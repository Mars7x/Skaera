use std::{
    fmt::Debug,
    hash::{Hash, Hasher},
};

use wayland_backend::client::ObjectId;

use skaero_core::{Bounds, DisplayId, Pixels, PlatformDisplay};

#[derive(Debug, Clone)]
pub(crate) struct WaylandDisplay {
    /// The ID of the wl_output object
    pub id: ObjectId,
    pub bounds: Bounds<Pixels>,
    /// Its current mode's refresh rate, in hertz, if the compositor said.
    pub refresh_rate: Option<f32>,
}

impl Hash for WaylandDisplay {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

impl PlatformDisplay for WaylandDisplay {
    fn id(&self) -> DisplayId {
        DisplayId::new(self.id.protocol_id())
    }

    fn bounds(&self) -> Bounds<Pixels> {
        self.bounds
    }

    fn refresh_rate(&self) -> Option<f32> {
        self.refresh_rate
    }
}
