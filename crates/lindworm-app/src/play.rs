use std::time::Duration;

use lindworm_run::{Crash, Replay, step_or_crash};
use lindworm_sim::{Game, Sim};
use web_time::SystemTime;

use crate::renderer::fit_viewport;
use crate::window::{Layer, Program, Screen, open_window};
use crate::{Canvas, Controls};

/// After a pause longer than this, the game slows down instead of racing to
/// catch up.
pub const LONGEST_CATCH_UP: Duration = Duration::from_millis(100);

/// How one game is played and shown.
pub trait View: 'static {
    type Game: Game;

    const TITLE: &'static str;
    const TICKS_PER_SECOND: u32;
    /// Half the visible width and height in world units.
    const VIEW_HALF: [f32; 2];

    /// Turns the controls into one input per player.
    fn inputs(
        &mut self,
        game: &Self::Game,
        controls: &Controls,
    ) -> Vec<<Self::Game as Game>::Input>;

    /// Draws the moment `blend` of the way from `before` to `after`, which are
    /// one tick apart.
    fn draw(&self, before: &Self::Game, after: &Self::Game, blend: f32, canvas: &mut Canvas);

    /// Called after every tick, for effects that are not part of the rules.
    fn after_tick(&mut self, _before: &Self::Game, _after: &Self::Game) {}

    /// Whether to throw this game away and start a new one.
    fn wants_restart(&self, _game: &Self::Game, _controls: &Controls) -> bool {
        false
    }

    /// Called with the full recording when a game ends or crashes.
    fn ended(&mut self, _replay: &Replay, _crash: Option<&Crash>) {}
}

/// Opens a window, or fills the browser page, and plays until it is closed.
///
/// # Errors
///
/// If the window or graphics card cannot be used, or if a rule panics. In a
/// browser this returns at once, and later problems go to the console.
pub fn run<V: View>(view: V) -> Result<(), String> {
    report_crashes();
    open_window(Player { view, session: Session::new(), unspent: Duration::ZERO })
}

/// A seed that differs every time.
pub fn new_seed() -> u64 {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    now.as_micros() as u64
}

/// Adds the tick and system to panic messages in the browser console. On
/// desktop, `step_or_crash` reports them.
fn report_crashes() {
    #[cfg(target_family = "wasm")]
    std::panic::set_hook(Box::new(|info| {
        if let Some((tick, system)) = lindworm_run::running_system() {
            let place = format!("the rules stopped at tick {tick} in system `{system}`");
            web_sys::console::error_1(&place.into());
        }
        console_error_panic_hook::hook(info);
    }));
}

struct Player<V: View> {
    view: V,
    session: Session<V::Game>,
    /// Time that has passed but has not been simulated yet.
    unspent: Duration,
}

/// One game from start to finish, with its recording.
struct Session<G: Game> {
    before: Sim<G>,
    after: Sim<G>,
    replay: Replay,
}

impl<G: Game> Session<G> {
    fn new() -> Session<G> {
        let seed = new_seed();
        let sim = Sim::new(seed);
        Session { before: sim.clone(), after: sim, replay: Replay::new::<G>(seed) }
    }
}

impl<V: View> Program for Player<V> {
    fn title(&self) -> String {
        V::TITLE.to_owned()
    }

    fn frame(
        &mut self,
        controls: &mut Controls,
        screen: Screen,
        elapsed: Duration,
    ) -> Result<Vec<Layer>, String> {
        let viewport = fit_viewport([0.0, 0.0, screen.size[0], screen.size[1]], V::VIEW_HALF);
        controls.locate_mouse(viewport, V::VIEW_HALF);

        if self.view.wants_restart(self.session.after.game(), controls) {
            self.view.ended(&self.session.replay, None);
            self.session = Session::new();
        }
        if let Err(crash) = self.catch_up(controls, elapsed) {
            self.view.ended(&self.session.replay, Some(&crash));
            return Err(crash.to_string());
        }

        let tick_length = Duration::from_secs(1) / V::TICKS_PER_SECOND;
        let blend = self.unspent.as_secs_f32() / tick_length.as_secs_f32();
        let mut canvas = Canvas::new(V::VIEW_HALF);
        let Session { before, after, .. } = &self.session;
        self.view.draw(before.game(), after.game(), blend, &mut canvas);
        Ok(vec![Layer { viewport, canvas }])
    }

    fn closing(&mut self) {
        self.view.ended(&self.session.replay, None);
    }
}

impl<V: View> Player<V> {
    /// Runs as many ticks as real time calls for.
    fn catch_up(&mut self, controls: &Controls, elapsed: Duration) -> Result<(), Crash> {
        let tick_length = Duration::from_secs(1) / V::TICKS_PER_SECOND;
        self.unspent += elapsed.min(LONGEST_CATCH_UP);
        while self.unspent >= tick_length {
            self.unspent -= tick_length;
            let Session { before, after, replay } = &mut self.session;
            let inputs = self.view.inputs(after.game(), controls);
            replay.push(&inputs);
            before.clone_from(after);
            step_or_crash(after, &inputs)?;
            self.view.after_tick(before.game(), after.game());
        }
        Ok(())
    }
}
