use std::collections::BTreeMap;
use std::fmt::Write;
use std::sync::Arc;
use std::time::{Duration, Instant};

use lindworm_link::{BrokenCheck, CrashInfo, Inputs, Moment, ObjectInfo, Scenery};
use lindworm_run::ENGINE_VERSION;
use lindworm_world::{
    ActionKind, Actions, Button, Chosen, Pad, Pads, RandomPlayer, Scene, TICKS_PER_SECOND, Ways,
};
use serde::Deserialize;
use serde_json::Value;

use super::calls::Calls;
use super::edits::{Edit, try_out};
use super::game::{Game, Lost, find, names_of, several};
use super::overview::{read_scene, with_level};
use super::states::compare_states;
use super::tools::{count, read};
use super::values::{Asked, End, Wanted};
use crate::advice::{Dismissed, advice_for, tell};
use crate::project::{Folder, RUNS, manual};
use crate::runs::{Player, Runs, SavedRun, code_stamp};

const MOST_LOG_LINES: usize = 60;
/// Longer changes of an earlier run are not written out.
const LONGEST_CHANGES: usize = 1000;
/// Of the games that failed in a series. More of them rarely show something new.
const MOST_SAVED: usize = 3;
/// What a call says that the AI gave up. Nobody hears it.
const GIVEN_UP: &str = "given up";
/// AI apps do not wait for an answer forever.
const LONGEST_SERIES: Duration = Duration::from_secs(60);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Arguments {
    #[serde(default)]
    inputs: Vec<Row>,
    run: Option<String>,
    until: Option<u32>,
    seed: Option<u64>,
    games: Option<u32>,
    level: Option<String>,
    /// To try out, as in `edit_scene`.
    #[serde(default)]
    changes: Vec<Value>,
    /// To tell at the end of each game.
    #[serde(default)]
    values: Vec<Wanted>,
    #[serde(default)]
    note: String,
    /// The name of a file for a test.
    keep: Option<String>,
    /// Whether to tell how long the rules took.
    #[serde(default)]
    times: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    /// What clicks or writes can leave it out.
    ticks: Option<u32>,
    #[serde(default)]
    held: Vec<String>,
    /// Actions that are directions, with where they point.
    #[serde(default)]
    ways: BTreeMap<String, [f32; 2]>,
    mouse: Option<Mouse>,
    /// The mouse goes down here in the first tick, and up in the second.
    click: Option<Mouse>,
    /// One letter in every tick.
    #[serde(default)]
    write: String,
    /// What player 2 does meanwhile, player 3, and so on.
    #[serde(default)]
    others: Vec<Other>,
    bot: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Other {
    #[serde(default)]
    held: Vec<String>,
    #[serde(default)]
    ways: BTreeMap<String, [f32; 2]>,
}

#[derive(Deserialize)]
#[serde(untagged, expecting = "expected a place such as [3, 0.5], or the name of an object")]
enum Mouse {
    Place([f64; 2]),
    Object(String),
}

impl Row {
    /// How many ticks it takes.
    fn length(&self) -> usize {
        let clicks = if self.click.is_some() { 2 } else { 0 };
        let done = self.write.chars().count() + clicks;
        done.max(self.ticks.unwrap_or(0) as usize)
    }
}

/// A [`Row`] that fits the game.
enum Order<'a> {
    /// The pads have everything but the mouse.
    Keys {
        ticks: u32,
        pads: Pads,
        mouse: Option<&'a Mouse>,
    },
    Bot {
        ticks: u32,
        name: &'a str,
    },
}

impl<'a> Order<'a> {
    /// What a row asks for, one after the other.
    fn all_of(
        row: &'a Row,
        bots: &'a [String],
        actions: &Actions,
    ) -> Result<Vec<Order<'a>>, String> {
        let Some(wanted) = &row.bot else { return Order::by_hand(row, actions) };
        let has_keys = !row.held.is_empty() || !row.ways.is_empty() || !row.write.is_empty();
        let has_mouse = row.mouse.is_some() || row.click.is_some();
        if has_keys || has_mouse || !row.others.is_empty() {
            return Err("A bot chooses keys and mouse by itself. Leave out `held`, `ways`, \
                        `mouse`, `click`, `write` and `others`, or `bot`."
                .to_owned());
        }
        let ticks = row.ticks.ok_or_else(no_ticks)?;
        Ok(vec![Order::Bot { ticks, name: find_bot(bots, wanted)? }])
    }

    /// First the click, then the letters, and then whatever is left of its ticks.
    fn by_hand(row: &'a Row, actions: &Actions) -> Result<Vec<Order<'a>>, String> {
        let others = row.others.iter().map(|other| pad(&other.held, &other.ways, actions));
        let others: Vec<Pad> = others.collect::<Result<_, _>>()?;
        let with_others = |first: Pad| match others[..] {
            [] => Pads::from(first),
            _ => Pads::of_players(std::iter::once(first).chain(others.iter().copied())),
        };
        let up = pad(&row.held, &row.ways, actions)?;
        let mouse = row.mouse.as_ref();
        let mut orders = Vec::new();
        if let Some(place) = &row.click {
            if mouse.is_some() {
                return Err("Leave out `mouse`, because `click` moves it.".to_owned());
            }
            let held = row.held.iter().cloned().chain(["MouseLeft".to_owned()]);
            let down = pad(&held.collect::<Vec<_>>(), &row.ways, actions)?;
            let (down, up) = (with_others(down), with_others(up));
            orders.push(Order::Keys { ticks: 1, pads: down, mouse: Some(place) });
            orders.push(Order::Keys { ticks: 1, pads: up, mouse: None });
        }
        for letter in row.write.chars() {
            let pads = with_others(up.with_letter(Some(letter)));
            orders.push(Order::Keys { ticks: 1, pads, mouse });
        }
        if let Some(ticks) = row.ticks {
            let done = u32::try_from(orders.len()).unwrap_or(u32::MAX);
            let (ticks, pads) = (ticks.saturating_sub(done), with_others(up));
            orders.push(Order::Keys { ticks, pads, mouse });
        }
        if orders.is_empty() { Err(no_ticks()) } else { Ok(orders) }
    }
}

fn no_ticks() -> String {
    "This step needs `ticks`, for how long it is.".to_owned()
}

/// A bot can be named with its module or without it.
fn find_bot<'a>(bots: &'a [String], wanted: &str) -> Result<&'a str, String> {
    let is_wanted = |bot: &&String| *bot == wanted || bot.rsplit("::").next() == Some(wanted);
    if let Some(bot) = bots.iter().find(is_wanted) {
        return Ok(bot);
    }
    if wanted == RandomPlayer::NAME {
        return Ok(RandomPlayer::NAME);
    }
    let known = match bots {
        [] => "It has none yet.".to_owned(),
        bots => format!("It has: {}.", bots.join(", ")),
    };
    Err(format!(
        "The game has no bot called `{wanted}`. {known} {}/code.md shows how to write one. \
         `{}` is always there, and presses anything.",
        manual(),
        RandomPlayer::NAME
    ))
}

/// The advice for the game that was just played, and measured.
fn advise(folder: &Folder, scene: &Scene, game: &Game) -> String {
    let dismissed = Dismissed::open(folder.working_folder().join("advice"));
    let tick_ms = game.speed.total_of_last(120).map(|(average, ..)| average);
    tell(&advice_for(scene, tick_ms, &dismissed))
}

pub fn play(folder: &Folder, arguments: Value, calls: &Calls) -> Result<String, String> {
    let arguments: Arguments = read(arguments)?;
    let Arguments { inputs: rows, run, until, seed, games, level, .. } = arguments;
    let Arguments { changes, values, note, keep, times, .. } = arguments;
    let edits: Vec<Edit> = read(Value::Array(changes.clone()))?;
    if run.is_some() && seed.is_some() {
        return Err("A repeated run keeps its seed. Leave out `seed` or `run`.".to_owned());
    }
    if run.is_none() && until.is_some() {
        return Err("`until` says how much of `run` to repeat, so `run` is needed too.".to_owned());
    }
    if run.is_some() && games.is_some() {
        return Err("Every game starts anew. Leave out `games` or `run`.".to_owned());
    }
    if games == Some(0) {
        return Err("`games` has to be at least 1.".to_owned());
    }
    if keep.is_some() && games.is_some() {
        return Err("Only a single game can be kept. Leave out `games` or `keep`.".to_owned());
    }
    if times && games.is_some() {
        return Err("Only a single game is measured. Leave out `games` or `times`.".to_owned());
    }
    let runs = Runs::of(folder);
    // Before a long game is played for nothing.
    keep.as_ref().map(|name| runs.name_to_keep(name)).transpose()?;
    let (mut scene, mut warnings) = read_scene(folder)?;
    let earlier = run.map(|name| runs.load(&name).map(|run| (run, name))).transpose()?;
    if let (Some((run, name)), Some(until)) = (&earlier, until)
        && until > run.ticks()
    {
        return Err(format!("{name} has no tick {until}. It ends after {}.", run.ticks()));
    }
    let repeated = earlier.as_ref().map_or(0, |(run, _)| until.unwrap_or(run.ticks())) as usize;
    let all = rows.iter().fold(repeated, |sum, row| sum.saturating_add(row.length()));
    if all == 0 {
        return Err("Say what the player does with `inputs`, or name a `run` to repeat. \
[{\"ticks\": 60}] waits for a second."
            .to_owned());
    }

    // What everybody pressed is kept for every tick, and how the game was after it.
    const BYTES_PER_TICK: u64 = 64;
    if !crate::memory::holds((all as u64).saturating_mul(BYTES_PER_TICK)) {
        return Err(format!("There is not enough memory for {all} ticks."));
    }

    let mut game = Game::build(folder)?;
    if !edits.is_empty() {
        let tried = count(edits.len(), "change");
        scene = try_out(folder, &mut game, edits, calls)?;
        let _ =
            writeln!(warnings, "Played with {tried} that the files of the project do not have.");
    }
    // Only now, because `changes` can add actions: presses of those would be lost if
    // the run had been translated to the actions of the project first.
    let earlier = earlier.map(|(run, name)| (run.with_actions(&scene.actions), name));
    let mut inputs = earlier.as_ref().map(|(run, _)| run.inputs()).unwrap_or_default();
    inputs.truncate(repeated);
    let bots = game.bots.clone();
    let orders = rows.iter().map(|row| Order::all_of(row, &bots, &scene.actions));
    let orders: Vec<Order> =
        orders.collect::<Result<Vec<_>, String>>()?.into_iter().flatten().collect();
    let asked = Asked::new(&values, &game.components)?;
    // A repeated run keeps its level, and what the player had chosen before it.
    let start = earlier.as_ref().and_then(|(run, _)| Scene::parse(&run.scene).ok());
    let start = start.unwrap_or_default();
    let chosen = Chosen::from_lines(start.chosen.lines(&start.game), &scene.game);
    let scene = Scene { chosen, ..with_level(scene, level.or(start.level))? };
    let seed = earlier.as_ref().map_or(seed.unwrap_or(1), |(run, _)| run.seed);
    let scene_text = scene.write();
    let code = code_stamp(folder);
    let save = |game: &mut Game, played: &mut Played, seed: u64, note: String| {
        let mut run = played.finish(game, seed, &scene_text);
        (run.note, run.code, run.changes) = (note, code, changes.clone());
        run.engine = ENGINE_VERSION.to_owned();
        (runs.add(&run), run)
    };
    // Most of what random keys press has nothing to do with what goes wrong. A repeated
    // run stays as it is, to be compared with the earlier one.
    let is_random = |order: &Order| matches!(order, Order::Bot { name: RandomPlayer::NAME, .. });
    let is_random = earlier.is_none() && orders.iter().any(is_random);
    let shorten = |game: &mut Game, played: &mut Played, seed: u64| {
        if is_random { played.shorten(game, seed, &scene_text) } else { None }
    };
    if let Some(games) = games {
        let save = |game: &mut Game, played: &mut Played, seed: u64| {
            let before = shorten(game, played, seed);
            let shortened = before.map(|before| shortened_from(before, played));
            let note =
                format!("Seed {seed} of {games} games. {} {note}", shortened.unwrap_or_default());
            match save(game, played, seed, note.trim_end().to_owned()).0 {
                Ok(name) if before.is_some() => {
                    format!("Saved as {name}, shortened to {} ticks.", played.inputs.len())
                }
                Ok(name) => format!("Saved as {name}"),
                Err(error) => format!("Cannot save it: {error}"),
            }
        };
        let series = Series { scene: &scene, first: seed, games, orders: &orders, asked: &asked };
        let text = play_many(&mut game, &series, &save, calls, all as u64);
        if calls.is_given_up() {
            return Err(GIVEN_UP.to_owned());
        }
        return Ok(warnings + &text);
    }
    let go_on = |ticks| calls.go_on(ticks, all as u64, "ticks");
    let mut played = Played::new(&mut game, seed, &scene_text, inputs, &orders, &go_on);
    if calls.is_given_up() {
        return Err(GIVEN_UP.to_owned());
    }
    let mut note = note;
    if let Some(before) = shorten(&mut game, &mut played, seed) {
        let shortened = shortened_from(before, &played);
        note = format!("{shortened} {note}").trim_end().to_owned();
        played.hints.push(shortened);
    }
    let end = played.read_end(&mut game, &asked);
    let took = times.then(|| game.speed.tell() + &advise(folder, &scene, &game));
    let (name, saved) = save(&mut game, &mut played, seed, note);
    // The game was played. What came out of it is told even if it cannot be kept.
    let saved_as = match name {
        Ok(name) => format!("Saved as {name}:"),
        Err(error) => format!("Cannot save the run: {error}. It had"),
    };

    let mut text = format!("{saved_as} {}", count(saved.ticks() as usize, "tick"));
    let seconds = saved.ticks() as f32 / TICKS_PER_SECOND as f32;
    let _ = writeln!(text, " ({seconds:.1} s), seed {seed}.");
    match keep.map(|name| runs.keep(&saved, &name)) {
        Some(Ok(file)) => {
            let _ = writeln!(
                text,
                "A test can repeat it with kept_run::<World>(include_str!(\"../{RUNS}/{file}\"), \
&scenes.actions). {}/code.md shows how under \"Repeat a run in a test\".",
                manual()
            );
        }
        Some(Err(problem)) => {
            let _ = writeln!(text, "{problem}");
        }
        None => {}
    }
    text.push_str(&warnings);
    describe_crash(&mut text, saved.crash.as_ref());
    describe_broken(&mut text, played.last.as_ref());
    if let Some((earlier, earlier_name)) = &earlier {
        text.push_str(&left_out(earlier, earlier_name, &saved));
        text.push_str(&compare(earlier, earlier_name, &saved, repeated as u32));
    }
    for hint in &played.hints {
        let _ = writeln!(text, "{hint}");
    }
    if let Some(end) = end.filter(|end| !end.is_empty()) {
        let _ = writeln!(text, "At the end: {}", asked.tell(&end));
    }
    if let Some(took) = took {
        let _ = writeln!(text, "{took}");
    }
    describe_log(&mut text, &saved.log);
    let printed = game.printed.trim();
    // A lost game takes its last lines along in its message.
    let is_told = saved.lost().is_some_and(|crash| crash.message.ends_with(printed));
    if !printed.is_empty() && !is_told {
        let _ = writeln!(text, "The game printed:\n{printed}");
    }
    if let Some(last) = &played.last {
        text.push_str(&describe_objects(&scene, &last.objects));
    }
    Ok(text.trim_end().to_owned())
}

fn shortened_from(before: usize, played: &Played) -> String {
    let now = played.inputs.len();
    format!("Shortened from {before} ticks to {now}, and the same still goes wrong.")
}

/// Says so if the earlier run had changes that this one goes without.
fn left_out(earlier: &SavedRun, name: &str, now: &SavedRun) -> String {
    if earlier.changes.is_empty() || earlier.changes == now.changes {
        return String::new();
    }
    let changes = Value::Array(earlier.changes.clone()).to_string();
    let what = if changes.len() > LONGEST_CHANGES { String::new() } else { format!(": {changes}") };
    format!(
        "{name} was played with other `changes`, which the files of the project do not have. \
Give them again to keep them{what}\n"
    )
}

/// The same orders with one seed after the other.
struct Series<'a> {
    scene: &'a Scene,
    first: u64,
    games: u32,
    orders: &'a [Order<'a>],
    asked: &'a Asked,
}

/// `save` keeps a game that failed, and tells where.
/// `ticks` is how long one game is.
fn play_many(
    game: &mut Game,
    series: &Series,
    save: &dyn Fn(&mut Game, &mut Played, u64) -> String,
    calls: &Calls,
    ticks: u64,
) -> String {
    let Series { scene, first, games, orders, asked } = *series;
    let start = Instant::now();
    let scene_text = scene.write();
    let mut lines = String::new();
    let mut ends: Vec<End> = Vec::new();
    let mut last = Arc::default();
    let mut done = 0;
    let mut failed = 0;
    let mut why = "";
    for number in 0..games {
        let seed = first.wrapping_add(number.into());
        let all = u64::from(games).saturating_mul(ticks);
        let before = u64::from(number) * ticks;
        let go_on = |ticks| calls.go_on(before + ticks, all, "ticks");
        let mut played = Played::new(game, seed, &scene_text, Vec::new(), orders, &go_on);
        if calls.is_given_up() {
            break;
        }
        let end = played.read_end(game, asked);
        let told = end.as_ref().map(|end| asked.tell(end)).unwrap_or_default();
        let mut line = sum_up(&played, scene, &told);
        if played.has_broken_rules() {
            failed += 1;
            if failed <= MOST_SAVED {
                let told = played.hints.len();
                add_sentence(&mut line, &save(game, &mut played, seed));
                for hint in &played.hints[told..] {
                    add_sentence(&mut line, hint.trim_end());
                }
            }
        }
        let _ = writeln!(lines, "  seed {seed}: {line}");
        ends.extend(end);
        last = played.last.map(|last| last.objects).unwrap_or_default();
        done += 1;
        if played.is_lost {
            why = " The others were left out, because the game does not answer anymore.";
            break;
        }
        if start.elapsed() > LONGEST_SERIES {
            why = " The others were left out, because it took too long.";
            break;
        }
    }
    let mut text = format!("Played {}.", count(done as usize, "game"));
    if done < games {
        let next = first.wrapping_add(done.into());
        let _ = write!(text, "{why} The next seed is {next}.");
    }
    let _ = match failed {
        0 => write!(text, " They are not saved."),
        1 => write!(text, " One failed."),
        _ => write!(text, " {failed} failed, and the first {} are saved.", failed.min(MOST_SAVED)),
    };
    let _ = writeln!(text, " Play a `seed` on its own to look at it.\n{lines}");
    let all = asked.sum_up(&ends);
    if !all.is_empty() {
        let _ = write!(text, "In {}:\n{all}", count(ends.len(), "game"));
    }
    let missing = asked.missing(&ends).join(" or ");
    if !ends.is_empty() && !missing.is_empty() {
        let names = names_of(&last, &last);
        let _ = writeln!(text, "No game had {missing}. The last one ended with: {names}.");
    }
    text.trim_end().to_owned()
}

/// Adds a sentence to a line that is one already, with one point between them.
fn add_sentence(line: &mut String, sentence: &str) {
    if !line.ends_with('.') {
        line.push('.');
    }
    line.push(' ');
    line.push_str(sentence);
}

/// How a game ended, in one line. `values` are those that were asked for.
fn sum_up(played: &Played, scene: &Scene, values: &str) -> String {
    let mut text = count(played.inputs.len(), "tick");
    if let Some(crash) = &played.crash {
        let message = crash.message.lines().next().unwrap_or_default();
        let _ = write!(text, ", crashed in tick {}: {message}", crash.tick);
    }
    if let Some(broken) = played.last.as_ref().and_then(|last| last.broken.as_ref()) {
        let BrokenCheck { tick, check, message } = broken;
        let _ = write!(text, ", broke the check `{check}` in tick {tick}: {message}");
    }
    for hint in &played.hints {
        add_sentence(&mut text, hint.trim_end());
    }
    if !values.is_empty() {
        add_sentence(&mut text, values);
    }
    if let Some((tick, line)) = played.log.last() {
        add_sentence(&mut text, &format!("Last log line in tick {tick}: {line}"));
    }
    let gone = played.last.as_ref().map(|last| gone(scene, &last.objects)).unwrap_or_default();
    if !gone.is_empty() {
        add_sentence(&mut text, &format!("Gone: {}", gone.join(", ")));
    }
    text
}

#[derive(Default)]
struct Played {
    /// Also the one of the tick that crashed.
    inputs: Vec<Inputs>,
    log: Vec<(u32, String)>,
    crash: Option<CrashInfo>,
    last: Option<Moment>,
    /// What the AI should know about its orders.
    hints: Vec<String>,
    /// Whether a bot could not go on. The rules are not to blame.
    has_failed: bool,
    /// Whether the game does not answer anymore.
    is_lost: bool,
}

impl Played {
    /// Starts anew, repeats the inputs, and follows the orders.
    fn new(
        game: &mut Game,
        seed: u64,
        scene: &str,
        inputs: Vec<Inputs>,
        orders: &[Order],
        go_on: &dyn Fn(u64) -> bool,
    ) -> Played {
        let mut played = Played { inputs, ..Played::default() };
        let mut repeating = |tick: u32| go_on(tick.into());
        match game.run(seed, scene, played.inputs.clone(), &mut repeating) {
            Ok(result) => {
                played.log = result.log;
                played.take(result.moment);
            }
            Err(lost) => played.lose(lost),
        }
        for order in orders {
            let is_over = played.is_lost || played.crash.is_some() || played.has_failed;
            if is_over || !go_on(played.inputs.len() as u64) {
                break;
            }
            match order {
                Order::Keys { ticks, pads, mouse } => {
                    played.press(game, *ticks, pads, *mouse, go_on);
                }
                Order::Bot { ticks, name } => played.follow(game, *ticks, name, go_on),
            }
        }
        played
    }

    /// The run as far as it was played, with a hash for each tick.
    fn finish(&mut self, game: &mut Game, seed: u64, scene: &str) -> SavedRun {
        let mut run = SavedRun::new(Player::Ai, seed, scene, &self.inputs);
        run.log.clone_from(&self.log);
        run.crash.clone_from(&self.crash);
        if self.is_lost {
            return run;
        }
        match game.hashes() {
            Ok(hashes) => {
                (run.hashes, run.tables, run.parts) = (hashes.all, hashes.tables, hashes.parts);
            }
            Err(problem) => {
                self.hints.push(format!("Going through the run once more failed: {problem}"));
            }
        }
        self.hints.extend(game.strays());
        run
    }

    /// Plays a shorter run instead, if rules went wrong and one can be found that can
    /// replace this one. Returns how many ticks there were before.
    fn shorten(&mut self, game: &mut Game, seed: u64, scene: &str) -> Option<usize> {
        if !self.has_broken_rules() || self.is_lost || self.has_failed {
            return None;
        }
        let inputs = match game.shorten() {
            Ok(inputs) => inputs?,
            Err(problem) => {
                self.give_up_shortening(&problem);
                return None;
            }
        };
        let before = self.inputs.len();
        if inputs.len() >= before {
            return None;
        }
        let shorter = Played::new(game, seed, scene, inputs, &[], &|_| true);
        if !shorter.can_replace(self) {
            match &shorter.crash {
                Some(crash) if shorter.is_lost => self.give_up_shortening(&crash.message),
                _ => self.go_back_to(game, seed, scene),
            }
            return None;
        }
        let hints = std::mem::take(&mut self.hints);
        *self = shorter;
        self.hints.splice(0..0, hints);
        Some(before)
    }

    /// Whether this shorter run can be kept instead of the longer one. It has to fail,
    /// which rules that use something outside of the world might not do again. And it is
    /// made shorter up to what goes wrong first, so a crash that came later would be lost.
    fn can_replace(&self, longer: &Played) -> bool {
        !self.is_lost && self.has_broken_rules() && (longer.crash.is_none() || self.crash.is_some())
    }

    /// The game does not answer anymore, so nothing more can be asked of it.
    fn give_up_shortening(&mut self, problem: &str) {
        self.is_lost = true;
        self.hints.push(format!("The run cannot be shortened: {problem}"));
    }

    /// Repeats this run again, because the game has played another one since.
    fn go_back_to(&mut self, game: &mut Game, seed: u64, scene: &str) {
        if let Err(lost) = game.run(seed, scene, self.inputs.clone(), &mut |_| true) {
            self.is_lost = true;
            self.hints.push(format!("The game was lost: {}", lost.problem));
        }
    }

    fn has_broken_rules(&self) -> bool {
        self.crash.is_some() || self.last.as_ref().is_some_and(|last| last.broken.is_some())
    }

    /// Nothing if the game does not answer anymore.
    fn read_end(&mut self, game: &mut Game, asked: &Asked) -> Option<End> {
        let last = self.last.as_ref().filter(|_| !self.is_lost)?;
        match asked.read(game, last) {
            Ok(end) => Some(end),
            Err(problem) => {
                self.hints.push(format!("The values cannot be read: {problem}"));
                None
            }
        }
    }

    fn take(&mut self, moment: Moment) {
        if let Some(crash) = &moment.crash {
            self.inputs.truncate(crash.tick as usize);
            self.crash = Some(crash.clone());
        }
        self.last = Some(moment);
    }

    fn lose(&mut self, lost: Lost) {
        self.is_lost = true;
        self.inputs.truncate(lost.tick as usize);
        let system = String::new();
        self.crash =
            Some(CrashInfo { tick: lost.tick, system, message: lost.problem, place: None });
    }

    fn press(
        &mut self,
        game: &mut Game,
        ticks: u32,
        pads: &Pads,
        mouse: Option<&Mouse>,
        go_on: &dyn Fn(u64) -> bool,
    ) {
        let mut is_found = false;
        if let (Some(Mouse::Object(wanted)), Some(now)) = (mouse, &self.last)
            && let Some(problem) = several(&find(&now.objects, wanted), wanted, &now.objects)
        {
            self.hints.push(format!("{problem} The mouse follows the first one that is drawn."));
        }
        for _ in 0..ticks {
            if !go_on(self.inputs.len() as u64) {
                return;
            }
            let Some(last) = self.last.as_ref().filter(|_| self.crash.is_none()) else { return };
            let target = mouse.and_then(|mouse| place_of(last, mouse));
            is_found |= target.is_some();
            let mouse = target.map_or_else(|| self.mouse(), |(view, at)| in_view(view, at));
            let input = with_mouse(pads, mouse).to_bits();
            self.inputs.push(input.clone());
            match game.step(input) {
                Ok(moment) => {
                    if moment.crash.is_none() {
                        let lines = moment.log.iter();
                        self.log.extend(lines.map(|line| (moment.tick, line.clone())));
                    }
                    self.take(moment);
                }
                Err(problem) => self.lose(Lost { tick: self.inputs.len() as u32, problem }),
            }
        }
        if let Some(Mouse::Object(wanted)) = mouse
            && !is_found
        {
            self.hints.push(format!(
                "The mouse could not follow `{wanted}` up to tick {}, because no such object was drawn.",
                self.inputs.len()
            ));
        }
    }

    fn follow(&mut self, game: &mut Game, ticks: u32, bot: &str, go_on: &dyn Fn(u64) -> bool) {
        let before = self.inputs.len();
        let (run, end) = game.play(bot, ticks, &mut |done| go_on((before + done) as u64));
        for (tick, lines) in (before as u32 + 1..).zip(run.logs) {
            self.log.extend(lines.into_iter().map(|line| (tick, line)));
        }
        self.inputs.extend(run.inputs);
        let now = self.inputs.len();
        match (end, run.problem) {
            (Ok(moment), None) => {
                self.take(moment);
                if self.crash.is_none() && now < before + ticks as usize {
                    self.hints.push(format!("The bot `{bot}` stopped after tick {now}."));
                }
            }
            (end, Some(problem)) => {
                self.is_lost = end.is_err();
                self.last = end.ok();
                self.hints.push(format!("The bot `{bot}` failed after tick {now}: {problem}"));
                self.has_failed = true;
            }
            (Err(problem), None) => self.lose(Lost { tick: now as u32, problem }),
        }
    }

    /// Where the mouse is now, in the units of a [`Pad`].
    fn mouse(&self) -> [i16; 2] {
        self.inputs.last().map_or([0, 0], |input| Pads::from_bits(input).first().mouse())
    }
}

/// The mouse belongs to player 1.
fn with_mouse(pads: &Pads, mouse: [i16; 2]) -> Pads {
    let all = pads.clone().with_first(pads.first().with_mouse(mouse));
    match pads.get(1) {
        Some(player) => all.with_player(1, player.with_mouse(mouse)),
        None => all,
    }
}

/// Where the mouse should point to in the world. An object may not be there yet,
/// or be gone.
///
/// Player 1 has the first view. With a shared window, menus are in views of their own.
fn place_of<'a>(now: &'a Moment, mouse: &Mouse) -> Option<(&'a Scenery, [f64; 2])> {
    let wanted = match mouse {
        Mouse::Place(place) => return Some((&now.views[0], *place)),
        Mouse::Object(wanted) => find(&now.objects, wanted),
    };
    let is_wanted = |id: u64| wanted.iter().any(|object| object.id == id);
    now.views.iter().find_map(|view| {
        let found = view.items.iter().find(|item| is_wanted(item.object))?;
        Some((view, view.in_world(found.center)))
    })
}

/// Where the mouse has to be in the window for this place in a view, in the units of a [`Pad`].
fn in_view(view: &Scenery, place: [f64; 2]) -> [i16; 2] {
    // Half of a window is this many times as wide and high as half the height of a camera. The
    // keys of this tool come from a window that is just as wide as every camera has to be.
    const WINDOW: [f32; 2] = [16.0 / 9.0, 1.0];
    let [left, bottom, right, top] = view.part;
    let size = [right - left, top - bottom];
    // Where a part is higher than that, it shows more above and below, and else at the sides.
    let shape = size[0] / size[1];
    let shown = if shape >= 1.0 { [WINDOW[0] * shape, 1.0] } else { [WINDOW[0], 1.0 / shape] };
    let middle = [left + right - 1.0, bottom + top - 1.0];
    let half = (view.height / 2.0).max(f32::EPSILON);
    let place = view.seen_from_origin(place);
    let part = |axis: usize| {
        let inner = (place[axis] - view.center[axis]) / half / shown[axis];
        let outer = (inner * size[axis] + middle[axis]) * WINDOW[axis];
        // The conversion stops at the ends of the range.
        (outer * f32::from(Pad::MOUSE_UNIT)).round() as i16
    };
    [part(0), part(1)]
}

/// Everything that is held down, by the names of actions, keys and mouse buttons.
fn pad(
    held: &[String],
    ways: &BTreeMap<String, [f32; 2]>,
    actions: &Actions,
) -> Result<Pad, String> {
    let (mut buttons, mut places) = (Vec::new(), Vec::new());
    for name in held {
        let is_it = |button: &&Button| format!("{button:?}").eq_ignore_ascii_case(name);
        if let Some(place) = actions.place(name, ActionKind::Button) {
            places.push(place);
        } else if let Some(button) = Button::ALL.iter().find(is_it) {
            buttons.push(*button);
        } else {
            return Err(no_such_button(name, actions));
        }
    }
    let mut all = Ways::default();
    for (name, way) in ways {
        let place = actions.place(name, ActionKind::Direction).ok_or_else(|| {
            let known = names(actions, ActionKind::Direction).join(", ");
            let known = if known.is_empty() { "none" } else { &known };
            format!("There is no action called `{name}` that is a direction. There are: {known}.")
        })?;
        let unit = f32::from(Pad::WAY_UNIT);
        all[place as usize] = way.map(|part| (part.clamp(-1.0, 1.0) * unit).round() as i8);
    }
    Ok(Pad::new(buttons.into_iter(), [0, 0]).with_actions(places.into_iter(), all))
}

fn names(actions: &Actions, kind: ActionKind) -> Vec<String> {
    actions.of_kind(kind).map(|action| action.name.clone()).collect()
}

fn no_such_button(name: &str, actions: &Actions) -> String {
    if actions.get(name).is_some() {
        return format!(
            "`{name}` is a direction. Give it in `ways`, as in {{\"{name}\": [1, 0]}}."
        );
    }
    let mut known = names(actions, ActionKind::Button);
    known.extend(Button::ALL.iter().map(|button| format!("{button:?}")));
    format!("There is no action or button called `{name}`. There are: {}.", known.join(", "))
}

/// What was added and removed since the start.
fn describe_objects(scene: &Scene, objects: &[ObjectInfo]) -> String {
    let added = objects.iter().filter(|object| object.scene_id.is_none()).cloned();
    let added: Vec<ObjectInfo> = added.collect();
    let gone = gone(scene, objects);
    let mut text = String::from("At the end, the objects of the scene are there");
    if !gone.is_empty() {
        let _ = write!(text, " except {}", gone.join(", "));
    }
    if !added.is_empty() {
        let _ = write!(text, ", and also {}", names_of(&added, objects));
    }
    text.push_str(".\n");
    text
}

/// The objects of the scene that are not there anymore.
fn gone<'a>(scene: &'a Scene, objects: &[ObjectInfo]) -> Vec<&'a str> {
    // Copies and levels have the ids of their own scenes.
    let is_there = |id: u32| {
        objects.iter().any(|object| object.scene_id == Some(id) && object.part_of.is_none())
    };
    let gone = scene.objects.iter().filter(|object| !is_there(object.id));
    gone.map(|object| object.name.as_str()).collect()
}

pub fn describe_crash(text: &mut String, crash: Option<&CrashInfo>) {
    let Some(crash) = crash else { return };
    let _ = write!(text, "Crash in tick {}", crash.tick);
    if !crash.system.is_empty() {
        let _ = write!(text, ", in the system `{}`", crash.system);
    }
    let _ = write!(text, ": {}", crash.message);
    if let Some((file, line)) = &crash.place {
        let _ = write!(text, " ({file}:{line})");
    }
    text.push('\n');
}

/// Tells the first check that did not hold in the run of this moment.
pub fn describe_broken(text: &mut String, now: Option<&Moment>) {
    let Some(broken) = now.and_then(|now| now.broken.as_ref()) else { return };
    let BrokenCheck { tick, check, message } = broken;
    let _ = writeln!(text, "The check `{check}` does not hold in tick {tick}: {message}");
}

pub fn describe_log(text: &mut String, log: &[(u32, String)]) {
    if log.is_empty() {
        text.push_str("The log is empty.\n");
        return;
    }
    let skipped = log.len().saturating_sub(MOST_LOG_LINES);
    let _ = match skipped {
        0 => writeln!(text, "Log, with ticks:"),
        _ => writeln!(
            text,
            "The last {MOST_LOG_LINES} of {} lines of the log, with ticks:",
            log.len()
        ),
    };
    for (tick, line) in &log[skipped..] {
        let _ = writeln!(text, "  {tick}: {line}");
    }
}

/// What is different in the ticks that both runs have.
fn compare(earlier: &SavedRun, name: &str, now: &SavedRun, repeated: u32) -> String {
    let crash = |run: &SavedRun| run.crash.clone().filter(|crash| crash.tick <= repeated);
    let mut text = format!("Compared with {name}:");
    if let Some(engine) = earlier.other_engine() {
        let _ = write!(
            text,
            " it was made with Lindworm {engine}, and this is {ENGINE_VERSION}, whose rules can \
             be others."
        );
    }
    match (crash(earlier), crash(now)) {
        (None, None) => {}
        (Some(old), Some(new)) if old.tick == new.tick && is_same_crash(&old, &new) => {
            text.push_str(" it still crashes in the same way.");
        }
        (Some(old), Some(new)) if old.tick == new.tick => {
            let _ = write!(
                text,
                " it crashed in tick {} before too, but with another message.",
                old.tick
            );
        }
        (Some(old), Some(new)) => {
            let _ = write!(
                text,
                " it crashed in tick {} before, and now in tick {}.",
                old.tick, new.tick
            );
        }
        (Some(old), None) => {
            let _ = write!(text, " it crashed in tick {} before, and now it does not.", old.tick);
        }
        (None, Some(_)) => text.push_str(" it did not crash before."),
    }
    match first_difference(&earlier.log, &now.log, repeated) {
        None => text.push_str(" The log is the same."),
        Some((tick, old, new)) => {
            let quoted =
                |line: Option<&str>| line.map_or("nothing".to_owned(), |line| format!("`{line}`"));
            let _ = write!(
                text,
                " The log is different from tick {tick} on: {} before, and {} now.",
                quoted(old),
                quoted(new)
            );
        }
    }
    text.push_str(&compare_states(earlier, name, now, repeated));
    text.push('\n');
    text
}

fn is_same_crash(old: &CrashInfo, new: &CrashInfo) -> bool {
    // The first line says why a game was lost. What it printed comes after it, and
    // is no part of that.
    let why = |crash: &CrashInfo| match crash.system.is_empty() {
        true => crash.message.lines().next().unwrap_or_default().to_owned(),
        false => crash.message.clone(),
    };
    old.system == new.system && why(old) == why(new)
}

/// The first line of two logs that is not the same up to this tick.
pub fn first_difference<'a>(
    old: &'a [(u32, String)],
    new: &'a [(u32, String)],
    until: u32,
) -> Option<(u32, Option<&'a str>, Option<&'a str>)> {
    let line =
        |log: &'a [(u32, String)], place: usize| log.get(place).filter(|(tick, _)| *tick <= until);
    for place in 0..=old.len().max(new.len()) {
        let (old, new) = (line(old, place), line(new, place));
        if old == new {
            continue;
        }
        let tick = [old, new].into_iter().flatten().map(|(tick, _)| *tick).min()?;
        let at_that_tick = |line: Option<&'a (u32, String)>| {
            line.filter(|(at, _)| *at == tick).map(|(_, text)| text.as_str())
        };
        return Some((tick, at_that_tick(old), at_that_tick(new)));
    }
    None
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::{fs, process};

    use serde_json::json;

    use super::super::Home;
    use super::super::kept::tests::{ask, change_code, server};
    use super::*;
    use crate::runs::lost_message;
    use lindworm_world::{Game as _, Project, Tick, fx};

    /// A check does not hold from tick 10 on, and the rules panic in tick 50. With an
    /// object called Quits, they end the game instead, when a run is played again.
    const TROUBLE: &str = r#"
fn trouble(world: &mut World) {
    static PLAYED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if world.objects.find("Quits").is_none() {
        assert!(world.tick < 50, "it fell");
    } else if world.tick == 1 && PLAYED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        std::process::exit(3);
    }
}

fn is_young(world: &World) -> Option<String> {
    (world.tick >= 10).then(|| "too old".to_owned())
}
"#;

    /// A new project with these rules, and a server for it.
    fn troubled_game(name: &str) -> (PathBuf, Home) {
        let root = std::env::temp_dir().join(format!("lindworm-{name}-{}", process::id()));
        let _ = fs::remove_dir_all(&root);
        Folder::create(&root, "Trouble").unwrap();
        change_code(&root, "systems {", "systems {\n        trouble,");
        change_code(
            &root,
            "}\n}\n\nfn main",
            "}\n    checks {\n        is_young,\n    }\n}\n\nfn main",
        );
        change_code(&root, "lindworm::project!", "use lindworm::prelude::*;\n\nlindworm::project!");
        let main = fs::read_to_string(root.join("src/main.rs")).unwrap();
        fs::write(root.join("src/main.rs"), main + TROUBLE).unwrap();
        let home = server(&root);
        (root, home)
    }

    #[test]
    fn more_ticks_than_memory_can_hold_are_refused() {
        let root = std::env::temp_dir().join(format!("lindworm-endless-ai-{}", process::id()));
        let _ = fs::remove_dir_all(&root);
        crate::project::Folder::create(&root, "Endless").unwrap();
        // It cannot be built, so that nothing is played if the ticks get past.
        change_code(&root, "lindworm::project!", "compile_error!(\"no\");\nlindworm::project!");
        let rows = vec![json!({ "ticks": u32::MAX }); 100];
        let refused = ask(&server(&root), "play", &json!({ "inputs": rows })).unwrap_err();
        assert!(refused.starts_with("There is not enough memory"), "{refused}");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_crash_after_a_broken_check_is_not_lost_when_a_run_is_shortened() {
        let (root, home) = troubled_game("crash-ai");
        let inputs = json!([{ "ticks": 100, "bot": "random" }]);
        let played = ask(&home, "play", &json!({ "inputs": inputs })).unwrap();
        assert!(played.starts_with("Saved as ai-1: 50 ticks"), "{played}");
        assert!(played.contains("Crash in tick 50, in the system `trouble`: it fell"), "{played}");
        assert!(played.contains("is_young` does not hold in tick 10: too old"), "{played}");
        let saved = Runs::of(&Folder::open(&root).unwrap()).load("ai-1").unwrap();
        assert_eq!(saved.crash.map(|crash| crash.tick), Some(50));
        assert_eq!(saved.hashes.len(), 50, "the game is back at this run");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_first_difference_counts() {
        let log = |lines: &[(u32, &str)]| -> Vec<(u32, String)> {
            lines.iter().map(|(tick, line)| (*tick, (*line).to_owned())).collect()
        };
        let old = log(&[(3, "hit"), (9, "hit")]);
        let new = log(&[(3, "hit"), (7, "missed")]);
        assert_eq!(first_difference(&old, &new, 20), Some((7, None, Some("missed"))));
        assert_eq!(first_difference(&old, &new, 5), None);
        assert_eq!(first_difference(&old, &old[..1], 20), Some((9, Some("hit"), None)));
    }

    #[test]
    fn what_a_lost_game_printed_is_not_how_it_crashed() {
        let run = |system: &str, message: &str| {
            let mut run = SavedRun::new(Player::Ai, 0, "", &vec![Inputs::default(); 2]);
            let (system, message) = (system.to_owned(), message.to_owned());
            run.crash = Some(CrashInfo { tick: 2, system, message, place: None });
            run
        };
        let compared = |old: &SavedRun, new: &SavedRun| compare(old, "ai-1", new, 2);
        let lost = run("", &lost_message("Gone.", "one"));
        let same = compared(&lost, &run("", "Gone."));
        assert!(same.contains("it still crashes in the same way."), "{same}");
        let other = compared(&run("walk", "left\n1"), &run("walk", "left\n2"));
        assert!(other.contains("tick 2 before too, but with another message."), "{other}");
    }

    #[test]
    fn a_game_that_is_lost_while_a_run_is_shortened_ends_the_series() {
        let (root, home) = troubled_game("quit-ai");
        let inputs = json!([{ "ticks": 20, "bot": "random" }]);
        let quits = json!([{ "op": "add", "name": "Quits", "components": {} }]);
        let series = json!({ "inputs": inputs, "games": 3, "changes": quits });
        let played = ask(&home, "play", &series).unwrap();
        let told = "Played 1 game. The others were left out, because the game does not answer \
                    anymore. The next seed is 2.";
        assert!(played.contains(told), "{played}");
        assert!(played.contains("Saved as ai-1. The run cannot be shortened: "), "{played}");
        assert!(!played.contains("crashed in tick 1"), "{played}");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_shorter_run_that_does_not_fail_replaces_nothing() {
        let (check, message) = ("is_young".to_owned(), "too old".to_owned());
        let broken = Some(BrokenCheck { tick: 3, check, message });
        let last = Some(Moment { broken, ..Moment::default() });
        let longer = Played { last, ..Played::default() };
        let shorter = Played { last: Some(Moment::default()), ..Played::default() };
        assert!(!shorter.can_replace(&longer));
        // A game that was lost in the shorter run looks like a crash, and is none.
        let mut lost = Played::default();
        lost.lose(Lost { tick: 3, problem: "Gone.".to_owned() });
        assert!(!lost.can_replace(&longer));
    }

    #[test]
    fn a_line_of_a_game_has_single_points() {
        let message = "Star (#4.0) has no Coin. Use `get` if that can happen.".to_owned();
        let crash = CrashInfo { tick: 3, system: "walk".to_owned(), message, place: None };
        let hints = vec!["The bot stopped after tick 3.".to_owned()];
        let played = Played { crash: Some(crash), hints, ..Played::default() };
        let mut line = sum_up(&played, &Scene::default(), "");
        add_sentence(&mut line, "Saved as ai-2");
        assert!(line.ends_with(" happen. The bot stopped after tick 3. Saved as ai-2"), "{line}");
    }

    #[test]
    fn a_row_says_what_every_player_does() {
        let actions = "lindworm-actions 1\nbutton jump\n  Space\n";
        let actions = Actions::parse(actions).unwrap();
        let row = |text: Value| serde_json::from_value::<Row>(text).unwrap();
        let both =
            row(json!({ "held": ["jump"], "others": [{}, { "held": ["jump"] }], "ticks": 3 }));
        let orders = Order::all_of(&both, &[], &actions).unwrap();
        let [Order::Keys { ticks: 3, pads, .. }] = &orders[..] else { panic!("one order") };
        let pads = with_mouse(pads, [5, 6]);
        let jumps = |pad: &Pad| pad.with_mouse([0, 0]) == pads[1].with_mouse([0, 0]);
        assert_eq!(pads.iter().map(jumps).collect::<Vec<_>>(), [false, true, false, true]);
        let mouse = pads.iter().map(|pad| pad.mouse());
        assert_eq!(mouse.collect::<Vec<_>>(), [[5, 6], [5, 6], [0, 0], [0, 0]]);
        let with_bot = row(json!({ "bot": "random", "others": [{}], "ticks": 3 }));
        assert!(Order::all_of(&with_bot, &["random".to_owned()], &actions).is_err());
        let wrong = row(json!({ "others": [{ "held": ["fly"] }], "ticks": 3 }));
        assert!(Order::all_of(&wrong, &[], &actions).is_err());
    }

    #[test]
    fn bots_are_found_with_and_without_their_module() {
        let bots = ["bots::careful".to_owned(), "bots::wild".to_owned()];
        assert_eq!(find_bot(&bots, "wild"), Ok("bots::wild"));
        assert_eq!(find_bot(&bots, "bots::careful"), Ok("bots::careful"));
        let problem = find_bot(&bots, "ful").unwrap_err();
        assert!(problem.contains("bots::careful, bots::wild"), "{problem}");
    }

    #[test]
    fn the_mouse_points_into_the_world() {
        let part = [0.0, 0.0, 1.0, 1.0];
        let view = Scenery { part, height: 20.0, center: [4.0, 0.0], ..Scenery::default() };
        let wanted = [Pad::MOUSE_UNIT / 2, -Pad::MOUSE_UNIT];
        assert_eq!(in_view(&view, [9.0, -10.0]), wanted);
        let far = Scenery { origin: [2_000_000_000, -7], ..view };
        assert_eq!(in_view(&far, [2_000_000_009.0, -17.0]), wanted);
    }

    /// The game has to find the place again that was meant.
    #[test]
    fn the_mouse_points_into_a_part_of_the_window() {
        let camera = |player: i32, x: i32| {
            format!(
                "object 0000000{player} Camera {player}\n  place\n    position {x} 5\n  camera\n    \
                 player {player}\n    height 12\n\n"
            )
        };
        let menu = "object 00000009 Menu\n  place\n    position 3 2\n  overlay\n  shape\n\n";
        let scene = ["lindworm-scene 1\n\n", &camera(1, 10), &camera(2, 90), &camera(3, 50), menu];
        for players in 1..=3 {
            let scene = Scene::parse(&scene.concat()).unwrap();
            let (mut world, issues) = crate::stage::World::load(1, &scene);
            assert_eq!(issues, []);
            world.keys.join_up_to(3);
            let pads = (1..=players)
                .fold(Pads::default(), |pads, player| pads.with_player(player, Pad::default()));
            let mut step = |mouse: [i16; 2]| {
                let tick = Tick { number: 0, inputs: &with_mouse(&pads, mouse) };
                crate::stage::World::SYSTEMS.iter().for_each(|it| (it.run)(&mut world, &tick));
                let views = world.pictures_in(0).iter().map(lindworm_link::picture).collect();
                (world.mouse_of(1), Moment { views, ..Moment::default() })
            };
            let (_, now) = step([0, 0]);
            let has_all = now.views[0].part == [0.0, 0.0, 1.0, 1.0];
            assert_eq!(has_all, players == 1, "the window is shared");
            let (found, _) = step(in_view(&now.views[0], [11.5, 3.25]));
            let away = [found.x - fx!(11.5), found.y - fx!(3.25)].map(|way| way.abs() < fx!(0.02));
            assert_eq!(away, [true; 2], "{players} players: {found:?}");
        }
    }
}
