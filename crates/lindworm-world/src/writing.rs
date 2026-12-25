//! Texts, and the marks inside of them.

use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::vec::Vec;

use lindworm_sim::{Fx, StateHash, StateHasher, Table, Vec2};

use crate::{
    Choice, Color, Component, FieldValue, Kind, Objects, TICKS_PER_SECOND, is_action_name,
};

/// The name of a file in the folder `fonts` of the project, such as `title.ttf`, or of a
/// font that every game has: `pixel` or `smooth`. Without a name, it is the small font
/// that only has capitals.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct FontFile(pub String);

impl FontFile {
    /// The fonts with a name that every game has.
    pub const BUILT_IN: [&str; 2] = ["pixel", "smooth"];

    /// Whether it has to be in the folder `fonts`.
    pub fn is_file(&self) -> bool {
        !self.0.is_empty() && !FontFile::BUILT_IN.contains(&self.0.as_str())
    }
}

impl From<&str> for FontFile {
    fn from(name: &str) -> FontFile {
        FontFile(name.to_owned())
    }
}

impl StateHash for FontFile {
    fn hash_into(&self, hasher: &mut StateHasher) {
        self.0.hash_into(hasher);
    }
}

impl FieldValue for FontFile {
    const KIND: Kind = Kind::Font;

    fn to_text(&self, _: &Objects) -> String {
        self.0.clone()
    }

    fn from_text(text: &str, _: &Objects) -> Option<FontFile> {
        Some(text.into())
    }
}

/// Writes text, in one or more lines.
///
/// Marks between braces change what follows, or stand for something else:
///
/// - `{jump}` shows the key for the action `jump`.
/// - `{#ff5555}` writes on in this color, and `{#}` in the color of the text again.
/// - `{coin.png}` shows a picture, and `{coin.png 3}` one frame of it.
#[derive(Component, Debug)]
pub struct Text {
    #[default("Text")]
    pub text: String,
    /// A TTF or OTF file in the folder `fonts`, or `pixel` or `smooth`. Without one, it
    /// is the small font that only has capitals.
    pub font: FontFile,
    /// The height of a capital letter.
    #[default(1)]
    #[range(0..=4)]
    pub size: Fx,
    /// Lines that would be longer go on in the next one. With 0, they are as long as
    /// their words.
    #[range(0..=30)]
    pub width: Fx,
    pub color: Color,
    /// Which part of the text is at the place of the object.
    pub align: Align,
    /// The same from top to bottom.
    pub vertical: Vertical,
    /// The width of a line around all letters.
    #[range(0..=0.5)]
    pub outline: Fx,
    #[default(0x000000)]
    pub outline_color: Color,
    /// How far away the shadow is. With 0 and 0 there is none.
    pub shadow: Vec2,
    #[default(0x000000)]
    pub shadow_color: Color,
    /// How many letters appear per second. With 0, all of them are there at once.
    #[range(0..=60)]
    pub speed: Fx,
    /// Adds the color of the letters to what is behind them, and lets them shine on what is
    /// around them.
    #[range(0..=1)]
    #[later]
    pub glow: Fx,
    /// Whatever has a higher number is drawn on top.
    #[default(10)]
    pub order: i32,
    /// How many letters have appeared since it started.
    #[hidden]
    pub shown: Fx,
}

/// Which part of a text stays where it is when the text gets longer.
#[derive(Choice, Default, Debug)]
pub enum Align {
    Left,
    #[default]
    Center,
    Right,
}

/// Which part of a text stays where it is when the text gets more lines.
#[derive(Choice, Default, Debug)]
pub enum Vertical {
    Top,
    #[default]
    Middle,
    Bottom,
}

impl Text {
    /// Writes something else, letter by letter if the text has a `speed`. If it says the
    /// same already, it goes on, so that a rule can call this in every tick.
    pub fn say(&mut self, words: &str) {
        if self.text != words {
            self.text.clear();
            self.text.push_str(words);
            self.start_over();
        }
    }

    /// Lets the letters appear again, from the first one.
    pub fn start_over(&mut self) {
        self.shown = Fx::ZERO;
    }

    /// Shows the rest of the letters at once, for example when the player is in a hurry.
    pub fn finish(&mut self) {
        self.shown = letters(&self.text);
    }

    /// Whether all letters are there.
    pub fn is_over(&self) -> bool {
        self.speed <= Fx::ZERO || self.shown >= letters(&self.text)
    }

    /// How many letters are there by now. A picture or a key counts as one.
    pub fn letters_shown(&self) -> u32 {
        let all = letters(&self.text);
        let shown = if self.speed <= Fx::ZERO { all } else { self.shown.min(all) };
        shown.floor().max(0) as u32
    }

    /// Goes on by one tick.
    fn advance(&mut self) {
        if !self.is_over() {
            // Both are far too small to be more than a number can hold.
            self.shown = self.shown.max(Fx::ZERO) + self.speed / Fx::int(TICKS_PER_SECOND as i32);
        }
    }
}

/// Runs at the end of every tick, also of those in which the game is paused: what a text
/// says is often the reason for the pause.
pub fn write_on(texts: &mut Table<Text>) {
    for (_, text) in texts.iter_mut() {
        text.advance();
    }
}

/// A part of a text.
#[derive(Clone, PartialEq, Debug)]
pub enum Piece<'a> {
    Letters(&'a str),
    /// What follows has this color, or without one that of the text.
    Color(Option<Color>),
    /// A frame of a picture.
    Picture(&'a str, i32),
    /// The key for an action.
    Action(&'a str),
}

/// Splits a text at its marks. Braces around anything else are letters.
pub fn pieces(text: &str) -> Vec<Piece<'_>> {
    let mut pieces = Vec::new();
    // Where the letters begin that are not in a piece yet, and where to look for a mark.
    let (mut start, mut from) = (0, 0);
    while let Some(open) = text[from..].find('{').map(|at| from + at) {
        let Some(close) = text[open..].find('}').map(|at| open + at) else { break };
        let Some(mark) = mark(&text[open + 1..close]) else {
            from = open + 1;
            continue;
        };
        if start < open {
            pieces.push(Piece::Letters(&text[start..open]));
        }
        pieces.push(mark);
        (start, from) = (close + 1, close + 1);
    }
    if start < text.len() {
        pieces.push(Piece::Letters(&text[start..]));
    }
    pieces
}

/// What stands between two braces.
fn mark(text: &str) -> Option<Piece<'_>> {
    if let Some(color) = text.strip_prefix('#') {
        let color = (!color.is_empty()).then(|| Color::parse(color));
        // Neither `{#}` nor a color.
        return (color != Some(None)).then(|| Piece::Color(color.flatten()));
    }
    let is_picture = |name: &str| name.len() > 4 && name.to_lowercase().ends_with(".png");
    if is_picture(text) {
        return Some(Piece::Picture(text, 0));
    }
    let frame = text.rsplit_once(' ').filter(|(name, _)| is_picture(name));
    if let Some((name, number)) = frame {
        return number.parse().ok().map(|number| Piece::Picture(name, number));
    }
    is_action_name(text).then_some(Piece::Action(text))
}

/// How many letters have to appear until everything is there. A picture and a key count
/// as one.
fn letters(text: &str) -> Fx {
    // More than anyone writes, and less than a number can hold.
    let one_more = |count: i32| (count + 1).min(30_000);
    let count = pieces(text).into_iter().fold(0, |count, piece| match piece {
        Piece::Letters(letters) => letters.chars().fold(count, |count, _| one_more(count)),
        Piece::Color(_) => count,
        Piece::Picture(..) | Piece::Action(_) => one_more(count),
    });
    Fx::int(count)
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use lindworm_sim::fx;

    use super::*;

    #[test]
    fn marks_are_found_between_the_letters() {
        use Piece::{Action, Letters, Picture};
        let red = Piece::Color(Some(Color::hex(0xFF5555)));
        let text = "Press {jump}: {#ff5555}10{#} {my coin.png 3}{Ö.PNG}";
        let found = [
            Letters("Press "),
            Action("jump"),
            Letters(": "),
            red,
            Letters("10"),
            Piece::Color(None),
            Letters(" "),
            Picture("my coin.png", 3),
            Picture("Ö.PNG", 0),
        ];
        assert_eq!(pieces(text), found);
        for text in ["{", "a{b", "}{", "{}", "{ }", "{#12}", "{a b}", "{coin.png x}", "{.png}"] {
            assert_eq!(pieces(text), [Letters(text)], "{text}");
        }
        assert_eq!(pieces("{{jump}}"), [Letters("{"), Action("jump"), Letters("}")]);
        assert_eq!(pieces(""), []);
    }

    #[test]
    fn letters_appear_one_after_the_other() {
        let mut text = Text { speed: fx!(30), ..Text::default() };
        text.say("a{#}ö{coin.png}{jump}");
        let mut shown = vec![text.letters_shown()];
        for _ in 0..9 {
            assert!(!text.is_over() || shown.len() > 8);
            text.advance();
            shown.push(text.letters_shown());
        }
        assert_eq!(shown, [0, 0, 1, 1, 2, 2, 3, 3, 4, 4]);
        assert!(text.is_over());

        text.say("a{#}ö{coin.png}{jump}");
        assert!(text.is_over(), "it says the same");
        text.say("something else");
        assert_eq!(text.letters_shown(), 0);
        text.finish();
        assert!(text.is_over());
    }

    #[test]
    fn nonsense_does_not_stop_a_text() {
        for (speed, shown) in [(fx!(-1), fx!(0)), (Fx::MAX, Fx::MIN), (fx!(1), Fx::MAX)] {
            let mut text = Text { speed, shown, ..Text::default() };
            text.advance();
            text.advance();
            assert!(text.is_over());
        }
    }
}
