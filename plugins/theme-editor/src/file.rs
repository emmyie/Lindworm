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

/// The file with another value for this name.
pub fn with(text: &str, name: &str, value: &str) -> String {
    let new = format!("{name} = {value}");
    let mut is_there = false;
    let mut lines: Vec<&str> = Vec::new();
    for line in text.lines() {
        if name_of(line) != Some(name) {
            lines.push(line);
        } else if !std::mem::replace(&mut is_there, true) {
            lines.push(&new);
        }
    }
    if !is_there {
        lines.push(&new);
    }
    lines.join("\n") + "\n"
}

/// The file without a line for this name, so that the theme works the value out.
pub fn without(text: &str, name: &str) -> String {
    let others = text.lines().filter(|line| name_of(line) != Some(name));
    others.collect::<Vec<_>>().join("\n") + "\n"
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
}
