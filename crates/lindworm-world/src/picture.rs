use alloc::borrow::Cow;
use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::sync::Arc;
use alloc::vec::Vec;

use lindworm_sim::{Angle, EntityId, Fx, Vec2};

use crate::blocks::{distance, moved};
use crate::camera::{camera_of, shaken};
use crate::drawing::{Layer, Moved, Ranking, backdrop_around};
use crate::interface::{Area, Showing, is_dim, overlay_around, player_of_overlay};
use crate::particles::{Left, Spot};
use crate::physics::fine::{Fine, Fine2};
use crate::sprite::SheetLookup;
use crate::tiles::box_of;
use crate::tween::tint;
use crate::view::{Cameras, View, own_view};
use crate::writing::letters;
use crate::{
    Align, Blocks, Cells, Color, Dot, Form, Grid, Ground, Mark, Outline, Overlay, Particles, Piece,
    Place, Points, Quarters, Ribbon, Sheet, Sprite, Text, Tiles, Trail, Vertical, pieces,
};

/// How many cells a tile can stick out of its own cell. Only the program that draws it knows how
/// large its picture is.
const TALLEST: i64 = 128;
/// More rows of pixels than any screen has that a game runs on.
const MOST_PIXEL_ROWS: i32 = 4320;

/// Everything there is to draw, from the bottom to the top. It holds no more
/// than the world does, so any program can draw it.
#[derive(Clone, PartialEq, Debug)]
pub struct Picture {
    /// The part of the window that it fills. The left and the lower edge of the window are at 0,
    /// and the others at 1.
    pub part: Area,
    /// Whether it lies over all others without a background of its own.
    pub is_clear: bool,
    /// The player who has this part of the window, or 0 if it is for everybody.
    pub player: i32,
    /// The middle of the view.
    pub center: Vec2,
    /// How much of the world fits on the screen from top to bottom.
    pub height: Fx,
    pub background: Color,
    /// How strongly what glows shines on what is around it, from 0 to 1.
    pub bloom: Fx,
    /// Whether the player turned [`Settings::smooth_edges`](crate::Settings) off.
    pub hard_edges: bool,
    pub items: Vec<Item>,
    /// On top of everything, but only for the person who makes the game.
    pub marks: Vec<Mark>,
}

/// One shape, sprite, map or text.
#[derive(Clone, PartialEq, Debug)]
pub struct Item {
    pub object: EntityId,
    pub center: Vec2,
    pub angle: Angle,
    /// Half the width and height. For a text, `y` is half the height of a capital letter,
    /// and `x` is half of how wide a line can be, or 0. For a map, it is half of a tile,
    /// and the center is the corner where its cells begin.
    pub half: Vec2,
    pub color: Color,
    /// How much of it is added to what is behind it, from 0 to 1.
    pub glow: Fx,
    pub look: Look,
    /// Nothing of it shows outside of this, because it is in a list that scrolls.
    pub area: Option<Area>,
    /// After how many units it is there again, to the sides and up or down. With 0 it is only
    /// there once.
    pub repeat: Vec2,
    /// Draw it also where it is smaller than a pixel.
    pub stays: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Look {
    Shape {
        form: Form,
        /// Where a form with straight sides has its corners, in halves of the width and
        /// height. A box has none here, and neither has something round. Shapes of the same
        /// form share them.
        corners: Arc<[Vec2]>,
        corner: Fx,
        border: Fx,
        border_color: Color,
    },
    Sprite(Frame),
    Tiles(Box<Painted>),
    /// The tiles of a map of the same object that are at this height, as in [`Grid::row`]. The
    /// map itself then shows nothing.
    TileRow(i64),
    Text(Box<Writing>),
    /// All particles of an object. The center and the size of the item mean nothing.
    Particles(Box<Swarm>),
    /// The angle and the size of the item mean nothing.
    Ribbon(Ribbon),
}

/// A map.
#[derive(Clone, PartialEq, Debug)]
pub struct Painted {
    /// Every tile is a frame of this picture. The number of the frame means nothing.
    pub frame: Frame,
    pub cells: Cells,
    /// See [`Sheet::important`](crate::Sheet::important).
    pub important: Vec<i32>,
    /// See [`Sheet::map_colors`](crate::Sheet::map_colors).
    pub map_colors: Vec<(i32, Color)>,
    /// Some tiles are shown as others for now, because they move.
    pub swaps: Vec<Swap>,
    pub grid: Grid,
    /// See [`Sheet::ground`](crate::Sheet::ground).
    pub ground: Option<Ground>,
    /// Whether there is a [`Look::TileRow`] for each of its rows.
    pub by_row: bool,
    /// Where the map is, and the width and height of its cells.
    place: Place,
    size: Vec2,
}

/// Tiles that move show another frame of the picture.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Swap {
    /// The first and the last number of these tiles.
    pub first: i32,
    pub last: i32,
    /// How much higher the number of the frame is that each of them shows.
    pub by: i32,
}

/// What all particles of an object have in common, and where each of them is.
#[derive(Clone, PartialEq, Debug)]
pub struct Swarm {
    /// The first frame of their picture. Its number is counted up over their life.
    pub frame: Option<Frame>,
    /// As in [`Look::Shape`].
    pub form: Form,
    /// As in [`Look::Shape`], but shared by all particles of the effect.
    pub corners: Arc<[Vec2]>,
    /// How much of the way from the edge to the middle fades out, from 0 to 1.
    pub soft: Fx,
    /// The oldest one first.
    pub dots: Vec<Dot>,
}

/// What a text says, and how it looks.
#[derive(Clone, PartialEq, Debug)]
pub struct Writing {
    /// With the marks that [`pieces`] finds.
    pub text: Arc<str>,
    /// A file in the folder `fonts`, or as in [`FontFile`](crate::FontFile).
    pub font: Arc<str>,
    /// The place of the item is at this part of the text.
    pub align: Align,
    pub vertical: Vertical,
    pub outline: Fx,
    pub outline_color: Color,
    pub shadow: Vec2,
    pub shadow_color: Color,
    /// How many letters have appeared. Nothing if all are there.
    pub shown: Option<u32>,
    /// The pictures between the letters, in their order.
    pub pictures: Vec<Frame>,
    /// See [`Text::shrinks`].
    pub shrinks: bool,
}

/// One frame of a picture.
#[derive(Clone, PartialEq, Debug)]
pub struct Frame {
    /// A file in the folder `pictures`. All that show the same file share the name.
    pub picture: Arc<str>,
    pub columns: i32,
    pub rows: i32,
    /// Counted from 0, from left to right and then from top to bottom.
    pub number: i32,
    /// Shown as in a mirror.
    pub flip: bool,
    pub smooth: bool,
    /// See [`Sheet::sharp_when_small`](crate::Sheet::sharp_when_small).
    pub sharp_when_small: bool,
    /// How many pixels at each side are not stretched, and how wide they are in the world. See
    /// [`Sheet::edge`](crate::Sheet::edge).
    pub edge: i32,
    pub edge_size: Fx,
}

impl Item {
    /// Moves all of it.
    fn go(&mut self, way: Vec2) {
        self.center = moved(self.center, way);
        match &mut self.look {
            Look::Particles(swarm) => {
                swarm.dots.iter_mut().for_each(|dot| dot.center = moved(dot.center, way));
            }
            Look::Ribbon(ribbon) => {
                ribbon.bends.iter_mut().for_each(|bend| bend.at = moved(bend.at, way));
            }
            Look::Shape { .. } | Look::Sprite(_) | Look::Text(_) => {}
            Look::Tiles(_) | Look::TileRow(_) => {}
        }
    }

    /// How high in the world the middle of a row of tiles is.
    fn row_height(&self) -> Option<Fx> {
        let Look::TileRow(height) = self.look else { return None };
        // `half` is half of a cell.
        let up = Fine::from(self.half.y) * Fine::ratio(height, 2);
        let place = Place { position: self.center, angle: self.angle, ..Place::default() };
        Some(place.point(Vec2::new(Fx::ZERO, up.to_fx())).y)
    }

    /// Goes to where the backdrop around it is.
    fn go_with(&mut self, moved: Option<Moved>) {
        if let Some(Moved { way, repeat }) = moved {
            self.go(way);
            self.repeat = repeat;
        }
    }

    /// Changes every color of it.
    fn recolor(&mut self, change: impl Fn(&mut Color)) {
        change(&mut self.color);
        match &mut self.look {
            Look::Shape { border_color, .. } => change(border_color),
            Look::Particles(swarm) => swarm.dots.iter_mut().for_each(|dot| change(&mut dot.color)),
            Look::Ribbon(ribbon) => change(&mut ribbon.end_color),
            // The outline and the shadow of a text are drawn as clear as its letters.
            Look::Sprite(_) | Look::Tiles(_) | Look::TileRow(_) | Look::Text(_) => {}
        }
    }

    fn dim(&mut self) {
        self.recolor(Color::dim);
        if let Look::Text(writing) = &mut self.look {
            writing.outline_color.dim();
            writing.shadow_color.dim();
        }
    }
}

/// What many items of a picture have in common, such as the name of a file. Each of these is kept
/// once and handed out again, so that making a picture does not ask for memory for every item
/// of it.
struct Shared<'a> {
    names: BTreeSet<Arc<str>>,
    /// Of the forms with straight sides, by the form and how it is mirrored.
    corners: BTreeMap<(u8, bool, bool), Arc<[Vec2]>>,
    sheets: SheetLookup<'a>,
}

impl<'a> Shared<'a> {
    fn new(sheets: &'a [Sheet]) -> Shared<'a> {
        Shared {
            names: BTreeSet::new(),
            corners: BTreeMap::new(),
            sheets: SheetLookup::new(sheets),
        }
    }

    fn name(&mut self, name: &str) -> Arc<str> {
        if let Some(known) = self.names.get(name) {
            return known.clone();
        }
        let new: Arc<str> = name.into();
        self.names.insert(new.clone());
        new
    }

    /// What [`Form::outline`] finds. Only a free form has corners of its own.
    fn outline(
        &mut self,
        form: Form,
        size: Vec2,
        points: &Points,
        scale: Vec2,
    ) -> (Vec2, Vec2, Arc<[Vec2]>) {
        let outline = || form.outline(size, points, scale);
        if form == Form::Free {
            let Outline { middle, size, corners } = outline();
            return (middle, size, corners.into());
        }
        let key = (form as u8, scale.x < Fx::ZERO, scale.y < Fx::ZERO);
        let corners = self.corners.entry(key).or_insert_with(|| outline().corners.into());
        (Vec2::ZERO, size, corners.clone())
    }

    /// The corners of the form of a swarm. All particles of an effect have the same ones, and
    /// a free form has no points here, so it has none. Shapes never read the key of a free
    /// form, so that key can hold the empty list that every free swarm shares.
    fn swarm_corners(&mut self, form: Form) -> Arc<[Vec2]> {
        if form == Form::Free {
            let key = (form as u8, false, false);
            return self.corners.entry(key).or_insert_with(|| Vec::new().into()).clone();
        }
        let one = Vec2::new(Fx::ONE, Fx::ONE);
        self.outline(form, one, &Points::default(), one).2
    }
}

impl Frame {
    fn new(sprite: &Sprite, blocks: &Blocks, is_mirrored: bool, shared: &mut Shared) -> Frame {
        let sheet = shared.sheets.get(&sprite.picture);
        let smooth = sheet.and_then(|sheet| sheet.smooth);
        Frame {
            picture: shared.name(&sprite.picture.0),
            columns: sheet.map_or(1, |sheet| sheet.columns),
            rows: sheet.map_or(1, |sheet| sheet.rows),
            number: sprite.frame,
            flip: sprite.flip != is_mirrored,
            smooth: smooth.unwrap_or(blocks.game.smooth_pictures),
            sharp_when_small: sheet.is_some_and(|sheet| sheet.sharp_when_small),
            edge: sheet.map_or(0, |sheet| sheet.edge),
            edge_size: sheet.map_or(Fx::ZERO, |sheet| sheet.edge_size),
        }
    }

    fn of_mark(picture: &str, number: i32, blocks: &Blocks, shared: &mut Shared) -> Frame {
        let sprite = Sprite { picture: picture.into(), frame: number, ..Sprite::default() };
        Frame::new(&sprite, blocks, false, shared)
    }
}

impl Painted {
    fn new(id: EntityId, tiles: &Tiles, blocks: &Blocks, shared: &mut Shared) -> Painted {
        let (place, size) = tiles.grid(&blocks.objects.place(blocks.place, id));
        let sprite = Sprite { picture: tiles.picture.clone(), ..Sprite::default() };
        let sheet = shared.sheets.get(&tiles.picture);
        let is_sorted = blocks.drawing.get(id).is_some_and(|drawing| drawing.by_height);
        // A backdrop is nothing to walk around in, and its rows could not repeat.
        let layer = Layer::around(id, blocks.objects, blocks.place, blocks.backdrop);
        Painted {
            frame: Frame::new(&sprite, blocks, false, shared),
            cells: tiles.cells.clone(),
            swaps: sheet.map_or_else(Vec::new, |sheet| sheet.swaps(tiles.age)),
            important: sheet
                .map_or_else(Vec::new, |sheet| sheet.important.iter().copied().collect()),
            map_colors: sheet.map_or_else(Vec::new, |sheet| {
                sheet.map_colors.iter().map(|(number, color)| (*number, *color)).collect()
            }),
            grid: sheet.map_or(Grid::Square, |sheet| sheet.grid),
            ground: sheet.and_then(|sheet| sheet.ground),
            by_row: tiles.by_row && is_sorted && layer.is_none(),
            place,
            size,
        }
    }

    /// A place in the map that is close to `middle`, or its corner if that is close enough. It
    /// comes as the way there from the corner, in [`Quarters`] of a cell, and as where it is in
    /// the world.
    ///
    /// Whoever draws with fewer digits counts from there. Cells far away from the corner would
    /// not be exactly next to each other otherwise.
    pub fn start_near(&self, middle: Vec2) -> (Quarters, Vec2) {
        /// This many cells to a side can still be drawn exactly.
        const CLOSE: i64 = 1024;
        let cells = self.cell_at(middle).map(|at| at / CLOSE * CLOSE);
        if cells == [0; 2] {
            return ([0; 2], self.place.position);
        }
        let [x, y] = cells.map(|cells| Fine::ratio(cells, 1));
        let inner = Fine2::new(x * self.size.x.into(), y * self.size.y.into());
        (cells.map(|cells| cells * 4), self.place.point(inner.to_vec()))
    }

    /// Without the chunks that are not in `sight`, so that whoever draws it, also through a
    /// pipe, only gets what can be seen.
    fn seen(mut self, sight: Option<&Area>) -> Painted {
        let Some(area) = sight else { return self };
        // Tiles stick into the view from further away, the tall ones over a ground most of all.
        // One can be turned or lie on its side, so its long side counts both ways.
        let scaled = |size: Fx, scale: Fx| size.saturating_mul(scale);
        let across = scaled(self.size.x, self.place.scale.x);
        let longest = across.max(scaled(self.size.y, self.place.scale.y));
        let cells = if self.ground.is_some() { TALLEST } else { 1 };
        let far = longest.saturating_mul(Fx::int(i32::try_from(cells).unwrap_or(i32::MAX)));
        let Area { from, to } = area.wider(far);
        let [low, high] = box_of(self.grid, &self.place, self.size, [from, to]);
        self.cells = self.cells.only(low, high);
        self
    }

    /// The part of the world that it can fill, or nothing without tiles.
    fn area(&self) -> Option<Area> {
        let [[left, bottom], [right, top]] = self.grid.room(self.cells.room()?);
        let more = if self.ground.is_some() { TALLEST * 4 } else { 0 };
        let (across, up) = ([left - more, right + more], [bottom - more, top + more]);
        let corners = across.into_iter().flat_map(|x| up.map(|y| [x, y]));
        Area::around(corners.map(|corner| {
            let [x, y] = corner.map(|at| Fine::ratio(at, 4));
            let inner = Fine2::new(x * self.size.x.into(), y * self.size.y.into());
            self.place.point(inner.to_vec())
        }))
    }

    /// Whether no screen has the pixels to show the cells one by one, in a view that is this
    /// high in the world and takes this share of the height of the window. The painter draws
    /// the map as one flat chart from 2 pixels per cell down.
    fn is_only_a_chart(&self, height: Fx, share: Fx) -> bool {
        let side = |size: Fx, scale: Fx| length(size.saturating_mul(scale));
        let narrow = side(self.size.x, self.place.scale.x);
        let narrow = narrow.min(side(self.size.y, self.place.scale.y));
        height >= narrow.saturating_mul(share).saturating_mul(Fx::int(MOST_PIXEL_ROWS / 2))
    }

    /// The heights of its rows, if each of them stands by itself. Those that nobody can see in
    /// `sight` are left out.
    fn rows(&self, sight: Option<&Area>) -> impl Iterator<Item = i64> {
        let bounds = if self.by_row { self.cells.bounds() } else { None };
        let [low, high] = bounds.map_or([[0, 0], [0, -1]], |bounds| self.grid.room(bounds));
        // From the middle of the lowest cells to that of the highest.
        let (mut low, mut high) = (low[1] + 2, high[1] - 2);
        if let Some(Area { from, to }) = sight.filter(|_| self.by_row) {
            let corners = [*from, *to, Vec2::new(from.x, to.y), Vec2::new(to.x, from.y)];
            let seen = corners.map(|corner| self.cell_at(corner)[1]);
            let [least, most] = [seen.iter().min(), seen.iter().max()].map(|it| *it.unwrap_or(&0));
            low = low.max((least - TALLEST).saturating_mul(4));
            high = high.min((most + TALLEST).saturating_mul(4));
        }
        (low..=high).filter(|height| self.grid.row(*height).is_some())
    }

    /// How many cells a place in the world is to the right of the corner of the map, and how many
    /// it is up.
    fn cell_at(&self, at: Vec2) -> [i64; 2] {
        let along = Fine2::from(self.place.angle.direction());
        let way = Fine2::from(distance(self.place.position, at)).turned_back(along);
        let size = Vec2::new(
            self.size.x.saturating_mul(self.place.scale.x),
            self.size.y.saturating_mul(self.place.scale.y),
        );
        [way.x.over(size.x.into()), way.y.over(size.y.into())].map(|at| i64::from(at.floor()))
    }
}

impl Swarm {
    /// That of an object which is there, also of what is outside of the view.
    pub fn of(blocks: &Blocks, id: EntityId) -> Option<Swarm> {
        let (spot, around) = Spot::of(id, blocks.objects, blocks.place, blocks.overlay);
        let particles = blocks.particles.get(id)?;
        Some(Swarm::new(particles, (&spot, &around), None, blocks, &mut Shared::new(blocks.sheets)))
    }

    /// `at` is where the object is, and the place of the menu that it belongs to. It has no
    /// dots if none of them can be in `sight`.
    fn new(
        particles: &Particles,
        at: (&Spot, &Place),
        sight: Option<&Area>,
        blocks: &Blocks,
        shared: &mut Shared,
    ) -> Swarm {
        let frame = (!particles.picture.0.is_empty()).then(|| {
            let sprite = Sprite { picture: particles.picture.clone(), ..Sprite::default() };
            Frame::new(&sprite, blocks, false, shared)
        });
        let corners = shared.swarm_corners(particles.form);
        let soft = particles.soft.clamp(Fx::ZERO, Fx::ONE);
        let is_seen = sight.is_none_or(|sight| particles.can_reach(at.0, sight));
        let mut dots = if is_seen { particles.dots(at.0, at.1) } else { Vec::new() };
        if blocks.settings.particles < Fx::ONE {
            dots.retain(|dot| is_among(dot.number, blocks.settings.particles));
        }
        Swarm { frame, form: particles.form, corners, soft, dots }
    }
}

/// Whether the particle with this number is still drawn if only a `part` of all is. It is the
/// same one in every tick, and the ones that are left are spread evenly.
fn is_among(number: u32, part: Fx) -> bool {
    // The golden ratio puts every number as far as possible from those before it.
    let place = number.wrapping_mul(0x9E37_79B9) >> 16;
    i64::from(place) < part.raw()
}

/// The texts that show what a player typed, rather than a word of the game.
fn typed_texts(blocks: &Blocks) -> BTreeSet<EntityId> {
    let mut ids = BTreeSet::new();
    for (_, entry) in blocks.entry.iter() {
        if !entry.text.is_empty()
            && let Some(id) = entry.value_text
        {
            ids.insert(id);
        }
    }
    ids
}

/// What a text says in the language of the player.
fn words_of<'a>(
    id: EntityId,
    text: &'a Text,
    blocks: &'a Blocks,
    typed: &BTreeSet<EntityId>,
) -> Cow<'a, str> {
    // What a player types is not a word of the game, even if it says the same.
    match typed.contains(&id) {
        true => Cow::Borrowed(text.text.as_str()),
        false => blocks.scenes.in_language(&text.text, &blocks.settings.language),
    }
}

/// No letter of these words is further away from the place of the text than this, in heights of a
/// capital letter. Only the program that draws it knows its font, so this takes the widest letters
/// and the highest lines that there are.
pub fn longest(words: &str) -> i32 {
    /// What one byte of a text can add, and what a picture or the name of a key can.
    const LETTER: u32 = 3;
    const MARK: u32 = 100;
    let marks = (words.matches('{').count() as u32).saturating_mul(MARK);
    let letters = (words.len() as u32).saturating_add(1).saturating_mul(LETTER);
    i32::try_from(letters.saturating_add(marks)).unwrap_or(i32::MAX)
}

/// How far from its place a text can be seen.
fn reach_of(text: &Text, words: &str) -> Vec2 {
    // The height of the letters goes along with the scale of the place, and so does their width.
    let far = length(text.size).saturating_mul(Fx::int(longest(words)));
    let [x, y] =
        [text.shadow.x, text.shadow.y].map(|at| length(at).saturating_add(length(text.outline)));
    Vec2::new(x, far.saturating_add(y))
}

impl Writing {
    fn new(
        id: EntityId,
        text: &Text,
        words: &str,
        place: &Place,
        blocks: &Blocks,
        shared: &mut Shared,
    ) -> Writing {
        let scale = line_scale(place);
        // What a text says is seldom said by another one, so it is not looked up.
        let font = shared.name(&text.font.0);
        let picture = |piece: &Piece| match piece {
            Piece::Picture(name, number) => Some(Frame::of_mark(name, *number, blocks, shared)),
            _ => None,
        };
        // How many letters the text has. It is kept from one tick to the next, so it is
        // worked out again only where the text may have changed since.
        let all = blocks.tally.kept(blocks.text, id).unwrap_or_else(|| letters(&text.text));
        let is_over = text.speed <= Fx::ZERO || text.shown >= all;
        Writing {
            text: words.into(),
            font,
            align: text.align,
            vertical: text.vertical,
            outline: text.outline.saturating_mul(scale),
            outline_color: text.outline_color,
            shadow: Vec2::new(
                text.shadow.x.saturating_mul(scale),
                text.shadow.y.saturating_mul(scale),
            ),
            shadow_color: text.shadow_color,
            shown: (!is_over).then(|| same_part(text, words, all)),
            pictures: pieces(words).iter().filter_map(picture).collect(),
            shrinks: text.shrinks,
        }
    }
}

/// Whether two strings are the same one in memory, and not only the same letters.
fn same_string(one: &str, other: &str) -> bool {
    one.len() == other.len() && one.as_ptr() == other.as_ptr()
}

/// How many letters of the translated words are there when a text appears letter by letter.
/// It takes as long as in the language of the game, which is the one that rules wait for.
/// `all` is how many letters the text of the game has, already worked out by the caller.
fn same_part(text: &Text, words: &str, all: Fx) -> u32 {
    // The same words are the same string, and need no count of their own.
    let new = if same_string(words, &text.text) { all } else { letters(words) };
    // As in [`Text::letters_shown`], with the count that is already worked out.
    let shown = if text.speed <= Fx::ZERO { all } else { text.shown.min(all) };
    let shown = u64::from(shown.floor().max(0) as u32);
    let [all, new] = [all, new].map(|count| count.floor().max(1) as u64);
    (shown * new / all) as u32
}

/// How much wider lines get. They follow the smaller side, so that they have the same
/// width everywhere.
pub(crate) fn line_scale(place: &Place) -> Fx {
    length(place.scale.x).min(length(place.scale.y))
}

/// Which part of everything a picture shows.
#[derive(Clone, Copy)]
enum Shown<'a> {
    /// Also what belongs to players who are not there, to make the game.
    All,
    /// The same of these objects alone.
    Only(&'a BTreeSet<EntityId>),
    /// Everything there is to see for somebody who has the whole window.
    Whole,
    /// The world as one of these views has it.
    World(&'a [View]),
    /// The overlays that lie in the same part of the window.
    Overlays(&'a [View]),
}

impl Shown<'_> {
    /// Known without looking at the object, which saves going through the places of all
    /// others.
    fn leaves_out(self, object: EntityId) -> bool {
        matches!(self, Shown::Only(objects) if !objects.contains(&object))
    }

    fn has(self, blocks: &Blocks, view: &View, object: EntityId) -> bool {
        match self {
            Shown::All => return true,
            Shown::Only(objects) => return objects.contains(&object),
            _ => {}
        }
        let overlay = player_of_overlay(blocks, object);
        if overlay.is_some_and(|player| Cameras::of(blocks).is_for_nobody(player)) {
            return false;
        }
        match (self, overlay) {
            (Shown::All, _) | (Shown::Whole, Some(_)) => true,
            (Shown::Whole, None) => !is_for_another(blocks, view, &[], object),
            (Shown::World(views), None) => !is_for_another(blocks, view, views, object),
            (Shown::Overlays(views), Some(player)) => {
                own_view(views, player).map_or(0, |view| view.player) == view.player
            }
            (Shown::World(_), Some(_)) | (Shown::Overlays(_), None) | (Shown::Only(_), _) => false,
        }
    }
}

/// What can be seen of the world. Everything can if `area` is nothing.
struct Sight<'a> {
    blocks: &'a Blocks<'a>,
    area: Option<Area>,
    /// The middle of the view, which backdrops follow.
    center: Vec2,
}

impl Sight<'_> {
    /// Whether an object can be seen that fills this part of the world. It is sometimes wrong if
    /// it says yes, but never if it says no. Most objects of a large world are far away, so this
    /// has to be much less work than to find out what they look like.
    fn has(&self, id: EntityId, own: &Area) -> bool {
        let Some(area) = self.area.filter(|area| !area.meets(own)) else { return true };
        // A backdrop is drawn somewhere else than where its object is.
        let moved = backdrop_around(self.blocks, id, self.center);
        moved.is_some_and(|moved| moved.sight(area).is_none_or(|area| area.meets(own)))
    }

    /// The same for what is at most this far away from the place of the object, before the scale
    /// of the place.
    fn has_around(&self, id: EntityId, place: &Place, far: Vec2) -> bool {
        let along = |far: Fx, scale: Fx| length(far).saturating_mul(length(scale));
        let far = along(far.x, place.scale.x).saturating_add(along(far.y, place.scale.y));
        self.has(id, &Area { from: place.position, to: place.position }.wider(far))
    }
}

impl Picture {
    pub fn new(blocks: &Blocks) -> Picture {
        Picture::of(blocks, &Cameras::of(blocks).views()[0].all_over(), Shown::All, None)
    }

    /// What there is of these objects alone, for a program that moves some of them and keeps
    /// the picture of all others.
    pub fn of_objects(blocks: &Blocks, ids: &BTreeSet<EntityId>) -> Picture {
        Picture::of(blocks, &Cameras::of(blocks).views()[0].all_over(), Shown::Only(ids), None)
    }

    /// What a window of this shape can show. See
    /// [`Project::pictures_in`](crate::Project::pictures_in).
    pub fn in_window(blocks: &Blocks, window: u16) -> Vec<Picture> {
        let views = Cameras::of(blocks).views();
        if let [view] = &views[..] {
            return Vec::from([Picture::of(blocks, view, Shown::Whole, Some(window))]);
        }
        let world = views.iter().map(|view| (*view, Shown::World(&views)));
        // They lie over all that is seen of the world, also over a small map.
        let own = views.iter().filter(|view| view.player != 0 && !view.is_small).copied();
        let overlays = own.chain([views[0].all_over()]).map(|view| (view, Shown::Overlays(&views)));
        let all = world.chain(overlays);
        all.map(|(view, shown)| Picture::of(blocks, &view, shown, Some(window))).collect()
    }

    /// What the window cannot show is left out if it is known.
    fn of(blocks: &Blocks, view: &View, shown: Shown, window: Option<u16>) -> Picture {
        let (center, camera) = (view.center, camera_of(blocks, view));
        let sight = window.map(|window| view.sight(window, camera.shaking));
        let sight = Sight { blocks, area: sight, center };
        let place_of = |id| blocks.objects.place(blocks.place, id);
        let ranking = Ranking::of(blocks);
        let is_shown = |id: EntityId| shown.has(blocks, view, id);
        let mut shared = Shared::new(blocks.sheets);
        let mut items: Vec<(i32, Item)> = Vec::new();
        for (id, shape) in blocks.shape.iter().filter(|(id, _)| !shown.leaves_out(*id)) {
            let place = place_of(id);
            let is_free = shape.form == Form::Free;
            let far = if is_free { shape.points.furthest() } else { shape.size };
            if !sight.has_around(id, &place, far) || !is_shown(id) {
                continue;
            }
            let scale = line_scale(&place);
            let (middle, size, corners) =
                shared.outline(shape.form, shape.size, &shape.points, place.scale);
            let look = Look::Shape {
                form: shape.form,
                corners,
                corner: shape.corner.saturating_mul(scale),
                border: shape.border.saturating_mul(scale),
                border_color: shape.border_color,
            };
            let center = place.point(middle);
            let item = Item { glow: shape.glow, ..item(id, &place, size, shape.color, look) };
            items.push((shape.order, Item { center, ..item }));
        }
        for (id, sprite) in blocks.sprite.iter().filter(|(id, _)| !shown.leaves_out(*id)) {
            let place = place_of(id);
            if !sight.has_around(id, &place, sprite.size) || !is_shown(id) {
                continue;
            }
            let mut frame = Frame::new(sprite, blocks, place.scale.x < Fx::ZERO, &mut shared);
            frame.edge_size = frame.edge_size.saturating_mul(line_scale(&place));
            let look = Look::Sprite(frame);
            let item = item(id, &place, sprite.size, sprite.color, look);
            items.push((sprite.order, Item { glow: sprite.glow, ..item }));
        }
        let maps = blocks.tiles.iter().filter(|(_, tiles)| !tiles.cells.is_empty());
        for (id, tiles) in maps.filter(|(id, _)| is_shown(*id)) {
            let painted = Painted::new(id, tiles, blocks, &mut shared);
            if painted.area().is_none_or(|area| !sight.has(id, &area)) {
                continue;
            }
            // Where the map itself is looked at. A backdrop that repeats shows all of itself.
            let looked_at = match backdrop_around(blocks, id, center) {
                Some(moved) => sight.area.and_then(|area| moved.sight(area)),
                None => sight.area,
            };
            let painted = painted.seen(looked_at.as_ref());
            let (place, size) = tiles.grid(&place_of(id));
            let item = |look| (tiles.order, item(id, &place, size, tiles.color, look));
            let rows = painted.rows(sight.area.as_ref());
            // A chart goes behind the furthest row, and the other rows draw nothing then. A
            // large map in a small corner has thousands of them.
            if window.is_some() && painted.is_only_a_chart(camera.height, view.share_of_height()) {
                items.extend(rows.last().map(|row| item(Look::TileRow(row))));
            } else {
                items.extend(rows.map(|row| item(Look::TileRow(row))));
            }
            items.push(item(Look::Tiles(Box::new(painted))));
        }
        let typed = typed_texts(blocks);
        for (id, text) in blocks.text.iter().filter(|(id, _)| !shown.leaves_out(*id)) {
            let place = place_of(id);
            let words = words_of(id, text, blocks, &typed);
            if !sight.has_around(id, &place, reach_of(text, &words)) || !is_shown(id) {
                continue;
            }
            let size = Vec2::new(text.width, text.size);
            let writing = Writing::new(id, text, &words, &place, blocks, &mut shared);
            let look = Look::Text(Box::new(writing));
            let item = item(id, &place, size, text.color, look);
            items.push((text.order, Item { glow: text.glow, ..item }));
        }
        let mut swarm_of = |id, particles: &Particles, at: (Spot, Place), moved: Option<Moved>| {
            let sight = match moved {
                Some(moved) => sight.area.and_then(|sight| moved.sight(sight)),
                None => sight.area,
            };
            let swarm = Swarm::new(particles, (&at.0, &at.1), sight.as_ref(), blocks, &mut shared);
            let item =
                item(id, &place_of(id), Vec2::ZERO, Color::WHITE, Look::Particles(Box::new(swarm)));
            (particles.order, Item { glow: particles.glow, ..item })
        };
        for (id, particles) in blocks.particles.iter().filter(|(id, _)| is_shown(*id)) {
            let at = Spot::of(id, blocks.objects, blocks.place, blocks.overlay);
            items.push(swarm_of(id, particles, at, backdrop_around(blocks, id, center)));
        }
        for (id, rope) in blocks.rope.iter().filter(|(id, _)| is_shown(*id)) {
            let Some(bends) = rope.bends(id, blocks) else { continue };
            let area = Area::around(bends.iter().map(|bend| bend.at));
            if area.is_none_or(|area| !sight.has(id, &area.wider(bends[0].half))) {
                continue;
            }
            let ribbon = Ribbon { bends, end_color: rope.color, is_trail: false };
            let item = item(id, &place_of(id), Vec2::ZERO, rope.color, Look::Ribbon(ribbon));
            items.push((rope.order, item));
        }
        for (id, line) in blocks.line.iter().filter(|(id, _)| is_shown(*id)) {
            let Some(bends) = line.bends(id, blocks) else { continue };
            let area = Area::around(bends.iter().map(|bend| bend.at));
            if area.is_none_or(|area| !sight.has(id, &area.wider(bends[0].half))) {
                continue;
            }
            let ribbon = Ribbon { bends, end_color: line.color, is_trail: false };
            let item = item(id, &place_of(id), Vec2::ZERO, line.color, Look::Ribbon(ribbon));
            items.push((line.order, Item { glow: line.glow, ..item }));
        }
        let trail_of = |id, trail: &Trail, around: Place| {
            let look = Look::Ribbon(trail.ribbon(&around));
            let item = item(id, &Place::default(), Vec2::ZERO, trail.color, look);
            (trail.order, Item { glow: trail.glow, ..item })
        };
        let trails = blocks.trail.iter().filter(|(_, trail)| !trail.is_gone());
        for (id, trail) in trails.filter(|(id, _)| is_shown(*id)) {
            let (_, around) = Spot::of(id, blocks.objects, blocks.place, blocks.overlay);
            if trail.area(&around).is_some_and(|area| sight.has(id, &area)) {
                items.push(trail_of(id, trail, around));
            }
        }
        for (_, item) in &mut items {
            item.go_with(backdrop_around(blocks, item.object, center));
        }
        // What is left of objects that are gone knows its backdrop itself.
        for (id, Left { it, layer }) in blocks.loose.particles().filter(|(id, _)| is_shown(*id)) {
            let moved = layer.as_ref().map(|layer| layer.moved(center));
            let (order, mut item) = swarm_of(id, it, (Spot::nowhere(), Place::default()), moved);
            item.go_with(moved);
            items.push((order, item));
        }
        for (id, Left { it, layer }) in blocks.loose.trails().filter(|(id, _)| is_shown(*id)) {
            let area = it.area(&Place::default());
            // In a backdrop it is somewhere else, and there are never many of these.
            if layer.is_none() && area.is_none_or(|area| !sight.has(id, &area)) {
                continue;
            }
            let (order, mut item) = trail_of(id, it, Place::default());
            item.go_with(layer.as_ref().map(|layer| layer.moved(center)));
            items.push((order, item));
        }
        if blocks.tween.iter().next().is_some() {
            for (_, item) in &mut items {
                let object = item.object;
                item.recolor(|color| tint(blocks.tween, blocks.objects, object, color));
            }
        }
        let showing = Showing::of(blocks);
        if showing.is_needed() {
            items.retain(|(_, item)| !showing.is_hidden(item.object));
            for (_, item) in &mut items {
                item.area = showing.area(item.object);
                item.stays = showing.stays_visible(item.object);
            }
        }
        if blocks.overlay.iter().next().is_some() {
            for (_, item) in items.iter_mut().filter(|(_, item)| is_dim(blocks, item.object)) {
                item.dim();
            }
        }
        let height = |object| overlay_around(blocks, object).map(Overlay::height_on_screen);
        if blocks.overlay.iter().next().is_some() || blocks.drawing.iter().next().is_some() {
            items.sort_by_cached_key(|(order, item)| {
                let rank = ranking.rank(item.object, *order, item.row_height());
                rank.in_overlay(height(item.object))
            });
        } else {
            // Objects with the same order keep the order of their ids. An item is large, so only
            // the keys are sorted, and then each item moves once.
            items.sort_by_cached_key(|(order, item)| (*order, item.object));
        }
        let mut items: Vec<Item> = items.into_iter().map(|(_, item)| item).collect();
        let is_clear = matches!(shown, Shown::Overlays(_));
        let shaken = if is_clear { Vec2::ZERO } else { shaken(blocks, &camera) };
        if shaken != Vec2::ZERO {
            // What the camera takes along has a fixed place on the screen.
            for item in items.iter_mut().filter(|item| is_in_camera(blocks, view, item.object)) {
                let is_left = match item.look {
                    Look::Particles(_) => stays_in_world(blocks, item.object),
                    Look::Ribbon(Ribbon { is_trail: true, .. }) => {
                        overlay_around(blocks, item.object).is_none()
                    }
                    _ => false,
                };
                if !is_left {
                    item.go(shaken);
                }
                item.area = item.area.map(|Area { from, to }| Area {
                    from: moved(from, shaken),
                    to: moved(to, shaken),
                });
            }
        }
        Picture {
            part: view.part(),
            is_clear,
            player: view.player,
            center: moved(center, shaken),
            height: camera.height,
            background: camera.background,
            bloom: camera.bloom.saturating_mul(blocks.settings.bloom.max(Fx::ZERO)),
            hard_edges: !blocks.settings.smooth_edges,
            items,
            marks: if is_clear { Vec::new() } else { blocks.debug.marks().to_vec() },
        }
    }
}

/// Whether the particles of an object that goes along with the camera stay behind in the
/// world, such as rain.
fn stays_in_world(blocks: &Blocks, object: EntityId) -> bool {
    let is_left = blocks.particles.get(object).is_none_or(|particles| !particles.follows);
    is_left && overlay_around(blocks, object).is_none()
}

fn is_in_camera(blocks: &Blocks, view: &View, object: EntityId) -> bool {
    overlay_around(blocks, object).is_some()
        || view.camera.is_some_and(|camera| is_inside(blocks, object, camera))
}

/// Whether an object is inside of a camera that is not the one of this view, but has a view of
/// its own or would have one if its player was there.
fn is_for_another(blocks: &Blocks, view: &View, views: &[View], object: EntityId) -> bool {
    blocks.camera.iter().any(|(id, camera)| {
        let has_view = || views.iter().any(|view| view.camera == Some(id));
        let is_own = camera.player != 0 || camera.is_small() || has_view();
        is_own && view.camera != Some(id) && is_inside(blocks, object, id)
    })
}

/// Whether an object is this camera, or inside of it.
fn is_inside(blocks: &Blocks, object: EntityId, camera: EntityId) -> bool {
    object == camera || blocks.objects.parents(object).any(|outer| outer == camera)
}

/// An item that is `size` large before the scale of its place.
fn item(object: EntityId, place: &Place, size: Vec2, color: Color, look: Look) -> Item {
    let half = |size: Fx, scale: Fx| length(size.saturating_mul(scale)) * Fx::ratio(1, 2);
    let half = Vec2::new(half(size.x, place.scale.x), half(size.y, place.scale.y));
    let (center, angle, glow) = (place.position, place.angle, Fx::ZERO);
    let (area, repeat, stays) = (None, Vec2::ZERO, false);
    Item { object, center, angle, half, color, glow, look, area, repeat, stays }
}

/// Without the sign. Unlike [`Fx::abs`], it works for every number, also for
/// [`Fx::MIN`].
pub(crate) fn length(value: Fx) -> Fx {
    value.max(-Fx::MAX).abs()
}

#[cfg(test)]
mod tests {
    use alloc::borrow::ToOwned;
    use alloc::format;

    use lindworm_sim::fx;

    use super::*;
    use crate::sprite::sheet_of;
    use crate::{Game, Project, Scene};

    /// The way `same_part` worked before the count was given: every string is read again.
    fn same_part_reading_everything(text: &Text, words: &str) -> u32 {
        let [all, new] =
            [text.text.as_str(), words].map(|words| letters(words).floor().max(1) as u64);
        (u64::from(text.letters_shown()) * new / all) as u32
    }

    #[test]
    fn the_part_of_the_words_is_the_same_with_a_count_given() {
        for speed in [fx!(-1), Fx::ZERO, fx!(1), fx!(30), Fx::MAX] {
            for shown in [Fx::MIN, fx!(-1), Fx::ZERO, fx!(0.5), fx!(1), fx!(5), Fx::MAX] {
                for words in ["", "a", "abc", "{#ff5555}a{#}", "ö"] {
                    let text = Text { text: words.to_owned(), speed, shown, ..Text::default() };
                    let all = letters(&text.text);
                    // The count that is given is the one the text has, and the words are
                    // another string, the same one in memory, and the text itself.
                    let other = words.to_owned();
                    for asked in [words, text.text.as_str(), other.as_str()] {
                        assert_eq!(
                            same_part(&text, asked, all),
                            same_part_reading_everything(&text, asked),
                            "speed {speed:?} shown {shown:?} words {words:?}"
                        );
                    }
                    // Whether the text is over is the same question as is_over asks.
                    assert_eq!(
                        text.speed <= Fx::ZERO || text.shown >= all,
                        text.is_over(),
                        "speed {speed:?} shown {shown:?} words {words:?}"
                    );
                }
            }
        }
    }

    lindworm::project! {
        components {}
        systems {}
    }

    fn linear_frame(sprite: &Sprite, blocks: &Blocks, shared: &mut Shared) -> Frame {
        let sheet = sheet_of(blocks.sheets, &sprite.picture);
        let smooth = sheet.and_then(|sheet| sheet.smooth);
        Frame {
            picture: shared.name(&sprite.picture.0),
            columns: sheet.map_or(1, |sheet| sheet.columns),
            rows: sheet.map_or(1, |sheet| sheet.rows),
            number: sprite.frame,
            flip: sprite.flip,
            smooth: smooth.unwrap_or(blocks.game.smooth_pictures),
            sharp_when_small: sheet.is_some_and(|sheet| sheet.sharp_when_small),
            edge: sheet.map_or(0, |sheet| sheet.edge),
            edge_size: sheet.map_or(Fx::ZERO, |sheet| sheet.edge_size),
        }
    }

    #[test]
    fn frames_match_linear_lookup() {
        let sheets: Vec<_> = (0..12)
            .map(|number| Sheet {
                columns: number % 4 + 1,
                rows: 2,
                smooth: Some(true),
                sharp_when_small: true,
                edge: 3,
                edge_size: Fx::ONE,
                ..Sheet::new(&format!("sheet-{number}.png"))
            })
            .chain([Sheet { columns: 4, ..Sheet::new("sheet-0.png") }])
            .collect();
        let mut world = World::new(0, &Scene { sheets, ..Scene::default() });
        for number in 0..24 {
            let id = world.objects.add("Thing");
            world.place.set(id, Place::default());
            let name = if number % 5 == 0 {
                "missing.png".to_owned()
            } else {
                format!("sheet-{}.png", number % 12)
            };
            world.sprite.set(
                id,
                Sprite { picture: name.as_str().into(), frame: number, ..Sprite::default() },
            );
        }
        let blocks = world.blocks();
        let picture = Picture::new(&blocks);
        let frames: BTreeMap<_, _> = picture
            .items
            .iter()
            .filter_map(|item| match &item.look {
                Look::Sprite(frame) => Some((item.object, frame)),
                _ => None,
            })
            .collect();
        let mut shared = Shared::new(blocks.sheets);
        for (id, sprite) in blocks.sprite.iter() {
            let expected = linear_frame(sprite, &blocks, &mut shared);
            assert_eq!(frames.get(&id).copied(), Some(&expected));
        }
    }
}
