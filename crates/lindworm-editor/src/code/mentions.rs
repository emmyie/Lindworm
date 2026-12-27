//! Finds where code names pictures, their animations, sounds, fonts, scenes and actions.

use std::collections::BTreeMap;
use std::ops::Range;

use super::highlight::{TokenKind, highlight};
use super::line_and_column;
use crate::assets::Asset;

/// What a text in the code is the name of.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Named {
    Picture,
    Animation,
    Sound,
    Font,
    Scene,
    /// Of the player, such as `jump`.
    Action,
}

/// A name between quotation marks.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Mention {
    pub what: Named,
    pub name: String,
    /// Without the quotation marks, in bytes.
    pub range: Range<usize>,
    /// Both are counted from 1.
    pub line: u32,
    pub column: u32,
}

/// A row of a table that code asks for, as in `world.weapons["bow"]`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct RowMention {
    /// Whatever is asked. That can also be something else than a table.
    pub table: String,
    pub name: String,
    /// Without the quotation marks, in bytes.
    pub range: Range<usize>,
    /// Both are counted from 1.
    pub line: u32,
    pub column: u32,
}

/// Something that code says to the player, as in `text.say("Well done")`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Words {
    pub words: String,
    /// Both are counted from 1.
    pub line: u32,
    pub column: u32,
}

/// What all code files name. A file is only searched again when it changes.
#[derive(Default)]
pub struct CodeMentions {
    files: BTreeMap<String, Searched>,
    /// Goes up with every change.
    version: u64,
}

/// The text of a file, and what is in it.
struct Searched {
    text: String,
    mentions: Vec<Mention>,
    rows: Vec<RowMention>,
    said: Vec<Words>,
}

impl CodeMentions {
    /// Takes the names and the texts of all files.
    pub fn refresh(&mut self, files: impl Iterator<Item = (String, String)>) {
        let mut old = std::mem::take(&mut self.files);
        for (file, text) in files {
            let known = old.remove(&file).filter(|known| known.text == text);
            let found = known.unwrap_or_else(|| {
                self.version += 1;
                let (mentions, rows, said) = (mentions(&text), rows(&text), said(&text));
                Searched { text, mentions, rows, said }
            });
            self.files.insert(file, found);
        }
        self.version += old.len() as u64;
    }

    /// Changes together with the code.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// What it says to the player, together with the file.
    pub fn said(&self) -> impl Iterator<Item = (&str, &Words)> {
        let files = self.files.iter();
        files.flat_map(|(name, file)| file.said.iter().map(move |said| (name.as_str(), said)))
    }

    /// Whether this is anywhere in the code, whatever it means there.
    pub fn has_text(&self, text: &str) -> bool {
        self.files.values().any(|file| file.text.contains(text))
    }

    /// The names together with the file that they are in.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Mention)> {
        let files = self.files.iter();
        files.flat_map(|(name, file)| file.mentions.iter().map(move |found| (name.as_str(), found)))
    }

    /// The rows of tables together with the file that they are in.
    pub fn rows(&self) -> impl Iterator<Item = (&str, &RowMention)> {
        let files = self.files.iter();
        files.flat_map(|(name, file)| file.rows.iter().map(move |found| (name.as_str(), found)))
    }
}

/// Every text in square brackets behind a name, and every one that `get` is asked for.
pub fn rows(code: &str) -> Vec<RowMention> {
    let Texts { found, code_only } = Texts::of(code);
    let is_part = |letter: char| letter.is_alphanumeric() || letter == '_';
    let row = |range: Range<usize>| {
        let before = code_only[..range.start].trim_end();
        let before = before.strip_suffix('[').or_else(|| before.strip_suffix(".get("))?.trim_end();
        let table = before.rsplit(|letter| !is_part(letter)).next().filter(|it| !it.is_empty())?;
        let (line, column) = line_and_column(code, range.start);
        let name = meant(code, &range);
        Some(RowMention { table: table.to_owned(), name, range, line, column })
    };
    found.into_iter().filter_map(row).collect()
}

/// What takes something to say, up to that.
const SAY_STARTS: [&str; 3] = ["say(", "say_with(", "with_values("];
/// The fields that say something, also where a component is made.
const SAYING: [&str; 2] = ["text", "label"];

/// Every text that is said, or that a field for it is set to. Others may be said as well, but
/// could just as well be names.
fn said(code: &str) -> Vec<Words> {
    let Texts { found, code_only } = Texts::of(code);
    let starts = SAY_STARTS.iter().flat_map(|start| code_only.match_indices(start));
    let calls: Vec<Range<usize>> =
        starts.map(|(place, start)| inside(&code_only, place + start.len())).collect();
    // What is said can have a name first, as in `let words = "Well done";`.
    let named = calls.iter().filter_map(|call| {
        let first = *arguments(&code_only[call.clone()]).first()?;
        let bound = binding(&code_only[..call.start], first.trim().trim_start_matches('&'))?;
        let equals = code_only[bound.clone()].find('=')?;
        Some(bound.start + equals + 1..bound.end)
    });
    let ways: Vec<Range<usize>> = calls.iter().cloned().chain(named).collect();
    let is_said = |range: &Range<usize>| {
        let is_given = ways.iter().any(|way| {
            way.contains(&range.start) && is_value(&code_only[way.clone()], range, way.start)
        });
        let before = code_only[..range.start].trim_end();
        let field = before.strip_suffix(['=', ':']).unwrap_or_default().trim_end();
        let is_field = |name: &&str| {
            let before = field.strip_suffix(*name);
            before.is_some_and(|before| before.ends_with(['.', ' ', '{', ',', '(']))
        };
        is_given || SAYING.iter().any(is_field)
    };
    let words = found.into_iter().filter(is_said).map(|range| {
        let (line, column) = line_and_column(code, range.start);
        let words = meant(code, &range);
        Words { words, line, column }
    });
    words.filter(|said| !said.words.is_empty()).collect()
}

/// Whether the text at `range` stands between `r"` and `"`, or with any number of `#`.
fn is_raw(code: &str, range: &Range<usize>) -> bool {
    code[..range.start].trim_end_matches(['#', '"']).ends_with('r')
}

/// What Rust makes of the text of a literal at `range`, which is between its quotation marks.
fn meant(code: &str, range: &Range<usize>) -> String {
    let text = &code[range.clone()];
    if is_raw(code, range) { text.to_owned() } else { without_signs(text) }
}

/// What Rust makes of the text between two quotation marks, such as a new line of `\\n`.
fn without_signs(text: &str) -> String {
    let mut words = String::new();
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        if letter != '\\' {
            words.push(letter);
            continue;
        }
        match letters.next() {
            Some('n') => words.push('\n'),
            Some('t') => words.push('\t'),
            Some('u') => {
                let code: String = letters.by_ref().take_while(|letter| *letter != '}').collect();
                let code = u32::from_str_radix(code.trim_start_matches('{'), 16).ok();
                words.extend(code.and_then(char::from_u32));
            }
            // The text goes on at the next letter.
            Some('\n') => while letters.next_if(|letter| letter.is_whitespace()).is_some() {},
            Some(other) => words.push(other),
            None => {}
        }
    }
    words
}

/// Returns the new code if it asks the table for the row.
pub fn rename_row(code: &str, table: &str, [old, new]: [&str; 2]) -> Option<String> {
    let mut renamed = code.to_owned();
    let found = rows(code).into_iter().rev();
    for row in found.filter(|row| row.table == table && row.name == old) {
        let written = new.replace('\\', "\\\\").replace('"', "\\\"");
        // A raw text takes no signs, so that one that needs them becomes a plain one.
        if is_raw(code, &row.range) && written != new {
            let start = code[..row.range.start].trim_end_matches(['#', '"']).len() - 1;
            let after = &code[row.range.end + 1..];
            let end = code.len() - after.trim_start_matches('#').len();
            renamed.replace_range(start..end, &format!("\"{written}\""));
        } else if is_raw(code, &row.range) {
            renamed.replace_range(row.range, new);
        } else {
            renamed.replace_range(row.range, &written);
        }
    }
    (renamed != code).then_some(renamed)
}

/// What starts an animation, up to its name.
const STARTS: [&str; 2] = [".play(", "Animation::of("];
/// What takes the name of a sound, up to that name.
const SOUND_STARTS: [&str; 6] = [
    "sounds.play(",
    "sounds.play_at(",
    "sounds.play_music(",
    "Sound::of(",
    "SoundFile::from(",
    "SoundFile(",
];
/// What takes the name of a scene, up to that name.
const SCENE_STARTS: [&str; 4] = ["add_scene(", "open_level(", "SceneFile::from(", "SceneFile("];
/// What takes the names of two scenes.
const TWO_SCENES: [&str; 1] = ["open_level_with("];

/// What takes the name of an action, up to that name. Something else than the keys may
/// have functions with these names.
const ACTION_STARTS: [&str; 5] =
    ["keys.held(", "keys.pressed(", "keys.released(", "keys.direction_of(", "keys.ask_for_key("];
/// What a bot does. This takes lists of names. Tests call it on what a run returns.
const ACT: [&str; 1] = [".act("];

/// Every text that ends like a picture, a sound or a font, and every one that is given to a
/// function that takes a sound, a scene or an action, or starts an animation.
pub fn mentions(code: &str) -> Vec<Mention> {
    let Texts { found, code_only } = Texts::of(code);
    let calls_of = |starts: &[&str]| -> Vec<Range<usize>> {
        let starts = starts.iter().flat_map(|start| code_only.match_indices(start));
        starts.map(|(place, start)| inside(&code_only, place + start.len())).collect()
    };
    let (sounds, mut scenes) = (calls_of(&SOUND_STARTS), calls_of(&SCENE_STARTS));
    for call in calls_of(&TWO_SCENES) {
        let mut start = call.start;
        for argument in arguments(&code_only[call]) {
            scenes.push(start..start + argument.len());
            start += argument.len() + 1;
        }
    }
    let (actions, acts) = (calls_of(&ACTION_STARTS), calls_of(&ACT));
    let bound = bound_for(&code_only, &acts);
    // Something else may have a function called `play` too.
    let has_animations = code_only.to_lowercase().contains("animation");
    let animations = if has_animations { calls_of(&STARTS) } else { Vec::new() };
    let mut mentions = Vec::new();
    // No name has several lines.
    for range in found.into_iter().filter(|range| !code[range.clone()].contains('\n')) {
        let name = &code[range.clone()];
        let is_given = |call: &Range<usize>| {
            call.contains(&range.start) && is_value(&code_only[call.clone()], &range, call.start)
        };
        let is_listed = |call: &Range<usize>| {
            call.contains(&range.start) && is_in_list(&code_only[call.start..range.start])
        };
        let is_bound = |statement: &Range<usize>| {
            statement.contains(&range.start)
                && is_in_bound_list(&code_only[statement.start..range.start])
        };
        let what = if let Some(asset) = asset_of(name) {
            asset.named()
        } else if sounds.iter().any(is_given) {
            Named::Sound
        } else if scenes.iter().any(is_given) {
            Named::Scene
        } else if animations.iter().any(is_given) {
            Named::Animation
        } else if actions.iter().any(is_given)
            || acts.iter().any(is_listed)
            || bound.iter().any(is_bound)
        {
            Named::Action
        } else {
            continue;
        };
        let names = if what == Named::Sound { names_in_list(code, range) } else { vec![range] };
        mentions.extend(names.into_iter().map(|range| {
            let (line, column) = line_and_column(code, range.start);
            Mention { what, name: code[range.clone()].to_owned(), range, line, column }
        }));
    }
    mentions
}

/// Where the names are in a text with commas between them, without the spaces around them.
fn names_in_list(code: &str, list: Range<usize>) -> Vec<Range<usize>> {
    let mut start = list.start;
    let names = code[list].split(',').map(|part| {
        let name = part.trim();
        let first = start + part.len() - part.trim_start().len();
        start += part.len() + 1;
        first..first + name.len()
    });
    names.collect()
}

/// The lines with a text that is just this name, where nothing tells what it means.
pub fn unclear_lines(code: &str, name: &str) -> Vec<u32> {
    let known: Vec<usize> = mentions(code).iter().map(|mention| mention.range.start).collect();
    let found = Texts::of(code).found.into_iter();
    let unclear =
        found.filter(|range| &code[range.clone()] == name && !known.contains(&range.start));
    unclear.map(|range| line_and_column(code, range.start).0).collect()
}

/// Returns the new code if the name was in it.
pub fn rename(code: &str, what: Named, old: &str, new: &str) -> Option<String> {
    let mut renamed = code.to_owned();
    let mentions = mentions(code).into_iter();
    let old_ones = mentions.filter(|mention| mention.what == what && mention.name == old);
    let mut places: Vec<Range<usize>> = old_ones.map(|mention| mention.range).collect();
    if matches!(what, Named::Action | Named::Picture) {
        places.extend(in_braces(code, what, old));
        places.sort_by_key(|range| range.start);
    }
    for range in places.into_iter().rev() {
        renamed.replace_range(range, new);
    }
    (renamed != code).then_some(renamed)
}

/// Where texts show the key of an action, as in `"Press {jump}"`, or a picture. What
/// `format!` and other macros are given has two braces for that, because one is for a
/// value.
fn in_braces(code: &str, what: Named, name: &str) -> Vec<Range<usize>> {
    let Texts { found, code_only } = Texts::of(code);
    let macros = code_only.match_indices("!(").map(|(place, _)| inside(&code_only, place + 2));
    let macros: Vec<Range<usize>> = macros.collect();
    let mut places = Vec::new();
    for range in found {
        let is_macro = macros.iter().any(|call| call.contains(&range.start));
        let braces = if is_macro { "{{" } else { "{" };
        let shown = format!("{braces}{name}");
        let text = &code[range.clone()];
        // Behind the name of a picture can be the number of a frame.
        let ends =
            |rest: &str| rest.starts_with('}') || what == Named::Picture && rest.starts_with(' ');
        let starts = text.match_indices(&shown);
        let starts = starts.filter(|(place, _)| ends(&text[place + shown.len()..]));
        let starts = starts.map(|(place, _)| range.start + place + braces.len());
        places.extend(starts.map(|start| start..start + name.len()));
    }
    places
}

/// The texts in some code, and what is left without them.
pub(super) struct Texts {
    /// Where they are, without the quotation marks.
    found: Vec<Range<usize>>,
    /// The code with spaces in place of texts and comments.
    pub(super) code_only: String,
}

impl Texts {
    pub(super) fn of(code: &str) -> Texts {
        let mut found = Vec::new();
        let mut code_only = code.as_bytes().to_vec();
        let mut start = 0;
        // Where a text starts, where it goes on, and what closes it. It can have several lines.
        let mut open: Option<(usize, usize, String)> = None;
        for (line, tokens) in code.split('\n').zip(highlight(code)) {
            for (range, kind) in tokens {
                if !matches!(kind, TokenKind::Text | TokenKind::Comment) {
                    continue;
                }
                code_only[start + range.start..start + range.end].fill(b' ');
                let text = &line[range.clone()];
                // `r#"` opens a text that `"#` closes.
                let signs = text.strip_prefix('r').and_then(|text| text.strip_suffix('"'));
                match open.take() {
                    Some((first, next, closing))
                        if next == start + range.start && kind == TokenKind::Text =>
                    {
                        if text.ends_with(closing.as_str()) {
                            found.push(first..start + range.end - closing.len());
                        } else {
                            open = Some((first, start + range.end, closing));
                        }
                    }
                    _ => {
                        let first = start + range.end;
                        let closing = if text == "\"" {
                            Some("\"".to_owned())
                        } else {
                            signs.map(|signs| format!("\"{signs}"))
                        };
                        open = closing.map(|closing| (first, first, closing));
                    }
                }
            }
            let end = start + line.len();
            start = end + 1;
            // Only what was not closed in this line goes on in the next one.
            open = open
                .filter(|(_, next, _)| *next == end)
                .map(|(first, _, closing)| (first, start, closing));
        }
        // Only whole letters were replaced.
        Texts { found, code_only: String::from_utf8(code_only).unwrap_or_default() }
    }
}

/// From `start` to the bracket that closes what was opened right before it.
fn inside(code: &str, start: usize) -> Range<usize> {
    let mut depth = 1;
    for (place, letter) in code[start..].char_indices() {
        match letter {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return start..start + place;
        }
    }
    start..code.len()
}

/// Whether a text can be what a call is given: the text alone, or what one way
/// through an `if` or a `match` ends with. Others are compared with something, or
/// go to another function. `start` is where the inside of the call starts.
fn is_value(call: &str, range: &Range<usize>, start: usize) -> bool {
    let before = call[..range.start - start].trim_end();
    let after = call[(range.end - start).min(call.len())..].trim_start();
    let is_alone = before.is_empty() || ["{", "=>", ";"].iter().any(|end| before.ends_with(end));
    is_alone && (after.is_empty() || after.starts_with(['}', ',', '.']))
}

/// Whether the next text is a part of a list, such as `["one", ("two", way)]`, and not
/// given to another function.
fn is_in_list(before: &str) -> bool {
    let before = before.trim_end();
    let is_call = |rest: &str| rest.ends_with(|last: char| last.is_alphanumeric() || last == '_');
    before.ends_with(['[', ',']) || before.strip_suffix('(').is_some_and(|rest| !is_call(rest))
}

/// The statements that bind a name which `act` then gets for what is held or steered,
/// such as `let held = if is_close { &["shoot"] } else { &[] };`.
fn bound_for(code_only: &str, acts: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut statements = Vec::new();
    for call in acts {
        let given = arguments(&code_only[call.clone()]).into_iter().take(2);
        let names = given.map(|given| given.trim().trim_start_matches('&'));
        statements.extend(names.filter_map(|name| binding(&code_only[..call.start], name)));
    }
    statements
}

/// What a call is given, apart at the commas that are not inside of brackets.
fn arguments(call: &str) -> Vec<&str> {
    let mut depth = 0;
    call.split(|letter| {
        match letter {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            _ => {}
        }
        letter == ',' && depth == 0
    })
    .collect()
}

/// The last `let` of this name in the function that `before` ends in.
fn binding(before: &str, name: &str) -> Option<Range<usize>> {
    let is_of_name = |place: &usize| {
        let rest = before[place + "let ".len()..].trim_start();
        let rest = rest.strip_prefix("mut ").unwrap_or(rest);
        rest.strip_prefix(name).is_some_and(|rest| rest.trim_start().starts_with([':', '=']))
    };
    let start = before.rmatch_indices("let ").map(|(place, _)| place).find(is_of_name)?;
    let is_same_function = !before[start..].contains("fn ");
    is_same_function.then(|| start..start + statement_length(&before[start..]))
}

/// Up to the `;` that ends it, and not one inside of a block or an array type.
fn statement_length(code: &str) -> usize {
    let mut depth = 0;
    let end = code.find(|letter| {
        match letter {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            _ => {}
        }
        letter == ';' && depth == 0
    });
    end.unwrap_or(code.len())
}

/// Whether the next text is in a list that is itself what a statement binds, or what
/// one way through it ends with, and not one that is asked something or given to a
/// function.
fn is_in_bound_list(before: &str) -> bool {
    let Some(mut open) = open_bracket(before) else { return false };
    // A way to steer is a pair in the list: `("move", way)`.
    let is_call = |rest: &str| rest.ends_with(|last: char| last.is_alphanumeric() || last == '_');
    if before[open..].starts_with('(') && !is_call(&before[..open]) {
        let Some(outer) = open_bracket(&before[..open]) else { return false };
        open = outer;
    }
    if !before[open..].starts_with('[') {
        return false;
    }
    let start = before[..open].trim_end().trim_end_matches("vec!").trim_end();
    let start = start.trim_end_matches('&').trim_end();
    let is_compared = ["==", "!=", "<=", ">="].iter().any(|sign| start.ends_with(sign));
    start.ends_with("=>") || start.ends_with(['=', '{']) && !is_compared
}

/// The last bracket in `code` that is not closed.
fn open_bracket(code: &str) -> Option<usize> {
    let mut depth = 0;
    let open = code.char_indices().rev().find(|(_, letter)| {
        match letter {
            ')' | ']' | '}' => depth += 1,
            '(' | '[' | '{' => depth -= 1,
            _ => {}
        }
        depth < 0
    });
    open.map(|(place, _)| place)
}

/// Whether it is a name such as `moth.png`. It is not if there is only the ending, or if
/// a part is filled in.
fn asset_of(name: &str) -> Option<Asset> {
    let (stem, _) = name.rsplit_once('.')?;
    let is_whole = !stem.is_empty() && !stem.ends_with('/') && !stem.contains('{');
    Asset::of(name).filter(|_| is_whole)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CODE: &str = r##"
// It is never "old.png" or .play("comment").
pub fn update(world: &mut World) {
    let moth = Sprite { picture: "ö/moth.png".into(), ..Sprite::default() };
    let file = format!("{name}.png");
    let is_fast = world.keys.held(Button::Left);
    world.animation[id].play(if state == "dead" { "fall" } else { "fly" });
    world.animation.insert(id, Animation::of("hop"));
    world.animation[id].play(match name.as_str() { "a" | "b" => "one", _ => "" });
    world.animation[id].play(match kind { "Moth" if is_fast => "two", Some("dead") => r"three" });
    world.animation[id].play(if name.starts_with("Big") { r#"four"# } else { pick("odd") });
    log!("fly");
    let is_picture = name.ends_with(".png");
}
"##;

    fn names(what: Named) -> Vec<String> {
        let found = mentions(CODE).into_iter().filter(|mention| mention.what == what);
        found.map(|mention| mention.name).collect()
    }

    #[test]
    fn a_row_with_quotes_in_its_name_is_renamed_as_rust_writes_it() {
        let code = r#"world.weapons["the \"old\" bow"] world.weapons.get(r"a\b")"#;
        let renamed = rename_row(code, "weapons", ["the \"old\" bow", "the \"big\" \\ bow"]);
        let renamed = renamed.expect("the code asks for that row");
        assert_eq!(renamed, r#"world.weapons["the \"big\" \\ bow"] world.weapons.get(r"a\b")"#);
        // A raw text cannot hold every name, so that it becomes a plain one.
        let renamed = rename_row(code, "weapons", [r"a\b", "c\"d"]).expect("that one too");
        assert!(renamed.ends_with(r#"world.weapons.get("c\"d")"#), "{renamed}");
    }

    #[test]
    fn what_code_says_is_found() {
        let code = r##"
            text.say("Well done");
            text.say(if is_night { "Good \"night\"" } else { "Two\nlines" });
            text.say_with("Wave {wave}", &[("wave", &wave)]);
            let label = with_values(r"C:\dir", &[]);
            world.text[id].text = "Set".into();
            Text { text: "Made \u{e9}".into(), ..Text::default() };
            Button { label: "Go
                on".into(), action: "go".into() };
            if world.text[id].text == "Compared" { world.log.write("logged"); }
            text.say(&format!("{points} points"));
            let words = if is_late { "Good evening" } else { "Good day" };
            let other = "Not said";
            text.say(words);
        "##;
        let said: Vec<String> = said(code).into_iter().map(|said| said.words).collect();
        let lines = "Go\n                on";
        let known = ["Well done", "Good \"night\"", "Two\nlines", "Wave {wave}", "C:\\dir", "Set"];
        let more = ["Made é", lines, "Good evening", "Good day"];
        assert_eq!(said, [&known[..], &more].concat());
    }

    #[test]
    fn names_in_code_are_found() {
        assert_eq!(names(Named::Picture), ["ö/moth.png"]);
        assert_eq!(
            names(Named::Animation),
            ["fall", "fly", "hop", "one", "", "two", "three", "four"]
        );
        let mention = &mentions(CODE)[0];
        assert_eq!((mention.line, mention.column), (4, 35));
        assert_eq!(&CODE[mention.range.clone()], "ö/moth.png");
        assert_eq!(mentions("r#\"a.png\"#")[0].range, 3..8);
        assert_eq!(mentions("sound.play(\"boom\")"), []);
        assert_eq!(mentions("animation.play(\"\n\");\n\"a\""), [], "an odd text ends somewhere");
    }

    #[test]
    fn names_of_scenes_are_found_where_they_are_given() {
        let code = r#"
            world.add_scene("bullet", place_of("gun"));
            world.open_level(if won { "levels/end" } else { "levels/cave" });
            let next = SceneFile("shop".into());
            world.open_level_with(if won { "levels/end" } else { "shop" }, "parts/fade");
        "#;
        let found: Vec<_> =
            mentions(code).into_iter().map(|found| (found.what, found.name)).collect();
        let scenes =
            ["bullet", "levels/end", "levels/cave", "shop", "levels/end", "shop", "parts/fade"];
        assert_eq!(found, scenes.map(|name| (Named::Scene, name.to_owned())));
    }

    #[test]
    fn names_of_sounds_are_found_where_they_are_played() {
        let code = r#"
            let animation = 1;
            world.sounds.play(if is_big { "boom.wav" } else { "pop" });
            world.sounds.play_at(Sound { volume: fx!(0.5), ..Sound::of("hit.OGG") }, place);
            world.sounds.set_volume("music", fx!(0.5));
            world.sounds.play(format!("step{number}.wav"));
            world.sounds.play("step1.wav, step2.wav");
        "#;
        let found: Vec<_> =
            mentions(code).into_iter().map(|found| (found.what, found.name)).collect();
        let sounds = ["boom.wav", "pop", "hit.OGG", "step1.wav", "step2.wav"];
        assert_eq!(found, sounds.map(|name| (Named::Sound, name.to_owned())));
        let renamed = rename(code, Named::Sound, "step2.wav", "stone.wav").unwrap();
        assert!(renamed.contains(r#".play("step1.wav, stone.wav")"#), "{renamed}");
    }

    #[test]
    fn names_of_actions_are_found_where_they_are_asked_for() {
        let code = r#"
            if world.keys.pressed("jump") && door.pressed("bell") {}
            let way = world.keys.direction_of("move");
            world.act(&["shoot", "jump"], &[("move", place_of("gate"))], Vec2::ZERO);
            sim.game().act(&["jump"], &[], Vec2::ZERO)
        "#;
        let found: Vec<_> =
            mentions(code).into_iter().map(|found| (found.what, found.name)).collect();
        let actions = ["jump", "move", "shoot", "jump", "move", "jump"];
        assert_eq!(found, actions.map(|name| (Named::Action, name.to_owned())));
    }

    #[test]
    fn lists_that_are_bound_for_act_name_actions() {
        let code = r#"
            fn bot() {
                let held: &[&str] = if is_close { &["shoot"] } else { &[] };
                let ways = vec![("move", way)];
                let other = pick(&["not"], ["nor"].contains(&x), map["no"], "none");
                world.act(held, &ways, aim);
                world.act(other, &[], aim);
            }
            fn next(held: &[&str]) {
                let names = ["sound"];
                world.act(held, &[], aim);
            }
        "#;
        let found: Vec<_> = mentions(code).into_iter().map(|found| found.name).collect();
        assert_eq!(found, ["shoot", "move"]);
    }

    #[test]
    fn only_the_names_themselves_are_renamed() {
        let code = rename(CODE, Named::Animation, "fly", "glide").unwrap();
        assert!(code.contains("{ \"glide\" }") && code.contains("log!(\"fly\")"));
        let code = rename(CODE, Named::Picture, "ö/moth.png", "moon.png").unwrap();
        assert!(code.contains("\"moon.png\".into()"));
        assert_eq!(rename(CODE, Named::Picture, "old.png", "new.png"), None);
    }

    #[test]
    fn actions_are_also_renamed_where_a_text_shows_their_key() {
        let code = r#"
            text.text = "{jump} or {jumps}".to_owned();
            text.text = format!("{jump} times, {{jump}} again");
            world.keys.pressed("jump"); // {jump}
        "#;
        let renamed = r#"
            text.text = "{hop} or {jumps}".to_owned();
            text.text = format!("{jump} times, {{hop}} again");
            world.keys.pressed("hop"); // {jump}
        "#;
        assert_eq!(rename(code, Named::Action, "jump", "hop").as_deref(), Some(renamed));
        assert_eq!(rename("log(\"{jump}\")", Named::Scene, "jump", "hop"), None);
    }
}
