//! What the player can choose: buttons, sliders, pickers and entries.

use alloc::string::String;

use lindworm_sim::{EntityId, Fx};

use super::Liveliness;
use crate::{Choice, Color, Component, SceneFile, SoundFile};

/// What a button does by itself. Rules can do everything else.
#[derive(Choice, Default, Debug)]
pub enum Does {
    /// Only rules notice it.
    #[default]
    Nothing,
    /// Adds a scene, such as a menu, over this one.
    Open,
    /// Closes the overlay that it is in.
    Close,
    /// Changes the level.
    OpenLevel,
    /// Starts the game again from the main scene.
    Restart,
    Quit,
    /// Asks the player for another key.
    ChangeKey,
    /// Gives all actions their first keys again.
    FirstKeys,
    /// Shows a page.
    ShowPage,
    /// Writes its label into an entry. This is for a keyboard on the screen.
    Type,
    /// Takes the last letter out of an entry again.
    Delete,
}

/// Can be chosen and pressed with the mouse, keys and a controller. Its shape or sprite is
/// where the mouse can press it.
#[derive(Component, Debug)]
pub struct PushButton {
    /// What its text says. Without this, the text stays as it is.
    pub label: String,
    /// The text for the label.
    pub label_text: Option<EntityId>,
    /// What it does by itself, at the end of the tick in which it is pressed.
    pub does: Does,
    /// The scene to open.
    pub scene: SceneFile,
    /// The transition that covers the screen while the level changes, such as a ready-made
    /// fade.
    #[later]
    pub through: SceneFile,
    /// The object to show, if it is one of several pages. While it is shown, the button
    /// looks chosen.
    pub page: Option<EntityId>,
    /// The action that gets another key.
    #[name]
    pub action: String,
    /// The text that shows which key it is now.
    pub value_text: Option<EntityId>,
    /// Instead of that of the overlay.
    pub sound: SoundFile,
    /// What the hint text of the overlay says while it is chosen.
    pub hint: String,
    /// The color of its shape while it is chosen.
    #[default(0x34507A)]
    pub chosen_color: Color,
    /// How much larger it gets while it is chosen. With 0 it stays as it is.
    #[default(0.06)]
    #[range(0..=0.5)]
    pub grows: Fx,
    /// It can neither be chosen nor pressed.
    pub off: bool,
    /// Whether it is pressed in this tick.
    #[hidden]
    pub is_pressed: bool,
    #[hidden]
    pub look: Liveliness,
}

/// What a slider or a picker changes by itself.
#[derive(Choice, Default, Debug)]
pub enum Sets {
    /// Only rules use its value.
    #[default]
    Nothing,
    /// How loud a group of sounds is. The name is that of the group: all, music, effects
    /// or one of your own.
    Volume,
    FullScreen,
    /// How many rows of pixels the picture has, or 0.
    Resolution,
    Vsync,
    FpsCap,
    SmoothEdges,
    MouseSpeed,
    /// How large overlays are, if they follow it. 1 is as they were made.
    InterfaceSize,
    /// One of the settings that only this game has. The name is that of the setting.
    Own,
    // The hash of a slider has the number of its choice. So new ones come last, although they
    // would fit better above.
    /// How strongly controllers shake, from 0 to 1.
    Rumble,
    /// How bright everything is. 1 is as it was made.
    Brightness,
    /// How much light shines around what glows. 1 is as much as the camera says.
    Bloom,
    /// How far the picture shakes. 1 is as far as the rules say.
    Shake,
    /// How many of all particles are drawn, from 0 to 1.
    Particles,
    /// With a resolution, sharp pixels that are all alike.
    WholePixels,
    /// Prepares fewer pictures ahead, so that the screen shows a little sooner what the player
    /// does.
    LowLatency,
    /// The FPS cap while another window is in front.
    BackgroundFpsCap,
    /// The language of all texts. A picker offers every language that the game has, without
    /// choices of its own.
    Language,
}

/// A number that the player can change with the mouse, with left and right.
#[derive(Component, Debug)]
pub struct Slider {
    /// What its text says. Without this, the text stays as it is.
    pub label: String,
    /// The text for the label.
    pub label_text: Option<EntityId>,
    pub value: Fx,
    pub least: Fx,
    #[default(1)]
    pub most: Fx,
    /// How far it goes with one press. With 0, it is a tenth of the way.
    #[default(0.1)]
    pub step: Fx,
    pub sets: Sets,
    /// Which volume or setting of the game it is.
    #[name]
    pub name: String,
    /// The object with the bar. The mouse drags along it.
    pub bar: Option<EntityId>,
    /// The object inside of the bar that fills it.
    pub fill: Option<EntityId>,
    /// The text that shows the value.
    pub value_text: Option<EntityId>,
    /// Shows 0.5 as 50 %.
    pub percent: bool,
    /// What the hint text of the overlay says while it is chosen.
    pub hint: String,
    #[default(0x34507A)]
    pub chosen_color: Color,
    #[default(0.02)]
    #[range(0..=0.5)]
    pub grows: Fx,
    pub off: bool,
    /// Whether the player changed it in this tick.
    #[hidden]
    pub is_changed: bool,
    #[hidden]
    pub look: Liveliness,
}

/// One of several choices, such as On and Off.
#[derive(Component, Debug)]
pub struct Picker {
    /// What its text says. Without this, the text stays as it is.
    pub label: String,
    /// The text for the label.
    pub label_text: Option<EntityId>,
    /// With commas between them.
    #[default("Off, On")]
    pub choices: String,
    /// Which one it is, counted from 0.
    pub picked: i32,
    pub sets: Sets,
    /// Which volume or setting of the game it is.
    #[name]
    pub name: String,
    /// The number that each choice stands for in a setting, with commas between them.
    /// Without any, they are 0, 1, 2 and so on.
    #[name]
    pub numbers: String,
    /// The text that shows the choice.
    pub value_text: Option<EntityId>,
    /// What the hint text of the overlay says while it is chosen.
    pub hint: String,
    #[default(0x34507A)]
    pub chosen_color: Color,
    #[default(0.02)]
    #[range(0..=0.5)]
    pub grows: Fx,
    pub off: bool,
    /// Whether the player changed it in this tick.
    #[hidden]
    pub is_changed: bool,
    #[hidden]
    pub look: Liveliness,
}

impl Picker {
    /// The words of every choice.
    pub fn words(&self) -> impl Iterator<Item = &str> {
        self.choices.split(',').map(str::trim)
    }

    fn count(&self) -> i32 {
        self.words().count() as i32
    }

    /// The word that is picked.
    pub fn word(&self) -> &str {
        let found = (0..).zip(self.words()).find(|(at, _)| *at == self.picked);
        found.map_or("", |(_, word)| word)
    }

    /// Goes on by so many choices. The first one comes after the last.
    pub(super) fn go(&mut self, steps: i32) {
        self.picked = self.picked.saturating_add(steps).rem_euclid(self.count().max(1));
    }

    fn number_of(&self, place: i32) -> Fx {
        let number = (0..).zip(self.numbers.split(',')).find(|(at, _)| *at == place);
        let number = number.and_then(|(_, number)| Fx::parse(number.trim()));
        number.unwrap_or(Fx::int(place.clamp(0, i32::from(i16::MAX))))
    }

    /// The number of what is picked.
    pub fn number(&self) -> Fx {
        self.number_of(self.picked)
    }

    /// Picks what stands for this number, or the first one if nothing does.
    pub(super) fn pick(&mut self, number: Fx) {
        let found = (0..self.count()).find(|place| self.number_of(*place) == number);
        self.picked = found.unwrap_or(0);
    }
}

impl Slider {
    fn one_step(&self) -> Fx {
        if self.step > Fx::ZERO {
            return self.step;
        }
        let tenth = self.most.saturating_sub(self.least).saturating_div(Fx::int(10));
        let near = to_thousandths(tenth);
        // Dividing rounds down, so 0.1 could be a little too small.
        if near.saturating_sub(tenth).abs() <= Fx::from_raw(1) { near } else { tenth }
    }

    /// How full it is, from 0 to 1.
    pub fn part(&self) -> Fx {
        let [value, least, way] = self.raw_way(self.value);
        if way <= 0 {
            return Fx::ZERO;
        }
        // At most 1.
        Fx::from_raw(share((value - least).clamp(0, way), Fx::ONE.raw(), way))
    }

    /// A value, the lowest one and the way from there to the highest one, which can be too
    /// long for `Fx`.
    fn raw_way(&self, value: Fx) -> [i64; 3] {
        let [value, least, most] = [value, self.least, self.most].map(Fx::raw);
        [value, least, most - least]
    }

    pub(super) fn go(&mut self, steps: i32) {
        let way = self.one_step().saturating_mul(Fx::int(steps));
        self.set(self.value.saturating_add(way));
    }

    pub(super) fn go_to_part(&mut self, part: Fx) {
        let [_, least, way] = self.raw_way(self.value);
        let wanted = least.saturating_add(share(way.max(0), part.raw(), Fx::ONE.raw()));
        self.set(Fx::saturating_from_raw(wanted));
    }

    /// The closest step to a value, or the highest value if that is closer.
    fn set(&mut self, wanted: Fx) {
        let step = self.one_step();
        if step <= Fx::ZERO || self.most <= self.least {
            return;
        }
        let wanted = wanted.clamp(self.least, self.most);
        // A long slider has more steps than `Fx` can count.
        let ([near, least, _], one_step) = (self.raw_way(wanted), step.raw());
        let steps = (near - least + one_step / 2) / one_step;
        let value = Fx::saturating_from_raw(least + steps * one_step);
        // 0.1 cannot be written exactly, and after eleven steps that would make 1.10006.
        let is_short = [step, self.least].iter().all(|it| to_thousandths(*it) == *it);
        let value = if is_short { to_thousandths(value) } else { value };
        let far = |value: Fx| value.saturating_sub(wanted).abs();
        let is_end_closer = far(self.most) < far(value);
        self.value = if is_end_closer { self.most } else { value.clamp(self.least, self.most) };
    }
}

/// The closest number with three decimals, rounded as [`Fx::parse`] does it.
fn to_thousandths(value: Fx) -> Fx {
    let one = Fx::ONE.raw();
    let raw = value.raw();
    let thousandths = (raw.abs() * 1000 + one / 2) / one;
    let near = (thousandths * one + 999) / 1000 * raw.signum();
    Fx::saturating_from_raw(near)
}

/// `value * part / whole`, also if the product does not fit into 64 bits.
fn share(value: i64, part: i64, whole: i64) -> i64 {
    let share = i128::from(value) * i128::from(part) / i128::from(whole);
    share.clamp(i64::MIN.into(), i64::MAX.into()) as i64
}

/// A line that the player can write, such as a name. Enter or a click begins and ends it,
/// and Escape gives it up. Meanwhile, rules notice no keys.
#[derive(Component, Debug)]
pub struct Entry {
    #[name]
    pub text: String,
    /// What it shows as long as nothing is written.
    pub empty: String,
    /// The most letters it can have.
    #[default(12)]
    #[range(1..=60)]
    pub most: i32,
    /// The text that shows what is written.
    pub value_text: Option<EntityId>,
    /// An overlay with buttons that write letters. It opens for a player who uses a
    /// controller.
    pub keyboard: SceneFile,
    /// What the hint text of the overlay says while it is chosen.
    pub hint: String,
    #[default(0x34507A)]
    pub chosen_color: Color,
    #[default(0.02)]
    #[range(0..=0.5)]
    pub grows: Fx,
    pub off: bool,
    #[hidden]
    pub is_writing: bool,
    /// Whether the player ended it in this tick.
    #[hidden]
    pub is_done: bool,
    /// Whether it waits for its keyboard on the screen to close.
    #[hidden]
    pub has_keyboard: bool,
    /// What it said before, for a player who gives it up.
    #[hidden]
    pub before: String,
    #[hidden]
    pub look: Liveliness,
}

impl Entry {
    /// What a player types to take a letter out again.
    pub const DELETE: char = '\u{8}';

    /// Writes a letter at the end, or takes the last one out for [`Entry::DELETE`].
    pub(super) fn write(&mut self, letter: char) {
        let last = self.most.checked_sub(1).and_then(|last| last.try_into().ok());
        let has_space = last.is_some_and(|last| self.text.chars().nth(last).is_none());
        if letter == Entry::DELETE {
            self.text.pop();
        } else if can_be_written(letter) && has_space {
            self.text.push(letter);
        }
    }
}

/// Braces would begin a mark in the text that shows it.
fn can_be_written(letter: char) -> bool {
    !letter.is_control() && !matches!(letter, '{' | '}')
}

#[cfg(test)]
mod tests {
    use lindworm_sim::fx;

    use super::*;

    #[test]
    fn a_slider_stops_at_numbers_without_a_rest() {
        let tenths = Slider { most: fx!(2), step: fx!(0.1), ..Slider::default() };
        let free = Slider { most: fx!(1), step: Fx::ZERO, ..Slider::default() };
        let below = Slider { least: fx!(-1), most: fx!(1), value: fx!(-1), ..tenths.clone() };
        for (mut slider, steps, value) in [
            (tenths.clone(), 11, fx!(1.1)),
            (tenths, 9, fx!(0.9)),
            (free, 7, fx!(0.7)),
            (below, 3, fx!(-0.7)),
        ] {
            for _ in 0..steps {
                slider.go(1);
            }
            assert_eq!(slider.value, value);
        }
        let mut thirds = Slider { step: Fx::ratio(1, 3), ..Slider::default() };
        thirds.go(2);
        assert_eq!(thirds.value, Fx::ratio(1, 3) * fx!(2), "other steps stay as they are");
    }

    #[test]
    fn a_slider_reaches_both_of_its_ends() {
        let uneven = Slider { step: fx!(0.3), ..Slider::default() };
        let long = Slider { most: fx!(30000), step: fx!(0.1), ..Slider::default() };
        let wide = Slider { least: fx!(-20000), most: fx!(20000), ..long.clone() };
        for mut slider in [uneven, long, wide] {
            slider.go_to_part(Fx::ONE);
            assert_eq!(slider.value, slider.most);
            slider.go_to_part(Fx::ZERO);
            assert_eq!(slider.value, slider.least);
        }
    }
}
