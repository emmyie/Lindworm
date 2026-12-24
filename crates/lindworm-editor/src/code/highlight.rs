//! Finds out what the parts of Rust code are, well enough to give them colors.

use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TokenKind {
    Plain,
    Keyword,
    Type,
    Function,
    Text,
    Number,
    Comment,
}

/// A part of a line, in bytes.
pub type Token = (Range<usize>, TokenKind);

const KEYWORDS: [&str; 38] = [
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern",
    "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub",
    "ref", "return", "self", "static", "struct", "super", "trait", "true", "type", "union",
    "unsafe", "use", "where", "while",
];

const SMALL_TYPES: [&str; 16] = [
    "bool", "char", "f32", "f64", "i8", "i16", "i32", "i64", "isize", "str", "u8", "u16", "u32",
    "u64", "usize", "Self",
];

/// What goes on from one line to the next.
#[derive(Clone, Copy, PartialEq)]
enum Inside {
    Code,
    /// How many comments are open.
    Comment(u32),
    Text,
    /// How many `#` end it.
    RawText(usize),
}

/// The colored parts of every line. What is left out is plain.
pub fn highlight(code: &str) -> Vec<Vec<Token>> {
    let mut inside = Inside::Code;
    code.split('\n').map(|line| highlight_line(line, &mut inside)).collect()
}

fn highlight_line(line: &str, inside: &mut Inside) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut at = 0;
    while at < line.len() {
        let rest = &line[at..];
        let (length, kind) = match *inside {
            Inside::Comment(depth) => {
                let (length, depth) = comment_length(rest, depth);
                *inside = if depth == 0 { Inside::Code } else { Inside::Comment(depth) };
                (length, TokenKind::Comment)
            }
            Inside::Text => {
                let (length, is_done) = text_length(rest);
                *inside = if is_done { Inside::Code } else { Inside::Text };
                (length, TokenKind::Text)
            }
            Inside::RawText(signs) => {
                let end = format!("\"{}", "#".repeat(signs));
                let found = rest.find(&end);
                *inside = if found.is_some() { Inside::Code } else { Inside::RawText(signs) };
                (found.map_or(rest.len(), |place| place + end.len()), TokenKind::Text)
            }
            Inside::Code => next_token(rest, inside),
        };
        if kind != TokenKind::Plain && length > 0 {
            tokens.push((at..at + length, kind));
        }
        at += length.max(1);
        // A letter can have several bytes.
        while !line.is_char_boundary(at) {
            at += 1;
        }
    }
    tokens
}

fn next_token(rest: &str, inside: &mut Inside) -> (usize, TokenKind) {
    if rest.starts_with("//") {
        return (rest.len(), TokenKind::Comment);
    }
    if rest.starts_with("/*") {
        let (length, depth) = comment_length(rest, 0);
        *inside = if depth == 0 { Inside::Code } else { Inside::Comment(depth) };
        return (length, TokenKind::Comment);
    }
    if rest.starts_with('"') {
        *inside = Inside::Text;
        return (1, TokenKind::Text);
    }
    if let Some(signs) = raw_text_start(rest) {
        *inside = Inside::RawText(signs);
        return (signs + 2, TokenKind::Text);
    }
    if let Some(length) = letter_length(rest) {
        return (length, TokenKind::Text);
    }
    let first = rest.chars().next().unwrap_or(' ');
    let is_word = |letter: char| letter.is_alphanumeric() || letter == '_';
    if first.is_ascii_digit() {
        let mut length = rest.find(|letter| !is_word(letter)).unwrap_or(rest.len());
        let fraction = rest[length..].strip_prefix('.');
        let digits = fraction.map(|rest| rest.bytes().take_while(u8::is_ascii_digit).count());
        length += digits.filter(|digits| *digits > 0).map_or(0, |digits| digits + 1);
        return (length, TokenKind::Number);
    }
    if !is_word(first) {
        return (first.len_utf8(), TokenKind::Plain);
    }
    let length = rest.find(|letter| !is_word(letter)).unwrap_or(rest.len());
    let word = &rest[..length];
    let kind = if KEYWORDS.contains(&word) {
        TokenKind::Keyword
    } else if first.is_uppercase() || SMALL_TYPES.contains(&word) {
        TokenKind::Type
    } else if rest[length..].starts_with(['(', '!']) && !rest[length..].starts_with("!=") {
        TokenKind::Function
    } else {
        TokenKind::Plain
    };
    (length, kind)
}

/// Up to the end of the comment or the line, and how many are still open.
fn comment_length(rest: &str, mut depth: u32) -> (usize, u32) {
    let bytes = rest.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at..].starts_with(b"/*") {
            depth += 1;
            at += 2;
        } else if bytes[at..].starts_with(b"*/") {
            depth = depth.saturating_sub(1);
            at += 2;
            if depth == 0 {
                return (at, 0);
            }
        } else {
            at += 1;
        }
    }
    (rest.len(), depth)
}

/// Up to the closing quotation mark or the end of the line.
fn text_length(rest: &str) -> (usize, bool) {
    let mut is_escaped = false;
    for (place, letter) in rest.char_indices() {
        match letter {
            _ if is_escaped => is_escaped = false,
            '\\' => is_escaped = true,
            '"' => return (place + 1, true),
            _ => {}
        }
    }
    (rest.len(), false)
}

/// How many `#` a raw text such as `r#"..."#` starts with.
fn raw_text_start(rest: &str) -> Option<usize> {
    let after = rest.strip_prefix('r')?;
    let signs = after.bytes().take_while(|byte| *byte == b'#').count();
    after[signs..].starts_with('"').then_some(signs)
}

/// The length of a single letter such as `'a'`. Lifetimes are something else.
fn letter_length(rest: &str) -> Option<usize> {
    let mut letters = rest.strip_prefix('\'')?.chars();
    match letters.next()? {
        // What follows the backslash may be a quotation mark itself.
        '\\' => rest.get(3..)?.find('\'').map(|place| place + 4),
        letter => letters.next().filter(|end| *end == '\'').map(|_| letter.len_utf8() + 2),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(code: &str) -> Vec<(&str, TokenKind)> {
        let lines = code.split('\n').zip(highlight(code));
        lines
            .flat_map(|(line, tokens)| {
                tokens.into_iter().map(move |(range, kind)| (&line[range], kind))
            })
            .collect()
    }

    #[test]
    fn words_get_their_kinds() {
        use TokenKind::{Function, Keyword, Number, Type};
        assert_eq!(
            kinds("pub fn fly(world: &mut World) { fx!(4.5); a != 0..=12 }"),
            [
                ("pub", Keyword),
                ("fn", Keyword),
                ("fly", Function),
                ("mut", Keyword),
                ("World", Type),
                ("fx", Function),
                ("4.5", Number),
                ("0", Number),
                ("12", Number),
            ]
        );
    }

    #[test]
    fn texts_and_comments_can_have_many_lines() {
        use TokenKind::{Comment, Keyword, Text};
        assert_eq!(
            kinds("/* a /* b\n*/ let */ let \"x \\\" // y\nz\" // c"),
            [
                ("/* a /* b", Comment),
                ("*/ let */", Comment),
                ("let", Keyword),
                ("\"", Text),
                ("x \\\" // y", Text),
                ("z\"", Text),
                ("// c", Comment),
            ]
        );
        assert_eq!(kinds("r#\"a\"b\"#"), [("r#\"", Text), ("a\"b\"#", Text)]);
        assert_eq!(kinds("&'a str '\\n' 'ö'")[1..], [("'\\n'", Text), ("'ö'", Text)]);
        let escaped = "f('\\'', '\\\\', '\\u{e9}') // c";
        let texts = ["'\\''", "'\\\\'", "'\\u{e9}'", "// c"];
        assert_eq!(kinds(escaped)[1..].iter().map(|(text, _)| *text).collect::<Vec<_>>(), texts);
    }

    #[test]
    fn unfinished_code_does_no_harm() {
        for code in ["'", "'\\", "\"", "r#", "/*", "ö", "1.", "r##\"", "'ö"] {
            highlight(code);
        }
    }
}
