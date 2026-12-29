//! Menus, and everything else that stays on the screen.
//!
//! At the start of a tick, before every rule, [`use_interface`] finds out what the player
//! chose and pressed, so that rules can ask for it. At its end, [`finish_interface`] does
//! what the buttons do, and puts everything in its place. In between, a rule still sees
//! the menu that is about to close.

mod arrange;
mod choices;
mod layout;
mod look;
mod parts;
mod seen;
mod settings;
mod steer;
mod typing;

use alloc::vec::Vec;

use lindworm_sim::{EntityId, Fx, Table, Vec2};

pub use arrange::{Arranged, arrange, held_by, order_by_place, pinned};
pub use choices::{Does, Entry, Picker, PushButton, Sets, Slider};
pub use parts::{Bar, Liveliness, Overlay, Pages, Pin, Side, Stack};
pub use seen::{Area, Showing};

use crate::load::try_add_scene;
use crate::project::{Beginning, Pause, remove_gone};
use crate::transition::try_begin_transition;
use crate::view::Cameras;
use crate::{
    ActionKind, Blocks, Camera, Drawing, Keys, Objects, Pad, Place, Project, SceneFile, Settings,
    Shape, Sounds, Sprite, Text, Tween,
};

/// The components of an interface. A game without any of them keeps the hashes that it had
/// before there were any.
pub const TABLES: [&str; 9] =
    ["overlay", "pin", "stack", "pages", "button", "slider", "picker", "entry", "bar"];

/// What it takes to run an interface.
pub struct Interface<'a> {
    pub tick: u32,
    pub objects: &'a mut Objects,
    pub keys: &'a mut Keys,
    pub sounds: &'a mut Sounds,
    pub settings: &'a mut Settings,
    pub place: &'a mut Table<Place>,
    pub shape: &'a mut Table<Shape>,
    pub sprite: &'a mut Table<Sprite>,
    pub text: &'a mut Table<Text>,
    pub tween: &'a mut Table<Tween>,
    pub camera: &'a Table<Camera>,
    pub drawing: &'a mut Table<Drawing>,
    pub overlay: &'a mut Table<Overlay>,
    pub pin: &'a Table<Pin>,
    pub stack: &'a mut Table<Stack>,
    pub pages: &'a mut Table<Pages>,
    pub button: &'a mut Table<PushButton>,
    pub slider: &'a mut Table<Slider>,
    pub picker: &'a mut Table<Picker>,
    pub entry: &'a mut Table<Entry>,
    pub bar: &'a mut Table<Bar>,
    pub pause: &'a mut Pause,
    pub beginning: &'a mut Beginning,
}

impl Interface<'_> {
    /// The overlay an object belongs to for what the player does: itself if it is one, else
    /// the innermost one around it through the parents. Overlays stack as siblings, by layer
    /// and by when they were opened, and only the highest one with choices reacts; an object
    /// that several overlays contain through their parents belongs to the innermost of them.
    /// Whether that one is also the highest depends on the layers the scene gives them.
    /// [`overlay_around`] answers the outermost instead, for drawing.
    fn overlay_of(&self, id: EntityId) -> Option<EntityId> {
        if self.overlay.has(id) {
            return Some(id);
        }
        self.objects.parents(id).find(|outer| self.overlay.has(*outer))
    }

    /// Whether there is anything to do.
    fn is_used(&self) -> bool {
        self.overlay.iter().next().is_some()
            || self.stack.iter().next().is_some()
            || self.pages.iter().next().is_some()
            || self.pin.iter().next().is_some()
            || self.bar.iter().next().is_some()
    }

    /// Everything that can be chosen now in an overlay.
    pub(super) fn choices_in(&self, overlay: EntityId) -> Vec<EntityId> {
        let buttons = self.button.iter().filter(|(_, button)| !button.off).map(|(id, _)| id);
        let sliders = self.slider.iter().filter(|(_, slider)| !slider.off).map(|(id, _)| id);
        let pickers = self.picker.iter().filter(|(_, picker)| !picker.off).map(|(id, _)| id);
        let entries = self.entry.iter().filter(|(_, entry)| !entry.off).map(|(id, _)| id);
        let all = buttons.chain(sliders).chain(pickers).chain(entries);
        let all = all.filter(|id| self.overlay_of(*id) == Some(overlay));
        all.filter(|id| !self.showing().is_hidden(*id)).collect()
    }

    /// What the hint text says about something.
    fn hint_of(&self, id: EntityId) -> Option<&str> {
        let hint = self.button.get(id).map(|it| &it.hint);
        let hint = hint.or_else(|| self.slider.get(id).map(|it| &it.hint));
        let hint = hint.or_else(|| self.picker.get(id).map(|it| &it.hint));
        hint.or_else(|| self.entry.get(id).map(|it| &it.hint)).map(|hint| hint.as_str())
    }

    /// The scale of something while it neither glows nor sinks, and without its tween.
    fn first_scale(&self, id: EntityId) -> Vec2 {
        let look = self.button.get(id).map(|it| it.look);
        let look = look.or_else(|| self.slider.get(id).map(|it| it.look));
        let look = look.or_else(|| self.picker.get(id).map(|it| it.look));
        let look = look.or_else(|| self.entry.get(id).map(|it| it.look));
        let first = look.and_then(|look| look.first).map(|(scale, _)| scale);
        let first = first.or_else(|| self.tween.get(id)?.own_scale());
        first.unwrap_or_else(|| self.place.get(id).cloned().unwrap_or_default().scale)
    }

    /// How far a tween has moved something from where it belongs.
    fn moved(&self, id: EntityId) -> Vec2 {
        self.tween.get(id).map_or(Vec2::ZERO, Tween::moved)
    }

    /// Where something is around the object that it is in, without its tween.
    fn position_of(&self, id: EntityId) -> Option<Vec2> {
        let place = self.place.get(id)?;
        Some(layout::minus(place.position, self.moved(id)))
    }

    /// The overlay that has the keys of a player, with all of its choices. The highest one gets
    /// them: one for everybody takes them from all players, and one for a player takes them from
    /// those for everybody. With 0, it is the one for everybody.
    fn top(&self, player: i32) -> Option<(EntityId, Vec<EntityId>)> {
        let cameras = self.cameras();
        let counts = |id: &EntityId| {
            let own = self.overlay[*id].player;
            (player == 0 || [0, player].contains(&own)) && !cameras.is_for_nobody(own)
        };
        let mut all = self.overlay.ids();
        all.retain(counts);
        all.sort_by_key(|id| (self.overlay[*id].height_on_screen(), *id));
        let with_choices = all.into_iter().rev().map(|id| (id, self.choices_in(id)));
        let top = with_choices.into_iter().find(|(_, choices)| !choices.is_empty());
        top.filter(|(id, _)| self.overlay[*id].player == player)
    }

    /// Whether an overlay has the keys.
    fn is_on_top(&self, overlay: Option<EntityId>) -> bool {
        let top = |player| self.top(player).map(|(top, _)| top);
        overlay.is_some_and(|id| top(self.overlay[id].player) == Some(id))
    }

    /// Width and height of a shape or a sprite, before any scale.
    fn own_size(&self, id: EntityId) -> Option<Vec2> {
        let shape = self.shape.get(id).map(|shape| shape.size);
        shape.or_else(|| self.sprite.get(id).map(|sprite| sprite.size))
    }

    /// The same, also for a stack or for pages without a shape of their own.
    fn size_of(&self, id: EntityId) -> Option<Vec2> {
        let stack = || self.stack.get(id).map(|stack| stack.seen);
        let page = || self.size_of(self.shown_page(id)?);
        self.own_size(id).or_else(stack).or_else(page)
    }

    fn shown_page(&self, id: EntityId) -> Option<EntityId> {
        let page = self.pages.get(id)?.shown?;
        // A rule could have written anything there.
        (self.objects.get(page)?.parent == Some(id)).then_some(page)
    }

    /// The middle of what has the size of [`Interface::size_of`], as measured from the place
    /// of the object. Without a shape of its own, a stack can lie to one side of that.
    fn middle_of(&self, id: EntityId) -> Vec2 {
        // What has a shape or a sprite of its own fills its place, so the questions about
        // stacks and pages are only asked when there is none.
        if self.own_size(id).is_some() {
            return Vec2::ZERO;
        }
        let middle = match (self.stack.get(id), self.shown_page(id)) {
            (None, None) => return Vec2::ZERO,
            (Some(stack), _) => stack.middle,
            (None, Some(page)) => {
                let position = self.position_of(page).unwrap_or_default();
                layout::plus(position, self.middle_of(page))
            }
        };
        let scale = self.first_scale(id);
        Vec2::new(middle.x.saturating_mul(scale.x), middle.y.saturating_mul(scale.y))
    }

    fn set_size(&mut self, id: EntityId, size: Vec2) {
        if let Some(shape) = self.shape.get_mut(id) {
            shape.size = size;
        } else if let Some(sprite) = self.sprite.get_mut(id) {
            sprite.size = size;
        }
    }

    /// How large the player wants an overlay.
    fn size_of_overlay(&self, resizes: bool) -> Fx {
        let size = self.settings.interface_size.clamp(Fx::ratio(1, 4), Fx::int(4));
        if resizes { size } else { Fx::ONE }
    }

    fn place_of(&self, id: EntityId) -> Place {
        self.objects.place(self.place, id)
    }

    fn is_mouse_over(&self, id: EntityId, around: Fx) -> bool {
        let place = self.place_of(id);
        let Some(size) = self.size_of(id) else { return false };
        let mouse = self.mouse_for(id);
        let at = place.inner_point(mouse);
        let is_near = |at: Fx, size: Fx| {
            let half = size.saturating_mul(Fx::ratio(1, 2));
            at.max(-Fx::MAX).abs() < half.saturating_add(around)
        };
        let area = self.showing().area(id);
        is_near(at.x, size.x) && is_near(at.y, size.y) && area.is_none_or(|area| area.has(mouse))
    }

    /// Where the mouse of whoever can use an object is in the world.
    fn mouse_for(&self, id: EntityId) -> Vec2 {
        let overlay = self.overlay_of(id);
        let player = overlay.map_or(0, |overlay| self.overlay[overlay].player);
        let mouse = self.keys.of(player).mouse_in_view();
        self.cameras().view_for_overlay(player).under_mouse(mouse, self.keys.window())
    }

    /// What whoever can use an overlay does.
    fn keys_for(&self, overlay: EntityId) -> &Keys {
        self.keys.of(self.overlay[overlay].player)
    }

    fn cameras(&self) -> Cameras<'_> {
        let Interface { objects, place, keys, .. } = self;
        Cameras { objects, place, camera: self.camera, keys }
    }

    /// Everybody whose keys count for some overlay. With 0, it is anybody.
    fn players(&self) -> Vec<i32> {
        let has_own = self.overlay.iter().any(|(_, overlay)| overlay.player != 0);
        let players = if has_own { self.keys.players() } else { Vec::new() };
        core::iter::once(0).chain(players).collect()
    }
}

/// Finds out what the player chose and pressed.
pub fn use_interface(world: &mut impl Project) {
    let mut interface = world.interface();
    if interface.overlay.iter().next().is_none() {
        return;
    }
    settings::read_all(&mut interface);
    steer::forget_presses(&mut interface);
    let was_writing = typing::written(&interface).is_some();
    let is_only_writing = typing::write(&mut interface);
    for player in interface.players().into_iter().filter(|_| !is_only_writing) {
        if let Some((overlay, choices)) = interface.top(player) {
            steer::steer(&mut interface, overlay, &choices);
        }
    }
    settings::write_changed(&mut interface);
    let is_writing = was_writing || typing::written(&interface).is_some();
    interface.keys.set_writing(is_writing);
}

/// A scene that a button or an entry opens.
struct Opened {
    scene: SceneFile,
    /// The level to change to, if the scene is a transition.
    level: Option<SceneFile>,
    /// The layer of the overlay that it came from.
    above: i32,
    /// The entry that its letters are for.
    writes: Option<EntityId>,
}

/// Does what was pressed, and puts everything in its place.
pub fn finish_interface(world: &mut impl Project) {
    let mut interface = world.interface();
    if !interface.is_used() && !interface.pause.is_by_overlay() {
        interface.objects.take_new();
        interface.keys.set_writing(false);
        return;
    }
    let scenes = interface.beginning.scenes();
    let pressed = interface.button.iter().filter(|(_, button)| button.is_pressed && !button.off);
    let pressed: Vec<EntityId> = pressed.map(|(id, _)| id).collect();
    let opened = pressed.into_iter().filter_map(|id| interface.press(id));
    let opened: Vec<Opened> = opened.collect();
    let keyboard = interface.missing_keyboard();
    interface.close_overlays();
    remove_gone(world);
    for Opened { scene, level, above, writes } in opened.into_iter().chain(keyboard) {
        let id = match level {
            Some(level) => try_begin_transition(world, &scenes, level, &scene),
            None => try_add_scene(world, &scenes, &scene.0, Vec2::ZERO),
        };
        let id = match id {
            Ok(id) => id,
            Err(problem) => {
                // A name from a scene file that does not fit is reported when the scene
                // is loaded; the press is skipped, says so in the log, and does not
                // stop the game.
                world.log_mut().write(problem);
                continue;
            }
        };
        if let Some(overlay) = world.interface().overlay.get_mut(id) {
            overlay.writes = writes;
            overlay.layer = overlay.layer.max(above.saturating_add(1));
        }
    }

    let mut interface = world.interface();
    interface.follow_pause();
    let is_writing = typing::written(&interface).is_some();
    interface.keys.set_writing(is_writing);
    settle(world);
}

/// Shows all values and puts everything in its place, also before the first tick.
pub fn settle(world: &mut impl Project) {
    let mut interface = world.interface();
    if !interface.is_used() {
        interface.objects.take_new();
        return;
    }
    interface.forget_removed();
    settings::read_all(&mut interface);
    look::show_all(&mut interface);
    layout::put_in_place(&mut interface);
}

/// Shows an interface while nobody plays, for the editor: in a window of this shape, as in
/// [`Pad::with_window`], and scrolled and turned to the pages where these objects are.
pub fn show_at_rest(world: &mut impl Project, window: u16, wanted: &[EntityId]) {
    let mut interface = world.interface();
    interface.keys.set_window(window);
    for id in wanted {
        let around: Vec<EntityId> = interface.objects.parents(*id).collect();
        for (page, outer) in core::iter::once(*id).chain(around.iter().copied()).zip(&around) {
            if let Some(pages) = interface.pages.get_mut(*outer) {
                pages.shown = Some(page);
            }
        }
        for id in core::iter::once(*id).chain(around) {
            if let Some(drawing) = interface.drawing.get_mut(id) {
                drawing.hidden = false;
            }
        }
    }
    layout::put_in_place(&mut interface);
    for id in wanted {
        steer::follow(&mut interface, *id);
    }
    interface.stack.iter_mut().for_each(|(_, stack)| stack.glided = stack.scrolled);
    layout::put_in_place(&mut interface);
}

/// Whether an object is neither hidden, nor on a page that is not shown, nor scrolled out of
/// sight.
pub fn is_in_sight(world: &impl Project, id: EntityId) -> bool {
    let blocks = world.blocks();
    let showing = Showing::of(&blocks);
    let position = blocks.objects.place(blocks.place, id).position;
    !showing.is_hidden(id) && showing.area(id).is_none_or(|area| area.has(position))
}

/// The name of the button that is pressed in this tick.
pub fn pressed_button<'a>(blocks: &Blocks<'a>, player: Option<i32>) -> Option<&'a str> {
    let is_theirs = |id| player.is_none_or(|player| player_of_overlay(blocks, id) == Some(player));
    let pressed = blocks.button.iter().filter(|(_, button)| button.is_pressed);
    pressed.map(|(id, _)| id).find(|id| is_theirs(*id)).map(|id| blocks.objects.name(id))
}

/// What a player does to click on something that can be chosen: the mouse goes down on it in
/// one tick, and up in the next.
pub fn click(world: &impl Project, name: &str) -> Option<Pad> {
    let blocks = world.blocks();
    let named = blocks.objects.iter().filter(|(_, object)| object.name == name).map(|(id, _)| id);
    let showing = Showing::of(&blocks);
    // What is in the overlay on top comes before the rest.
    let layer = |id: &EntityId| (overlay_around(&blocks, *id).map(Overlay::height_on_screen), *id);
    let shown = named.filter(|id| is_off(&blocks, *id) == Some(false) && !showing.is_hidden(*id));
    let id = shown.max_by_key(layer)?;
    let held = [crate::Button::MouseLeft];
    let held = if blocks.keys.is_down(held[0]) { &[] } else { &held[..] };
    let cameras = Cameras::of(&blocks);
    let view = match player_of_overlay(&blocks, id) {
        Some(player) => cameras.view_for_overlay(player),
        None => cameras.views()[0],
    };
    let place = blocks.objects.place(blocks.place, id).position;
    Some(Pad::new(held.iter().copied(), view.mouse_at(place, blocks.keys.window())))
}

/// Whether something that could be chosen is off. Nothing if it never can be.
fn is_off(blocks: &Blocks, id: EntityId) -> Option<bool> {
    let Blocks { button, slider, picker, entry, .. } = blocks;
    let off = button.get(id).map(|it| it.off);
    let off = off.or_else(|| slider.get(id).map(|it| it.off));
    let off = off.or_else(|| picker.get(id).map(|it| it.off));
    off.or_else(|| entry.get(id).map(|it| it.off))
}

/// Whether it belongs to something that is off, which shows it.
pub fn is_dim(blocks: &Blocks, id: EntityId) -> bool {
    let around = core::iter::once(id).chain(blocks.objects.parents(id));
    around.into_iter().any(|id| is_off(blocks, id) == Some(true))
}

impl Interface<'_> {
    /// Does what a button does. Returns the scene that it opens.
    fn press(&mut self, id: EntityId) -> Option<Opened> {
        let button = self.button.get(id)?;
        match button.does {
            Does::Nothing => {}
            Does::Open => {
                let (scene, above) = (button.scene.clone(), self.layer_of(id));
                return Some(Opened { scene, level: None, above, writes: None });
            }
            Does::Close => {
                let overlay = self.overlay_of(id).and_then(|id| self.overlay.get_mut(id));
                overlay?.is_closing = true;
            }
            Does::OpenLevel => {
                let (level, scene) = (button.scene.clone(), button.through.clone());
                if !scene.0.is_empty() {
                    self.pause.end_after_overlay();
                    let above = self.layer_of(id);
                    return Some(Opened { scene, level: Some(level), above, writes: None });
                }
                self.pause.want(false);
                self.beginning.open_level(level.0);
            }
            Does::Restart => self.beginning.restart(),
            Does::Quit => self.keys.quit(),
            Does::ChangeKey => {
                let action = button.action.clone();
                // The name came from a scene file. One that is not a button action is
                // skipped rather than stopping the game; rules that ask directly still
                // get the panic that [`Keys::ask_for_key`] documents.
                let is_button = self
                    .keys
                    .actions()
                    .get(&action)
                    .is_some_and(|known| known.kind == ActionKind::Button);
                if is_button {
                    self.keys.ask_for_key(&action);
                }
            }
            Does::FirstKeys => self.keys.use_first_keys(),
            Does::ShowPage => {
                let page = button.page?;
                let pages = self.objects.get(page)?.parent?;
                self.pages.get_mut(pages)?.shown = Some(page);
            }
            Does::Type | Does::Delete => typing::press_letter(self, id),
        }
        None
    }

    /// The keyboard for the entry that the player just began to write into with a controller.
    fn missing_keyboard(&self) -> Option<Opened> {
        let id = typing::written(self)?;
        let entry = self.entry.get(id).filter(|entry| entry.has_keyboard)?;
        let is_open = self.overlay.iter().any(|(_, overlay)| overlay.writes == Some(id));
        let (scene, above) = (entry.keyboard.clone(), self.layer_of(id));
        (!is_open).then_some(Opened { scene, level: None, above, writes: Some(id) })
    }

    fn layer_of(&self, id: EntityId) -> i32 {
        self.overlay_of(id).map_or(0, |overlay| self.overlay[overlay].layer)
    }

    /// Rules can remove what is chosen, and look it up later.
    fn forget_removed(&mut self) {
        for (_, overlay) in self.overlay.iter_mut() {
            overlay.chosen = overlay.chosen.filter(|id| self.objects.get(*id).is_some());
        }
    }

    fn close_overlays(&mut self) {
        for (id, _) in self.overlay.iter().filter(|(_, overlay)| overlay.is_closing) {
            self.objects.remove(id);
        }
    }

    /// Pauses the game when the first overlay appears that wants it. When the last one is
    /// gone, it is up to the rules again. In between, they can still do something else.
    fn follow_pause(&mut self) {
        let is_paused = self.overlay.iter().any(|(_, overlay)| overlay.pauses);
        match is_paused {
            true => self.pause.begin_overlay(),
            false => self.pause.end_overlay(),
        }
    }
}

/// The player whose overlay an object is in. With 0, it is for everybody.
pub fn player_of_overlay(blocks: &Blocks, id: EntityId) -> Option<i32> {
    overlay_around(blocks, id).map(|overlay| overlay.player)
}

/// The outermost overlay that an object is in, through itself and its parents, for how high
/// it is drawn and which player's view it is in: everything an overlay contains is drawn at
/// the height of the outermost overlay around it. Overlays that a button opens stack above by
/// layer instead of by place (see the manual), so the outermost differs from the innermost
/// only in a scene that puts an overlay inside another by hand; [`Interface::overlay_of`]
/// answers the innermost for input.
pub fn overlay_around<'a>(blocks: &Blocks<'a>, id: EntityId) -> Option<&'a Overlay> {
    // Most of what is drawn in a game without any is asked this.
    blocks.overlay.iter().next()?;
    let all = core::iter::once(id).chain(blocks.objects.parents(id));
    all.filter_map(|id| blocks.overlay.get(id)).last()
}

impl Overlay {
    /// The highest one is on top: that with the highest layer, and of those with the same
    /// one that which was opened last.
    pub(crate) fn height_on_screen(&self) -> (i32, u32) {
        (self.layer, self.opened)
    }
}
