//! A run as a text, so that a test can repeat it for as long as the game exists.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::project::TICKS_PER_SECOND;
use crate::{Actions, Pad, PadBits, Scene};

/// The version of Lindworm that this is, from its `Cargo.toml`. Between two releases it
/// stays the same, so it only tells releases apart.
pub const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");

const HEADER: &str = "lindworm-run 1";
/// How the scenes start, which are the rest of the file.
const SCENES: &str = "lindworm-scene ";
/// In ticks, which is a whole day. Nobody played a file that says more.
const LONGEST: u64 = 24 * 60 * 60 * TICKS_PER_SECOND as u64;

/// Everything that is needed to repeat a run. It has scenes of its own, so that it stays
/// the same when a level changes.
///
/// ```
/// # use lindworm_world::RunFile;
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
    /// What was pressed in each tick.
    pub pads: Vec<Pad>,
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
            let mut numbers = same[0].to_bits().to_vec();
            while numbers.last() == Some(&0) {
                numbers.pop();
            }
            text.push_str(&format!("pressed {}", same.len()));
            for number in numbers {
                text.push_str(&format!(" {number:x}"));
            }
            text.push('\n');
        }
        text.push('\n');
        text + &self.scenes.write()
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
        run.scenes = Scene::parse(scenes).map_err(|error| {
            format!("line {}: {}", above + u64::from(error.line), error.problem)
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
        let mut numbers = PadBits::default();
        let mut given = 0;
        for number in &mut numbers {
            let Some(word) = words.next() else { break };
            *number =
                u128::from_str_radix(word, 16).map_err(|_| "expected numbers for the keys")?;
            given += 1;
        }
        if words.next().is_some() {
            return Err("expected at most 3 numbers for the keys");
        }
        if ticks == 0 && given == numbers.len() {
            self.engine = numbers.map(|number| number.to_string()).join(".");
        }
        if self.pads.len() as u64 + u64::from(ticks) > LONGEST {
            return Err("nobody played for that long");
        }
        self.pads.extend((0..ticks).map(|_| Pad::from_bits(numbers)));
        Ok(())
    }

    /// The same run for a game that has other actions by now. Rules ask for those that
    /// there are today, and not for those of the time when it was played.
    pub fn with_actions(mut self, actions: &Actions) -> RunFile {
        let translation = actions.since(&self.scenes.actions);
        for pad in &mut self.pads {
            *pad = pad.translated(&translation);
        }
        self.scenes.actions.clone_from(actions);
        self
    }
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
                let numbers = [number(), number(), number()].map(|number| number * (number & 1));
                let pad = Pad::from_bits(numbers);
                run.pads.extend((0..random.below(4)).map(|_| pad));
            }
            assert_eq!(RunFile::parse(&run.write()), Ok(run.clone()));
            // Git can change the ends of the lines on Windows.
            assert_eq!(RunFile::parse(&run.write().replace('\n', "\r\n")), Ok(run));
        }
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
