//! Ways around walls, and the objects that walk them.
//!
//! The walls follow from the maps and the colliders that stand still. What ways are searched in
//! is made from them before it is used, and kept until they change. It is no part of the state:
//! a copy of a world has the same ways with it and without it.

mod arcs;
mod chunk;
mod follow;
mod graph;
mod grounds;
mod lattice;
mod links;
mod obstacles;
mod pathfinder;
mod search;
mod side;
mod walls;

use alloc::collections::BTreeSet;
use alloc::sync::Arc;
use alloc::vec::Vec;

use lindworm_sim::{EntityId, Fx, Table, Vec2, Watch};

use self::arcs::{Flight, Profile, flights};
pub use self::follow::{AtEnd, Follower, Track};
use self::graph::Graph;
use self::grounds::{Ground, ground_for, grounds_of};
use self::lattice::{Lattice, Node};
use self::links::{Links, Reach};
use self::obstacles::{Class, Land, Obstacles};
pub use self::pathfinder::{Others, Pathfinder, Walk};
pub use self::search::End as RouteEnd;
use self::search::Search;
use self::side::Side;
use self::walls::{Key, SIDE, Walls, taken};
use crate::physics::{Inside, Marks};
use crate::rebuild::Rebuild;
use crate::{
    Body, Collider, Hinge, Line, Objects, Overlay, Pin, Place, Project, Rail, Sheet, Tiles,
};

/// Without a map, the cells are this wide.
const WITHOUT_MAP: Fx = Fx::ratio(1, 2);
/// Ways that nobody asked for in this many ticks are forgotten.
const PATIENCE: u32 = 600;

/// The parts of a world that ways are made from, and what is made from them.
pub struct Routing<'a> {
    pub objects: &'a mut Objects,
    pub place: &'a mut Table<Place>,
    pub collider: &'a mut Table<Collider>,
    pub body: &'a mut Table<Body>,
    pub hinge: &'a mut Table<Hinge>,
    pub rail: &'a mut Table<Rail>,
    pub tiles: &'a mut Table<Tiles>,
    pub pathfinder: &'a mut Table<Pathfinder>,
    pub follower: &'a mut Table<Follower>,
    pub track: &'a mut Table<Track>,
    pub line: &'a mut Table<Line>,
    pub overlay: &'a mut Table<Overlay>,
    pub pin: &'a mut Table<Pin>,
    pub sheets: &'a [Sheet],
    pub ways: &'a mut Ways,
    pub tick: u32,
    /// For how many steps ways may be searched in a tick. 0 is no limit.
    pub steps: u32,
}

/// What ways are searched in. Copies share it.
#[derive(Clone, Default)]
pub struct Ways {
    made: Arc<Made>,
}

/// A new one knows nothing about the world.
impl Rebuild for Ways {
    fn rebuilt(&self) -> Ways {
        Ways::default()
    }
}

#[derive(Clone, Default)]
struct Made {
    /// The grids that ways go over, which the walls and the ways below name by their place
    /// here.
    grounds: Vec<Ground>,
    /// Notes what changes, so that only that is looked at again.
    watch: Watch,
    inside: Inside,
    /// Who had a walker or a part of a menu, which keeps a collider from being a wall.
    members: [Vec<u64>; 4],
    classes: Vec<Obstacles>,
    kinds: Vec<Kind>,
    jumpers: Vec<Jumpers>,
}

/// The ways of jumpers of one class, size and strength, in a game seen from the side.
#[derive(Clone)]
struct Jumpers {
    ground: u32,
    class: Class,
    profile: Profile,
    flights: Arc<Vec<Flight>>,
    reach: Arc<Reach>,
    links: Arc<Links>,
    /// The tick when somebody last asked for it.
    used: u32,
}

/// The ways of walkers of one class and size.
#[derive(Clone)]
struct Kind {
    ground: u32,
    class: Class,
    size: u32,
    graph: Graph,
    /// The tick when somebody last asked for it.
    used: u32,
}

/// A way that rules asked for.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Route {
    /// Where to walk, one after the other. The last one is the goal.
    pub points: Vec<Vec2>,
    pub end: RouteEnd,
}

impl Route {
    /// How far it is from `from` over all of its points.
    pub fn length(&self, from: Vec2) -> Fx {
        let mut at = from;
        let mut length = Fx::ZERO;
        for point in &self.points {
            length = length.saturating_add((*point - at).length());
            at = *point;
        }
        length
    }
}

/// Everything that says how wide a walker is and what it meets.
#[derive(Clone, PartialEq)]
pub struct Shape {
    pub class: Class,
    /// Its width in the world.
    pub width: Fx,
}

impl Shape {
    /// The shape of a walker with this width, or with that of its collider.
    pub fn of(width: Fx, collider: Option<&Collider>, place: &Place) -> Shape {
        let Some(collider) = collider else {
            return Shape { class: Class::default(), width };
        };
        let class = Class { layers: collider.layers.clone(), meets: collider.meets.clone() };
        let width = if width > Fx::ZERO {
            width
        } else {
            let [x, y] = [
                collider.size.x.saturating_mul(place.scale.x),
                collider.size.y.saturating_mul(place.scale.y),
            ]
            .map(|side| side.max(side.saturating_mul(-Fx::ONE)));
            x.max(y)
        };
        Shape { class, width }
    }
}

impl Routing<'_> {
    fn land(&self) -> Land<'_> {
        Land {
            objects: self.objects,
            place: self.place,
            collider: self.collider,
            body: self.body,
            hinge: self.hinge,
            rail: self.rail,
            tiles: self.tiles,
            sheets: self.sheets,
            pathfinder: self.pathfinder,
            follower: self.follower,
            overlay: self.overlay,
            pin: self.pin,
        }
    }

    /// Brings the ways of all kinds up to date with what changed. Call it before they are used.
    pub fn sync(&mut self) {
        if self.ways.made.kinds.is_empty() && self.ways.made.grounds.is_empty() {
            return;
        }
        let changed = self.changes();
        let grounds = grounds_of(&self.land());
        let mut made = core::mem::take(&mut self.ways.made);
        let data = Arc::make_mut(&mut made);
        let lattices = data.grounds.iter().map(|ground| &ground.lattice);
        if !lattices.eq(grounds.iter().map(|ground| &ground.lattice)) {
            data.classes.clear();
            data.kinds.clear();
            data.jumpers.clear();
        }
        data.grounds = grounds;
        let land = self.land();
        let mut others: Vec<(u32, Class, BTreeSet<Key>)> = Vec::new();
        for obstacles in &mut data.classes {
            let Some(ground) = ground_at(&data.grounds, obstacles.ground) else { continue };
            let stale = obstacles.follow(&land, ground, changed.as_ref());
            if stale.is_empty() {
                continue;
            }
            for kind in &mut data.kinds {
                let is_theirs = kind.ground == obstacles.ground && kind.class == obstacles.class;
                if !obstacles.platforms && is_theirs {
                    update(&mut kind.graph, &obstacles.walls, kind.size, &stale);
                }
            }
            others.push((obstacles.ground, obstacles.class.clone(), stale));
        }
        for jumpers in &mut data.jumpers {
            let theirs = others
                .iter()
                .filter(|(ground, class, _)| *ground == jumpers.ground && *class == jumpers.class);
            let stale: BTreeSet<Key> = theirs.flat_map(|(_, _, keys)| keys).copied().collect();
            let Some(ground) = ground_at(&data.grounds, jumpers.ground) else { continue };
            if !stale.is_empty() {
                jumpers.link(&data.classes, &ground.lattice, &stale);
            }
        }
        self.ways.made = made;
    }

    /// Looks for the grounds, if that was not done before. From then on changes are noted.
    fn lay(&mut self) {
        if !self.ways.made.grounds.is_empty() {
            return;
        }
        let grounds = grounds_of(&self.land());
        Arc::make_mut(&mut self.ways.made).grounds = grounds;
        self.changes();
    }

    /// The ground of a walker at a place. `jumps` is how far up one that gravity pulls on
    /// reaches.
    fn ground(&mut self, at: Vec2, jumps: Option<Fx>) -> u32 {
        self.lay();
        ground_for(&self.ways.made.grounds, at, jumps)
    }

    /// Which objects may be other ones than when this was last asked, if that is known. From
    /// now on, the tables note their changes again.
    fn changes(&mut self) -> Option<Marks> {
        let mut made = core::mem::take(&mut self.ways.made);
        let data = Arc::make_mut(&mut made);
        let watch = &data.watch;
        let known = [
            self.place.changes(watch),
            self.collider.changes(watch),
            self.body.changes(watch),
            self.hinge.changes(watch),
            self.rail.changes(watch),
        ];
        let changed = known.iter().all(Option::is_some).then(|| {
            let mut marks = Marks::default();
            for changes in known.iter().flatten() {
                marks.add_all(changes);
            }
            marks
        });
        // These change all the time, so only who has one is compared.
        let members = [
            self.pathfinder.filled(),
            self.follower.filled(),
            self.overlay.filled(),
            self.pin.filled(),
        ];
        let others = mark_differences(&mut data.members, members);
        let changed = changed.map(|mut marks| {
            others.iter().for_each(|index| _ = marks.add(index));
            marks
        });
        let changed = changed.and_then(|marks| data.inside.follow(self.objects, watch, marks));
        if changed.is_none() {
            data.inside = Inside::new(self.objects);
        }
        self.objects.watch(watch);
        self.place.watch(watch);
        self.collider.watch(watch);
        self.body.watch(watch);
        self.hinge.watch(watch);
        self.rail.watch(watch);
        self.ways.made = made;
        changed
    }

    /// The number of the ways of walkers of a shape on a ground, which are made if there are
    /// none yet.
    fn kind(&mut self, shape: &Shape, ground: u32) -> u32 {
        self.lay();
        let Some(under) = ground_at(&self.ways.made.grounds, ground) else { return 0 };
        let lattice = under.lattice.clone();
        let size = size_of(&lattice, shape.width);
        let tick = self.tick;
        let found = self.ways.made.kinds.iter().position(|kind| {
            kind.ground == ground && kind.class == shape.class && kind.size == size
        });
        if let Some(number) = found {
            if self.ways.made.kinds[number].used != tick {
                Arc::make_mut(&mut self.ways.made).kinds[number].used = tick;
            }
            return number as u32;
        }
        let mut made = core::mem::take(&mut self.ways.made);
        let data = Arc::make_mut(&mut made);
        self.look_at(data, ground, &shape.class, false);
        let mut graph = Graph::new(lattice.is_hexagon());
        if let Some(obstacles) = obstacles(&data.classes, ground, &shape.class, false) {
            match alike(data, obstacles, size) {
                Some(kind) => graph = kind.graph.clone(),
                None => {
                    let all: BTreeSet<Key> = obstacles.walls.keys().collect();
                    update(&mut graph, &obstacles.walls, size, &all);
                }
            }
        }
        let class = shape.class.clone();
        data.kinds.push(Kind { ground, class, size, graph, used: tick });
        let number = data.kinds.len() as u32 - 1;
        self.ways.made = made;
        number
    }

    /// Looks at the walls, or the platforms, of a class, if that was not done before.
    fn look_at(&self, data: &mut Made, ground: u32, class: &Class, platforms: bool) {
        if obstacles(&data.classes, ground, class, platforms).is_some() {
            return;
        }
        let Some(under) = ground_at(&data.grounds, ground) else { return };
        let mut found = Obstacles::new(ground, class.clone(), platforms);
        found.follow(&self.land(), under, None);
        data.classes.push(found);
    }

    /// The number of the ways of jumpers of a shape, which are made if there are none yet.
    /// `None` on a ground that is not of upright squares.
    fn jumpers(&mut self, shape: &Shape, profile: &Profile, ground: u32) -> Option<u32> {
        let lattice = ground_at(&self.ways.made.grounds, ground)?.lattice.clone();
        let cell = lattice.upright()?;
        let tick = self.tick;
        let found = self.ways.made.jumpers.iter().position(|known| {
            known.ground == ground && known.class == shape.class && known.profile == *profile
        });
        if let Some(number) = found {
            if self.ways.made.jumpers[number].used != tick {
                Arc::make_mut(&mut self.ways.made).jumpers[number].used = tick;
            }
            return Some(number as u32);
        }
        let mut made = core::mem::take(&mut self.ways.made);
        let data = Arc::make_mut(&mut made);
        self.look_at(data, ground, &shape.class, false);
        self.look_at(data, ground, &shape.class, true);
        let flights = Arc::new(flights(profile, cell));
        let walk = side::walk_ticks(cell, profile.speed);
        let reach = Reach::new(&flights, |flight| side::jump_ticks(flight, walk));
        let mut jumpers = Jumpers {
            ground,
            class: shape.class.clone(),
            profile: profile.clone(),
            flights,
            reach: Arc::new(reach),
            links: Arc::default(),
            used: tick,
        };
        let theirs = data.classes.iter();
        let theirs = theirs.filter(|walls| walls.ground == ground && walls.class == shape.class);
        let all: BTreeSet<Key> = theirs.flat_map(|walls| walls.walls.keys()).collect();
        jumpers.link(&data.classes, &lattice, &all);
        data.jumpers.push(jumpers);
        let number = data.jumpers.len() as u32 - 1;
        self.ways.made = made;
        Some(number)
    }

    /// A way for rules, at once.
    pub fn route(&mut self, from: Vec2, to: Vec2, shape: &Shape) -> Route {
        self.sync();
        let ground = self.ground(from, None);
        let kind = self.kind(shape, ground);
        let Some(view) = self.ways.view(kind) else { return Route::default() };
        let search = view.search();
        let [start, goal] = [from, to].map(|at| view.node(at));
        let mut steps = 0;
        let found = search.way(start, goal, &mut steps);
        let corners = search.corners(start, &found.points, &mut steps);
        let mut points: Vec<Vec2> = corners.into_iter().map(|node| view.point(node)).collect();
        // The goal itself, and not the middle of its cell.
        if found.end == RouteEnd::Goal {
            match points.last_mut() {
                Some(last) => *last = to,
                None => points.push(to),
            }
        }
        Route { points, end: found.end }
    }
}

/// Lets all walkers walk and all followers follow, once in every tick.
pub fn move_walkers(world: &mut impl Project) {
    let mut routing = world.routing();
    pathfinder::walk(&mut routing);
    follow::follow(&mut routing);
}

/// A way for rules from one place to another, for something of this width.
pub fn route(world: &mut impl Project, from: Vec2, to: Vec2, width: Fx) -> Route {
    let shape = Shape::of(width, None, &Place::default());
    world.routing().route(from, to, &shape)
}

/// The same for an object, with the width and layers that it walks with.
pub fn route_of(world: &mut impl Project, id: EntityId, to: Vec2) -> Route {
    let mut routing = world.routing();
    if let Some((points, end)) = pathfinder::leap_route(&mut routing, id, to) {
        return Route { points, end };
    }
    let place = routing.objects.place(routing.place, id);
    let width = routing.pathfinder.get(id).map_or(Fx::ZERO, |walker| walker.width);
    let shape = Shape::of(width, routing.collider.get(id), &place);
    let from = pathfinder::middle_of(&routing, id);
    routing.route(from, to, &shape)
}

/// What a search for one kind of walker sees.
#[derive(Clone, Copy)]
struct View<'a> {
    lattice: &'a Lattice,
    graph: &'a Graph,
    /// From the middle of a cell to where the middle of a walker is, if it takes up more
    /// than one cell.
    anchor: Vec2,
    /// How much of a walker the walls of this kind have made room for, from its middle to its
    /// side.
    spare: Fx,
}

impl<'a> View<'a> {
    fn search(self) -> Search<'a> {
        Search { graph: self.graph, lattice: self.lattice }
    }

    /// The point where a walker with its middle there is.
    fn node(self, at: Vec2) -> Node {
        self.lattice.node(at - self.anchor)
    }

    /// Where the middle of a walker at a point is.
    fn point(self, node: Node) -> Vec2 {
        self.lattice.middle(node) + self.anchor
    }
}

impl Ways {
    /// Whether the land has been looked at.
    fn is_ready(&self) -> bool {
        !self.made.grounds.is_empty()
    }

    /// Whether a jumper at a place is on upright squares, where it can jump.
    fn jumps_at(&self, at: Vec2, headroom: Fx) -> bool {
        let number = ground_for(&self.made.grounds, at, Some(headroom));
        let ground = ground_at(&self.made.grounds, number);
        ground.is_some_and(|ground| ground.lattice.upright().is_some())
    }

    /// Drops what no walker and no rule has used for long. The numbers of the kinds change.
    fn forget(&mut self, tick: u32) {
        let is_used = |used: u32| tick.saturating_sub(used) < PATIENCE;
        let kinds = self.made.kinds.iter().all(|kind| is_used(kind.used));
        if kinds && self.made.jumpers.iter().all(|jumpers| is_used(jumpers.used)) {
            return;
        }
        let made = Arc::make_mut(&mut self.made);
        made.kinds.retain(|kind| is_used(kind.used));
        made.jumpers.retain(|jumpers| is_used(jumpers.used));
        made.classes.retain(|walls| {
            let is_theirs = |ground, class: &Class| ground == walls.ground && *class == walls.class;
            let by_kinds = made.kinds.iter().any(|kind| is_theirs(kind.ground, &kind.class));
            by_kinds || made.jumpers.iter().any(|one| is_theirs(one.ground, &one.class))
        });
    }

    /// What one kind of jumper sees, with its number.
    #[expect(clippy::disallowed_types, reason = "turns a number into a place in a list")]
    fn jumper(&self, number: Option<u32>) -> Option<(u32, Side<'_>, &Links, &Lattice)> {
        let number = number?;
        let jumpers = self.made.jumpers.get(number as usize)?;
        let lattice = &ground_at(&self.made.grounds, jumpers.ground)?.lattice;
        let [walls, platforms] = solids(&self.made.classes, jumpers.ground, &jumpers.class)?;
        let side = Side {
            walls,
            platforms,
            profile: &jumpers.profile,
            cell: lattice.upright()?,
            flights: &jumpers.flights,
            rows: rows_of([walls, platforms]),
        };
        Some((number, side, &jumpers.links, lattice))
    }

    #[expect(clippy::disallowed_types, reason = "turns a number into a place in a list")]
    fn view(&self, kind: u32) -> Option<View<'_>> {
        let kind = self.made.kinds.get(kind as usize)?;
        let lattice = &ground_at(&self.made.grounds, kind.ground)?.lattice;
        let anchor = anchor_of(lattice, kind.size);
        let spare = lattice.narrowest() * Fx::ratio(kind.size as i32 - 1, 2);
        Some(View { lattice, graph: &kind.graph, anchor, spare })
    }
}

impl Jumpers {
    /// Works out the links again around chunks whose walls or platforms changed.
    fn link(&mut self, classes: &[Obstacles], lattice: &Lattice, changed: &BTreeSet<Key>) {
        let (Some([walls, platforms]), Some(cell)) =
            (solids(classes, self.ground, &self.class), lattice.upright())
        else {
            return;
        };
        let land = links::Land {
            walls: walls.clone(),
            platforms: platforms.clone(),
            profile: self.profile.clone(),
            cell,
            rows: rows_of([walls, platforms]),
            flights: self.flights.clone(),
            reach: self.reach.clone(),
        };
        Arc::make_mut(&mut self.links).update(&land, changed);
    }
}

/// The ground with a number.
#[expect(clippy::disallowed_types, reason = "turns a number into a place in a list")]
fn ground_at(grounds: &[Ground], number: u32) -> Option<&Ground> {
    grounds.get(number as usize)
}

/// The walls and the platforms of a class on a ground.
fn solids<'a>(all: &'a [Obstacles], ground: u32, class: &Class) -> Option<[&'a Walls; 2]> {
    let walls = &obstacles(all, ground, class, false)?.walls;
    Some([walls, &obstacles(all, ground, class, true)?.walls])
}

/// The lowest and the highest row with anything in it.
fn rows_of(walls: [&Walls; 2]) -> [i32; 2] {
    let rows = walls.into_iter().filter_map(Walls::rows);
    rows.reduce(|a, b| [a[0].min(b[0]), a[1].max(b[1])]).unwrap_or([0, 0])
}

/// The walls, or the platforms, of a class on a ground.
fn obstacles<'a>(
    all: &'a [Obstacles],
    ground: u32,
    class: &Class,
    platforms: bool,
) -> Option<&'a Obstacles> {
    let mut all = all.iter();
    all.find(|walls| {
        walls.ground == ground && walls.class == *class && walls.platforms == platforms
    })
}

/// Walkers of the same size that are stopped by the same walls. Who is stopped by what often
/// differs in name only, and a graph of a large land is worth keeping: copies share its parts.
fn alike<'a>(data: &'a Made, walls: &Obstacles, size: u32) -> Option<&'a Kind> {
    data.kinds.iter().find(|kind| {
        let theirs = obstacles(&data.classes, kind.ground, &kind.class, false);
        kind.ground == walls.ground
            && kind.size == size
            && theirs.is_some_and(|theirs| theirs.walls == walls.walls)
    })
}

fn anchor_of(lattice: &Lattice, size: u32) -> Vec2 {
    let cells = taken(size, lattice.is_hexagon());
    let first = lattice.middle([0, 0]);
    let mut sum = [0_i64; 2];
    for node in &cells {
        let away = lattice.middle(*node) - first;
        sum = [sum[0] + away.x.raw(), sum[1] + away.y.raw()];
    }
    let count = cells.len() as i64;
    Vec2::new(Fx::from_raw(sum[0] / count), Fx::from_raw(sum[1] / count))
}

/// How many cells next to each other a walker of this width needs.
fn size_of(lattice: &Lattice, width: Fx) -> u32 {
    let narrowest = lattice.narrowest();
    if narrowest <= Fx::ZERO {
        return 1;
    }
    let wide = width - Fx::ratio(1, 500);
    // Up to the next whole number.
    let cells = wide.saturating_mul(-Fx::ONE).saturating_div(narrowest).floor().saturating_neg();
    cells.clamp(1, 4 * SIDE) as u32
}

fn update(graph: &mut Graph, walls: &Walls, size: u32, stale: &BTreeSet<Key>) {
    if size <= 1 {
        graph.update(Arc::new(walls.clone()), stale);
        return;
    }
    let cells = taken(size, graph.is_hexagon);
    let reach = size as i32 / SIDE + 1;
    let around = |key: &Key| {
        let key = *key;
        (-reach..=reach).flat_map(move |row| {
            (-reach..=reach).map(move |column| [key[0] + row, key[1] + column])
        })
    };
    let keys: BTreeSet<Key> = stale.iter().flat_map(around).collect();
    let mut wide = (*graph.walls).clone();
    let changed: BTreeSet<Key> =
        keys.into_iter().filter(|key| wide.set(*key, walls.widened(&cells, *key))).collect();
    graph.update(Arc::new(wide), &changed);
}

/// The places where one of the sets has something else than it had, one bit for each. Takes
/// over what they have now.
fn mark_differences(had: &mut [Vec<u64>; 4], have: [&[u64]; 4]) -> Marks {
    let mut differ = Marks::default();
    for (had, have) in had.iter_mut().zip(have) {
        for word in 0..had.len().max(have.len()) {
            let [old, new] = [had.get(word), have.get(word)].map(|word| *word.unwrap_or(&0));
            let mut bits = old ^ new;
            while bits != 0 {
                differ.add((word as u32) * 64 + bits.trailing_zeros());
                bits &= bits - 1;
            }
        }
        had.clear();
        had.extend_from_slice(have);
    }
    differ
}
