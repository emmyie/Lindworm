//! An export for players measures and shows nothing. `dev.rs` is what stands here in a
//! development export.

use std::time::Duration;

use lindworm_app::{Controls, Layer, Screen};
use lindworm_link::Scenery;
use lindworm_run::{Crash, step_or_crash};
use lindworm_world::{Pad, Project, Sim};

use crate::Media;

/// What a tick took, which is not asked for here.
pub(crate) struct Measured;

impl Measured {
    pub(crate) fn step<W: Project>(
        sim: &mut Sim<W>,
        pads: &[Pad],
    ) -> (Result<(), Crash>, Measured) {
        (step_or_crash(sim, pads), Measured)
    }

    #[expect(clippy::unused_self, reason = "the same as in a development export")]
    pub(crate) fn pictured(&mut self, _: Duration) {}
}

#[derive(Default)]
pub(crate) struct Dev {}

impl Dev {
    #[expect(clippy::unused_self, reason = "the same as in a development export")]
    pub(crate) fn note(&mut self, _: Measured) {}

    #[expect(clippy::unused_self, reason = "the same as in a development export")]
    pub(crate) fn frame(
        &mut self,
        _: &mut Controls,
        _: Screen,
        _: &mut Vec<Layer>,
        _: (&[Scenery], Duration),
        _: Media,
    ) {
    }
}
