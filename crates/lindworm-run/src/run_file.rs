//! A run as a text, so that a test can repeat it for as long as the game exists.

use miniz_oxide::deflate::compress_to_vec;
use miniz_oxide::inflate::decompress_to_vec_with_limit;

use lindworm_world::{Actions, PadBits, Pads, ROW, Scene, TICKS_PER_SECOND};

/// The version of Lindworm that this is, from its `Cargo.toml`. Between two releases it
/// stays the same, so it only tells releases apart.
pub const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");

const HEADER: &str = "lindworm-run 1";
/// How the scenes start, which are the rest of the file.
const SCENES: &str = "lindworm-scene ";
/// Stands before the packed rows of a long value, such as the cells of a large map, with
/// the number of bytes that they take unpacked. Such rows are most of a large level.
/// Names of objects, components and fields stay as they are, and can be changed by hand.
const PACKED: &str = "packed ";
/// Stands after them.
const PACKED_END: &str = "packed end";
/// Values with more bytes than this in their rows are packed.
const PACKS_FROM: u64 = 64 * 1024;
/// Stands before what each player does.
const PLAYER: &str = "/";
/// In ticks, which is a whole day. Nobody played a file that says more.
const LONGEST: u64 = 24 * 60 * 60 * TICKS_PER_SECOND as u64;

/// Everything that is needed to repeat a run. It has scenes of its own, so that it stays
/// the same when a level changes.
///
/// ```
/// # use lindworm_run::RunFile;
/// // Nothing for a second, and then the first key for 3 ticks.
/// let text = "lindworm-run 1
///
/// seed 7
/// pressed 0 0 1 9
/// pressed 60
/// pressed 3 1
///
/// lindworm-scene 1
/// ";
/// let run = RunFile::parse(text).unwrap();
/// assert_eq!((run.seed, run.pads.len(), run.engine.as_str()), (7, 63, "0.1.9"));
/// assert_eq!(run.write(), text);
/// ```
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct RunFile {
    pub seed: u64,
    /// What it started from.
    pub scenes: Scene,
    /// What everybody pressed in each tick.
    pub pads: Vec<Pads>,
    /// The [version of Lindworm](ENGINE_VERSION) that it was played with, or nothing if
    /// that is not known.
    pub engine: String,
}

impl RunFile {
    pub fn write(&self) -> String {
        let mut text = format!("{HEADER}\n\nseed {}\n", self.seed);
        if let Some(version) = version_numbers(&self.engine) {
            // A line for no tick at all has the version in place of keys. Up to 0.1.8,
            // such a line is read as nothing, so that those editors still read the file.
            let [major, minor, patch] = version;
            text.push_str(&format!("pressed 0 {major:x} {minor:x} {patch:x}\n"));
        }
        for same in self.pads.chunk_by(|a, b| a == b) {
            text.push_str(&format!("pressed {}", same.len()));
            for (player, pad) in same[0].to_bits().iter().enumerate() {
                if player > 0 {
                    text.push_str(&format!(" {PLAYER}"));
                }
                let count = pad.iter().rposition(|number| *number != 0).map_or(0, |last| last + 1);
                pad.iter().take(count).for_each(|number| text.push_str(&format!(" {number:x}")));
            }
            text.push('\n');
        }
        text.push('\n');
        text + &pack(&self.scenes.write())
    }

    /// # Errors
    ///
    /// If the text is not a run, with the first line that is wrong.
    pub fn parse(text: &str) -> Result<RunFile, String> {
        let end = text.find(SCENES).ok_or("the run has no scenes")?;
        let (start, scenes) = text.split_at(end);
        let mut lines = (1..).zip(start.lines());
        if lines.next().is_none_or(|(_, line)| line != HEADER) {
            return Err(format!("expected `{HEADER}` in line 1"));
        }
        let mut run = RunFile::default();
        for (number, line) in lines.filter(|(_, line)| !line.is_empty()) {
            run.read_line(line).map_err(|problem| format!("line {number}: {problem}"))?;
        }
        let above = start.lines().count() as u64;
        let (scenes, packed) = unpack(scenes).ok_or("the packed rows of the scenes are damaged")?;
        run.scenes = Scene::parse(&scenes).map_err(|error| {
            let line = above + line_in_file(&packed, u64::from(error.line));
            format!("line {line}: {}", error.problem)
        })?;
        Ok(run)
    }

    fn read_line(&mut self, line: &str) -> Result<(), &'static str> {
        if let Some(seed) = line.strip_prefix("seed ") {
            self.seed = seed.parse().map_err(|_| "expected a number for the seed")?;
            return Ok(());
        }
        let rest = line.strip_prefix("pressed ").ok_or("expected `seed` or `pressed`")?;
        let mut words = rest.split(' ');
        let ticks = words.next().and_then(|ticks| ticks.parse::<u32>().ok());
        let ticks = ticks.ok_or("expected a number of ticks")?;
        let words: Vec<&str> = words.collect();
        if let ([major, minor, patch], 0) = (&words[..], ticks) {
            let [major, minor, patch] = [read(major)?, read(minor)?, read(patch)?];
            self.engine = format!("{major}.{minor}.{patch}");
        }
        let pads: Result<Vec<PadBits>, _> = words.split(|word| *word == PLAYER).map(pad).collect();
        let pads = Pads::from_bits(&pads?);
        if self.pads.len() as u64 + u64::from(ticks) > LONGEST {
            return Err("nobody played for that long");
        }
        self.pads.extend((0..ticks).map(|_| pads.clone()));
        Ok(())
    }

    /// The same run for a game that has other actions by now. Rules ask for those that
    /// there are today, and not for those of the time when it was played.
    pub fn with_actions(mut self, actions: &Actions) -> RunFile {
        let translation = actions.since(&self.scenes.actions);
        for pads in &mut self.pads {
            *pads = pads.translated(&translation);
        }
        self.scenes.actions.clone_from(actions);
        self
    }
}

/// Packs the rows of every long value.
fn pack(scenes: &str) -> String {
    let mut text = String::new();
    let mut rows = String::new();
    for line in scenes.split_inclusive('\n') {
        if line.starts_with(ROW) {
            rows.push_str(line);
            continue;
        }
        add_rows(&mut text, &rows);
        rows.clear();
        text.push_str(line);
    }
    add_rows(&mut text, &rows);
    text
}

fn add_rows(text: &mut String, rows: &str) {
    if rows.len() as u64 <= PACKS_FROM {
        text.push_str(rows);
        return;
    }
    text.push_str(&format!("{PACKED}{}\n", rows.len()));
    // Level 4 takes a quarter of the time of the usual 6, for a file a tenth larger.
    for line in to_base64(&compress_to_vec(rows.as_bytes(), 4)).chunks(100) {
        text.extend(line.iter().map(|letter| char::from(*letter)));
        text.push('\n');
    }
    text.push_str(PACKED_END);
    text.push('\n');
}

/// Where packed rows were put back, and how many lines they are there and in the file.
struct Packed {
    first: u64,
    rows: u64,
    written: u64,
}

/// The scenes with their packed rows put back, and where those are.
fn unpack(scenes: &str) -> Option<(String, Vec<Packed>)> {
    let (mut text, mut packed) = (String::new(), Vec::new());
    let mut number = 1;
    let mut lines = scenes.split_inclusive('\n');
    while let Some(line) = lines.next() {
        let Some(length) = line.strip_prefix(PACKED) else {
            text.push_str(line);
            number += 1;
            continue;
        };
        let length = length.trim().parse().ok()?;
        // A packed block cannot be larger than the whole file, and a file has a sane bound.
        const MOST_PACKED: usize = 64 * 1024 * 1024;
        if length > MOST_PACKED {
            return None;
        }
        let letters = lines.by_ref().take_while(|line| line.trim_end() != PACKED_END);
        let letters: Vec<&str> = letters.collect();
        let bytes = from_base64(letters.iter().flat_map(|line| line.trim_end().bytes()))?;
        let rows = decompress_to_vec_with_limit(&bytes, length).ok()?;
        let rows = core::str::from_utf8(&rows).ok()?;
        text.push_str(rows);
        // In the file, they have a line before them and one after them.
        let block = Packed {
            first: number,
            rows: rows.lines().count() as u64,
            written: letters.len() as u64 + 2,
        };
        number += block.rows;
        packed.push(block);
    }
    Some((text, packed))
}

/// The line in the file of a line of the unpacked scenes. For one of the packed rows, it is the
/// line where those begin.
fn line_in_file(packed: &[Packed], line: u64) -> u64 {
    // What the packed rows above it have of lines, in the file and unpacked.
    let (mut written, mut rows) = (0, 0);
    for block in packed.iter().take_while(|block| block.first <= line) {
        if line < block.first + block.rows {
            return block.first + written - rows;
        }
        written += block.written;
        rows += block.rows;
    }
    line + written - rows
}

const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Base64: three bytes make four letters, and `=` fills the last group up.
fn to_base64(bytes: &[u8]) -> Vec<u8> {
    let mut text = Vec::new();
    for group in bytes.chunks(3) {
        let [a, b, c] = [0, 1, 2].map(|place| u32::from(group.get(place).copied().unwrap_or(0)));
        let bits = a << 16 | b << 8 | c;
        let letters = [18, 12, 6, 0].map(|shift| LETTERS[(bits >> shift) as usize % 64]);
        let kept = group.len() + 1;
        text.extend(letters.iter().enumerate().map(
            |(place, letter)| {
                if place < kept { *letter } else { b'=' }
            },
        ));
    }
    text
}

/// The bytes of base64 text. Nothing, if it has other letters.
fn from_base64(letters: impl Iterator<Item = u8>) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    let (mut bits, mut count) = (0_u32, 0_u32);
    // All of them are read, so that what follows them is left to the caller.
    for letter in letters.filter(|letter| *letter != b'=') {
        let value = match letter {
            b'A'..=b'Z' => letter - b'A',
            b'a'..=b'z' => letter - b'a' + 26,
            b'0'..=b'9' => letter - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        (bits, count) = (bits << 6 | u32::from(value), count + 6);
        if count >= 8 {
            count -= 8;
            bytes.push((bits >> count) as u8);
        }
    }
    Some(bytes)
}

fn read(number: &str) -> Result<u128, &'static str> {
    u128::from_str_radix(number, 16).map_err(|_| "expected numbers for the keys")
}

/// What one of them pressed. Zeros at the end are left out.
fn pad(words: &[&str]) -> Result<PadBits, &'static str> {
    let mut pad = PadBits::default();
    if words.len() > pad.len() {
        return Err("expected at most 3 numbers for the keys");
    }
    for (number, word) in pad.iter_mut().zip(words) {
        *number = read(word)?;
    }
    Ok(pad)
}

/// The three numbers of a version such as `0.1.9`.
fn version_numbers(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.split('.').map(|part| part.parse().ok());
    let numbers = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(numbers)
}

#[cfg(test)]
mod tests {
    use lindworm_sim::Rng;

    use super::*;
    use lindworm_world::{Button, Pad};

    fn space() -> impl Iterator<Item = Button> {
        [Button::Space].into_iter()
    }

    #[test]
    fn any_run_is_the_same_after_it_was_written() {
        let mut random = Rng::new(4, 0);
        let scenes =
            Scene::parse("lindworm-scene 1\n\nlevel cave\n\nown_setting 3 gold\n").unwrap();
        let engines = ["", "0.1.9", "12.0.300"].into_iter().cycle();
        for (engine, _) in engines.zip(0..50) {
            let (pads, engine) = (Vec::new(), engine.into());
            let mut run = RunFile { seed: u64::MAX, scenes: scenes.clone(), pads, engine };
            for _ in 0..random.below(20) {
                let mut number = || u128::from(random.next_u32()) << random.below(97);
                let mut pad = || [number(), number(), number()].map(|number| number * (number & 1));
                let all = [pad(), pad(), pad()];
                let count = 1 + random.below(3);
                let some: Vec<PadBits> = (0..count).zip(all).map(|(_, bits)| bits).collect();
                let pads = Pads::from_bits(&some);
                run.pads.extend((0..random.below(4)).map(|_| pads.clone()));
            }
            assert_eq!(RunFile::parse(&run.write()), Ok(run.clone()));
            // Git can change the ends of the lines on Windows.
            assert_eq!(RunFile::parse(&run.write().replace('\n', "\r\n")), Ok(run));
        }
    }

    #[test]
    fn long_values_are_packed_and_names_stay() {
        let mut text =
            String::from("lindworm-scene 1\n\nobject 00000001 Land\n  tiles\n    cells\n");
        for row in 0..2000 {
            text.push_str(&format!("      0 {row} {} 0*3 2 0 1 0*7 3 2 0 4 0 1\n", row % 9));
        }
        text.push_str("\nobject 00000002 Guard\n  walker\n    speed 3\n");
        let scenes = Scene::parse(&text).unwrap();
        let run = RunFile { seed: 1, scenes, pads: Vec::new(), engine: String::new() };
        let written = run.write();
        assert!(written.len() < text.len() / 3 && written.contains("\n    speed 3\n"));
        assert_eq!(RunFile::parse(&written), Ok(run.clone()));
        // Git can change the ends of the lines on Windows.
        assert_eq!(RunFile::parse(&written.replace('\n', "\r\n")), Ok(run));
        assert!(RunFile::parse(&written.replacen("\npacked ", "\npacked x", 1)).is_err());
        // A mistake after the packed rows is named by its line in the file.
        let wrong = written.replacen("\nobject 00000002", "\nobject two", 1);
        let line = 1 + wrong.lines().position(|line| line.starts_with("object two")).unwrap();
        let problem = RunFile::parse(&wrong).unwrap_err();
        assert!(problem.starts_with(&format!("line {line}: ")), "{problem}");
        assert!(RunFile::parse(&written[..written.len() / 2]).is_err());
    }

    #[test]
    fn rows_that_pack_badly_do_not_shift_the_lines_of_mistakes() {
        let mut random = Rng::new(7, 0);
        let mut text =
            String::from("lindworm-scene 1\n\nobject 00000001 Land\n  tiles\n    cells\n");
        // Few and long rows, which take more lines packed than they are.
        for row in 0..70 {
            let cells: Vec<String> = (0..300).map(|_| format!("{}", random.below(1000))).collect();
            text.push_str(&format!("      0 {row} {}\n", cells.join(" ")));
        }
        text.push_str("\nobject 00000002 Guard\n  walker\n    speed 3\n");
        let scenes = Scene::parse(&text).unwrap();
        let run = RunFile { seed: 1, scenes, pads: Vec::new(), engine: String::new() };
        let written = run.write();
        assert!(written.lines().count() > 2 * text.lines().count());
        assert_eq!(RunFile::parse(&written), Ok(run));
        let wrong = written.replacen("\nobject 00000002", "\nobject two", 1);
        let line = 1 + wrong.lines().position(|line| line.starts_with("object two")).unwrap();
        let problem = RunFile::parse(&wrong).unwrap_err();
        assert!(problem.starts_with(&format!("line {line}: ")), "{problem}, not {line}");
    }

    #[test]
    fn base64_is_what_others_write() {
        let all: Vec<u8> = (0..=255).collect();
        assert_eq!(from_base64(to_base64(&all).into_iter()), Some(all));
        for (bytes, letters) in [(&b""[..], ""), (b"f", "Zg=="), (b"fo", "Zm8="), (b"foo", "Zm9v")]
        {
            assert_eq!(to_base64(bytes), letters.as_bytes());
            assert_eq!(from_base64(letters.bytes()), Some(bytes.to_vec()));
        }
        assert_eq!(from_base64("Zm9 ".bytes()), None);
    }

    /// Files that games keep for their tests. Never change these texts.
    #[test]
    fn kept_files_of_every_format_are_read() {
        let file = |lines: &str| {
            let text = format!("lindworm-run 1\n\nseed 7\n{lines}\nlindworm-scene 1\n");
            RunFile::parse(&text).unwrap()
        };
        // Up to 0.1.8, without a version.
        let old = file("pressed 60\npressed 3 1\n");
        assert_eq!((old.pads.len(), old.engine.as_str()), (63, ""));
        // With one, which adds no tick.
        let new = file("pressed 0 0 1 9\npressed 60\npressed 3 1\n");
        assert_eq!((new.engine.as_str(), &new.pads), ("0.1.9", &old.pads));
        assert_eq!(file("pressed 0 0 1 a\n").engine, "0.1.10");
        // Without all three numbers, a line for no tick says nothing, as it always did.
        assert_eq!(file("pressed 0\npressed 0 1\n"), file(""));
        // From 0.2.0 on, with several players. Here, the second one does something.
        let here = Pad::default().of_player();
        let both = Pads::default().with_player(1, here).with_player(2, Pad::new(space(), [0, 0]));
        let here = "20000000000000000000000000000000";
        let several = file(&format!("pressed 2 / 0 0 {here} / 40000 0 {here}\n"));
        assert_eq!(several.pads, [both.clone(), both]);
    }

    #[test]
    fn a_damaged_file_says_where() {
        let wrong = |lines: &str, scenes: &str| {
            let text = format!("lindworm-run 1\n\nseed 1\n{lines}\n\nlindworm-scene 1\n{scenes}");
            RunFile::parse(&text).unwrap_err()
        };
        assert_eq!(wrong("held 3", ""), "line 4: expected `seed` or `pressed`");
        assert_eq!(wrong("pressed 3 x", ""), "line 4: expected numbers for the keys");
        assert_eq!(
            wrong("pressed 1 1 1 1 1", ""),
            "line 4: expected at most 3 numbers for the keys"
        );
        let long = "pressed 4000000000\n".repeat(2);
        assert_eq!(wrong(&long, ""), "line 4: nobody played for that long");
        assert!(wrong("pressed 3", "nonsense\n").starts_with("line 7: "));
        assert_eq!(RunFile::parse("lindworm-run 1\n"), Err("the run has no scenes".into()));
        let newer = RunFile::parse("lindworm-run 2\n\nlindworm-scene 1\n");
        assert_eq!(newer, Err("expected `lindworm-run 1` in line 1".into()));
    }
}
