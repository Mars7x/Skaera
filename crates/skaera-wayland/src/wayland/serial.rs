use skaera_core::collections::HashMap;

#[derive(Debug, Hash, PartialEq, Eq)]
pub(crate) enum SerialKind {
    DataDevice,
    InputMethod,
    MouseEnter,
    MousePress,
    KeyPress,
}

#[derive(Debug)]
struct SerialData {
    serial: u32,
}

impl SerialData {
    fn new(value: u32) -> Self {
        Self { serial: value }
    }
}

#[derive(Debug)]
/// Helper for tracking of different serial kinds.
pub(crate) struct SerialTracker {
    serials: HashMap<SerialKind, SerialData>,
    popup_input: Option<(u32, bool)>,
}

impl SerialTracker {
    pub fn new() -> Self {
        Self {
            serials: HashMap::default(),
            popup_input: None,
        }
    }

    pub fn update(&mut self, kind: SerialKind, value: u32) {
        if matches!(kind, SerialKind::MousePress | SerialKind::KeyPress) {
            self.popup_input = Some((value, matches!(kind, SerialKind::KeyPress)));
        }
        self.serials.insert(kind, SerialData::new(value));
    }

    /// Most recent actual pointer/key press, preserving input order across serial wraparound.
    pub fn popup_input(&self) -> Option<(u32, bool)> {
        self.popup_input
    }

    /// Returns the latest tracked serial of the provided [`SerialKind`]
    ///
    /// Will return 0 if not tracked.
    pub fn get(&self, kind: SerialKind) -> u32 {
        self.serials
            .get(&kind)
            .map(|serial_data| serial_data.serial)
            .unwrap_or(0)
    }
}
