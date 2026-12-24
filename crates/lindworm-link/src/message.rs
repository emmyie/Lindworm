use serde::{Deserialize, Serialize};

/// What the editor asks for. The game answers every message except
/// [`ToGame::Watch`], most of them with a [`Moment`].
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum ToGame {
    /// Starts anew, repeats these inputs, and shows the state after `show` ticks
    /// or at the end.
    Run {
        seed: u64,
        scene: String,
        inputs: Vec<u128>,
        show: u32,
    },
    /// Adds one tick at the end and shows it.
    Step {
        input: u128,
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
    /// Asks how these fields of an object changed during the run, given as
    /// component and field.
    Trace {
        object: u64,
        fields: Vec<(String, String)>,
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
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ValueName {
    pub object: u64,
    pub component: String,
    pub field: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum FromGame {
    /// The first message.
    Ready {
        engine: String,
        components: Vec<ComponentInfo>,
        bots: Vec<String>,
    },
    /// The run starts anew. This comes before the first tick.
    Started {
        issues: Vec<IssueInfo>,
    },
    /// One more input of [`ToGame::Run`] was repeated. If this stops, the rules
    /// hang in the next tick.
    Repeating {
        tick: u32,
    },
    /// All inputs of [`ToGame::Run`] were repeated. `log` holds all lines so far
    /// with their ticks.
    Repeated {
        log: Vec<(u32, String)>,
    },
    /// A bot chose this input for the next tick. If nothing follows, the rules
    /// hang in that tick.
    Pressed {
        input: u128,
    },
    /// The rules did the tick of a bot, and wrote these lines. If nothing
    /// follows, the bot hangs.
    Played {
        log: Vec<String>,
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
    Values(Vec<Watched>),
    /// One entry per tick with one text per value, or nothing if the object or
    /// the component was not there.
    History(Vec<Vec<Option<String>>>),
}

/// The state after one tick, as far as the editor shows it.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct Moment {
    pub tick: u32,
    /// The last tick of the run.
    pub end: u32,
    pub objects: Vec<ObjectInfo>,
    /// The object that has the whole level inside of it.
    pub level: Option<u64>,
    pub scenery: Scenery,
    pub watched: Option<Watched>,
    /// What the rules wrote during this tick.
    pub log: Vec<String>,
    /// What the rules asked for during this tick.
    pub wish: Option<WishInfo>,
    /// Set if the rules cannot go on after the last tick.
    pub crash: Option<CrashInfo>,
}

/// See [`lindworm_world::Wish`].
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum WishInfo {
    NewKey(String),
    FirstKeys,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ObjectInfo {
    pub id: u64,
    /// See `Object` in `lindworm-world` for these two.
    pub scene_id: Option<u32>,
    pub part_of: Option<u64>,
    pub name: String,
    pub parent: Option<u64>,
}

/// The values of one object after a tick.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Watched {
    pub object: u64,
    /// The components with their fields.
    pub parts: Vec<(String, Vec<Value>)>,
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
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct IssueInfo {
    /// Empty for the main scene.
    pub scene: String,
    pub object: u32,
    pub component: String,
    pub field: String,
    pub problem: String,
}

/// How one object changed during the run. Every list starts at tick `first` and
/// has one entry per tick.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct Traces {
    pub object: u64,
    pub first: u32,
    /// Where it was in the world.
    pub path: Vec<Option<[f32; 2]>>,
    pub fields: Vec<FieldTrace>,
}

/// How a field changed. A vector has one of these for `x` and one for `y`.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct FieldTrace {
    pub component: String,
    pub field: String,
    /// `x`, `y`, or nothing.
    pub axis: String,
    /// Switches are 0 or 1.
    pub values: Vec<Option<f32>>,
}

/// What there is to draw, from the bottom to the top.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct Scenery {
    pub center: [f32; 2],
    /// How much of the world fits on the screen from top to bottom.
    pub height: f32,
    pub background: [u8; 4],
    pub items: Vec<Drawn>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Drawn {
    pub object: u64,
    pub center: [f32; 2],
    /// In radians, counterclockwise.
    pub angle: f32,
    pub half: [f32; 2],
    pub color: [u8; 4],
    pub look: DrawnLook,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum DrawnLook {
    Shape { round: bool, corner: f32, border: f32, border_color: [u8; 4] },
    Sprite(FrameInfo),
    Text(String),
}

/// One frame of a picture. See [`lindworm_world::Frame`].
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct FrameInfo {
    pub picture: String,
    pub columns: i32,
    pub rows: i32,
    pub number: i32,
    pub flip: bool,
    pub smooth: bool,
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
    Picture,
    Frames,
    Scene,
    Object,
    Choice(Vec<String>),
    Hidden,
}
