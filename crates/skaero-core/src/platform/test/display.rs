use crate::{Bounds, DisplayId, Pixels, PlatformDisplay, Point, px};

#[derive(Debug)]
pub(crate) struct TestDisplay {
    id: DisplayId,
    bounds: Bounds<Pixels>,
}

impl TestDisplay {
    pub fn new() -> Self {
        TestDisplay {
            id: DisplayId(1),
            bounds: Bounds::from_corners(Point::default(), Point::new(px(1920.), px(1080.))),
        }
    }
}

impl PlatformDisplay for TestDisplay {
    fn id(&self) -> crate::DisplayId {
        self.id
    }

    fn bounds(&self) -> crate::Bounds<crate::Pixels> {
        self.bounds
    }

    /// A common display's: tests see one, as on a desktop.
    fn refresh_rate(&self) -> Option<f32> {
        Some(60.)
    }
}
