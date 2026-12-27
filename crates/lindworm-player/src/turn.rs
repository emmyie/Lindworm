//! One tick of the rules, with the picture of what came of it. The window hands the game out
//! for it, and shows the ticks before it meanwhile.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use lindworm_link::Scenery;
use lindworm_run::Crash;
use lindworm_world::{Before, Pad, Project, Sim};
use web_time::Instant;

use crate::dev::Measured;

/// The running game.
pub(crate) struct Running<W: Project> {
    pub(crate) now: Sim<W>,
    /// The tick before the last one.
    pub(crate) before: Before<W>,
}

/// How a tick looks in a window of this shape.
pub(crate) struct Seen {
    /// Another one each time a tick is looked at.
    pub(crate) number: u64,
    pub(crate) tick: u32,
    pub(crate) window: u16,
    pub(crate) views: Vec<Scenery>,
}

impl Seen {
    pub(crate) fn of<W: Project>(sim: &Sim<W>, window: u16) -> Seen {
        static LAST: AtomicU64 = AtomicU64::new(0);
        let number = LAST.fetch_add(1, Ordering::Relaxed);
        Seen { number, tick: sim.tick(), window, views: views(sim, window) }
    }
}

/// A tick to do.
pub(crate) struct Task<W: Project> {
    pub(crate) game: Box<Running<W>>,
    pub(crate) pads: Vec<Pad>,
    /// The shape of the window, as in [`Pad::with_window`].
    pub(crate) window: u16,
}

/// What came of it.
pub(crate) struct Done<W: Project> {
    pub(crate) game: Box<Running<W>>,
    pub(crate) seen: Seen,
    /// The game then stays as it was before the tick.
    pub(crate) crash: Option<Crash>,
    pub(crate) measured: Measured,
    /// How long all of it took.
    pub(crate) took: Duration,
}

pub(crate) fn turn<W: Project>(task: Task<W>) -> Done<W> {
    let Task { mut game, pads, window } = task;
    let began = Instant::now();
    game.before.follow(&mut game.now);
    let (result, mut measured) = step(&mut game.now, &pads);
    let crash = result.err();
    if crash.is_some() {
        // The last good state stays on the screen.
        game.now = game.before.sim().clone();
    }
    let looking = Instant::now();
    let seen = Seen::of(&game.now, window);
    measured.pictured(looking.elapsed());
    Done { game, seen, crash, measured, took: began.elapsed() }
}

/// Does one tick of the rules. A crash names that tick as the editor does, which
/// counts the first one as 1.
fn step<W: Project>(sim: &mut Sim<W>, pads: &[Pad]) -> (Result<(), Crash>, Measured) {
    let (result, measured) = Measured::step(sim, pads);
    (result.map_err(|crash| Crash { tick: crash.tick + 1, ..crash }), measured)
}

/// What a window of this shape shows.
fn views<W: Project>(sim: &Sim<W>, window: u16) -> Vec<Scenery> {
    let mut views: Vec<Scenery> =
        sim.game().pictures_in(window).iter().map(lindworm_link::picture).collect();
    // What the rules draw for the person who makes the game is not for players.
    views.iter_mut().for_each(|view| view.marks.clear());
    views
}

#[cfg(test)]
mod tests {
    use lindworm_world::Scene;

    use super::*;
    use crate::helper::Helper;

    /// Fails in its third tick.
    fn fail(world: &mut World) {
        assert!(world.tick < 3, "no further");
    }

    lindworm_world::project! {
        components {}
        systems { fail }
    }

    fn start() -> Box<Running<World>> {
        let mut now = Sim::<World>::new(1, &Scene::default());
        Box::new(Running { before: Before::new(&mut now), now })
    }

    #[test]
    fn a_tick_that_is_done_elsewhere_comes_back_with_its_picture() {
        let mut helper = Helper::new("test", turn::<World>);
        let mut game = start();
        for tick in 1..=2 {
            helper.hand_out(Task { game, pads: vec![Pad::default()], window: 100 });
            let done = helper.take_back(true).unwrap();
            assert_eq!((done.seen.tick, done.seen.window, done.crash), (tick, 100, None));
            assert_eq!(done.game.before.sim().tick(), tick - 1);
            game = done.game;
        }
        // A rule that fails leaves the game as it was, and names the tick.
        helper.hand_out(Task { game, pads: vec![Pad::default()], window: 100 });
        let done = helper.take_back(true).unwrap();
        let crash = done.crash.expect("the rule fails");
        assert_eq!((crash.tick, crash.system), (3, "fail"));
        assert_eq!((done.game.now.tick(), done.seen.tick), (2, 2));
    }
}
