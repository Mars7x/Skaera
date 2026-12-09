//! What a window's display can show, and whether Skaera draws it in HDR:
//! [`DisplayColour`], what apps see. The platform decides it (Skaera's
//! Wayland platform from the compositor's colour management, in
//! `skaera-wayland`'s `display_colour.rs`); `docs/hdr.md` has the whole story.

/// What the display a window is on can show, and whether the window is
/// drawn in HDR there: [`Window::display_colour`](crate::Window::display_colour).
///
/// In HDR, the interface is drawn at SDR reference white as before and
/// only HDR pictures go brighter, up to [`headroom`](Self::headroom) times
/// that. In SDR (most displays, and wherever HDR isn't available), the
/// headroom is 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DisplayColour {
    /// Whether the window is drawn in HDR: 16 bits a channel in linear
    /// light, with HDR pictures at their true brightness.
    pub hdr: bool,
    /// SDR reference white, in cd/m²: where white in the interface is
    /// shown (the desktop's SDR brightness setting, on an HDR display).
    pub reference_white: f32,
    /// The darkest the display shows, in cd/m².
    pub min_luminance: f32,
    /// The brightest the window's frames reach, in cd/m²: the display's
    /// peak in HDR, reference white in SDR.
    pub max_luminance: f32,
}

impl DisplayColour {
    /// An SDR display at the sRGB defaults (80 cd/m² white).
    pub const SDR: Self = Self {
        hdr: false,
        reference_white: 80.0,
        min_luminance: 0.2,
        max_luminance: 80.0,
    };

    /// How much brighter than reference white the window can show: 1 in
    /// SDR, the display's peak over reference white in HDR.
    pub fn headroom(&self) -> f32 {
        if self.hdr {
            ((self.max_luminance - self.min_luminance)
                / (self.reference_white - self.min_luminance))
                .max(1.0)
        } else {
            1.0
        }
    }
}

impl Default for DisplayColour {
    fn default() -> Self {
        Self::SDR
    }
}
