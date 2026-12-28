//! Texts, and the marks inside of them.

use alloc::borrow::{Cow, ToOwned};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt::Display;
use core::ops::Range;

use lindworm_sim::{EntityId, Fx, StateHash, StateHasher, Table, Vec2, Watch};

use crate::languages::Rule;
use crate::rebuild::Rebuild;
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

    /// Goes on by one tick. `all` is how many letters the text has, as worked out by the
    /// caller, so that it is not read again here.
    fn advance(&mut self, all: Fx) {
        if self.speed > Fx::ZERO && self.shown < all {
            // Both are far too small to be more than a number can hold.
            self.shown = self.shown.max(Fx::ZERO) + self.speed / Fx::int(TICKS_PER_SECOND as i32);
        }
    }
}

/// Runs at the end of every tick, also of those in which the game is paused: what a text
/// says is often the reason for the pause.
pub fn write_on(texts: &mut Table<Text>, tally: &mut Tally) {
    tally.take_changes(texts);
    let Tally { letters: kept, writing, .. } = tally;
    writing.clear();
    for (id, text) in texts.iter() {
        let all = count(kept, id, text);
        if text.speed > Fx::ZERO && text.shown < all {
            writing.push((id, all));
        }
    }
    for (id, all) in writing.iter() {
        texts[*id].advance(*all);
    }
    tally.take_own(texts);
}

/// How many letters each text has, kept from one tick to the next, so that a text is not
/// read again every time someone asks how far it is written.
///
/// It only saves time. It is not a part of the state: no hash has it, a copy of a world
/// begins without it, and everything in it is worked out from the texts again when they may
/// have changed. The tables note every change, so what is kept is only used while the text
/// it belongs to is not noted as changed.
#[derive(Default)]
pub struct Tally {
    /// Whose changes in the table of texts this tally takes over.
    watch: Watch,
    /// By the place in the table. A place without an entry is read again. The list grows to
    /// the highest place a text has ever had and does not shrink again (except when everything
    /// is forgotten), so the memory it keeps follows the highest place, not the number of
    /// texts.
    letters: Vec<Option<Entry>>,
    /// Reused for the texts that are still writing, so that no list is asked for anew.
    writing: Vec<(EntityId, Fx)>,
}

/// What is kept about one text.
#[derive(Clone, Copy)]
struct Entry {
    /// The text this count belongs to. A place can be used by another text later.
    id: EntityId,
    /// Whole letters only: `letters` never answers a fraction, and the cap keeps it small.
    letters: i32,
}

impl Clone for Tally {
    /// A copy of a world is most often only kept, so it begins without what was worked out.
    fn clone(&self) -> Tally {
        Tally::default()
    }
}

impl Tally {
    /// Forgets what may have changed since the last call, and watches the table from now on.
    fn take_changes(&mut self, texts: &mut Table<Text>) {
        if texts.noted(&self.watch).is_none() {
            // A copy of a world begins without watchers, so everything is read again.
            self.letters.clear();
            texts.watch(&self.watch);
        }
        // `take` answers whether the places it names are all that changed. If not, everything
        // may have changed, for example because a loop asked for all values to change.
        let all = match texts.noted(&self.watch) {
            Some(changes) => changes.take(|place| self.forget(place)),
            None => false,
        };
        if !all {
            self.letters.clear();
        }
    }

    /// Forgets the changes that the last call itself made by writing on, so that only what
    /// others changed is seen the next time.
    ///
    /// `take` clears ALL notes, not only the ones made here. That is sound only because
    /// `write_on` is the sole writer between `take_changes` and `take_own`: nothing else runs
    /// in between, so every note cleared was made by the advances above. Were anything else to
    /// write in between, its note would be cleared too, and a changed text could be trusted
    /// with a count that is not its own.
    fn take_own(&self, texts: &Table<Text>) {
        if let Some(changes) = texts.noted(&self.watch) {
            changes.take(|_| {});
        }
    }

    /// Forgets what is kept about one place.
    #[expect(clippy::disallowed_types, reason = "turns a u32 index into a place in a list")]
    fn forget(&mut self, place: u32) {
        if let Some(entry) = self.letters.get_mut(place as usize) {
            *entry = None;
        }
    }

    /// Forgets everything that was worked out, but keeps watching. A world that only mirrors
    /// another one, such as the one before the last tick, does not write on itself.
    #[doc(hidden)]
    pub fn reset(&mut self) {
        self.letters.clear();
        self.writing.clear();
    }

    /// How many letters the text at this place has, if it is kept and may still be right.
    /// Whoever draws a picture only reads, so nothing is written here: what may have changed
    /// since it was kept is read again by the caller.
    #[expect(clippy::disallowed_types, reason = "turns a u32 index into a place in a list")]
    pub(crate) fn kept(&self, texts: &Table<Text>, id: EntityId) -> Option<Fx> {
        // Only a table that this tally watches has its changes taken over. A copy of a world
        // watches nothing, and neither does one whose values may all have changed.
        let changes = texts.changes(&self.watch)?;
        if changes.has(id.index()) {
            return None;
        }
        let place = id.index() as usize;
        let entry = self.letters.get(place)?.as_ref()?;
        (entry.id == id).then_some(Fx::int(entry.letters))
    }
}

/// A new tally knows nothing, and works everything out from the texts again.
impl Rebuild for Tally {
    fn rebuilt(&self) -> Tally {
        Tally::default()
    }
}

/// How many letters the text has, kept from the last time if it did not change.
#[expect(clippy::disallowed_types, reason = "turns a u32 index into a place in a list")]
fn count(kept: &mut Vec<Option<Entry>>, id: EntityId, text: &Text) -> Fx {
    let place = id.index() as usize;
    if kept.len() <= place {
        kept.resize_with(place + 1, || None);
    }
    match kept[place] {
        Some(entry) if entry.id == id => Fx::int(entry.letters),
        _ => {
            let all = letters(&text.text);
            // `letters` always answers a whole number, so keeping it as an i32 loses nothing.
            kept[place] = Some(Entry { id, letters: all.floor() });
            all
        }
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
    // Without a mark, every character is a letter, and an ASCII character is one byte, so
    // they are counted without going through them one by one. The cap — more than anyone
    // writes, and less than a number can hold — makes the count the same on every platform,
    // however long the text is.
    if !text.contains('{') {
        let count = if text.is_ascii() { text.len() } else { text.chars().take(30_000).count() };
        return Fx::int(i32::try_from(count.min(30_000)).unwrap_or(30_000));
    }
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
        let all = letters(&text.text);
        let mut shown = vec![text.letters_shown()];
        for _ in 0..9 {
            assert!(!text.is_over() || shown.len() > 8);
            text.advance(all);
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
            let all = letters(&text.text);
            text.advance(all);
            text.advance(all);
            assert!(text.is_over());
        }
    }

    #[test]
    fn a_text_without_marks_is_counted_without_going_through_it() {
        // The short way and the way through the pieces must agree.
        for (text, expected) in [
            ("", 0),
            ("a", 1),
            ("a}b", 3),
            ("öäü", 3),
            ("a".repeat(40_000).as_str(), 30_000),
            ("ö".repeat(40_000).as_str(), 30_000),
        ] {
            assert_eq!(letters(text), Fx::int(expected), "{text:.20}");
        }
        // What has a mark in it goes the way through the pieces.
        assert_eq!(letters("a{#ff5555}b{#}"), fx!(2));
        assert_eq!(letters("{jump}{coin.png}"), fx!(2));
        assert_eq!(letters("{"), fx!(1));
        assert_eq!(letters("a{b"), fx!(3));
    }

    /// The way write_on worked before the counts were kept: every text is read again.
    fn write_on_reading_everything(texts: &mut Table<Text>) {
        let writing: Vec<EntityId> =
            texts.iter().filter(|(_, text)| !text.is_over()).map(|(id, _)| id).collect();
        for id in writing {
            let all = letters(&texts[id].text);
            texts[id].advance(all);
        }
    }

    fn hash_of(texts: &Table<Text>) -> u64 {
        let mut hasher = StateHasher::new();
        texts.hash_into(&mut hasher);
        hasher.finish()
    }

    fn id(index: u32, generation: u32) -> EntityId {
        EntityId::from_bits(u64::from(index) | u64::from(generation) << 32)
    }

    #[test]
    fn kept_counts_write_on_the_same_as_reading_everything() {
        let mut kept = Table::new();
        let mut read = Table::new();
        let mut tally = Tally::default();
        let texts = [
            (id(0, 0), Text { text: "a".repeat(100), speed: fx!(1), ..Text::default() }),
            (
                id(1, 0),
                Text { text: "{#ff5555}a{#}".repeat(30), speed: fx!(30), ..Text::default() },
            ),
            (id(2, 0), Text { text: "short".to_owned(), speed: Fx::ZERO, ..Text::default() }),
            (
                id(3, 0),
                Text {
                    text: "{jump}!".to_owned(),
                    speed: fx!(-1),
                    shown: Fx::MIN,
                    ..Text::default()
                },
            ),
        ];
        for (id, text) in &texts {
            kept.set(*id, text.clone());
            read.set(*id, text.clone());
        }
        for tick in 0..40 {
            // Now and then something changes the texts, in every way that notes a change.
            // Both tables get the same changes.
            for texts in [&mut kept, &mut read] {
                match tick % 6 {
                    // A value that is set again, with other words each time.
                    0 => {
                        let words = if tick % 12 == 0 {
                            "{#ff5555}a{#}".repeat(30)
                        } else {
                            "{#00ff00}b{#}".repeat(30)
                        };
                        texts
                            .set(id(1, 0), Text { text: words, speed: fx!(30), ..Text::default() });
                    }
                    // A rule that says something else, also when it says the same as before.
                    1 => texts[id(0, 0)].say("something else entirely"),
                    // A field that is written directly.
                    2 => texts[id(1, 0)].speed = fx!(60),
                    3 => texts[id(2, 0)].finish(),
                    // A loop that may change everything, and a text that comes and goes.
                    4 => {
                        for (_, text) in texts.iter_mut() {
                            text.outline = fx!(0.1);
                        }
                        let gone = texts.remove(id(3, 0));
                        texts.set(id(3, 1), gone.unwrap_or_default());
                    }
                    _ => {}
                }
            }
            write_on(&mut kept, &mut tally);
            write_on_reading_everything(&mut read);
            assert_eq!(hash_of(&kept), hash_of(&read), "tick {tick}");
            // What is kept answers the same as a fresh count once the tick is done.
            for (id, text) in kept.iter() {
                assert_eq!(tally.kept(&kept, id), Some(letters(&text.text)), "tick {tick}, {id:?}");
            }
        }
    }

    /// The way `letters` worked before the short way: through the pieces, one by one.
    fn letters_reading_everything(text: &str) -> Fx {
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

    #[test]
    #[expect(clippy::disallowed_types, reason = "turns a number into a place in a list")]
    fn the_short_way_counts_the_same_as_reading_everything() {
        // A small generator of texts, so that the ways are compared on many of them,
        // with marks and without, with letters of more than one byte.
        let alphabet = ['a', 'b', '{', '}', '#', 'ö', '|', '=', ' ', '5', '.'];
        let mut state = 0x1234_5678u32;
        for len in [0usize, 1, 2, 7, 64, 300] {
            for _ in 0..200 {
                let mut text = String::new();
                for _ in 0..len {
                    state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    text.push(alphabet[(state >> 16) as usize % alphabet.len()]);
                }
                assert_eq!(letters(&text), letters_reading_everything(&text), "{text:?}");
            }
        }
        // And texts that are all letters, also longer than the cap.
        for len in [16, 4096, 40_000] {
            for letter in ["a", "ö"] {
                let text = letter.repeat(len);
                assert_eq!(letters(&text), letters_reading_everything(&text), "{letter} x {len}");
            }
        }
    }

    #[test]
    #[expect(clippy::disallowed_types, reason = "turns a count into a length for a test")]
    fn advancing_with_the_count_is_the_same_as_before() {
        for speed in [fx!(-1), Fx::ZERO, fx!(1), fx!(30), Fx::MAX, Fx::MIN] {
            for shown in [Fx::MIN, fx!(-1), Fx::ZERO, fx!(1), fx!(5), Fx::MAX] {
                for all in [0u32, 1, 5, 30_000] {
                    let mut before =
                        Text { text: "a".repeat(all as usize), speed, shown, ..Text::default() };
                    let mut after = before.clone();
                    // The way advance worked before: ask is_over, which reads the text again.
                    if !before.is_over() {
                        before.shown = before.shown.max(Fx::ZERO)
                            + before.speed / Fx::int(TICKS_PER_SECOND as i32);
                    }
                    after.advance(letters(&after.text));
                    assert_eq!(
                        before.shown, after.shown,
                        "speed {speed:?} shown {shown:?} all {all}"
                    );
                    assert_eq!(before.is_over(), after.is_over());
                }
            }
        }
    }

    #[test]
    fn a_copy_of_the_table_is_read_again() {
        let mut texts = Table::new();
        let mut tally = Tally::default();
        texts.set(id(0, 0), Text { text: "aaa".to_owned(), speed: fx!(1), ..Text::default() });
        write_on(&mut texts, &mut tally);
        assert_eq!(tally.kept(&texts, id(0, 0)), Some(fx!(3)));
        // A copy begins without watchers, so nothing kept may be trusted in it, and a
        // tally that is worked out from nothing knows nothing either.
        let mut copy = texts.clone();
        assert_eq!(tally.kept(&copy, id(0, 0)), None);
        assert_eq!(tally.rebuilt().kept(&texts, id(0, 0)), None);
        // Writing on in the copy gives the same as reading everything does.
        let mut reference = texts.clone();
        write_on(&mut copy, &mut tally);
        write_on_reading_everything(&mut reference);
        assert_eq!(hash_of(&copy), hash_of(&reference));
        assert_eq!(tally.kept(&copy, id(0, 0)), Some(fx!(3)));
    }

    #[test]
    fn a_follow_of_the_live_table_does_not_fool_the_tally() {
        let mut texts = Table::new();
        let mut tally = Tally::default();
        texts.set(id(0, 0), Text { text: "aaa".to_owned(), speed: fx!(1), ..Text::default() });
        texts.set(
            id(1, 0),
            Text { text: "{#ff5555}b{#}".to_owned(), speed: fx!(30), ..Text::default() },
        );
        write_on(&mut texts, &mut tally);
        // What Before does every tick: another watch watches the live table, and the follower
        // notes all of its own places.
        let watch = Watch::default();
        let mut follower = texts.clone();
        follower.follow(&mut texts, &watch);
        // The live table as the follower: all of its notes count for everybody, ours included,
        // so everything kept may be wrong and is read again.
        let mut other = texts.clone();
        texts.follow(&mut other, &watch);
        // Writing on gives the same as reading everything does, and what is kept is right.
        let mut reference = texts.clone();
        write_on(&mut texts, &mut tally);
        write_on_reading_everything(&mut reference);
        assert_eq!(hash_of(&texts), hash_of(&reference));
        for (id, text) in texts.iter() {
            assert_eq!(tally.kept(&texts, id), Some(letters(&text.text)), "{id:?}");
        }
    }

    #[test]
    fn a_wholesale_clone_of_table_and_tally_reads_everything() {
        // A copy of a world copies the table and the tally together. The copy begins without
        // watchers and without what was kept, so it reads everything again.
        let mut texts = Table::new();
        let mut tally = Tally::default();
        texts.set(id(0, 0), Text { text: "aaa".to_owned(), speed: fx!(1), ..Text::default() });
        write_on(&mut texts, &mut tally);
        assert_eq!(tally.kept(&texts, id(0, 0)), Some(fx!(3)));

        let mut copy = texts.clone();
        let mut copy_tally = tally.clone();
        assert_eq!(copy_tally.kept(&copy, id(0, 0)), None);
        let mut reference = copy.clone();
        write_on(&mut copy, &mut copy_tally);
        write_on_reading_everything(&mut reference);
        assert_eq!(hash_of(&copy), hash_of(&reference));
        assert_eq!(copy_tally.kept(&copy, id(0, 0)), Some(fx!(3)));
        // The original is untouched.
        assert_eq!(tally.kept(&texts, id(0, 0)), Some(fx!(3)));
    }
}
