//! Reads the faults from their files.

use std::path::Path;
use std::{fs, io};

/// A change to the engine that a test has to notice.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Fault {
    pub name: String,
    /// What is wrong with the engine after it.
    pub about: String,
    pub notice: Notice,
    pub edits: Vec<Edit>,
}

/// What has to fail.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Notice {
    /// One test, with the words that `cargo test` needs to find it.
    Test { place: Vec<String>, name: String },
    /// A test that is a program of its own, without names.
    Program(Vec<String>),
    /// A lint, with the words that `cargo clippy` needs to look at the right package.
    Lint { place: Vec<String>, name: String },
    /// A script of the repository, which looks at the source.
    Script(String),
}

impl Notice {
    /// The line that says this in the file of the fault.
    pub fn words(&self) -> String {
        match self {
            Notice::Test { place, name } => format!("test: {} {name}", place.join(" ")),
            Notice::Program(place) => format!("program: {}", place.join(" ")),
            Notice::Lint { place, name } => format!("lint: {} {name}", place.join(" ")),
            Notice::Script(script) => format!("script: {script}"),
        }
    }
}

/// A part of a file that is there once, and what comes in its place.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Edit {
    pub file: String,
    pub right: String,
    pub wrong: String,
}

impl Edit {
    pub fn plant(&self, text: &str) -> Result<String, String> {
        match text.matches(&self.right).count() {
            1 => Ok(text.replacen(&self.right, &self.wrong, 1)),
            count => Err(format!(
                "its place is in {} {count} times and not once. Write the fault anew for the \
                 code as it is now, or remove it if the code cannot have it any more.",
                self.file
            )),
        }
    }
}

/// All faults of a folder, in the order of the names of the files.
pub fn read_all(folder: &Path) -> io::Result<Vec<Fault>> {
    let mut files: Vec<_> =
        fs::read_dir(folder)?.map(|file| Ok(file?.path())).collect::<io::Result<_>>()?;
    files.sort();
    let mut faults = Vec::new();
    for file in files {
        let found = parse(&fs::read_to_string(&file)?).map_err(|problem| {
            io::Error::new(io::ErrorKind::InvalidData, format!("{}: {problem}", file.display()))
        })?;
        faults.extend(found);
    }
    Ok(faults)
}

/// The README next to this folder describes the format.
pub fn parse(text: &str) -> Result<Vec<Fault>, String> {
    let mut faults: Vec<Fault> = Vec::new();
    let mut lines = (1..).zip(text.lines());
    let mut file = None;
    while let Some((number, line)) = lines.next() {
        let wrong = |problem: &str| format!("line {number}: {problem}");
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix("=== ") {
            let about = lines.next().map(|(_, line)| line.to_owned()).unwrap_or_default();
            let notice = lines.next().and_then(|(_, line)| notice(line));
            let notice =
                notice.ok_or_else(|| wrong("the third line has to say what notices it"))?;
            faults.push(Fault { name: name.to_owned(), about, notice, edits: Vec::new() });
            file = None;
        } else if let Some(name) = line.strip_prefix("@ ") {
            file = Some(name.to_owned());
        } else if line == "<<<" {
            let fault = faults.last_mut().ok_or_else(|| wrong("no fault began yet"))?;
            let file = file.clone().ok_or_else(|| wrong("no file is named yet"))?;
            let right = until(&mut lines, "---").ok_or_else(|| wrong("`---` is missing"))?;
            let new = until(&mut lines, ">>>").ok_or_else(|| wrong("`>>>` is missing"))?;
            fault.edits.push(Edit { file, right, wrong: new });
        } else {
            return Err(wrong("expected a fault, a file or `<<<`"));
        }
    }
    match faults.iter().find(|fault| fault.edits.is_empty()) {
        Some(fault) => Err(format!("{} changes nothing", fault.name)),
        None => Ok(faults),
    }
}

/// Such as `test: -p lindworm-sim --lib fx::tests::printing`.
fn notice(line: &str) -> Option<Notice> {
    if let Some(script) = line.strip_prefix("script: ") {
        return Some(Notice::Script(script.to_owned()));
    }
    let words = |line: &str| line.split_whitespace().map(str::to_owned).collect::<Vec<_>>();
    if let Some(place) = line.strip_prefix("program: ") {
        return Some(Notice::Program(words(place)));
    }
    if let Some(line) = line.strip_prefix("lint: ") {
        let mut place = words(line);
        let name = place.pop()?;
        return Some(Notice::Lint { place, name });
    }
    let mut place = words(line.strip_prefix("test: ")?);
    let name = place.pop()?;
    Some(Notice::Test { place, name })
}

/// Whole lines up to one that ends the part.
fn until<'a>(lines: &mut impl Iterator<Item = (u32, &'a str)>, end: &str) -> Option<String> {
    let mut text = String::new();
    loop {
        let (_, line) = lines.next()?;
        if line == end {
            return Some(text);
        }
        text.push_str(line);
        text.push('\n');
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    const ONE: &str = "# About hashes.

=== forgotten-field
A field is not a part of the hash
test: -p lindworm-sim --lib hash::tests::all
@ a.rs
<<<
one
---
two
>>>
";

    #[test]
    fn a_fault_is_read_and_planted() {
        let [fault] = parse(ONE).unwrap().try_into().unwrap();
        assert_eq!(fault.name, "forgotten-field");
        assert_eq!(fault.about, "A field is not a part of the hash");
        let place = ["-p", "lindworm-sim", "--lib"].map(str::to_owned).to_vec();
        assert_eq!(fault.notice, Notice::Test { place, name: "hash::tests::all".to_owned() });
        let [edit] = &fault.edits[..] else { panic!("{fault:?}") };
        assert_eq!(edit.plant("zero\none\n").unwrap(), "zero\ntwo\n");
        assert!(edit.plant("one\none\n").unwrap_err().contains("2 times"));
        assert!(edit.plant("zero\n").unwrap_err().contains("0 times"));
    }

    #[test]
    fn a_broken_file_is_refused() {
        for (right, wrong) in [("---\n", ""), (">>>\n", ""), ("test: ", ""), ("@ a.rs\n", "")] {
            assert!(parse(&ONE.replace(right, wrong)).is_err(), "without {right:?}");
        }
        assert!(parse("=== a\nb\nscript: c.sh\n").unwrap_err().contains("changes nothing"));
    }

    /// This is a part of the checks of every pull request, so that whoever changes the
    /// code also takes care of the fault.
    #[test]
    fn every_fault_fits_the_code() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let faults = read_all(&Path::new(env!("CARGO_MANIFEST_DIR")).join("planted")).unwrap();
        let names: BTreeSet<&str> = faults.iter().map(|fault| &*fault.name).collect();
        assert_eq!(names.len(), faults.len(), "two faults have the same name");
        let mut problems = Vec::new();
        for fault in &faults {
            for edit in &fault.edits {
                let text = fs::read_to_string(root.join(&edit.file)).unwrap_or_default();
                // Git can write other ends of lines on Windows.
                if let Err(problem) = edit.plant(&text.replace("\r\n", "\n")) {
                    problems.push(format!("{}: {problem}", fault.name));
                }
            }
        }
        assert!(problems.is_empty(), "{}", problems.join("\n\n"));
    }

    /// People read the numbers there, so they have to be those of today.
    #[test]
    fn the_page_about_the_tests_has_the_right_numbers() {
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        let page = fs::read_to_string(here.join("../../docs/TESTING.md")).unwrap();
        let mut all = 0;
        for file in fs::read_dir(here.join("planted")).unwrap() {
            let file = file.unwrap();
            let count = parse(&fs::read_to_string(file.path()).unwrap()).unwrap().len();
            let row = format!("{}) | {count} |", file.file_name().display());
            assert!(page.contains(&row), "docs/TESTING.md does not have `{row}`");
            all += count;
        }
        assert!(page.contains(&format!("| **{all}** |")), "docs/TESTING.md: there are {all}");
    }
}
