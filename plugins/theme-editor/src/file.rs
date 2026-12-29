//! Changes single lines of a theme file, and leaves everything else as it is, also what
//! the user wrote next to it by hand.

fn name_of(line: &str) -> Option<&str> {
    let line = line.trim();
    let (name, _) = line.split_once('=').filter(|_| !line.starts_with('#'))?;
    Some(name.trim())
}

/// What the file says for this name, if it has a line for it.
pub fn value<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let line = text.lines().find(|line| name_of(line) == Some(name))?;
    Some(line.split_once('=')?.1.trim())
}

/// One line of the text, as a span in it. `end` is where the content stops,
/// before the ending, which is `\n`, `\r\n`, or nothing for a last line
/// without a newline.
struct Line {
    start: usize,
    end: usize,
    ending: &'static str,
}

/// The lines of the text, with their places in it.
fn lines(text: &str) -> Vec<Line> {
    let mut all = Vec::new();
    let mut start = 0;
    for (at, byte) in text.bytes().enumerate() {
        if byte != b'\n' {
            continue;
        }
        let cr = at > start && text.as_bytes()[at - 1] == b'\r';
        let (end, ending) = if cr { (at - 1, "\r\n") } else { (at, "\n") };
        all.push(Line { start, end, ending });
        start = at + 1;
    }
    if start < text.len() {
        all.push(Line { start, end: text.len(), ending: "" });
    }
    all
}

/// The file with another value for this name.
pub fn with(text: &str, name: &str, value: &str) -> String {
    let new = format!("{name} = {value}");
    let mut changed = String::with_capacity(text.len() + new.len());
    let mut found = false;
    let mut at = 0;
    for line in lines(text) {
        if name_of(&text[line.start..line.end]) != Some(name) {
            continue;
        }
        changed.push_str(&text[at..line.start]);
        if !found {
            // The first line for the name keeps its place and its ending.
            changed.push_str(&new);
            changed.push_str(line.ending);
            found = true;
        }
        // Any further line for the name goes away with its ending.
        at = line.end + line.ending.len();
    }
    changed.push_str(&text[at..]);
    if found {
        keep_final_newline(text, &mut changed);
    } else {
        append_line(&mut changed, text, &new);
    }
    changed
}

/// The file without a line for this name, so that the theme works the value out.
pub fn without(text: &str, name: &str) -> String {
    let mut changed = String::with_capacity(text.len());
    let mut at = 0;
    for line in lines(text) {
        if name_of(&text[line.start..line.end]) == Some(name) {
            changed.push_str(&text[at..line.start]);
            at = line.end + line.ending.len();
        }
    }
    changed.push_str(&text[at..]);
    keep_final_newline(text, &mut changed);
    changed
}

/// Adds a line at the end, with the endings that the text uses. A text that
/// does not end with a newline keeps not ending with one: the last line gets
/// an ending, and the new one gets none.
fn append_line(changed: &mut String, text: &str, new: &str) {
    let all = lines(text);
    let usual = all.iter().rev().find(|line| !line.ending.is_empty());
    let usual = usual.map_or("\n", |line| line.ending);
    match all.last() {
        Some(last) if last.ending.is_empty() => {
            changed.push_str(usual);
            changed.push_str(new);
        }
        Some(last) => {
            changed.push_str(new);
            changed.push_str(last.ending);
        }
        None => changed.push_str(new),
    }
}

/// Takes back an ending that a removed last line leaves behind, so that the
/// text ends with a newline exactly when it did before.
fn keep_final_newline(text: &str, changed: &mut String) {
    if text.ends_with('\n') {
        return;
    }
    if changed.ends_with("\r\n") {
        changed.truncate(changed.len() - 2);
    } else if changed.ends_with('\n') {
        changed.truncate(changed.len() - 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const THEME: &str = "# Mine\nbase = 111111\naccent=222222\n\n# bad = 333333\n";

    #[test]
    fn one_line_changes_and_the_rest_stays() {
        assert_eq!(value(THEME, "accent"), Some("222222"));
        assert_eq!(value(THEME, "bad"), None, "a comment is no value");

        let changed = with(THEME, "accent", "abcdef");
        assert_eq!(changed, "# Mine\nbase = 111111\naccent = abcdef\n\n# bad = 333333\n");
        let longer = with(&changed, "bad", "ff0000");
        assert_eq!(longer, format!("{changed}bad = ff0000\n"));
        assert_eq!(without(&longer, "bad"), changed);
        assert_eq!(without(&changed, "bad"), changed);
    }

    /// The last of two lines counts for a color, and the first one for the base.
    #[test]
    fn a_name_that_is_there_twice_ends_up_with_one_value() {
        let twice = "bad = 111111\nbase = 1\nbad = 222222\n";
        assert_eq!(with(twice, "bad", "333333"), "bad = 333333\nbase = 1\n");
        assert_eq!(without(twice, "bad"), "base = 1\n");
    }

    /// Line endings and the final newline stay as they are.
    #[test]
    fn endings_and_the_final_newline_stay() {
        let dos = "base = 111111\r\naccent = 222222\r\n";
        assert_eq!(with(dos, "accent", "abcdef"), "base = 111111\r\naccent = abcdef\r\n");
        assert_eq!(
            with(dos, "bad", "ff0000"),
            "base = 111111\r\naccent = 222222\r\nbad = ff0000\r\n"
        );
        assert_eq!(without(dos, "accent"), "base = 111111\r\n");

        let open = "base = 111111\naccent = 222222";
        assert_eq!(with(open, "accent", "abcdef"), "base = 111111\naccent = abcdef");
        assert_eq!(with(open, "bad", "ff0000"), "base = 111111\naccent = 222222\nbad = ff0000");
        assert_eq!(without(open, "accent"), "base = 111111");

        // A removed last line takes the ending before it with it.
        let twice = "bad = 1\nbase = 2\nbad = 3";
        assert_eq!(with(twice, "bad", "x"), "bad = x\nbase = 2");
        assert_eq!(without(twice, "bad"), "base = 2");
    }
}
