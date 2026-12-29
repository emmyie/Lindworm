use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use lindworm_sim::{EntityId, Fx, Game, StateHash, StateHasher, Table, Tick, Vec2};

use crate::camera::{Filming, move_cameras, next_position};
use crate::interface::{Interface, TABLES, click, finish_interface, pressed_button};
use crate::load::find;
use crate::particles::{Emitting, Loose, begin_all, emit, let_loose};
use crate::physics::{Index, Indexed, is_solid, near, on_line};
use crate::rebuild::Rebuild;
use crate::regions::Regions;
use crate::resting::{Far, Resting, look};
use crate::sound::{Sounding, play_objects};
use crate::sprite::{Animated, animate};
use crate::tiles::move_tiles;
use crate::timer::{Aging, end_lifetimes};
use crate::transition::advance_transitions;
use crate::tween::{TweenPart, Tweening, tween_all};
use crate::view::{Cameras, view_with_mouse};
use crate::ways::{Routing, move_walkers};
use crate::writing::{Tally, write_on};
use crate::{Acoustics, Follower, Hinge, Pathfinder, Rail, Rope, Track};
use crate::{
    AnyRows, AnyTable, Backdrop, Bar, Body, Button, Camera, Chosen, Collider, DebugDrawing,
    Drawing, Entry, GameSettings, Hit, Key, Keys, Line, Log, Mapped, Moving, Objects, Overlay, Pad,
    Pads, Pages, Particles, Picker, Picture, Pin, Place, PushButton, Saved, Scene, Settings, Shape,
    Sheet, Slider, Sound, Sounds, Soundscape, Sprite, Stack, Text, Tiles, Touch, Touches, Trail,
    Transition, Tween,
};

pub const TICKS_PER_SECOND: u32 = 60;

/// How many seconds a tick takes. Multiply speeds with it.
pub const STEP: Fx = Fx::ratio(1, TICKS_PER_SECOND as i32);

/// The part of a world that every game has.
pub struct Blocks<'a> {
    pub tick: u32,
    pub objects: &'a Objects,
    pub place: &'a Table<Place>,
    pub shape: &'a Table<Shape>,
    pub sprite: &'a Table<Sprite>,
    pub drawing: &'a Table<Drawing>,
    pub backdrop: &'a Table<Backdrop>,
    pub sheets: &'a [Sheet],
    pub tiles: &'a Table<Tiles>,
    pub collider: &'a Table<Collider>,
    pub body: &'a Table<Body>,
    pub hinge: &'a Table<Hinge>,
    pub rail: &'a Table<Rail>,
    pub rope: &'a Table<Rope>,
    pub acoustics: &'a Table<Acoustics>,
    pub touches: &'a Touches,
    #[doc(hidden)]
    pub index: &'a Index,
    /// How many letters each text has, kept from one tick to the next.
    #[doc(hidden)]
    pub tally: &'a Tally,
    pub text: &'a Table<Text>,
    pub camera: &'a Table<Camera>,
    pub particles: &'a Table<Particles>,
    pub trail: &'a Table<Trail>,
    pub line: &'a Table<Line>,
    pub far: &'a Table<Far>,
    pub pathfinder: &'a Table<Pathfinder>,
    pub follower: &'a Table<Follower>,
    pub track: &'a Table<Track>,
    pub resting: &'a Resting,
    pub regions: &'a Regions,
    /// The seed of the run.
    pub seed: u64,
    #[doc(hidden)]
    pub loose: &'a Loose,
    pub tween: &'a Table<Tween>,
    pub transition: &'a Table<Transition>,
    pub overlay: &'a Table<Overlay>,
    pub pin: &'a Table<Pin>,
    pub stack: &'a Table<Stack>,
    pub pages: &'a Table<Pages>,
    pub button: &'a Table<PushButton>,
    pub slider: &'a Table<Slider>,
    pub picker: &'a Table<Picker>,
    pub entry: &'a Table<Entry>,
    pub bar: &'a Table<Bar>,
    pub sound: &'a Table<Sound>,
    pub sounds: &'a Sounds,
    pub keys: &'a Keys,
    pub settings: &'a Settings,
    pub game: &'a GameSettings,
    /// All scenes, with what they say in other languages.
    #[doc(hidden)]
    pub scenes: &'a Scene,
    pub saved: &'a Saved,
    pub log: &'a Log,
    pub debug: &'a DebugDrawing,
    pub is_paused: bool,
}

impl Blocks<'_> {
    /// What the player chose and reached, for the next game to start with.
    pub fn chosen(&self) -> Chosen {
        Chosen {
            volumes: self.sounds.volumes(),
            settings: self.settings.clone(),
            saved: self.saved.clone(),
        }
    }
}

/// Plays a game in place of a person. It looks at the world and decides what to
/// press in the next tick, for example with [`Project::press`]. The run ends if it
/// returns nothing.
///
/// In the code of a game, it can return a [`Pad`] if one person plays, or [`Pads`] for several.
pub type Bot<W> = fn(&W) -> Option<Pads>;

/// Says what is wrong with the world, or nothing if all is well. The editor and the tests
/// ask it after every tick, but exported games do not.
pub type Check<W> = fn(&W) -> Option<String>;

/// A world made with [`project!`](crate::project).
pub trait Project: Game<Input = Pad, Start = Scene> {
    /// Every bot with its path in the code.
    const BOTS: &'static [(&'static str, Bot<Self>)];

    /// Every check with its path in the code.
    const CHECKS: &'static [(&'static str, Check<Self>)];
    /// The levels whose land the game makes, with the functions that make it.
    const GENERATORS: &'static [(&'static str, crate::Generator)];

    fn blocks(&self) -> Blocks<'_>;

    fn moving(&mut self) -> Moving<'_>;

    fn animated(&mut self) -> Animated<'_>;

    fn sounding(&mut self) -> Sounding<'_>;

    fn aging(&mut self) -> Aging<'_>;

    fn filming(&mut self) -> Filming<'_>;

    #[doc(hidden)]
    fn routing(&mut self) -> Routing<'_>;

    fn interface(&mut self) -> Interface<'_>;

    fn mapped(&mut self) -> Mapped<'_>;

    fn indexed(&mut self) -> Indexed<'_>;

    fn texts(&mut self) -> &mut Table<Text>;

    /// The texts and what is kept about how far they are written, for [`end_tick`].
    #[doc(hidden)]
    fn writing(&mut self) -> (&mut Table<Text>, &mut Tally);

    fn emitting(&mut self) -> Emitting<'_>;

    /// Moves every backdrop that moves by itself.
    fn drift(&mut self);

    fn tweening(&mut self, part: TweenPart) -> Tweening<'_>;

    fn transitions(&mut self) -> &mut Table<Transition>;

    fn resting_mut(&mut self) -> &mut Resting;

    fn regions_mut(&mut self) -> &mut Regions;

    /// The function that makes the land of a level, if the game has one for it.
    fn generator(&self, level: &str) -> Option<crate::Generator> {
        Self::GENERATORS.iter().find(|(name, _)| *name == level).map(|(_, generator)| *generator)
    }

    fn log_mut(&mut self) -> &mut Log;

    /// Every table with its name, in the order they are shown in.
    fn tables(&self) -> Vec<(&'static str, &dyn AnyTable)>;

    fn tables_mut(&mut self) -> (&mut Objects, Vec<(&'static str, &mut dyn AnyTable)>);

    /// Every table of data with its name, in the order of the list in the code.
    fn rows(&self) -> Vec<(&'static str, &dyn AnyRows)>;

    fn rows_mut(&mut self) -> Vec<(&'static str, &mut dyn AnyRows)>;

    /// Where a camera will be when this tick is over, as far as that can be told now: it
    /// follows after all rules have run. A rule that puts something next to it asks this, so
    /// that it is not a tick behind. It holds if nothing moves what the camera follows after
    /// that rule. For a camera that follows nothing, it is where it is.
    fn next_camera_position(&self, camera: EntityId) -> Vec2 {
        next_position(&self.blocks(), camera)
    }

    /// Where the mouse points to in the world. If the window is shared, it is what the player
    /// sees in whose part the mouse is.
    fn mouse(&self) -> Vec2 {
        self.mouse_of(0)
    }

    /// Where the mouse points to in what this player sees, also if it left that part of the
    /// window. There is only one mouse, and it belongs to whoever has the keyboard. For all
    /// others it stays in the middle of the window, and
    /// `world.keys.of(player).uses_controller()` tells who aims with a stick.
    fn mouse_of(&self, player: i32) -> Vec2 {
        let blocks = self.blocks();
        let (mouse, window) = (blocks.keys.of(player).mouse_in_view(), blocks.keys.window());
        let view = view_with_mouse(&Cameras::of(&blocks), player, mouse, window);
        view.under_mouse(mouse, window)
    }

    /// Every object with a [`Collider`] that is not further away from a place than `radius`,
    /// the closest first. It counts from the edge of the collider, solid or not. Maps are
    /// not included. It sees what a rule just moved, added or changed, also in the same system.
    fn near(&self, position: Vec2, radius: Fx) -> Vec<EntityId> {
        near(&self.blocks(), position, radius)
    }

    /// Everything with a [`Collider`] or solid tiles on the line between two places, the
    /// closest first. A map is there once, with its first tile. Platforms that only stop what
    /// comes from above are only there from above.
    ///
    /// ```
    /// # use lindworm_world::{Collider, Hit, Place, Project, Table, Vec2, vec2};
    /// # extern crate lindworm_world as lindworm;
    /// # lindworm::project! { components {} systems {} }
    /// # let mut world = World::empty(0);
    /// # let wall = world.objects.add("Wall");
    /// # world.place.set(wall, Place::at(vec2!(5, 0)));
    /// # world.collider.set(wall, Collider::default());
    /// # let (eyes, goal) = (Vec2::ZERO, vec2!(9, 0));
    /// let wall = world.on_line(eyes, goal).into_iter().find(|hit| hit.is_solid);
    /// # assert_eq!(wall.unwrap().at, vec2!(4.5, 0));
    /// ```
    fn on_line(&self, from: Vec2, to: Vec2) -> Vec<Hit> {
        on_line(&self.blocks(), from, to)
    }

    /// Whether the collider or the map of an object is in a layer, such as `enemy`.
    fn is_in_layer(&self, id: EntityId, layer: &str) -> bool {
        let Blocks { collider, tiles, .. } = self.blocks();
        let collider = collider.get(id).is_some_and(|collider| collider.layers.has(layer));
        collider || tiles.get(id).is_some_and(|tiles| tiles.layers.has(layer))
    }

    /// What an object stands on, if it is solid: the touch of the last physics that points up the
    /// most. There is none for something steeper than 60 degrees, nor for a coin or a goal.
    ///
    /// ```
    /// # use lindworm_world::{EntityId, Project, fx};
    /// # extern crate lindworm_world as lindworm;
    /// # lindworm::project! { components {} systems {} }
    /// # fn jump(world: &mut World, player: EntityId) {
    /// if world.keys.pressed("jump") && world.ground_under(player).is_some() {
    ///     world.body[player].velocity.y = fx!(10);
    /// }
    /// # }
    /// ```
    fn ground_under(&self, id: EntityId) -> Option<Touch> {
        const STEEPEST: Fx = Fx::ratio(1, 2);

        let Blocks { collider, touches, .. } = self.blocks();
        let floors = touches.of(id).filter(|touch| touch.away.y > STEEPEST);
        let floor =
            floors.filter(|touch| is_solid(collider, touch.other)).max_by_key(|touch| touch.away.y);
        floor.filter(|_| is_solid(collider, id)).copied()
    }

    /// The points of a [`Rope`], from the end on the object to the far one, as the last physics
    /// left them. There are none before the first.
    fn rope_points(&self, id: EntityId) -> Option<Vec<Vec2>> {
        self.blocks().touches.rope_points(id)
    }

    /// Tears a [`Rope`] at the piece that is closest to a place.
    ///
    /// ```
    /// # use lindworm_world::{EntityId, Project, vec2};
    /// # extern crate lindworm_world as lindworm;
    /// # lindworm::project! { components {} systems {} }
    /// # fn chop(world: &mut World, bridge: EntityId) {
    /// world.cut_rope(bridge, vec2!(2, 0));
    /// # }
    /// ```
    fn cut_rope(&mut self, id: EntityId, near: Vec2) {
        let moving = self.moving();
        if moving.touches.cut_rope(id, near) {
            moving.rope[id].torn = true;
        }
    }

    /// How fast something is, in units per second. This also goes for what has no body, if it
    /// is solid and a tween or a rule moved it before the last physics, such as a lift.
    fn velocity_of(&self, id: EntityId) -> Vec2 {
        let Blocks { body, objects, touches, .. } = self.blocks();
        let mut around = core::iter::once(id).chain(objects.parents(id));
        let velocity = around.find_map(|id| {
            let own = body.get(id).map(|body| body.velocity);
            own.or_else(|| touches.drive(id).map(|drive| drive.velocity()))
        });
        velocity.unwrap_or(Vec2::ZERO)
    }

    /// What a [`Bot`] presses: it holds these buttons down, and points the mouse
    /// to this place in the world, as the first camera shows it.
    fn press(&self, held: &[Button], mouse: Vec2) -> Pad {
        Pad::new(held.iter().copied(), self.in_view(mouse))
    }

    /// The same as a player would: with these keys of the keyboard, the mouse or a controller,
    /// and every [action](crate::Actions) that is on one of them. One key can do several
    /// actions, and pressing it does all of them.
    fn press_keys(&self, held: &[Key], mouse: Vec2) -> Pad {
        self.blocks().keys.press_keys(held, self.in_view(mouse))
    }

    /// The same with actions alone: what is held, and where each direction points.
    ///
    /// ```
    /// # use lindworm_world::{Actions, Project, Scene, Vec2, vec2};
    /// # extern crate lindworm_world as lindworm;
    /// # lindworm::project! { components {} systems {} }
    /// # let text = "lindworm-actions 1\nbutton shoot\ndirection move\n";
    /// # let actions = Actions::parse(text).unwrap();
    /// # let (world, _) = World::load(0, &Scene { actions, ..Scene::default() });
    /// let pad = world.act(&["shoot"], &[("move", vec2!(1, 0))], Vec2::ZERO);
    /// ```
    ///
    /// # Panics
    ///
    /// If there is no such action.
    #[track_caller]
    fn act(&self, held: &[&str], ways: &[(&str, Vec2)], mouse: Vec2) -> Pad {
        let pad = Pad::new(core::iter::empty(), self.in_view(mouse));
        self.blocks().keys.act(pad, held, ways)
    }

    /// The name of the button that the player pressed in this tick, for rules such as
    /// `if world.pressed_button() == Some("Buy")`.
    fn pressed_button(&self) -> Option<&str> {
        pressed_button(&self.blocks(), None)
    }

    /// The same in the overlays of one player.
    fn pressed_button_of(&self, player: i32) -> Option<&str> {
        pressed_button(&self.blocks(), Some(player))
    }

    /// What a [`Bot`] does to press the button with this name, or to click on something else
    /// that the player can choose. The mouse goes down on it, and up again in the next tick,
    /// so return this for as long as it is there. Nothing if there is no such button, or if
    /// it is off.
    fn click(&self, name: &str) -> Option<Pad>
    where
        Self: Sized,
    {
        click(self, name)
    }

    /// Where a place in the world is for the mouse of a [`Pad`].
    fn in_view(&self, mouse: Vec2) -> [i16; 2] {
        let blocks = self.blocks();
        Cameras::of(&blocks).views()[0].mouse_at(mouse, blocks.keys.window())
    }

    /// What the first camera sees.
    fn picture(&self) -> Picture {
        Picture::new(&self.blocks())
    }

    /// Everything that a window of this shape shows, as in [`Pad::with_window`], from the bottom
    /// to the top. There is more than one picture if several players share the window, or if a
    /// small camera lies over it. Whatever is far outside of it is left out, so that the time
    /// follows what there is to see, and not how large the world is.
    fn pictures_in(&self, window: u16) -> Vec<Picture> {
        Picture::in_window(&self.blocks(), window)
    }

    fn soundscape(&self) -> Soundscape {
        Soundscape::new(&self.blocks())
    }
}

/// All scenes of the game, and what happens to them at the end of this tick.
#[derive(Clone, Default)]
pub struct Beginning {
    scenes: Arc<Scene>,
    next: Option<Next>,
    /// Whether any scene has a part of an interface.
    has_interface: bool,
}

#[derive(Clone)]
pub enum Next {
    Restart,
    Level(String),
}

impl Beginning {
    pub fn new(scenes: Arc<Scene>) -> Beginning {
        let has_interface = scenes.uses_any(&TABLES);
        Beginning { scenes, next: None, has_interface }
    }

    pub fn scenes(&self) -> Arc<Scene> {
        self.scenes.clone()
    }

    pub fn shared(&self) -> &Arc<Scene> {
        &self.scenes
    }

    pub fn game(&self) -> &GameSettings {
        &self.scenes.game
    }

    pub fn all(&self) -> &Scene {
        &self.scenes
    }

    pub fn sheets(&self) -> &[Sheet] {
        &self.scenes.sheets
    }

    /// Whether the tables of an interface are a part of the hash. Without one, they are left
    /// out, so that a game keeps the hashes that it stored before there were any.
    pub fn has_interface(&self, tables: &[(&'static str, &dyn AnyTable)]) -> bool {
        let is_used =
            |(name, table): &(&str, &dyn AnyTable)| TABLES.contains(name) && !table.is_empty();
        self.has_interface || tables.iter().any(is_used)
    }

    pub fn restart(&mut self) {
        self.next = Some(Next::Restart);
    }

    /// # Panics
    ///
    /// If there is no such scene.
    #[track_caller]
    pub fn open_level(&mut self, name: String) {
        if let Err(problem) = find(&self.scenes, &name) {
            panic!("{problem}");
        }
        self.next = Some(Next::Level(name));
    }

    /// Whether the rules asked for another level or a restart during this tick.
    pub fn has_next(&self) -> bool {
        self.next.is_some()
    }

    /// Takes the wish for another level back.
    pub fn forget_level(&mut self) {
        self.next.take_if(|next| matches!(next, Next::Level(_)));
    }

    /// What the rules asked for last during this tick.
    pub fn take_next(&mut self) -> Option<Next> {
        self.next.take()
    }
}

/// Whether the game is paused. This only changes between two ticks, so that no system
/// sees half of it.
#[derive(Clone, Copy, Default)]
pub struct Pause {
    /// What the rules or an overlay asked for last.
    pub is_wanted: bool,
    pub is_on: bool,
    /// As long as an overlay pauses the game, what the rules want without it.
    pub without_overlay: Option<bool>,
}

impl Pause {
    /// What a rule asks for.
    pub fn want(&mut self, is_wanted: bool) {
        self.is_wanted = is_wanted;
        if let Some(without) = &mut self.without_overlay {
            *without = is_wanted;
        }
    }

    /// The game goes on, but not before the last overlay is gone that pauses it. A menu that
    /// opens a level behind a transition would otherwise let the old level run on.
    pub fn end_after_overlay(&mut self) {
        match &mut self.without_overlay {
            Some(without) => *without = false,
            None => self.is_wanted = false,
        }
    }

    pub fn is_by_overlay(&self) -> bool {
        self.without_overlay.is_some()
    }

    pub fn begin_overlay(&mut self) {
        if self.without_overlay.is_none() {
            self.without_overlay = Some(self.is_wanted);
            self.is_wanted = true;
        }
    }

    /// Also at the end of a level, so that an overlay of the next one can begin its own.
    pub fn end_overlay(&mut self) {
        if let Some(without) = self.without_overlay.take() {
            self.is_wanted = without;
        }
    }
}

impl StateHash for Pause {
    fn hash_into(&self, hasher: &mut StateHasher) {
        let Pause { is_wanted, is_on, without_overlay } = self;
        is_wanted.hash_into(hasher);
        is_on.hash_into(hasher);
        // It came with 0.1.9. The hashes that games have stored before stay the same.
        if let Some(without) = without_overlay {
            without.hash_into(hasher);
        }
    }
}

impl Rebuild for Pause {
    fn rebuilt(&self) -> Pause {
        let Pause { is_wanted, is_on, without_overlay } = *self;
        Pause { is_wanted, is_on, without_overlay }
    }
}

impl Rebuild for Beginning {
    fn rebuilt(&self) -> Beginning {
        let Beginning { scenes, next, has_interface: _ } = self;
        Beginning { next: next.clone(), ..Beginning::new(Arc::new(scenes.rebuilt())) }
    }
}

/// What the player can do and wants, before anything else is there.
pub fn prepare(
    keys: &mut Keys,
    sounds: &mut Sounds,
    (settings, saved): (&mut Settings, &mut Saved),
    scenes: &Scene,
) {
    keys.know(&scenes.actions);
    for (group, volume) in &scenes.chosen.volumes {
        sounds.set_volume(group, *volume);
    }
    settings.clone_from(&scenes.chosen.settings);
    saved.clone_from(&scenes.chosen.saved);
}

pub fn begin_tick(
    (keys, log): (&mut Keys, &mut Log),
    (sounds, debug): (&mut Sounds, &mut DebugDrawing),
    (pause, settings): (&mut Pause, &mut Settings),
    index: &mut Index,
    tick: &Tick<Pad>,
) {
    pause.is_on = pause.is_wanted;
    log.lines.clear();
    debug.begin_tick();
    sounds.begin_tick();
    index.begin_tick();
    keys.update(tick.inputs);
    settings.full_screen ^= tick.inputs.iter().any(|pad| pad.has_switched_window());
}

/// The components that came after 0.1.7 and are not for menus. They are only a part of the hash
/// while something uses them.
pub const EFFECT_TABLES: [&str; 14] = [
    "acoustics",
    "rail",
    "rope",
    "particles",
    "tween",
    "transition",
    "drawing",
    "backdrop",
    "trail",
    "line",
    "far",
    "pathfinder",
    "follower",
    "track",
];

/// The objects of the scene have the same IDs in every round, and those that
/// rules add never get an old one.
pub fn restart(new: &mut Objects, old: &Objects) {
    new.continue_after(old);
}

/// Gets ready for the questions that the system will most likely ask. Returns whether it hid
/// something from the system, which [`end_system`] has to show again.
pub fn begin_system(world: &mut impl Project) -> bool {
    world.indexed().begin_system();
    forget_new(world);
    let unseen = world.blocks().resting.unseen();
    // Going through all tables takes a while, and most games have nothing to hide.
    let has_hidden = unseen.is_some();
    if has_hidden {
        hide(world, unseen);
    }
    has_hidden
}

/// What was added in this tick does not rest yet, wherever it is.
fn forget_new(world: &mut impl Project) {
    if world.blocks().objects.new_ones().is_empty() {
        return;
    }
    let new = world.blocks().objects.new_ones().to_vec();
    world.resting_mut().forget(&new);
}

pub fn end_system(world: &mut impl Project, has_hidden: bool) {
    if has_hidden {
        hide(world, None);
    }
    remove_gone(world);
}

/// Leaves these places out of all loops over tables, or nothing any more.
pub(crate) fn hide(world: &mut impl Project, places: Option<Arc<Vec<u64>>>) {
    for (_, table) in world.tables_mut().1 {
        table.hide(places.clone());
    }
}

/// The tables of what can be seen or touched, and so can rest far away.
const RESTABLE: [&str; 11] = [
    "shape",
    "sprite",
    "text",
    "drawing",
    "particles",
    "collider",
    "body",
    "trail",
    "line",
    "pathfinder",
    "follower",
];
/// Maps, cameras and what stays on the screen never rest.
const NEVER_REST: [&str; 4] = ["tiles", "camera", "overlay", "backdrop"];

/// Finds out who rests in the tick that begins.
pub fn find_resting(world: &mut impl Project) {
    let mut restable = Vec::new();
    let mut never = Vec::new();
    for (name, table) in world.tables() {
        let into = if RESTABLE.contains(&name) {
            &mut restable
        } else if NEVER_REST.contains(&name) {
            &mut never
        } else {
            continue;
        };
        let filled = table.filled();
        into.resize(into.len().max(filled.len()), 0_u64);
        into.iter_mut().zip(filled).for_each(|(word, filled)| *word |= filled);
    }
    restable.iter_mut().zip(&never).for_each(|(word, never)| *word &= !never);
    let found = look(&world.blocks(), &restable);
    *world.resting_mut() = found;
}

/// Removed objects must not reach the next system.
pub fn remove_gone(world: &mut impl Project) {
    if !world.blocks().objects.is_any_leaving() {
        return;
    }
    // First, because this looks at the objects once more.
    let_loose(world.emitting());
    let (objects, tables) = world.tables_mut();
    if objects.clean_up() {
        drop_leftovers(objects, tables);
    }
}

/// Does what no rule has to think of: plays the sounds of new objects, removes those
/// whose time is over, goes on with all animations and texts, and moves the camera. In the end it
/// catches values that were set for objects that were already gone.
/// Everything in the world that moves without a rule or a body moves first, so that the rules
/// and the physics see where it is in this tick.
pub fn move_world(world: &mut impl Project) {
    if !world.blocks().is_paused {
        let delay = u32::try_from(world.blocks().game.load_ticks).unwrap_or(0);
        crate::regions::update(world, delay);
        find_resting(world);
        let stopped = world.blocks().resting.stopped();
        hide(world, stopped);
        tween_all(world.tweening(TweenPart::World));
        let blocks = world.blocks();
        let unmoved = blocks.resting.unmoved(blocks.body.filled());
        hide(world, unmoved);
        move_walkers(world);
        hide(world, None);
        remove_gone(world);
    }
}

pub fn end_tick(world: &mut impl Project) {
    forget_new(world);
    let stopped = world.blocks().resting.stopped();
    hide(world, stopped);
    play_objects(world.sounding());
    if !world.blocks().is_paused {
        end_lifetimes(world.aging());
        remove_gone(world);
        animate(world.animated());
        move_tiles(world.mapped());
        move_cameras(world.filming());
    }
    advance_transitions(world);
    tween_all(world.tweening(TweenPart::Screen));
    remove_gone(world);
    emit(world.emitting());
    world.drift();
    finish_interface(world);
    let (texts, tally) = world.writing();
    write_on(texts, tally);
    hide(world, None);
    let (objects, tables) = world.tables_mut();
    drop_leftovers(objects, tables);
    begin_effects(world);
}

/// Roughly how much memory a copy of the state takes. Only what there can be very many of
/// matters: objects, their components, and particles. Maps share what did not change.
pub fn bytes(blocks: &Blocks, tables: &[(&'static str, &dyn AnyTable)]) -> u64 {
    // Such as its name.
    const OF_AN_OBJECT: u64 = 100;
    let components: u64 = tables.iter().map(|(_, table)| table.bytes()).sum();
    let own = blocks.particles.iter().map(|(_, particles)| particles.bytes());
    let loose = blocks.loose.particles().map(|(_, left)| left.it.bytes());
    let particles: u64 = own.chain(loose).sum();
    u64::from(blocks.objects.count()) * OF_AN_OBJECT + components + particles
}

/// Lets the effects of objects begin that have just come from a scene. A menu that slides in
/// would be seen where it ends otherwise, for one picture.
pub fn begin_effects(world: &mut impl Project) {
    tween_all(world.tweening(TweenPart::New));
    begin_all(world.emitting());
}

fn drop_leftovers(objects: &Objects, tables: Vec<(&str, &mut dyn AnyTable)>) {
    for (_, table) in tables {
        table.clean_up(objects);
    }
}

/// Makes a `World` from the components and systems of a game.
///
/// `World` is a plain struct with one public table per component. Next to the
/// components of the game it has `place`, `shape`, `sprite`, `animation`, `tiles`,
/// `text`, `body`, `collider`, `hinge`, `rail`, `rope`, `acoustics`, `camera`, `sound`,
/// `lifetime`, `particles`, `tween`, `transition`, `drawing`, `backdrop`, `trail`, `line`,
/// `far`, `pathfinder`, `follower` and `track`, those of an interface, which are `overlay`,
/// `pin`, `stack`, `pages`, `button`, `slider`, `picker`, `entry` and `bar`, and these fields:
///
/// - `tick`: the number of this tick, from 1. The editor shows the same number.
/// - `objects`: all objects with their names. Add and remove them here.
/// - `keys`: what the player presses.
/// - `random`: random numbers that are the same when a run is repeated.
/// - `touches`: what touched during the last [`physics`](crate::physics).
/// - `settings`: what the player chose, such as a full screen.
/// - `saved`: progress that stays when the game is closed.
/// - `sounds`: play sounds and music here.
/// - `log`: write a line to the editor.
/// - `debug`: draw lines over the game that only the editor shows.
///
/// `world.add_scene("bullet", position)` adds a copy of a scene. The main scene stays
/// for the whole game, and `world.open_level("cave")` changes the level in it.
/// `world.open_level_with("cave", "parts/fade")` covers the screen meanwhile.
/// `world.restart()` starts from the beginning, for example after the player lost.
/// `world.pause()` stops the game until `world.resume()`.
///
/// After the components, there can be a list of tables of data, such as
/// `tables { weapons: Weapon }`. Each is a field with [`Rows`](crate::Rows).
///
/// Systems run one after the other, in the order of the list, 60 times per
/// second. The name of the game is the name of its package.
///
/// Before the systems, there can be a list of those that also run while the game is
/// paused, such as `always { menu::update }`. They come first in every tick.
///
/// After the systems, there can be a list of [bots](Bot), such as
/// `bots { bots::careful }`. An AI can let them play.
///
/// Then there can be a list of [checks](Check), such as
/// `checks { checks::nobody_is_in_a_wall }`, for what has to be true after every tick.
///
/// At the end, there can be a list of [generators](crate::Generator) that make the land of levels,
/// such as `generate { "island" => land::island }`.
///
/// ```
/// use lindworm_world::{Component, Fx, Project, STEP, vec2};
/// # extern crate lindworm_world as lindworm;
///
/// /// Flies upward.
/// #[derive(Component)]
/// pub struct Balloon {
///     /// Units per second.
///     #[default(6)]
///     #[range(0..=12)]
///     pub speed: Fx,
/// }
///
/// fn rise(world: &mut World) {
///     for (id, balloon) in world.balloon.iter() {
///         world.place[id].position += vec2!(0, 1) * balloon.speed * STEP;
///     }
/// }
///
/// lindworm::project! {
///     components {
///         balloon: Balloon,
///     }
///     systems {
///         rise,
///         lindworm::physics,
///     }
/// }
/// # fn main() {}
/// ```
#[macro_export]
macro_rules! project {
    (
        components { $($table:ident: $component:ty),* $(,)? }
        $(tables { $($rows:ident: $row:ty),* $(,)? })?
        $(always { $($always:path),* $(,)? })?
        systems { $($system:path),* $(,)? }
        $(bots { $($bot:path),* $(,)? })?
        $(checks { $($check:path),* $(,)? })?
        $(generate { $($level:literal => $generator:path),* $(,)? })?
    ) => {
        $crate::__world! {
            place: $crate::Place,
            shape: $crate::Shape,
            sprite: $crate::Sprite,
            animation: $crate::Animation,
            tiles: $crate::Tiles,
            text: $crate::Text,
            body: $crate::Body,
            collider: $crate::Collider,
            hinge: $crate::Hinge,
            rail: $crate::Rail,
            rope: $crate::Rope,
            acoustics: $crate::Acoustics,
            camera: $crate::Camera,
            sound: $crate::Sound,
            lifetime: $crate::Lifetime,
            particles: $crate::Particles,
            tween: $crate::Tween,
            transition: $crate::Transition,
            drawing: $crate::Drawing,
            backdrop: $crate::Backdrop,
            trail: $crate::Trail,
            line: $crate::Line,
            far: $crate::Far,
            pathfinder: $crate::Pathfinder,
            follower: $crate::Follower,
            track: $crate::Track,
            overlay: $crate::Overlay,
            pin: $crate::Pin,
            stack: $crate::Stack,
            pages: $crate::Pages,
            button: $crate::PushButton,
            slider: $crate::Slider,
            picker: $crate::Picker,
            entry: $crate::Entry,
            bar: $crate::Bar,
            $($table: $component,)*
            ;
            $($($rows: $row,)*)?
            ;
            $($($always),*)?
            ;
            $($system),*
            ;
            $($($bot),*)?
            ;
            $($($check),*)?
            ;
            $($($level => $generator),*)?
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __world {
    (
        $($table:ident: $component:ty,)* ; $($rows:ident: $row:ty,)* ;
        $($always:path),* ; $($system:path),* ; $($bot:path),* ; $($check:path),* ;
        $($level:literal => $generator:path),*
    ) => {
        /// The state of the game: every object, one table for each component,
        /// and what the player does.
        #[derive(Clone)]
        pub struct World {
            pub tick: u32,
            pub objects: $crate::Objects,
            pub keys: $crate::Keys,
            pub settings: $crate::Settings,
            pub saved: $crate::Saved,
            pub random: $crate::Rng,
            pub touches: $crate::Touches,
            pub sounds: $crate::Sounds,
            pub log: $crate::Log,
            pub debug: $crate::DebugDrawing,
            $(pub $table: $crate::Table<$component>,)*
            $(pub $rows: $crate::Rows<$row>,)*
            #[doc(hidden)]
            pub __pause: $crate::__private::Pause,
            #[doc(hidden)]
            pub __beginning: $crate::__private::Beginning,
            #[doc(hidden)]
            pub __index: $crate::__private::Index,
            #[doc(hidden)]
            pub __tally: $crate::__private::Tally,
            #[doc(hidden)]
            pub __loose: $crate::__private::Loose,
            #[doc(hidden)]
            pub __resting: $crate::Resting,
            #[doc(hidden)]
            pub __regions: $crate::Regions,
            #[doc(hidden)]
            pub __ways: $crate::__private::Ways,
            /// The seed of the run, which the land of generated levels is made with.
            #[doc(hidden)]
            pub __seed: u64,
        }

        $(impl $crate::InTable for $row {
            const TABLE: &'static str = stringify!($rows);
        })*

        impl $crate::StateHash for World {
            fn hash_into(&self, hasher: &mut $crate::StateHasher) {
                $crate::Game::hash_parts(self, &mut |_, part| part.hash_into(hasher));
            }
        }

        impl World {
            /// A world without objects.
            pub fn empty(seed: u64) -> World {
                World {
                    tick: 0,
                    objects: $crate::Objects::new(),
                    keys: ::core::default::Default::default(),
                    settings: ::core::default::Default::default(),
                    saved: ::core::default::Default::default(),
                    random: $crate::Rng::new(seed, 0),
                    touches: ::core::default::Default::default(),
                    sounds: ::core::default::Default::default(),
                    log: ::core::default::Default::default(),
                    debug: ::core::default::Default::default(),
                    $($table: $crate::Table::new(),)*
                    $($rows: ::core::default::Default::default(),)*
                    __pause: ::core::default::Default::default(),
                    __beginning: ::core::default::Default::default(),
                    __index: ::core::default::Default::default(),
                    __tally: ::core::default::Default::default(),
                    __loose: ::core::default::Default::default(),
                    __resting: ::core::default::Default::default(),
                    __regions: ::core::default::Default::default(),
                    __ways: ::core::default::Default::default(),
                    __seed: seed,
                }
            }

            /// A world that starts from a scene, and what the game could not use
            /// of it.
            pub fn load(
                seed: u64,
                scene: &$crate::Scene,
            ) -> (World, $crate::__private::Vec<$crate::Issue>) {
                World::begin(seed, seed, $crate::__private::Arc::new(scene.clone()))
            }

            fn begin(
                seed: u64,
                land_seed: u64,
                scenes: $crate::__private::Arc<$crate::Scene>,
            ) -> (World, $crate::__private::Vec<$crate::Issue>) {
                let mut world = World::empty(seed);
                world.__seed = land_seed;
                let World { keys, sounds, settings, saved, .. } = &mut world;
                $crate::__private::prepare(keys, sounds, (settings, saved), &scenes);
                world.__beginning = $crate::__private::Beginning::new(scenes.clone());
                let issues = $crate::__private::load(&mut world, &scenes);
                (world, issues)
            }

            /// Whether it is far from all players and rests, so that rules do not see it in this
            /// tick. Loops over tables leave such objects out, and `ids_all` has them as well.
            #[allow(dead_code, reason = "not every game needs it")]
            pub fn is_resting(&self, id: $crate::EntityId) -> bool {
                self.__resting.is_unseen(id)
            }

            /// How many ticks went by since rules last saw this object, itself included. It is 1
            /// for all that they see all the time, and more for an object that
            /// [runs slower](crate::WhenFar::RunsSlower) or counts time while it rests.
            #[allow(dead_code, reason = "not every game needs it")]
            pub fn passed(&self, id: $crate::EntityId) -> u32 {
                self.__resting.passed(id, self.tick)
            }

            /// The way around walls from one place to another, for something this wide. It is
            /// searched at once. A [`pathfinder`](crate::Pathfinder) finds its own ways.
            #[allow(dead_code, reason = "not every game needs it")]
            pub fn route(
                &mut self,
                from: $crate::Vec2,
                to: $crate::Vec2,
                width: $crate::Fx,
            ) -> $crate::Route {
                $crate::__private::route(self, from, to, width)
            }

            /// The same from where an object is, with its width and what its collider meets.
            #[allow(dead_code, reason = "not every game needs it")]
            pub fn route_of(&mut self, id: $crate::EntityId, to: $crate::Vec2) -> $crate::Route {
                $crate::__private::route_of(self, id, to)
            }

            /// Whether what is at a place is in the world. It always is, unless the level is
            /// loaded in regions and the region there has not arrived.
            #[allow(dead_code, reason = "not every game needs it")]
            pub fn is_loaded(&self, position: $crate::Vec2) -> bool {
                $crate::__private::is_loaded(&$crate::Project::blocks(self), position)
            }

            /// Lets every one of these objects look at the world and decide something, on
            /// all cores of the computer. Nothing changes while they do. The answers come in
            /// the order of the list, so that the rule can then act on them one by one. The
            /// result is the same with any number of cores.
            ///
            /// It pays when a decision takes long, such as a search around walls, or when
            /// there are thousands of them.
            ///
            /// ```
            /// # use lindworm_world::{Fx, Place, Project, Table, Vec2, fx, vec2};
            /// # extern crate lindworm_world as lindworm;
            /// # lindworm::project! { components {} systems {} }
            /// # let mut world = World::empty(0);
            /// # let crowd = world.objects.add("Enemy");
            /// # world.place.set(crowd, Place::at(vec2!(5, 0)));
            /// let enemies = world.place.ids();
            /// let ways = world.think_together(enemies, |world, id| {
            ///     let others = world.near(world.place[id].position, fx!(2));
            ///     (Vec2::ZERO - world.place[id].position).normalized_or(Vec2::ZERO) * fx!(3)
            ///         + Vec2::new(Fx::int(others.len() as i32), Fx::ZERO)
            /// });
            /// for (id, way) in ways {
            ///     world.place[id].position += way * lindworm::STEP;
            /// }
            /// ```
            ///
            /// The function only gets a shared world, so it cannot draw random numbers or
            /// change anything. Do that when you go through the answers.
            ///
            /// # Panics
            ///
            /// If `decide` does.
            #[allow(dead_code, reason = "not every game needs it")]
            pub fn think_together<T: Send + 'static>(
                &mut self,
                objects: $crate::__private::Vec<$crate::EntityId>,
                decide: impl Fn(&World, $crate::EntityId) -> T + Send + Sync + 'static,
            ) -> $crate::__private::Vec<($crate::EntityId, T)> {
                $crate::__private::think_together(self, World::empty(0), objects, decide)
            }

            /// Adds a copy of a scene, such as a bullet, and returns the object at
            /// its top. Change its values right away: nothing has seen it yet.
            ///
            /// # Panics
            ///
            /// If there is no such scene, or if it does not have exactly one object
            /// at the top.
            #[allow(dead_code, reason = "not every game needs it")]
            #[track_caller]
            pub fn add_scene(
                &mut self,
                scene: impl Into<$crate::SceneFile>,
                position: $crate::Vec2,
            ) -> $crate::EntityId {
                let scenes = self.__beginning.scenes();
                $crate::__private::add_scene(self, &scenes, &scene.into().0, position)
            }

            /// Changes the level, once all systems of this tick are done.
            /// Everything goes that is not a part of the main scene, or inside of a
            /// part of it. If it is called more than once, the last one counts. A game
            /// that is paused goes on.
            ///
            /// # Panics
            ///
            /// If there is no such scene.
            #[allow(dead_code, reason = "not every game needs it")]
            #[track_caller]
            pub fn open_level(&mut self, scene: impl Into<$crate::SceneFile>) {
                self.__beginning.open_level(scene.into().0);
                self.__pause.want(false);
            }

            /// The same behind a scene that covers the screen, such as a ready-made fade. The
            /// level changes as soon as nothing of it can be seen. Returns the outermost
            /// object of that scene, whose [`Transition`]($crate::Transition) says how far
            /// it is.
            ///
            /// # Panics
            ///
            /// If there is no such scene, or if `through` has no transition.
            #[allow(dead_code, reason = "not every game needs it")]
            #[track_caller]
            pub fn open_level_with(
                &mut self,
                scene: impl Into<$crate::SceneFile>,
                through: impl Into<$crate::SceneFile>,
            ) -> $crate::EntityId {
                let scenes = self.__beginning.scenes();
                let (scene, through) = (scene.into(), through.into());
                self.__pause.end_after_overlay();
                $crate::__private::begin_transition(self, &scenes, scene, &through)
            }

            /// The name of the level that is open.
            #[allow(dead_code, reason = "not every game needs it")]
            pub fn level(&self) -> Option<&str> {
                self.objects.level().map(|level| self.objects.name(level))
            }

            /// The settings of the whole game, such as its title and version. They never
            /// change while it runs. What the player chooses is in `world.settings`.
            #[allow(dead_code, reason = "not every game needs it")]
            pub fn game_settings(&self) -> &$crate::GameSettings {
                self.__beginning.game()
            }

            /// Starts from the main scene again, once all systems of this tick are
            /// done. Ticks and random numbers go on from here, so that the next
            /// round is not the same.
            #[allow(dead_code, reason = "not every game needs it")]
            pub fn restart(&mut self) {
                self.__beginning.restart();
            }

            /// Closes the game. In the editor, this stops the run. A game in a browser
            /// stays, because a page cannot close itself.
            #[allow(dead_code, reason = "not every game needs it")]
            pub fn quit(&mut self) {
                self.keys.quit();
            }

            /// Stops the game once this tick is over. Physics, animations and
            /// lifetimes stand still, and of all systems only those in the list
            /// `always` go on. Music plays on, and other sounds that repeat are
            /// silent.
            #[allow(dead_code, reason = "not every game needs it")]
            pub fn pause(&mut self) {
                self.__pause.want(true);
            }

            /// Goes on after [`World::pause`], with the next tick.
            #[allow(dead_code, reason = "not every game needs it")]
            pub fn resume(&mut self) {
                self.__pause.want(false);
            }

            /// Whether the game is paused, or will be with the next tick.
            #[allow(dead_code, reason = "not every game needs it")]
            pub fn is_paused(&self) -> bool {
                self.__pause.is_wanted
            }

            /// The cell of a map that a place in the world is in, also if there is no
            /// tile.
            ///
            /// # Panics
            ///
            /// If the object has no [`Tiles`]($crate::Tiles). This goes for everything
            /// about maps.
            #[allow(dead_code, reason = "not every game needs it")]
            #[track_caller]
            pub fn cell_at(
                &self,
                map: $crate::EntityId,
                position: $crate::Vec2,
            ) -> $crate::Cell {
                $crate::__private::cell_at(self, map, position)
            }

            /// Where the middle of a cell is in the world.
            #[allow(dead_code, reason = "not every game needs it")]
            #[track_caller]
            pub fn cell_center(
                &self,
                map: $crate::EntityId,
                cell: $crate::Cell,
            ) -> $crate::Vec2 {
                $crate::__private::cell_center(self, map, cell)
            }

            /// The cells of a map that have a side in common with this one: four, or six in
            /// a map of hexagons.
            #[allow(dead_code, reason = "not every game needs it")]
            #[track_caller]
            pub fn cells_beside(
                &self,
                map: $crate::EntityId,
                cell: $crate::Cell,
            ) -> $crate::__private::Vec<$crate::Cell> {
                $crate::__private::cells_beside(self, map, cell)
            }

            /// How many steps it is from one cell of a map to another, if each step goes over
            /// a side of a cell and nothing is in the way.
            #[allow(dead_code, reason = "not every game needs it")]
            #[track_caller]
            pub fn cell_distance(
                &self,
                map: $crate::EntityId,
                from: $crate::Cell,
                to: $crate::Cell,
            ) -> i32 {
                $crate::__private::cell_distance(self, map, from, to)
            }

            /// The cheapest way from one cell of a map to another, over the sides of cells,
            /// without the first one. `cost` says what it takes to step into a cell, at
            /// least 1, or `None` if one cannot. The way stays among the tiles of the map,
            /// the cells it starts and ends in, and one cell around them.
            #[allow(dead_code, reason = "not every game needs it")]
            #[track_caller]
            pub fn cell_route(
                &self,
                map: $crate::EntityId,
                from: $crate::Cell,
                to: $crate::Cell,
                cost: impl Fn($crate::Cell) -> Option<u32>,
            ) -> Option<$crate::__private::Vec<$crate::Cell>> {
                $crate::__private::cell_route(self, map, [from, to], cost)
            }

            /// Every cell of a map that can be reached from a cell with so many points, with
            /// what it takes to get there, row by row from the lower left. `cost` is that of
            /// [`cell_route`](Self::cell_route).
            #[allow(dead_code, reason = "not every game needs it")]
            #[track_caller]
            pub fn cells_in_reach(
                &self,
                map: $crate::EntityId,
                from: $crate::Cell,
                points: u32,
                cost: impl Fn($crate::Cell) -> Option<u32>,
            ) -> $crate::__private::Vec<($crate::Cell, u32)> {
                $crate::__private::cells_in_reach(self, map, from, points, cost)
            }

            /// The tile in a cell of a map.
            #[allow(dead_code, reason = "not every game needs it")]
            #[track_caller]
            pub fn tile(
                &self,
                map: $crate::EntityId,
                cell: $crate::Cell,
            ) -> Option<$crate::Tile> {
                self.tiles[map].cells.get(cell)
            }

            /// Which kind of tile is in a cell of a map, such as `wall`. The kinds are
            /// a part of the picture.
            #[allow(dead_code, reason = "not every game needs it")]
            #[track_caller]
            pub fn tile_kind(
                &self,
                map: $crate::EntityId,
                cell: $crate::Cell,
            ) -> Option<&str> {
                $crate::__private::tile_kind(self, map, cell)
            }

            /// Every cell of a map with this kind of tile, row by row from the lower
            /// left.
            #[allow(dead_code, reason = "not every game needs it")]
            #[track_caller]
            pub fn cells_of(
                &self,
                map: $crate::EntityId,
                kind: &str,
            ) -> $crate::__private::Vec<$crate::Cell> {
                $crate::__private::cells_of_kind(self, map, kind)
            }

            /// Changes a cell of a map: to a kind such as `"wall"`, which chooses the
            /// tile that fits, to exactly the tile with a number, or to nothing with
            /// `None`. The edges of the tiles around it follow.
            ///
            /// # Panics
            ///
            /// If the picture has no such kind.
            #[allow(dead_code, reason = "not every game needs it")]
            #[track_caller]
            pub fn set_tile(
                &mut self,
                map: $crate::EntityId,
                cell: $crate::Cell,
                new: impl Into<$crate::Paint>,
            ) {
                $crate::__private::set_tile(self, map, cell, new.into());
            }

            /// Shakes the picture for a moment. `strength` is how far it moves at
            /// first: for a view that is 20 high, 0.3 is a lot.
            #[allow(dead_code, reason = "not every game needs it")]
            pub fn shake_camera(&mut self, strength: $crate::Fx) {
                self.camera.iter_mut().for_each(|(_, camera)| camera.shake(strength));
            }

            /// Shakes the controller of the player, from 0 to 1, for example when something
            /// explodes. Nothing happens if they use the keyboard. If several shakes come
            /// together, the strongest one counts. They can make it weaker with
            /// `world.settings.rumble`.
            #[allow(dead_code, reason = "not every game needs it")]
            pub fn rumble(&mut self, strength: $crate::Fx, seconds: $crate::Fx) {
                self.keys.rumble(strength, strength, seconds);
            }
        }

        impl $crate::Game for World {
            type Input = $crate::Pad;
            type Start = $crate::Scene;

            const NAME: &'static str = env!("CARGO_PKG_NAME");
            const PLAYERS: u32 = 1;
            const SYSTEMS: &'static [$crate::System<World>] = &[
                $crate::System {
                    name: "begin the tick",
                    run: |world, tick| {
                        world.tick = tick.number + 1;
                        $crate::__private::begin_tick(
                            (&mut world.keys, &mut world.log),
                            (&mut world.sounds, &mut world.debug),
                            (&mut world.__pause, &mut world.settings),
                            &mut world.__index,
                            tick,
                        );
                        $crate::__private::use_interface(world);
                        $crate::__private::move_world(world);
                    },
                },
                $($crate::System {
                    name: stringify!($always),
                    run: |world, _| {
                        let has_hidden = $crate::__private::begin_system(world);
                        $always(world);
                        $crate::__private::end_system(world, has_hidden);
                    },
                },)*
                $($crate::System {
                    name: stringify!($system),
                    run: |world, _| {
                        if !world.__pause.is_on {
                            let has_hidden = $crate::__private::begin_system(world);
                            $system(world);
                            $crate::__private::end_system(world, has_hidden);
                        }
                    },
                },)*
                $crate::System {
                    name: "end the tick",
                    run: |world, _| {
                        $crate::__private::end_tick(world);
                        let scenes = world.__beginning.scenes();
                        match world.__beginning.take_next() {
                            Some($crate::__private::Next::Restart) => {}
                            Some($crate::__private::Next::Level(name)) => {
                                $crate::__private::open_level(world, &scenes, &name);
                                world.__pause.end_overlay();
                                $crate::__private::begin_effects(world);
                                return;
                            }
                            None => return,
                        }
                        let (mut start, _) = World::begin(0, world.__seed, scenes);
                        $crate::__private::restart(&mut start.objects, &world.objects);
                        *world = World {
                            tick: world.tick,
                            keys: world.keys.clone(),
                            settings: world.settings.clone(),
                            saved: world.saved.clone(),
                            random: world.random.clone(),
                            // The music goes on, and volumes stay as they are.
                            sounds: world.sounds.clone(),
                            log: world.log.clone(),
                            debug: world.debug.clone(),
                            $($rows: world.$rows.clone(),)*
                            ..start
                        };
                        $crate::__private::begin_effects(world);
                    },
                },
            ];

            fn new(seed: u64, scene: &$crate::Scene) -> World {
                let (mut world, _) = World::load(seed, scene);
                $crate::__private::begin_effects(&mut world);
                world
            }

            /// Every field is named, so a new one needs a decision here.
            fn rebuilt(&self) -> World {
                use $crate::__private::Rebuild as _;
                let scenes = self.__beginning.rebuilt();
                World {
                    tick: self.tick,
                    objects: self.objects.rebuilt(),
                    keys: $crate::__private::rebuilt_keys(&self.keys, &scenes.scenes()),
                    settings: self.settings.rebuilt(),
                    saved: self.saved.rebuilt(),
                    // Two numbers, and nothing to work out.
                    random: self.random.clone(),
                    touches: self.touches.rebuilt(),
                    sounds: self.sounds.rebuilt(),
                    log: self.log.rebuilt(),
                    debug: self.debug.rebuilt(),
                    $($table: self.$table.rebuilt(),)*
                    // They never change, and nothing in them is a shortcut.
                    $($rows: self.$rows.clone(),)*
                    __pause: self.__pause.rebuilt(),
                    __beginning: scenes,
                    __index: self.__index.rebuilt(),
                    __tally: self.__tally.rebuilt(),
                    __loose: self.__loose.rebuilt(),
                    __resting: self.__resting.clone(),
                    __regions: self.__regions.rebuilt(),
                    __ways: self.__ways.rebuilt(),
                    __seed: self.__seed,
                }
            }

            /// Every field is named here as well. One that is left out would stay behind.
            fn follow(&mut self, now: &mut World, watch: &$crate::Watch) {
                let World {
                    tick, objects, keys, settings, saved, random, touches, sounds, log, debug,
                    $($table,)*
                    $($rows,)*
                    __pause,
                    __beginning,
                    __index,
                    __tally: _,
                    __loose,
                    __resting,
                    __regions,
                    __ways,
                    __seed,
                } = now;
                self.tick = *tick;
                self.objects.follow(objects, watch);
                self.keys.clone_from(keys);
                self.settings.clone_from(settings);
                self.saved.clone_from(saved);
                self.random.clone_from(random);
                self.touches.follow(touches, watch);
                self.sounds.clone_from(sounds);
                self.log.clone_from(log);
                self.debug.clone_from(debug);
                $(self.$table.follow($table, watch);)*
                $(self.$rows.clone_from($rows);)*
                self.__pause = *__pause;
                self.__beginning.clone_from(__beginning);
                self.__index.clone_from(__index);
                // A world that only mirrors another one does not write on itself.
                self.__tally.reset();
                self.__loose.clone_from(__loose);
                self.__resting.clone_from(__resting);
                self.__regions.clone_from(__regions);
                self.__ways.clone_from(__ways);
                self.__seed = *__seed;
            }

            fn bytes(&self) -> u64 {
                let tables = $crate::Project::tables(self);
                $crate::__private::bytes(&$crate::Project::blocks(self), &tables)
            }

            /// The one list of what the state is made of. The hash takes it in this order.
            fn hash_parts(
                &self,
                part: &mut dyn FnMut(&'static str, &dyn $crate::StateHash),
            ) {
                let World {
                    tick, objects, keys, settings, saved, random, touches, sounds, log, debug,
                    $($table,)*
                    // The same as those of the scenes, which every run contains.
                    $($rows: _,)*
                    __pause,
                    // It is the same after every tick of a run.
                    __beginning: beginning,
                    // It only makes `near` faster.
                    __index: _,
                    // It only saves reading the texts again.
                    __tally: _,
                    __loose: loose,
                    __resting: resting,
                    __regions: regions,
                    // It only says what the maps and colliders say.
                    __ways: _,
                    // The same in every run of this recording, and in the hash of the regions.
                    __seed: _,
                } = self;
                part("tick", tick);
                part("objects", objects);
                part("keys", keys);
                part("settings", settings);
                part("saved values", saved);
                part("random numbers", random);
                part("touches", touches);
                part("sounds", sounds);
                part("log", log);
                part("debug drawing", debug);
                let has_interface = beginning.has_interface(&$crate::Project::tables(self));
                let is_interface =
                    |name: &str| $crate::__private::INTERFACE_TABLES.contains(&name);
                // Older versions did not have them. They are left out as long as nothing uses them.
                let is_effect = |name: &str| $crate::__private::EFFECT_TABLES.contains(&name);
                $(if !is_interface(stringify!($table)) && !is_effect(stringify!($table)) {
                    part(stringify!($table), $table);
                })*
                part("the pause", __pause);
                $(if has_interface && is_interface(stringify!($table)) {
                    part(stringify!($table), $table);
                })*
                $(if is_effect(stringify!($table)) && !$crate::AnyTable::is_empty($table) {
                    part(stringify!($table), $table);
                })*
                if !loose.is_empty() {
                    part("loose particles", loose);
                }
                if !resting.is_idle() {
                    part("resting", resting);
                }
                if regions.is_on() {
                    part("regions", regions);
                }
            }

            fn describe_difference(
                &self,
                expected: &World,
                part: &'static str,
            ) -> ::core::option::Option<$crate::__private::String> {
                $crate::__private::describe_difference(self, expected, part)
            }
        }

        impl $crate::Project for World {
            const BOTS: &'static [(&'static str, $crate::Bot<World>)] =
                &[$((stringify!($bot), |world| $bot(world).map(::core::convert::Into::into))),*];
            const CHECKS: &'static [(&'static str, $crate::Check<World>)] =
                &[$((stringify!($check), $check)),*];
            const GENERATORS: &'static [(&'static str, $crate::Generator)] =
                &[$(($level, $generator)),*];

            fn blocks(&self) -> $crate::Blocks<'_> {
                $crate::Blocks {
                    tick: self.tick,
                    objects: &self.objects,
                    place: &self.place,
                    shape: &self.shape,
                    sprite: &self.sprite,
                    drawing: &self.drawing,
                    backdrop: &self.backdrop,
                    sheets: self.__beginning.sheets(),
                    tiles: &self.tiles,
                    collider: &self.collider,
                    body: &self.body,
                    hinge: &self.hinge,
                    rail: &self.rail,
                    rope: &self.rope,
                    acoustics: &self.acoustics,
                    touches: &self.touches,
                    index: &self.__index,
                    tally: &self.__tally,
                    text: &self.text,
                    camera: &self.camera,
                    particles: &self.particles,
                    trail: &self.trail,
                    line: &self.line,
                    far: &self.far,
                    pathfinder: &self.pathfinder,
                    follower: &self.follower,
                    track: &self.track,
                    resting: &self.__resting,
                    regions: &self.__regions,
                    seed: self.__seed,
                    loose: &self.__loose,
                    tween: &self.tween,
                    transition: &self.transition,
                    overlay: &self.overlay,
                    pin: &self.pin,
                    stack: &self.stack,
                    pages: &self.pages,
                    button: &self.button,
                    slider: &self.slider,
                    picker: &self.picker,
                    entry: &self.entry,
                    bar: &self.bar,
                    sound: &self.sound,
                    sounds: &self.sounds,
                    keys: &self.keys,
                    settings: &self.settings,
                    game: self.__beginning.game(),
                    scenes: self.__beginning.all(),
                    saved: &self.saved,
                    log: &self.log,
                    debug: &self.debug,
                    is_paused: self.__pause.is_on,
                }
            }

            fn moving(&mut self) -> $crate::Moving<'_> {
                $crate::Moving {
                    objects: &mut self.objects,
                    place: &mut self.place,
                    body: &mut self.body,
                    collider: &mut self.collider,
                    hinge: &mut self.hinge,
                    rail: &mut self.rail,
                    rope: &mut self.rope,
                    resting: &mut self.__resting,
                    tiles: &mut self.tiles,
                    pathfinder: &mut self.pathfinder,
                    scenes: self.__beginning.shared(),
                    touches: &mut self.touches,
                    index: &mut self.__index,
                    log: &mut self.log,
                }
            }

            fn mapped(&mut self) -> $crate::Mapped<'_> {
                $crate::Mapped {
                    tiles: &mut self.tiles,
                    sheets: self.__beginning.sheets(),
                }
            }

            fn indexed(&mut self) -> $crate::__private::Indexed<'_> {
                $crate::__private::Indexed {
                    objects: &mut self.objects,
                    place: &mut self.place,
                    collider: &mut self.collider,
                    index: &mut self.__index,
                }
            }

            fn texts(&mut self) -> &mut $crate::Table<$crate::Text> {
                &mut self.text
            }

            fn writing(
                &mut self,
            ) -> (&mut $crate::Table<$crate::Text>, &mut $crate::__private::Tally) {
                (&mut self.text, &mut self.__tally)
            }

            fn emitting(&mut self) -> $crate::__private::Emitting<'_> {
                $crate::__private::Emitting {
                    objects: &self.objects,
                    place: &self.place,
                    overlay: &self.overlay,
                    drawing: &self.drawing,
                    backdrop: &self.backdrop,
                    tween: &self.tween,
                    particles: &mut self.particles,
                    trail: &mut self.trail,
                    loose: &mut self.__loose,
                    tick: self.tick,
                    is_paused: self.__pause.is_on,
                }
            }

            fn drift(&mut self) {
                $crate::__private::drift(
                    &mut self.backdrop,
                    &self.objects,
                    &self.overlay,
                    self.__pause.is_on,
                );
            }

            fn tweening(
                &mut self,
                part: $crate::__private::TweenPart,
            ) -> $crate::__private::Tweening<'_> {
                $crate::__private::Tweening {
                    objects: &mut self.objects,
                    place: &mut self.place,
                    shape: &mut self.shape,
                    tween: &mut self.tween,
                    overlay: &self.overlay,
                    transition: &self.transition,
                    part,
                }
            }

            fn transitions(&mut self) -> &mut $crate::Table<$crate::Transition> {
                &mut self.transition
            }

            fn animated(&mut self) -> $crate::__private::Animated<'_> {
                $crate::__private::Animated {
                    sprites: &mut self.sprite,
                    animations: &mut self.animation,
                    sheets: self.__beginning.sheets(),
                }
            }

            fn sounding(&mut self) -> $crate::__private::Sounding<'_> {
                $crate::__private::Sounding {
                    objects: &self.objects,
                    place: &self.place,
                    sound: &mut self.sound,
                    sounds: &mut self.sounds,
                }
            }

            fn aging(&mut self) -> $crate::__private::Aging<'_> {
                $crate::__private::Aging {
                    objects: &mut self.objects,
                    lifetime: &mut self.lifetime,
                    animation: &self.animation,
                    particles: &self.particles,
                }
            }

            fn routing(&mut self) -> $crate::__private::Routing<'_> {
                $crate::__private::Routing {
                    objects: &mut self.objects,
                    place: &mut self.place,
                    collider: &mut self.collider,
                    body: &mut self.body,
                    hinge: &mut self.hinge,
                    rail: &mut self.rail,
                    tiles: &mut self.tiles,
                    pathfinder: &mut self.pathfinder,
                    follower: &mut self.follower,
                    track: &mut self.track,
                    line: &mut self.line,
                    overlay: &mut self.overlay,
                    pin: &mut self.pin,
                    sheets: self.__beginning.sheets(),
                    ways: &mut self.__ways,
                    tick: self.tick,
                    steps: self.__beginning.game().way_steps.max(0).cast_unsigned(),
                }
            }

            fn filming(&mut self) -> $crate::__private::Filming<'_> {
                $crate::__private::Filming {
                    objects: &self.objects,
                    place: &mut self.place,
                    camera: &mut self.camera,
                    keys: &self.keys,
                }
            }

            fn interface(&mut self) -> $crate::__private::Interface<'_> {
                $crate::__private::Interface {
                    tick: self.tick,
                    objects: &mut self.objects,
                    keys: &mut self.keys,
                    sounds: &mut self.sounds,
                    settings: &mut self.settings,
                    place: &mut self.place,
                    shape: &mut self.shape,
                    sprite: &mut self.sprite,
                    text: &mut self.text,
                    tween: &mut self.tween,
                    camera: &self.camera,
                    drawing: &mut self.drawing,
                    overlay: &mut self.overlay,
                    pin: &self.pin,
                    stack: &mut self.stack,
                    pages: &mut self.pages,
                    button: &mut self.button,
                    slider: &mut self.slider,
                    picker: &mut self.picker,
                    entry: &mut self.entry,
                    bar: &mut self.bar,
                    pause: &mut self.__pause,
                    beginning: &mut self.__beginning,
                }
            }

            fn tables(
                &self,
            ) -> $crate::__private::Vec<(&'static str, &dyn $crate::AnyTable)> {
                $crate::__private::Vec::from([
                    $((stringify!($table), &self.$table as &dyn $crate::AnyTable)),*
                ])
            }

            fn resting_mut(&mut self) -> &mut $crate::Resting {
                &mut self.__resting
            }

            fn regions_mut(&mut self) -> &mut $crate::Regions {
                &mut self.__regions
            }

            fn log_mut(&mut self) -> &mut $crate::Log {
                &mut self.log
            }

            fn tables_mut(
                &mut self,
            ) -> (
                &mut $crate::Objects,
                $crate::__private::Vec<(&'static str, &mut dyn $crate::AnyTable)>,
            ) {
                let tables = $crate::__private::Vec::from([
                    $((stringify!($table), &mut self.$table as &mut dyn $crate::AnyTable)),*
                ]);
                (&mut self.objects, tables)
            }

            fn rows(
                &self,
            ) -> $crate::__private::Vec<(&'static str, &dyn $crate::AnyRows)> {
                $crate::__private::Vec::from([
                    $((stringify!($rows), &self.$rows as &dyn $crate::AnyRows)),*
                ])
            }

            fn rows_mut(
                &mut self,
            ) -> $crate::__private::Vec<(&'static str, &mut dyn $crate::AnyRows)> {
                $crate::__private::Vec::from([
                    $((stringify!($rows), &mut self.$rows as &mut dyn $crate::AnyRows)),*
                ])
            }
        }
    };
}
