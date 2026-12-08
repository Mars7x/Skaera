//! What a window's display can show, and whether Skaero draws it in HDR:
//! [`DisplayColour`], what apps see, and the logic behind it, kept free of
//! Wayland types so it can be tested on its own. The Wayland side
//! (`wayland/colour.rs`) feeds the compositor's events in and carries out
//! what comes back. `docs/hdr.md` has the whole story.
//!
//! The compositor describes the display a surface is mostly on with a
//! *preferred image description* (`wp_color_manager_v1`): its transfer
//! function, primaries and luminances. [`Feedback`] follows it as it
//! changes (the window moves to another monitor, the user turns HDR on);
//! [`decide`] turns it into the window's [`DisplayColour`], under the
//! [`HdrPolicy`] (what the compositor, GPU and driver allow, and the
//! `SKAERO_HDR` switch).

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

/// A transfer function the compositor names (the protocol's
/// `transfer_function`), as far as Skaero tells them apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Transfer {
    /// SMPTE ST 2084, the perceptual quantizer: an HDR output.
    Pq,
    /// Hybrid log-gamma: an HDR output.
    Hlg,
    /// Extended linear.
    Linear,
    /// Any SDR curve: gamma 2.2, sRGB's, BT.1886 and the rest.
    Sdr,
}

/// The luminances of an image description, in cd/m².
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Luminances {
    pub min: f32,
    pub max: f32,
    pub reference: f32,
}

impl Luminances {
    /// The protocol's defaults for a transfer function, used when the
    /// compositor doesn't send `luminances`.
    fn default_for(transfer: Transfer) -> Self {
        match transfer {
            Transfer::Pq => Self {
                min: 0.005,
                max: 10000.0,
                reference: 203.0,
            },
            Transfer::Hlg => Self {
                min: 0.005,
                max: 1000.0,
                reference: 203.0,
            },
            Transfer::Linear | Transfer::Sdr => Self {
                min: 0.2,
                max: 80.0,
                reference: 80.0,
            },
        }
    }
}

/// The display a surface is on, as its preferred image description says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Preferred {
    pub transfer: Transfer,
    pub luminances: Luminances,
    /// The mastering (target) display's peak, when the compositor gives
    /// it: the real display's, where `luminances.max` is PQ's nominal
    /// 10 000.
    pub target_max: Option<f32>,
}

/// The peak assumed for an HDR display described with PQ whose real peak
/// isn't known: a common HDR monitor's. Mutter 51 sends PQ's nominal
/// 10 000 cd/m² as the target when it doesn't know the panel's (seen on a
/// desktop monitor here), which would leave HDR pictures untouched up to
/// 40 times reference white and the monitor to clip them; tone mapping to
/// 1000 rolls them off smoothly instead.
const ASSUMED_HDR_PEAK: f32 = 1000.0;

/// PQ's nominal peak, which says nothing about the display.
const PQ_NOMINAL_PEAK: f32 = 10000.0;

/// Peak over reference white beyond which a display counts as HDR even
/// with an SDR transfer function (a compositor offering headroom on a
/// bright SDR panel); a little above 1, so rounding doesn't count.
const HDR_HEADROOM: f32 = 1.25;

impl Preferred {
    /// The brightest the display shows, in cd/m².
    pub fn peak(&self) -> f32 {
        let pq = self.transfer == Transfer::Pq;
        match self.target_max {
            Some(max) if max > self.luminances.reference && !(pq && max >= PQ_NOMINAL_PEAK) => max,
            _ if pq => ASSUMED_HDR_PEAK,
            _ => self.luminances.max,
        }
    }

    /// Whether the display is in HDR: a PQ or HLG output, or one with
    /// headroom above reference white.
    pub fn is_hdr(&self) -> bool {
        matches!(self.transfer, Transfer::Pq | Transfer::Hlg)
            || self.peak() > self.luminances.reference * HDR_HEADROOM
    }
}

/// One event of a `wp_image_description_info_v1`, as far as it matters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum InfoEvent {
    /// `tf_named`; `tf_power` comes as [`Transfer::Sdr`].
    Transfer(Transfer),
    /// `luminances`, with `min_lum` already divided by 10 000.
    Luminances(Luminances),
    /// `target_luminance`'s maximum.
    TargetMax(f32),
}

/// What the Wayland side should do next with a surface's feedback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FeedbackRequest {
    /// Ask for the preferred description (`get_preferred`), tagging it
    /// with this generation.
    GetPreferred(u64),
    /// Ask the description of this generation for its information.
    GetInformation(u64),
}

#[derive(Clone, Debug, PartialEq)]
enum FeedbackState {
    /// Waiting for the description of this generation to be ready.
    Waiting(u64),
    /// Reading the information of this generation.
    Reading(u64, Option<Transfer>, Option<Luminances>, Option<f32>),
    /// Up to date (or the compositor couldn't say).
    Settled,
}

/// Follows a surface's preferred image description: asks for it, reads
/// it, and asks again each time the compositor says it changed. Events for
/// a description that's been superseded are ignored, by generation.
#[derive(Clone, Debug)]
pub(crate) struct Feedback {
    state: FeedbackState,
    generation: u64,
    preferred: Option<Preferred>,
}

impl Feedback {
    /// A new surface's feedback, and its first request.
    pub fn new() -> (Self, FeedbackRequest) {
        let feedback = Self {
            state: FeedbackState::Waiting(0),
            generation: 0,
            preferred: None,
        };
        (feedback, FeedbackRequest::GetPreferred(0))
    }

    /// The display as last read, if it has been.
    pub fn preferred(&self) -> Option<Preferred> {
        self.preferred
    }

    /// `preferred_changed` (or `preferred_changed2`): ask again.
    pub fn changed(&mut self) -> FeedbackRequest {
        self.generation += 1;
        self.state = FeedbackState::Waiting(self.generation);
        FeedbackRequest::GetPreferred(self.generation)
    }

    /// A description is `ready`: read it, if it's the latest.
    pub fn ready(&mut self, generation: u64) -> Option<FeedbackRequest> {
        if self.state != FeedbackState::Waiting(generation) {
            return None;
        }
        self.state = FeedbackState::Reading(generation, None, None, None);
        Some(FeedbackRequest::GetInformation(generation))
    }

    /// A description `failed`: the display stays as it was last read (an
    /// SDR one if never), until the compositor says it changed again.
    pub fn failed(&mut self, generation: u64) {
        if matches!(self.state, FeedbackState::Waiting(g) if g == generation) {
            self.state = FeedbackState::Settled;
        }
    }

    /// One piece of a description's information.
    pub fn info(&mut self, generation: u64, event: InfoEvent) {
        let FeedbackState::Reading(g, transfer, luminances, target) = &mut self.state else {
            return;
        };
        if *g != generation {
            return;
        }
        match event {
            InfoEvent::Transfer(t) => *transfer = Some(t),
            InfoEvent::Luminances(l) => *luminances = Some(l),
            InfoEvent::TargetMax(max) => *target = Some(max),
        }
    }

    /// The information is `done`. Returns the display if it changed.
    pub fn done(&mut self, generation: u64) -> Option<Preferred> {
        let FeedbackState::Reading(g, transfer, luminances, target_max) = self.state else {
            return None;
        };
        if g != generation {
            return None;
        }
        self.state = FeedbackState::Settled;
        let transfer = transfer.unwrap_or(Transfer::Sdr);
        let preferred = Preferred {
            transfer,
            luminances: luminances.unwrap_or_else(|| Luminances::default_for(transfer)),
            target_max: target_max.filter(|max| *max > 0.0),
        };
        if self.preferred == Some(preferred) {
            return None;
        }
        self.preferred = Some(preferred);
        Some(preferred)
    }
}

/// What decides whether a window may be drawn in HDR, besides its display.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct HdrPolicy {
    /// `SKAERO_HDR`: `Some(true)` for `on` (HDR wherever it can be drawn,
    /// even on an SDR display or NVIDIA's driver), `Some(false)` for `off`.
    pub forced: Option<bool>,
    /// The GPU driver is trusted with HDR: not NVIDIA's proprietary one
    /// ([`driver_allows_hdr`]).
    pub driver_allows: bool,
    /// The compositor takes the description HDR frames need (parametric,
    /// extended linear, BT.2020, set luminances).
    pub compositor_describes: bool,
    /// The window's frames can be 16-bit float: the GPU draws and shares
    /// them, and the compositor takes them.
    pub frames: bool,
}

impl HdrPolicy {
    /// `SKAERO_HDR`, read once.
    pub fn forced_from_env() -> Option<bool> {
        static FORCED: std::sync::OnceLock<Option<bool>> = std::sync::OnceLock::new();
        *FORCED.get_or_init(|| parse_forced(std::env::var("SKAERO_HDR").ok().as_deref()))
    }
}

fn parse_forced(value: Option<&str>) -> Option<bool> {
    match value? {
        "on" | "1" => Some(true),
        "off" | "0" => Some(false),
        other => {
            log::warn!("SKAERO_HDR={other} isn't on or off; ignored");
            None
        }
    }
}

/// Whether a GPU driver is trusted with HDR output.
///
/// Workaround: NVIDIA's proprietary driver stays SDR. Its Wayland HDR has
/// been unreliable (610.43.02 passes invalid HDR metadata to the
/// compositor, which then kills the client), and Skaero's 16-bit float
/// dma-buf frames haven't been tried on it. Skaero doesn't use the driver's
/// own colour spaces (its frames bypass the Vulkan swapchain), so this may
/// well be overcautious: it can go once HDR is checked on NVIDIA hardware
/// with `SKAERO_HDR=on`, which overrides it meanwhile. NVK (Mesa's NVIDIA
/// driver) is "NVK" and isn't affected.
pub(crate) fn driver_allows_hdr(driver_name: &str) -> bool {
    driver_name != "NVIDIA"
}

/// The luminances Skaero describes its HDR frames with: the display's
/// minimum, peak and reference white, rounded as the protocol carries them
/// (the minimum to 0.0001 cd/m², the others to whole cd/m²) and made valid
/// for it (both the peak and reference white above the minimum).
pub(crate) fn output_luminances(preferred: &Preferred) -> Option<Luminances> {
    let l = preferred.luminances;
    let min = (l.min * 10_000.0).round() / 10_000.0;
    let reference = l.reference.round();
    let max = preferred.peak().max(l.reference).round();
    let valid = min >= 0.0 && reference > min && max > min && max.is_finite();
    valid.then_some(Luminances {
        min,
        max,
        reference,
    })
}

/// The window's display colour: HDR when the policy allows it and the
/// display is HDR (or HDR is forced on), SDR otherwise.
pub(crate) fn decide(preferred: Option<Preferred>, policy: HdrPolicy) -> DisplayColour {
    let sdr = |preferred: Option<Preferred>| {
        let reference = preferred.map_or(DisplayColour::SDR.reference_white, |p| {
            p.luminances.reference
        });
        DisplayColour {
            hdr: false,
            reference_white: reference,
            min_luminance: preferred.map_or(DisplayColour::SDR.min_luminance, |p| p.luminances.min),
            max_luminance: reference,
        }
    };
    if !policy.compositor_describes || !policy.frames || policy.forced == Some(false) {
        return sdr(preferred);
    }
    let Some(preferred) = preferred else {
        return sdr(None);
    };
    let wanted = match policy.forced {
        Some(forced) => forced,
        None => policy.driver_allows && preferred.is_hdr(),
    };
    match output_luminances(&preferred) {
        Some(l) if wanted => DisplayColour {
            hdr: true,
            reference_white: l.reference,
            min_luminance: l.min,
            max_luminance: l.max,
        },
        _ => sdr(Some(preferred)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALLOWED: HdrPolicy = HdrPolicy {
        forced: None,
        driver_allows: true,
        compositor_describes: true,
        frames: true,
    };

    /// What Mutter says about an HDR monitor: PQ, BT.2020, the user's SDR
    /// brightness as reference white, the panel's peak as the target.
    fn hdr_monitor() -> Preferred {
        Preferred {
            transfer: Transfer::Pq,
            luminances: Luminances {
                min: 0.005,
                max: 10000.0,
                reference: 250.0,
            },
            target_max: Some(1000.0),
        }
    }

    fn sdr_monitor() -> Preferred {
        Preferred {
            transfer: Transfer::Sdr,
            luminances: Luminances {
                min: 0.2,
                max: 80.0,
                reference: 80.0,
            },
            target_max: None,
        }
    }

    /// Feeds a whole description through, as the compositor sends it.
    fn read(feedback: &mut Feedback, generation: u64, events: &[InfoEvent]) -> Option<Preferred> {
        assert_eq!(
            feedback.ready(generation),
            Some(FeedbackRequest::GetInformation(generation))
        );
        for event in events {
            feedback.info(generation, *event);
        }
        feedback.done(generation)
    }

    #[test]
    fn the_feedback_reads_the_preferred_description_and_follows_changes() {
        let (mut feedback, first) = Feedback::new();
        assert_eq!(first, FeedbackRequest::GetPreferred(0));
        assert_eq!(feedback.preferred(), None);
        let hdr = read(
            &mut feedback,
            0,
            &[
                InfoEvent::Transfer(Transfer::Pq),
                InfoEvent::Luminances(hdr_monitor().luminances),
                InfoEvent::TargetMax(1000.0),
            ],
        );
        assert_eq!(hdr, Some(hdr_monitor()));
        // The window moves to an SDR monitor.
        assert_eq!(feedback.changed(), FeedbackRequest::GetPreferred(1));
        let sdr = read(&mut feedback, 1, &[InfoEvent::Transfer(Transfer::Sdr)]);
        assert_eq!(sdr, Some(sdr_monitor()));
        // The same again isn't a change.
        feedback.changed();
        assert_eq!(
            read(&mut feedback, 2, &[InfoEvent::Transfer(Transfer::Sdr)]),
            None
        );
        assert_eq!(feedback.preferred(), Some(sdr_monitor()));
    }

    #[test]
    fn a_superseded_description_is_ignored() {
        let (mut feedback, _) = Feedback::new();
        // Changed again before the first was ready: the first's events
        // don't count.
        feedback.changed();
        assert_eq!(feedback.ready(0), None);
        feedback.info(0, InfoEvent::Transfer(Transfer::Pq));
        assert_eq!(feedback.done(0), None);
        // Changed while reading: the old reading's done is dropped.
        assert!(feedback.ready(1).is_some());
        feedback.info(1, InfoEvent::Transfer(Transfer::Pq));
        feedback.changed();
        assert_eq!(feedback.done(1), None);
        assert_eq!(
            read(&mut feedback, 2, &[InfoEvent::Transfer(Transfer::Hlg)]).map(|p| p.transfer),
            Some(Transfer::Hlg)
        );
    }

    #[test]
    fn a_failed_description_keeps_the_last_display() {
        let (mut feedback, _) = Feedback::new();
        read(&mut feedback, 0, &[InfoEvent::Transfer(Transfer::Pq)]);
        feedback.changed();
        feedback.failed(1);
        assert_eq!(feedback.ready(1), None);
        assert_eq!(feedback.preferred().map(|p| p.transfer), Some(Transfer::Pq));
    }

    #[test]
    fn missing_luminances_take_the_protocols_defaults() {
        let (mut feedback, _) = Feedback::new();
        let pq = read(&mut feedback, 0, &[InfoEvent::Transfer(Transfer::Pq)]).unwrap();
        assert_eq!(pq.luminances.reference, 203.0);
        // No target: a common HDR monitor's peak is assumed, not PQ's 10 000.
        assert_eq!(pq.peak(), 1000.0);
        feedback.changed();
        let hlg = read(&mut feedback, 1, &[InfoEvent::Transfer(Transfer::Hlg)]).unwrap();
        assert_eq!((hlg.luminances.max, hlg.peak()), (1000.0, 1000.0));
    }

    #[test]
    fn a_target_of_pqs_nominal_peak_says_nothing_about_the_display() {
        // What Mutter 51 said about an HDR desktop monitor here.
        let (mut feedback, _) = Feedback::new();
        let mutter = read(
            &mut feedback,
            0,
            &[
                InfoEvent::Transfer(Transfer::Pq),
                InfoEvent::Luminances(Luminances {
                    min: 0.005,
                    max: 10000.0,
                    reference: 247.0,
                }),
                InfoEvent::TargetMax(10000.0),
            ],
        )
        .unwrap();
        assert_eq!(mutter.peak(), 1000.0);
        let colour = decide(Some(mutter), ALLOWED);
        assert!(colour.hdr && colour.reference_white == 247.0 && colour.max_luminance == 1000.0);
    }

    #[test]
    fn hdr_is_a_pq_or_hlg_display_or_one_with_headroom() {
        assert!(hdr_monitor().is_hdr());
        assert!(!sdr_monitor().is_hdr());
        let mut bright_sdr = sdr_monitor();
        bright_sdr.luminances.max = 400.0;
        assert!(bright_sdr.is_hdr());
        bright_sdr.luminances.max = 90.0;
        assert!(!bright_sdr.is_hdr());
    }

    #[test]
    fn an_hdr_display_is_drawn_in_hdr_at_its_reference_white() {
        let colour = decide(Some(hdr_monitor()), ALLOWED);
        assert!(colour.hdr);
        assert_eq!(colour.reference_white, 250.0);
        assert_eq!(colour.max_luminance, 1000.0);
        assert!((colour.headroom() - 1000.0 / 250.0).abs() < 1e-3);
        let sdr = decide(Some(sdr_monitor()), ALLOWED);
        assert!(!sdr.hdr);
        assert_eq!(sdr.headroom(), 1.0);
        // Before the compositor has said anything: SDR.
        assert_eq!(decide(None, ALLOWED), DisplayColour::SDR);
    }

    #[test]
    fn hdr_needs_the_compositor_frames_and_driver() {
        for policy in [
            HdrPolicy {
                compositor_describes: false,
                ..ALLOWED
            },
            HdrPolicy {
                frames: false,
                ..ALLOWED
            },
            HdrPolicy {
                driver_allows: false,
                ..ALLOWED
            },
            HdrPolicy {
                forced: Some(false),
                ..ALLOWED
            },
        ] {
            let colour = decide(Some(hdr_monitor()), policy);
            assert!(!colour.hdr, "{policy:?}");
            // SDR at the display's reference white.
            assert_eq!(colour.reference_white, 250.0);
        }
    }

    #[test]
    fn skaero_hdr_on_overrides_the_driver_and_an_sdr_display() {
        let forced = HdrPolicy {
            forced: Some(true),
            driver_allows: false,
            ..ALLOWED
        };
        assert!(decide(Some(hdr_monitor()), forced).hdr);
        // On an SDR display the frames are HDR with no headroom: the same
        // picture as SDR, through the HDR path.
        let colour = decide(Some(sdr_monitor()), forced);
        assert!(colour.hdr);
        assert!((colour.headroom() - 1.0).abs() < 1e-6);
        // It can't make HDR frames the compositor won't take.
        let colour = decide(
            Some(hdr_monitor()),
            HdrPolicy {
                frames: false,
                ..forced
            },
        );
        assert!(!colour.hdr);
        assert_eq!(parse_forced(Some("on")), Some(true));
        assert_eq!(parse_forced(Some("off")), Some(false));
        assert_eq!(parse_forced(Some("maybe")), None);
        assert_eq!(parse_forced(None), None);
    }

    #[test]
    fn luminances_the_protocol_would_refuse_stay_sdr() {
        let mut broken = hdr_monitor();
        broken.luminances.reference = 0.001;
        assert!(output_luminances(&broken).is_none());
        assert!(!decide(Some(broken), ALLOWED).hdr);
    }

    #[test]
    fn only_nvidias_proprietary_driver_is_held_back() {
        assert!(!driver_allows_hdr("NVIDIA"));
        for name in ["radv", "Intel open-source Mesa driver", "NVK", "llvmpipe"] {
            assert!(driver_allows_hdr(name), "{name}");
        }
    }
}
