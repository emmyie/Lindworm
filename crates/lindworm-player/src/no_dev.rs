//! An export for players measures and shows nothing. `dev.rs` is what stands here in a
//! development export.

use lindworm_app::{Controls, Layer, Screen};
use lindworm_link::Scenery;
use lindworm_run::{Crash, step_or_crash};
use lindworm_world::{Pad, Project, Sim};

#[derive(Default)]
pub(crate) struct Dev {}

impl Dev {
    #[expect(clippy::unused_self, reason = "the same as in a development export")]
    pub(crate) fn step<W: Project>(&mut self, sim: &mut Sim<W>, pads: &[Pad]) -> Result<(), Crash> {
        step_or_crash(sim, pads)
    }

    #[expect(clippy::unused_self, reason = "the same as in a development export")]
    pub(crate) fn frame<W: Project>(
        &mut self,
        _: &mut Controls,
        _: Screen,
        _: &mut Vec<Layer>,
        _: (&[Scenery], &Sim<W>),
    ) {
    }
}
