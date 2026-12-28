//! Texts, and the marks inside of them.

use alloc::borrow::{Cow, ToOwned};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt::Display;
use core::ops::Range;

use lindworm_sim::{EntityId, Fx, StateHash, StateHasher, Table, Vec2};

use crate::languages::Rule;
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
/// - `{jump}` shows the key for the action `jump`, and `{jump 2}` that of player 2, for a text
///   that several players see.
/// - `{#ff5555}` writes on in this color, and `{#}` in the color of the text again.
/// - `{coin.png}` shows a picture, and `{coin.png 3}` one frame of it.
/// - `{score}` is the place for a value, which [`Text::say_with`] puts in, and
///   `{score|one=point|other=points}` the word that fits its number.
/// - `{note: on a door}` is never shown. It helps whoever translates the text.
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
    /// Draws the words smaller where they are wider than `width`, instead of going on in
    /// the next line. For labels that have to fit in every language. Needs a `width`.
    #[later]
    pub shrinks: bool,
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

    /// The same with values for the names in braces, as in
    /// `text.say_with("Wave {wave}", &[("wave", &wave)])`.
    ///
    /// Always write a text with values in this way, and do not put it together from pieces.
    /// Then it can be translated as a whole, because other languages have another order.
    pub fn say_with(&mut self, words: &str, values: &[(&str, &dyn Display)]) {
        self.say(&with_values(words, values));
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
    let writing: Vec<EntityId> =
        texts.iter().filter(|(_, text)| !text.is_over()).map(|(id, _)| id).collect();
    for id in writing {
        texts[id].advance();
    }
}

/// A part of a text.
#[derive(Clone, PartialEq, Debug)]
pub enum Piece<'a> {
    /// Also a value that a rule has put in.
    Letters(Cow<'a, str>),
    /// What follows has this color, or without one that of the text.
    Color(Option<Color>),
    /// A frame of a picture.
    Picture(&'a str, i32),
    /// The key for an action, such as `jump`, or `jump 2` for the one of player 2.
    Action(&'a str),
}

/// Calls `each` for every piece of a text, in order, without collecting them.
fn each_piece<'a>(text: &'a str, mut each: impl FnMut(Piece<'a>)) {
    // Where the letters begin that are not in a piece yet, and where to look for a mark.
    let (mut start, mut from) = (0, 0);
    while let Some(open) = text[from..].find('{').map(|at| from + at) {
        let Some(close) = text[open..].find('}').map(|at| open + at) else { break };
        let inside = &text[open + 1..close];
        let mark = mark(inside);
        if mark.is_none() && !is_note(inside) {
            from = open + 1;
            continue;
        }
        if start < open {
            each(Piece::Letters(text[start..open].into()));
        }
        if let Some(piece) = mark {
            each(piece);
        }
        (start, from) = (close + 1, close + 1);
    }
    if start < text.len() {
        each(Piece::Letters(text[start..].into()));
    }
}

/// Splits a text at its marks. Braces around anything else are letters.
pub fn pieces(text: &str) -> Vec<Piece<'_>> {
    let mut pieces = Vec::new();
    each_piece(text, |piece| pieces.push(piece));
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
    let of_player = text.split_once(' ').is_some_and(|(name, player)| {
        is_action_name(name) && player.parse::<u32>().is_ok_and(|player| player > 0)
    });
    if is_action_name(text) || of_player {
        return Some(Piece::Action(text));
    }
    let gap = Gap::parse(text)?;
    // The rule of most languages. Whoever draws the text has put in the right form before.
    Some(Piece::Letters(if gap.forms.is_some() { gap.form(Rule::One) } else { gap.letters() }))
}

/// Something for whoever translates the text, such as `note: on a door`.
fn is_note(text: &str) -> bool {
    text.starts_with("note:")
}

/// Puts values into a text, in place of their names in braces. See [`Text::say_with`].
///
/// ```
/// # use lindworm_world::with_values;
/// let text = with_values("{coins} {coins|one=coin|other=coins}", &[("coins", &3)]);
/// # assert_eq!(text, "{coins=3} {coins=3|one=coin|other=coins}");
/// ```
///
/// The text keeps the names, so that it can still be translated.
pub fn with_values(text: &str, values: &[(&str, &dyn Display)]) -> String {
    let values: Vec<(&str, String)> =
        values.iter().map(|(name, value)| (*name, hidden(&value.to_string()))).collect();
    replaced(text, |gap| {
        let (_, value) = values.iter().find(|(name, _)| *name == gap.name)?;
        Some(Gap { value: Some(value), ..*gap }.write())
    })
}

/// Writes the signs of a value that would end it in another way.
fn hidden(value: &str) -> String {
    value.replace('\\', "\\\\").replace('}', "\\)").replace('|', "\\/")
}

/// The place for a value in a text: `name`, `name=value` or `name=value|one=word|other=words`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Gap<'a> {
    pub name: &'a str,
    /// As in [`hidden`].
    pub value: Option<&'a str>,
    /// Everything after the first line between them.
    pub forms: Option<&'a str>,
}

impl<'a> Gap<'a> {
    /// `text` is what stands between two braces.
    fn parse(text: &'a str) -> Option<Gap<'a>> {
        let (start, forms) = match text.split_once('|') {
            Some((start, forms)) => (start, Some(forms)),
            None => (text, None),
        };
        let (name, value) = match start.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (start, None),
        };
        let name = name.trim();
        is_action_name(name).then_some(Gap { name, value, forms })
    }

    /// With its braces.
    pub fn write(&self) -> String {
        let value = self.value.map(|value| format!("={value}")).unwrap_or_default();
        let forms = self.forms.map(|forms| format!("|{forms}")).unwrap_or_default();
        format!("{{{}{value}{forms}}}", self.name)
    }

    fn letters(&self) -> Cow<'a, str> {
        let value = self.value.unwrap_or_default();
        if !value.contains('\\') {
            return value.into();
        }
        let mut letters = value.chars();
        let mut shown = String::new();
        while let Some(letter) = letters.next() {
            shown.push(match letter {
                '\\' => match letters.next() {
                    Some(')') => '}',
                    Some('/') => '|',
                    _ => '\\',
                },
                letter => letter,
            });
        }
        shown.into()
    }

    /// The word for its value: one for exactly this value, or the one that the language has
    /// for such a number, or `other`, or the last one.
    pub fn form(&self, rule: Rule) -> Cow<'a, str> {
        let forms = self.forms.unwrap_or_default().split('|');
        let forms: Vec<(&str, &str)> = forms
            .map(|form| form.split_once('=').unwrap_or(("other", form)))
            .map(|(name, words)| (name.trim(), words.trim()))
            .collect();
        let of = |wanted: &str| forms.iter().find(|(name, _)| *name == wanted);
        let value = self.letters();
        let number = value.parse::<i64>().ok().map(|number| rule.form(number.unsigned_abs()));
        let exact = self.value.and_then(|_| of(&value));
        let form = exact.or_else(|| of(number?)).or_else(|| of("other")).or(forms.last());
        form.map_or("", |(_, words)| words).into()
    }
}

/// Every [`Gap`] of a text, and where it is with its braces.
#[expect(clippy::disallowed_types, reason = "places in a text, which rules never see")]
pub fn gaps(text: &str) -> impl Iterator<Item = (Range<usize>, Gap<'_>)> {
    let mut from = 0;
    core::iter::from_fn(move || {
        loop {
            let open = from + text[from..].find('{')?;
            let close = open + text[open..].find('}')?;
            if let Some(gap) = Gap::parse(&text[open + 1..close]) {
                from = close + 1;
                return Some((open..from, gap));
            }
            from = open + 1;
        }
    })
}

/// The text with something else in place of each gap for which there is something.
pub fn replaced(text: &str, new: impl Fn(&Gap) -> Option<String>) -> String {
    let mut result = String::new();
    let mut end = 0;
    for (place, gap) in gaps(text) {
        if let Some(new) = new(&gap) {
            result.push_str(&text[end..place.start]);
            result.push_str(&new);
            end = place.end;
        }
    }
    result.push_str(&text[end..]);
    result
}

/// How many letters have to appear until everything is there. A picture and a key count
/// as one.
pub(crate) fn letters(text: &str) -> Fx {
    // More than anyone writes, and less than a number can hold.
    let one_more = |count: i32| (count + 1).min(30_000);
    let mut count = 0;
    each_piece(text, |piece| match piece {
        Piece::Letters(letters) => {
            for _ in letters.chars() {
                count = one_more(count);
            }
        }
        Piece::Color(_) => {}
        Piece::Picture(..) | Piece::Action(_) => count = one_more(count),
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
        use Piece::{Action, Picture};
        #[expect(non_snake_case, reason = "it stands for the piece")]
        let Letters = |letters: &'static str| Piece::Letters(letters.into());
        let red = Piece::Color(Some(Color::hex(0xFF5555)));
        let text = "Press {jump}: {#ff5555}10{#} {my coin.png 3}{Ö.PNG}";
        assert_eq!(
            pieces("{use 2}{use 0}{use two}"),
            [Action("use 2"), Letters("{use 0}{use two}"),]
        );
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
            assert_eq!(pieces(text), [Piece::Letters(text.into())], "{text}");
        }
        assert_eq!(pieces("{{jump}}"), [Letters("{"), Action("jump"), Letters("}")]);
        assert_eq!(pieces(""), []);
    }

    #[test]
    fn values_stay_letters_and_notes_are_not_shown() {
        let shown = |text: &str| {
            let letters = pieces(text).into_iter().map(|piece| match piece {
                Piece::Letters(letters) => letters.into_owned(),
                other => format!("[{other:?}]"),
            });
            letters.collect::<String>()
        };
        let text = with_values("{a}{b}{c}", &[("a", &"{jump}"), ("b", &"a|b\\}\\)"), ("d", &1)]);
        assert_eq!(shown(&text), "{jump}a|b\\}\\)[Action(\"c\")]");
        // The next value takes the place of the last one.
        assert_eq!(with_values("{a=1} {a=1|one=x}", &[("a", &2)]), "{a=2} {a=2|one=x}");
        assert_eq!(shown("Open{note: a door}!"), "Open!");
        assert_eq!(letters("Open{note: a door}!"), fx!(5));
        assert_eq!(letters("{a=12} {a=12|one=x|other=xyz}"), fx!(6));
        assert_eq!(shown("{a b=1}{=1}{|x}"), "{a b=1}{=1}{|x}");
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
