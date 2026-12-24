//! For tests of your own rules: record a run, repeat it, and check that it always
//! ends the same way.

pub use lindworm_run::{
    Crash, Recording, RunError, check_independent, check_rollback, compare, play,
};
