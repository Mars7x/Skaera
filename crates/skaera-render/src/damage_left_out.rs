//! `damage` on iOS, whose display takes whole frames: nothing is noted.

use skaera_core::platform::Scene;

pub(crate) struct Damage;

impl Damage {
    pub(crate) fn new() -> Self {
        Self
    }

    pub(crate) fn whole(&mut self) {}

    pub(crate) fn frame(&mut self, _scene: &Scene, _width: u32, _height: u32) {}
}
