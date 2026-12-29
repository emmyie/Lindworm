use std::mem;
use std::sync::Arc;

use lindworm_world::{Cells, Grid, PadBits, Quarters};
use serde::{Deserialize, Serialize};

use crate::{Hashes, block};

/// What everybody does in one tick, as in [`Pads::to_bits`](lindworm_world::Pads::to_bits).
pub type Inputs = Vec<PadBits>;

/// What the editor asks for. The game answers every message except [`ToGame::Watch`] and
/// [`ToGame::Window`], most of them with a [`Moment`]. It answers in the order of the
/// questions, except for [`ToGame::Trace`].
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum ToGame {
    /// Starts anew, repeats these inputs, and shows the state after `show` ticks
    /// or at the end.
    Run {
        seed: u64,
        scene: String,
        inputs: Vec<Inputs>,
        show: u32,
    },
    /// Adds one tick at the end and shows it.
    Step {
        input: Inputs,
    },
    /// Lets a bot go on from the end for at most this many ticks, and shows the
    /// new end.
    Play {
        bot: String,
        ticks: u32,
    },
    Show {
        tick: u32,
    },
    /// Forgets everything after this tick and shows it.
    Cut {
        tick: u32,
    },
    /// The object whose values come with every moment.
    Watch {
        object: Option<u64>,
    },
    /// The shape of what shows the game, as in [`Pad::with_window`](lindworm_world::Pad::with_window).
    /// From then on, moments come without the particles that are far outside of it.
    Window {
        shape: u16,
    },
    /// Asks how these fields of an object changed during the run, given as
    /// component and field. With `after`, only what came after that tick.
    ///
    /// The graphs are about the run as it is now. They can take long, so the answer
    /// can come after those to later messages. If [`ToGame::Run`] or [`ToGame::Cut`]
    /// comes before they are done, the answer is [`FromGame::TracesDropped`].
    Trace {
        object: u64,
        fields: Vec<(String, String)>,
        after: Option<u32>,
    },
    /// Asks for the values of all objects after this tick.
    Values {
        tick: u32,
    },
    /// Asks for single values after every tick from `first` to `last`.
    History {
        values: Vec<ValueName>,
        first: u32,
        last: u32,
    },
    /// Asks for [`FromGame::Hashes`] of the whole run.
    Hashes,
    /// Asks for [`FromGame::Shortened`]. The run of the game stays as it is.
    Shorten,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ValueName {
    /// Without one, the value is how many objects have the component.
    pub object: Option<Whose>,
    pub component: String,
    /// Empty without an object.
    pub field: String,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Whose {
    Object(u64),
    /// Of the first object with this name, and when that one is gone, of the next.
    Name(String),
}

/// One entry per tick with one text per value, or nothing if the object or the component
/// was not there.
pub type Rows = Vec<Vec<Option<String>>>;

/// The objects behind a [`Whose::Name`].
#[derive(Clone, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Named {
    pub name: String,
    /// Each one with the tick from which on it was followed.
    pub objects: Vec<(u32, u64)>,
    /// How many had the name at the same time, at most.
    pub most: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum FromGame {
    /// The first message.
    Ready {
        engine: String,
        components: Vec<ComponentInfo>,
        /// The tables of data, each with the fields of its rows.
        tables: Vec<ComponentInfo>,
        bots: Vec<String>,
        /// What is checked after every tick.
        checks: Vec<String>,
        /// The rules in the order in which they run, also those of the engine.
        rules: Vec<String>,
    },
    /// The run starts anew. This comes before the first tick.
    Started {
        issues: Vec<IssueInfo>,
    },
    /// One more input of [`ToGame::Run`] was repeated. If this stops, the rules
    /// hang in the next tick. It also comes for each tick that is done again for
    /// [`ToGame::History`] and [`ToGame::Hashes`], because a long run can take minutes.
    Repeating {
        tick: u32,
    },
    /// The game still works on an answer about the past. It comes about once a second.
    Working,
    /// All inputs of [`ToGame::Run`] were repeated. `log` holds all lines so far
    /// with their ticks, and `times` one for each tick that was done.
    Repeated {
        log: Vec<(u32, String)>,
        times: Vec<RuleTimes>,
    },
    /// A bot chose this input for the next tick. If nothing follows, the rules
    /// hang in that tick.
    Pressed {
        input: Inputs,
    },
    /// The rules did the tick of a bot, and wrote these lines. If nothing
    /// follows, the bot hangs.
    Played {
        log: Vec<String>,
        times: RuleTimes,
    },
    /// [`ToGame::Play`] is over. If the code of the bot failed, this says why.
    BotDone {
        problem: Option<String>,
    },
    /// Whether ticks that were already done are now done again to look at them.
    /// What they print was printed before. It comes on standard output and on
    /// standard error, and [`GameProcess`](crate::GameProcess) takes care of it.
    Past(bool),
    Moment(Box<Moment>),
    Traces(Traces),
    /// The answer to [`ToGame::Trace`] with `after`.
    MoreTraces(Traces),
    /// The ticks before those of a [`FromGame::Traces`] that goes on.
    EarlierTraces(Traces),
    Values(Vec<Watched>),
    History {
        rows: Rows,
        /// One for each name in the question.
        named: Vec<Named>,
    },
    Hashes(Hashes),
    /// The run came out differently when its ticks were done again, from shortly before
    /// this tick on. This comes before the answer that needed those ticks.
    DoesNotRepeat {
        tick: u32,
    },
    /// The answer to a [`ToGame::Trace`] whose graphs were not done when the run
    /// changed.
    TracesDropped,
    /// The inputs of the run, as short and simple as they could be made while the same
    /// check fails or the same rule panics. Nothing if neither happens in the run, or if
    /// it does not happen again when the run is repeated.
    Shortened {
        inputs: Option<Vec<Inputs>>,
    },
}

/// The state after one tick, as far as the editor shows it.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct Moment {
    pub tick: u32,
    /// The last tick of the run.
    pub end: u32,
    /// All objects, in the order of their places in the pool. While the message is on its way,
    /// only those that are new or changed. It is the same list as in the moment before while
    /// nothing changes.
    pub objects: Arc<Vec<ObjectInfo>>,
    /// The IDs of the objects that are gone, while the message is on its way.
    pub gone_objects: Vec<u64>,
    /// The object that has the whole level inside of it.
    pub level: Option<u64>,
    /// What the window shows, from the bottom to the top. There is always one, and more if several
    /// cameras are used.
    pub views: Vec<Scenery>,
    pub sounds: Soundscape,
    pub watched: Option<Watched>,
    /// What the rules wrote during this tick.
    pub log: Vec<String>,
    /// What the rules asked for during this tick.
    pub wish: Option<WishInfo>,
    pub settings: SettingsInfo,
    /// The [`lindworm_world::Chosen::lines`] of what the player chose.
    pub chosen: Vec<String>,
    /// Set if the rules cannot go on after the last tick.
    pub crash: Option<CrashInfo>,
    /// The first check that did not hold in this run, also if that was at another tick.
    pub broken: Option<BrokenCheck>,
    /// What the rules gave to [`DebugDrawing::value`](lindworm_world::DebugDrawing::value),
    /// with its names.
    pub values: Vec<(String, String)>,
    /// Of this tick, if it was played just now and not only looked at again.
    pub work: Option<Work>,
}

/// How long each of the rules in [`FromGame::Ready`] took in one tick, in nanoseconds. More
/// than about four seconds are only shown as that.
pub type RuleTimes = Vec<u32>;

/// What a tick took, with all that the game does for the editor. The times are in nanoseconds.
#[derive(Clone, PartialEq, Eq, Default, Debug, Serialize, Deserialize)]
pub struct Work {
    pub rules: RuleTimes,
    /// Making the picture.
    pub picture: u32,
    /// Writing the moment before this one for the editor, and how many bytes it had.
    pub sending: u32,
    pub bytes: u64,
    /// Keeping what is needed to go back to this tick, and how many bytes all of that has.
    pub keeping: u32,
    pub kept: u64,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct BrokenCheck {
    /// The first tick after which it did not hold.
    pub tick: u32,
    /// Its path in the code.
    pub check: String,
    /// What it said.
    pub message: String,
}

/// See [`lindworm_world::Wish`].
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum WishInfo {
    NewKey(String),
    FirstKeys,
    Quit,
}

/// What a game wants from the window and the mouse. See [`lindworm_world::Settings`].
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SettingsInfo {
    pub full_screen: bool,
    pub resolution: i32,
    pub vsync: bool,
    pub fps_cap: u32,
    pub mouse_speed: f32,
    pub pointer: PointerInfo,
    /// Whether the player writes, so that the game needs letters.
    pub is_writing: bool,
    /// How many can play.
    pub places: u32,
    /// Those who were just told to leave.
    pub sent_away: Vec<i32>,
    /// How strongly the two motors of controllers shake now, from 0 to 1: at first of all of
    /// them if somebody plays alone, and then of that of each player.
    pub rumble: Vec<[f32; 2]>,
    pub brightness: f32,
    pub whole_pixels: bool,
    pub low_latency: bool,
    pub background_fps_cap: u32,
}

/// See [`lindworm_world::Pointer`].
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug, Serialize, Deserialize)]
pub enum PointerInfo {
    #[default]
    Arrow,
    Crosshair,
    Hidden,
}

impl Default for SettingsInfo {
    fn default() -> SettingsInfo {
        SettingsInfo {
            full_screen: false,
            resolution: 0,
            vsync: true,
            fps_cap: 0,
            mouse_speed: 1.0,
            pointer: PointerInfo::Arrow,
            is_writing: false,
            places: 1,
            sent_away: Vec::new(),
            rumble: Vec::new(),
            brightness: 1.0,
            whole_pixels: false,
            low_latency: false,
            background_fps_cap: 0,
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ObjectInfo {
    pub id: u64,
    /// See `Object` in `lindworm-world` for these two.
    pub scene_id: Option<u32>,
    pub part_of: Option<u64>,
    pub name: String,
    pub parent: Option<u64>,
    /// Whether it is far from all players, and rests or runs slower.
    pub far_away: bool,
}

/// The values of one object after a tick.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Watched {
    pub object: u64,
    /// The components with their fields.
    pub parts: Vec<(String, Vec<Value>)>,
    /// Where it walks, if it is a pathfinder on its way: its place, and the corners that are
    /// still ahead of it.
    pub way: Vec<[f64; 2]>,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Value {
    pub field: String,
    pub now: String,
    /// The value one tick earlier, if it was different.
    pub before: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct CrashInfo {
    /// The tick that could not be finished.
    pub tick: u32,
    /// Empty if the editor made this itself, for a game that hung or was lost.
    pub system: String,
    pub message: String,
    /// The file and the line in the code.
    pub place: Option<(String, u32)>,
}

/// Something in a scene that the game could not use.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct IssueInfo {
    /// The table and the row, if it is about a table of data.
    pub row: Option<[String; 2]>,
    /// Empty for the main scene.
    pub scene: String,
    pub object: u32,
    pub component: String,
    pub field: String,
    pub problem: String,
}

/// How one object changed during the run. Every list starts at tick `first` and
/// has one entry per tick.
#[derive(Clone, Default, PartialEq, Debug, Serialize, Deserialize)]
pub struct Traces {
    pub object: u64,
    pub first: u32,
    /// Where it was in the world.
    pub path: Vec<Option<[f64; 2]>>,
    pub fields: Vec<FieldTrace>,
    /// The older ticks of the same question follow, in [`FromGame::EarlierTraces`].
    pub goes_on: bool,
}

impl Traces {
    /// The last tick that it is about.
    pub fn last(&self) -> u32 {
        self.first.saturating_add(self.path.len() as u32).saturating_sub(1)
    }

    /// Adds the ticks that follow. If they do not fit to these, nothing changes, and it
    /// returns false.
    #[must_use]
    pub fn append(&mut self, next: Traces) -> bool {
        let fits = self.is_followed_by(&next);
        if fits {
            self.path.extend(next.path);
            for (known, next) in self.fields.iter_mut().zip(next.fields) {
                known.values.extend(next.values);
            }
        }
        fits
    }

    /// Adds the ticks before these. If they do not fit to these, nothing changes, and it
    /// returns false.
    #[must_use]
    pub fn prepend(&mut self, earlier: Traces) -> bool {
        if !earlier.is_followed_by(self) {
            return false;
        }
        let newer = mem::replace(self, earlier);
        // Those that were added last tell whether more follows.
        self.goes_on = newer.goes_on && self.goes_on;
        self.append(newer)
    }

    /// Whether the ticks of `next` come right after these, of the same object and fields.
    fn is_followed_by(&self, next: &Traces) -> bool {
        let is_same = |(one, other): (&FieldTrace, &FieldTrace)| {
            (&one.component, &one.field, &one.axis) == (&other.component, &other.field, &other.axis)
        };
        self.object == next.object
            && self.last().saturating_add(1) == next.first
            && self.fields.len() == next.fields.len()
            && self.fields.iter().zip(&next.fields).all(is_same)
    }
}

/// How a field changed. A vector has one of these for `x` and one for `y`.
#[derive(Clone, Default, PartialEq, Debug, Serialize, Deserialize)]
pub struct FieldTrace {
    pub component: String,
    pub field: String,
    /// `x`, `y`, or nothing.
    pub axis: String,
    /// Switches are 0 or 1.
    pub values: Vec<Option<f32>>,
}

/// What there is to draw in one part of the window, from the bottom to the top.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct Scenery {
    /// Left, bottom, right and top of its part of the window, from 0 to 1.
    pub part: [f32; 4],
    /// Whether what is behind it still shows, because it has no background.
    pub is_clear: bool,
    /// Who sees it, or 0 for everybody.
    pub player: i32,
    /// All places in it are seen from here, which is close to the center. An `f32` has too few
    /// digits for places far away from the middle of the world.
    pub origin: [i32; 2],
    pub center: [f32; 2],
    /// How much of the world fits on the screen from top to bottom.
    pub height: f32,
    pub background: [u8; 4],
    /// How strongly what glows shines on what is around it.
    pub bloom: f32,
    /// Whether the edges of shapes and pictures are not blended.
    pub hard_edges: bool,
    pub items: Vec<Drawn>,
    /// Lines and circles for the person who makes the game, on top of everything.
    pub marks: Vec<Mark>,
}

impl Scenery {
    /// Where one of its places is in the world.
    pub fn in_world(&self, at: [f32; 2]) -> [f64; 2] {
        [0, 1].map(|axis| f64::from(self.origin[axis]) + f64::from(at[axis]))
    }

    /// The reverse of [`Scenery::in_world`].
    pub fn seen_from_origin(&self, at: [f64; 2]) -> [f32; 2] {
        [0, 1].map(|axis| (at[axis] - f64::from(self.origin[axis])) as f32)
    }
}

/// See [`lindworm_world::DebugDrawing`].
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Mark {
    pub color: [u8; 4],
    pub form: MarkForm,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum MarkForm {
    Line { from: [f32; 2], to: [f32; 2] },
    Rect { center: [f32; 2], half: [f32; 2] },
    Circle { center: [f32; 2], radius: f32 },
    Text { center: [f32; 2], text: String },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Drawn {
    pub object: u64,
    pub center: [f32; 2],
    /// In radians, counterclockwise.
    pub angle: f32,
    pub half: [f32; 2],
    pub color: [u8; 4],
    /// How much of it is added to what is behind it, from 0 to 1.
    pub glow: f32,
    pub look: DrawnLook,
    /// Left, bottom, right and top of the area outside of which nothing of it shows.
    pub area: Option<[f32; 4]>,
    /// After how many units it is there again, to the sides and up or down. With 0 it is only
    /// there once.
    pub repeat: [f32; 2],
    /// Draw it also where it is smaller than a pixel.
    pub stays: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum DrawnLook {
    Shape {
        /// The shorter sides are half circles.
        round: bool,
        /// Where a form with straight sides has its corners, in halves of the width and
        /// height. There are none for a box and for something round. Shapes of the same
        /// form share them.
        corners: Arc<[[f32; 2]]>,
        corner: f32,
        border: f32,
        border_color: [u8; 4],
    },
    Sprite(FrameInfo),
    /// The center is where [`MapInfo::start`] is, and `half` is half of a cell.
    Tiles(MapInfo),
    /// See [`lindworm_world::Look::TileRow`]. The rest is like that of the map.
    TileRow(i64),
    /// `half` is half of how wide a line can be, or 0, and half the height of a capital
    /// letter.
    Text(Words),
    /// The center, the angle and `half` of the item mean nothing.
    Particles(Swarm),
    /// The angle and `half` of the item mean nothing.
    Ribbon {
        bends: Vec<BendInfo>,
        end_color: [u8; 4],
        /// And not a line, which the same object can have as well.
        is_trail: bool,
    },
}

/// See [`lindworm_world::Painted`].
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct MapInfo {
    /// Its number means nothing.
    pub frame: FrameInfo,
    /// Copying them costs next to nothing, however large the map is.
    #[serde(with = "cells")]
    pub cells: Cells,
    /// Only between a game and the editor: if this is there, `cells` has only what changed
    /// since the last picture, and these chunks, by their lower left cells, are gone.
    pub gone: Option<Vec<[i32; 2]>>,
    /// The tiles that stay visible far out, and the colors of some there. See
    /// [`lindworm_world::Sheet::important`].
    pub important: Vec<i32>,
    pub map_colors: Vec<(i32, [u8; 4])>,
    pub swaps: Vec<SwapInfo>,
    #[serde(with = "grid")]
    pub grid: Grid,
    /// The left edge, the lower edge, the width and the height, in pixels.
    pub ground: Option<[i32; 4]>,
    pub by_row: bool,
    /// See [`lindworm_world::Painted::start_near`].
    pub start: Quarters,
}

/// The [`Cells`] of a map go over the pipe as a list of [`TileChunk`](super::TileChunk)s.
mod cells {
    use lindworm_world::{Cell, Cells};
    use serde::de::Error as _;
    use serde::ser::SerializeSeq;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use super::TileChunk;
    use crate::block;

    /// A [`TileChunk`] that owns nothing.
    #[derive(Serialize)]
    struct Borrowed<'a> {
        corner: [i32; 2],
        #[serde(serialize_with = "block::serialize")]
        tiles: &'a [u32],
    }

    pub fn serialize<S: Serializer>(cells: &Cells, serializer: S) -> Result<S::Ok, S::Error> {
        // The pipe needs to know how many there are before the first one.
        let mut list = serializer.serialize_seq(Some(cells.count_chunks() as usize))?;
        for (Cell { x, y }, tiles) in cells.chunks() {
            list.serialize_element(&Borrowed { corner: [x, y], tiles })?;
        }
        list.end()
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Cells, D::Error> {
        let chunks = Vec::<TileChunk>::deserialize(deserializer)?.into_iter();
        let chunks = chunks.map(|TileChunk { corner: [x, y], tiles }| (Cell::new(x, y), tiles));
        Cells::from_chunks(chunks).ok_or_else(|| D::Error::custom("there is no such map"))
    }
}

/// A [`Grid`] goes over the pipe as its place among all of them.
mod grid {
    use lindworm_world::Grid;
    use serde::de::Error as _;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(grid: &Grid, serializer: S) -> Result<S::Ok, S::Error> {
        let place = Grid::ALL.iter().position(|other| other == grid);
        serializer.serialize_u8(place.expect("every grid is in ALL") as u8)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Grid, D::Error> {
        let grid = Grid::ALL.get(usize::from(u8::deserialize(deserializer)?));
        grid.copied().ok_or_else(|| D::Error::custom("there is no such grid"))
    }
}

/// Tiles from `first` to `last` show the frame that is `by` higher. See
/// [`lindworm_world::Swap`].
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct SwapInfo {
    pub first: i32,
    pub last: i32,
    pub by: i32,
}

/// A point that a ribbon goes through. See [`lindworm_world::Bend`].
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct BendInfo {
    /// The same in every tick, and higher for those that came later.
    pub number: u32,
    pub at: [f32; 2],
    pub half: f32,
    pub part: f32,
    pub starts: bool,
}

/// See [`lindworm_world::Swarm`].
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Swarm {
    pub frame: Option<FrameInfo>,
    pub round: bool,
    /// The same for all particles of the effect, and shared with the shapes that have them.
    pub corners: Arc<[[f32; 2]]>,
    pub soft: f32,
    /// The oldest one first.
    pub dots: Vec<Dot>,
}

/// One particle.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Dot {
    /// The same in every tick. A higher one is younger.
    pub number: u32,
    pub center: [f32; 2],
    pub angle: f32,
    pub half: [f32; 2],
    pub color: [u8; 4],
    /// How much of its life is over.
    pub part: f32,
}

/// What a text says, and how it looks. See [`lindworm_world::Writing`].
#[derive(Clone, PartialEq, Default, Debug, Serialize, Deserialize)]
pub struct Words {
    /// With the marks of [`lindworm_world::pieces`].
    pub text: Arc<str>,
    pub font: Arc<str>,
    /// The place of the item is at the left end (-1), in the middle (0) or at the right
    /// end (1) of the text, and at its bottom (-1), in the middle (0) or at its top (1).
    pub anchor: [f32; 2],
    pub outline: f32,
    pub outline_color: [u8; 4],
    pub shadow: [f32; 2],
    pub shadow_color: [u8; 4],
    /// How many letters have appeared. Nothing if all are there.
    pub shown: Option<u32>,
    /// The pictures between the letters, in their order.
    pub pictures: Vec<FrameInfo>,
    /// Lines that are wider than the text get smaller instead of going on in the next one.
    pub shrinks: bool,
    /// The keys for the actions in the text. Only the program that shows the game knows
    /// them.
    pub keys: Vec<KeyInfo>,
    /// The middle of all lines, and half their width and height, once a program that has
    /// the fonts has measured them.
    pub area: Option<[[f32; 2]; 2]>,
}

/// The key that the player presses for an action.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct KeyInfo {
    pub action: String,
    /// As in the file with the actions, such as `PadA`.
    pub name: String,
    /// The name for people, such as `A`.
    pub label: String,
}

/// A square part of a map.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct TileChunk {
    /// Its lower left cell.
    pub corner: [i32; 2],
    /// [`lindworm_world::Tile::to_bits`] for each cell, row by row from the bottom. A
    /// row has [`lindworm_world::Cells::CHUNK_SIDE`] of them.
    #[serde(with = "block")]
    pub tiles: Vec<u32>,
}

/// One frame of a picture. See [`lindworm_world::Frame`].
#[derive(Clone, PartialEq, Default, Debug, Serialize, Deserialize)]
pub struct FrameInfo {
    pub picture: Arc<str>,
    pub columns: i32,
    pub rows: i32,
    pub number: i32,
    pub flip: bool,
    pub smooth: bool,
    pub sharp_when_small: bool,
    /// How many pixels at each side are not stretched, and how wide they are in the world.
    pub edge: i32,
    pub edge_size: f32,
}

/// What there is to hear after a tick. See [`lindworm_world::Soundscape`].
#[derive(Clone, PartialEq, Default, Debug, Serialize, Deserialize)]
pub struct Soundscape {
    /// What started during this tick, and is heard once.
    pub played: Vec<Heard>,
    /// What goes on until it is no longer in this list.
    pub going: Vec<Going>,
    /// What happens to the sounds of each group that something happens to. The group `all`
    /// is every sound.
    pub effects: Vec<(String, Effects)>,
}

/// See [`lindworm_world::Effects`].
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Effects {
    pub dull: f32,
    pub hall: f32,
    pub hall_size: f32,
    pub echo: f32,
    pub echo_after: f32,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Going {
    /// Which object it comes from. The music comes from none.
    pub object: Option<u64>,
    /// How many ticks ago it started.
    pub age: u32,
    pub heard: Heard,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Heard {
    pub file: String,
    /// Which sounds it belongs to.
    pub group: String,
    pub volume: f32,
    /// From -1, which is left, to 1.
    pub pan: f32,
    /// 2 is an octave higher, and twice as fast.
    pub pitch: f32,
}

/// A component that objects can have.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ComponentInfo {
    pub name: String,
    pub doc: String,
    pub fields: Vec<FieldInfo>,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct FieldInfo {
    pub name: String,
    pub doc: String,
    pub kind: FieldKind,
    pub range: Option<[f32; 2]>,
    pub default: String,
}

/// See [`lindworm_world::Kind`].
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum FieldKind {
    Number,
    Whole,
    Switch,
    Vector,
    Angle,
    Color,
    Text,
    /// A text for the rules, which nobody sees.
    Name,
    Picture,
    Sound,
    Font,
    Frames,
    Scene,
    Tiles,
    /// The outline of a free form, such as `0 0, 4 0, 4 2`.
    Points,
    /// Points that something goes through, in the same form.
    Path,
    /// Names with commas between them, such as `enemy, flying`.
    Layers,
    Object,
    Choice(Vec<String>),
    /// The name of a row in this table.
    Row(String),
    /// Several of these with commas between them.
    List(Box<FieldKind>),
    Hidden,
}

#[cfg(test)]
mod tests {
    use lindworm_world::{Cell, Grid, Sheet, Tile};

    use super::*;

    /// The cells of a map as a part of a message.
    #[derive(PartialEq, Debug, Serialize, Deserialize)]
    struct Sent(#[serde(with = "super::cells")] Cells);

    /// A grid as a part of a message.
    #[derive(PartialEq, Debug, Serialize, Deserialize)]
    struct SentGrid(#[serde(with = "super::grid")] Grid);

    #[test]
    fn every_grid_is_sent_and_read_back() {
        // All of them by name, and the same list as Grid::ALL.
        let all = [
            Grid::Square,
            Grid::HexagonRows,
            Grid::HexagonColumns,
            Grid::Isometric,
            Grid::IsometricRows,
        ];
        assert_eq!(all, Grid::ALL);
        for grid in all {
            let bytes = postcard::to_stdvec(&SentGrid(grid)).unwrap();
            assert_eq!(postcard::from_bytes::<SentGrid>(&bytes).unwrap(), SentGrid(grid));
        }
    }

    #[test]
    fn a_map_is_sent_as_a_list_of_its_chunks() {
        // Any numbers that look mixed, and are the same in every run.
        let mut state = 1u64;
        let mut number = |most: u64| {
            state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            ((state >> 33) % most) as i32
        };
        let mut cells = Cells::default();
        for round in 0..200 {
            // Few cells around 0 also take chunks away again, many leave some far off.
            let spread = if round % 2 == 0 { 40 } else { 4_000 };
            for _ in 0..number(30) {
                let cell = Cell::new(
                    number(spread) - spread as i32 / 2,
                    number(spread) - spread as i32 / 2,
                );
                // Left of the middle only tiles that go over the pipe as one byte.
                let tile = (number(3) > 0).then(|| match cell.x < 0 {
                    true => Tile::new(number(255)),
                    false => {
                        Tile { number: number(4_096), flip: number(2) > 0, turns: number(4) as u8 }
                    }
                });
                cells.set(cell, tile);
            }
            let list: Vec<TileChunk> = cells
                .chunks()
                .map(|(at, tiles)| TileChunk { corner: [at.x, at.y], tiles: tiles.to_vec() })
                .collect();
            let bytes = postcard::to_stdvec(&Sent(cells.clone())).unwrap();
            assert_eq!(bytes, postcard::to_stdvec(&list).unwrap());
            assert_eq!(postcard::from_bytes::<Sent>(&bytes).unwrap(), Sent(cells.clone()));
        }
        // Several maps in one message, one of them empty.
        let layers = [Cells::default(), cells.clone(), cells].map(Sent);
        let bytes = postcard::to_stdvec(&layers).unwrap();
        assert_eq!(postcard::from_bytes::<[Sent; 3]>(&bytes).unwrap(), layers);
        // Chunks that no map has: a part of one, and one with nothing in it.
        for (corner, bits) in [([3, 0], 1), ([0, 0], 0)] {
            let bytes = postcard::to_stdvec(&[TileChunk { corner, tiles: vec![bits; 256] }][..]);
            assert!(postcard::from_bytes::<Sent>(&bytes.unwrap()).is_err());
        }
    }

    #[test]
    fn a_damaged_chunk_is_refused() {
        /// A [`TileChunk`] whose tiles are any bytes.
        #[derive(Serialize)]
        struct Raw<'a> {
            corner: [i32; 2],
            tiles: &'a [u8],
        }
        let written = |tiles: &[u8]| postcard::to_stdvec(&Raw { corner: [0; 2], tiles }).unwrap();
        // One byte for each tile, whatever it is.
        let every: Vec<u8> = (0..=255).collect();
        let chunk: TileChunk = postcard::from_bytes(&written(&every)).unwrap();
        assert!(chunk.tiles.iter().copied().eq(0..256));
        for bits in chunk.tiles {
            assert_eq!(Tile::from_bits(bits).map_or(0, Tile::to_bits), bits);
        }
        let is_read = |bytes: &[u8]| postcard::from_bytes::<TileChunk>(bytes).is_ok();
        let whole = written(&[0; 512]);
        assert!(is_read(&whole) && is_read(&written(&[0; 256])) && is_read(&written(&[0; 1_024])));
        for length in [0, 1, 255, 257, 511, 513, 768, 1_023, 1_025, 2_048] {
            assert!(!is_read(&written(&vec![0; length])), "{length} bytes");
        }
        // Mirrored or turned without a tile, more turns than there are, and numbers after
        // the last one.
        let after = (Sheet::MOST * Sheet::MOST) as u32 + 1;
        for bits in [1_u32 << 28, 1 << 29, 1 | 6 << 29, after] {
            let mut tiles = [0; 1_024];
            tiles[..4].copy_from_slice(&bits.to_le_bytes());
            assert!(!is_read(&written(&tiles)), "{bits:#x}");
        }
        assert!((0..whole.len()).all(|end| !is_read(&whole[..end])), "cut off");
        // It says that far more follows than does.
        assert!(!is_read(&[0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 0x0F, 1, 2]));
    }

    #[test]
    fn graphs_grow_at_both_ends() {
        let traces = |first: u32, ticks: u32| {
            let values: Vec<Option<f32>> =
                (first..first + ticks).map(|tick| Some(tick as f32)).collect();
            let field = FieldTrace { values: values.clone(), ..FieldTrace::default() };
            let path = values.iter().map(|tick| Some([f64::from((*tick)?), 0.0])).collect();
            Traces { object: 1, first, path, fields: vec![field], goes_on: false }
        };
        let mut known = traces(30_000, 20_001);
        assert!(known.append(traces(50_001, 3)));
        assert!(known.prepend(traces(0, 30_000)));
        assert_eq!(known, traces(0, 50_004));

        for wrong in [traces(50_005, 1), traces(50_003, 1)] {
            assert!(!known.append(wrong), "a tick is missing or there twice");
        }
        let mut other = traces(50_004, 1);
        other.fields[0].axis = "x".to_owned();
        assert!(!known.append(other), "the field has another kind of value now");
        let mut known_late = traces(10, 5);
        assert!(!known_late.prepend(traces(0, 9)), "a tick is missing");
        assert_eq!((known, known_late), (traces(0, 50_004), traces(10, 5)), "nothing changed");
    }
}
