use std::any::Any;
use std::cell::Cell;
use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};

use lindworm_sim::{Game, Sim};

/// A panic inside the rules, traced to a tick and a system.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Crash {
    pub tick: u32,
    pub system: &'static str,
    pub message: String,
}

impl fmt::Display for Crash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the rules stopped at tick {} in system `{}`: {}",
            self.tick, self.system, self.message
        )
    }
}

thread_local! {
    static RUNNING: Cell<Option<(u32, &'static str)>> = const { Cell::new(None) };
}

/// Advances the game by one tick, and catches panics where the platform can.
///
/// # Errors
///
/// If a rule panics. The state is then half updated, so go back to a snapshot
/// instead of using it.
pub fn step_or_crash<G: Game>(sim: &mut Sim<G>, inputs: &[G::Input]) -> Result<(), Crash> {
    let tick = sim.tick();
    RUNNING.set(Some((tick, "setup")));
    let result = catch_unwind(AssertUnwindSafe(|| {
        sim.step_observed(inputs, &mut |system| RUNNING.set(Some((tick, system))));
    }));
    let (tick, system) = RUNNING.take().unwrap_or((tick, "setup"));
    result.map_err(|panic| Crash { tick, system, message: message_of(&*panic) })
}

/// What a caught panic says.
pub fn message_of(panic: &(dyn Any + Send)) -> String {
    if let Some(text) = panic.downcast_ref::<&str>() {
        (*text).to_owned()
    } else if let Some(text) = panic.downcast_ref::<String>() {
        text.clone()
    } else {
        "panicked without a message".to_owned()
    }
}
