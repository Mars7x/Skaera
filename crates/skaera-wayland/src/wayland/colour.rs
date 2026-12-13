//! HDR on Wayland: Skaera speaks `wp_color_manager_v1` itself, as GTK does
//! (`docs/research/hdr-and-image-decoders.md`, A3), since its frames don't
//! go through a Vulkan swapchain whose driver could.
//!
//! - Each window follows its surface's preferred image description (the
//!   display it's mostly on) through a feedback object, read into
//!   [`Feedback`]; [`decide`] makes that the window's [`DisplayColour`].
//! - In HDR, the window's frames are 16-bit float, linear light, BT.2020
//!   (`skaera-render`), and the surface is described as exactly that: a
//!   parametric description, extended linear, with the display's own
//!   luminances, so reference white lands where the desktop's SDR white is.
//!   The description goes with the commit of the first such frame; going
//!   back to SDR, it's unset with the first 8-bit frame.
//!
//! The decisions themselves are in `display_colour.rs`, tested
//! there.

use super::client::{WaylandClientStatePtr, get_window};
use super::window::WaylandWindowStatePtr;
use crate::display_colour::{
    Feedback, FeedbackRequest, HdrPolicy, InfoEvent, Luminances, Transfer, decide,
    output_luminances, without_hdr,
};
use skaera_core::DisplayColour;
use skaera_render::OutputColour;
use wayland_backend::client::ObjectId;
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, WEnum};
use wayland_protocols::wp::color_management::v1::client::{
    wp_color_management_surface_feedback_v1 as feedback_v1,
    wp_color_management_surface_v1 as surface_v1, wp_color_manager_v1 as manager_v1,
    wp_image_description_creator_params_v1 as creator_v1, wp_image_description_info_v1 as info_v1,
    wp_image_description_v1 as description_v1,
};

/// What the compositor's colour manager offers, as far as HDR frames need:
/// sent once, as it's bound.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ColourSupport {
    parametric: bool,
    set_luminances: bool,
    ext_linear: bool,
    bt2020: bool,
    perceptual: bool,
}

impl ColourSupport {
    /// Whether HDR frames can be described: a parametric description,
    /// extended linear with BT.2020 primaries and the display's luminances,
    /// shown with the perceptual intent. Mutter 51 has all of it.
    pub fn describes_hdr(&self) -> bool {
        self.parametric && self.set_luminances && self.ext_linear && self.bt2020 && self.perceptual
    }
}

impl Dispatch<manager_v1::WpColorManagerV1, ()> for WaylandClientStatePtr {
    fn event(
        this: &mut Self,
        _: &manager_v1::WpColorManagerV1,
        event: manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let client = this.get_client();
        let state = client.borrow();
        let mut support = state.globals.colour_support.borrow_mut();
        match event {
            manager_v1::Event::SupportedFeature {
                feature: WEnum::Value(feature),
            } => match feature {
                manager_v1::Feature::Parametric => support.parametric = true,
                manager_v1::Feature::SetLuminances => support.set_luminances = true,
                _ => {}
            },
            manager_v1::Event::SupportedTfNamed {
                tf: WEnum::Value(manager_v1::TransferFunction::ExtLinear),
            } => support.ext_linear = true,
            manager_v1::Event::SupportedPrimariesNamed {
                primaries: WEnum::Value(manager_v1::Primaries::Bt2020),
            } => support.bt2020 = true,
            manager_v1::Event::SupportedIntent {
                render_intent: WEnum::Value(manager_v1::RenderIntent::Perceptual),
            } => support.perceptual = true,
            _ => {}
        }
    }
}

/// A transfer function, as `display_colour` tells them apart.
fn transfer(tf: WEnum<manager_v1::TransferFunction>) -> Transfer {
    match tf {
        WEnum::Value(manager_v1::TransferFunction::St2084Pq) => Transfer::Pq,
        WEnum::Value(manager_v1::TransferFunction::Hlg) => Transfer::Hlg,
        WEnum::Value(manager_v1::TransferFunction::ExtLinear) => Transfer::Linear,
        _ => Transfer::Sdr,
    }
}

/// A window's colour management.
pub(crate) struct WindowColour {
    feedback_object: feedback_v1::WpColorManagementSurfaceFeedbackV1,
    feedback: Feedback,
    policy: HdrPolicy,
    /// The surface's colour-management object, made when it's first
    /// described (only one may ever be made for a surface).
    surface: Option<surface_v1::WpColorManagementSurfaceV1>,
    /// The description being made for HDR frames, not ready yet, with the
    /// colour it's for and its serial.
    building: Option<(description_v1::WpImageDescriptionV1, DisplayColour, u64)>,
    serial: u64,
    /// A change to the surface's description, made with the next frame
    /// attached (the first in the new format).
    pending: Option<SurfaceChange>,
    /// Whether the surface has a description set (or pending).
    described: bool,
    /// What the window is drawn in now.
    applied: DisplayColour,
    /// Whether its last frame showed an HDR picture: only then is it drawn
    /// in HDR, as GTK's windows are. The interface alone is plain sRGB
    /// frames, which every part of the desktop shows right (GNOME's
    /// overview showed a window's HDR frames over-saturated, seen on
    /// GNOME 51.1), at half the memory.
    hdr_pictures: bool,
}

enum SurfaceChange {
    Describe(description_v1::WpImageDescriptionV1),
    Unset,
}

/// Which description an image description object is.
#[derive(Clone, Debug)]
pub(crate) struct DescriptionData {
    surface: ObjectId,
    kind: DescriptionKind,
}

#[derive(Clone, Copy, Debug)]
enum DescriptionKind {
    /// The surface's preferred description, of this generation.
    Preferred(u64),
    /// One made for the window's HDR frames, of this serial.
    Output(u64),
}

/// Whose information an info object is.
#[derive(Clone, Debug)]
pub(crate) struct InfoData {
    surface: ObjectId,
    generation: u64,
}

impl WindowColour {
    /// Starts following a new window's display, when the compositor has a
    /// colour manager. `frames` says whether its frames can be HDR, and
    /// `driver` names the GPU driver.
    pub fn new(
        manager: &manager_v1::WpColorManagerV1,
        support: ColourSupport,
        surface: &wayland_client::protocol::wl_surface::WlSurface,
        qh: &QueueHandle<WaylandClientStatePtr>,
        frames: bool,
        driver: &str,
    ) -> Self {
        let feedback_object = manager.get_surface_feedback(surface, qh, surface.id());
        let (feedback, first) = Feedback::new();
        let policy = HdrPolicy {
            forced: HdrPolicy::forced_from_env(),
            driver_allows: crate::display_colour::driver_allows_hdr(driver),
            compositor_describes: support.describes_hdr(),
            frames,
        };
        log::info!("HDR: {policy:?}");
        let mut colour = Self {
            feedback_object,
            feedback,
            policy,
            surface: None,
            building: None,
            serial: 0,
            pending: None,
            described: false,
            applied: DisplayColour::SDR,
            hdr_pictures: false,
        };
        colour.request(first, &surface.id(), qh);
        colour
    }

    pub fn applied(&self) -> DisplayColour {
        self.applied
    }

    /// Whether the window's colour may yet change from SDR as it's worked
    /// out: it could be HDR, and its display hasn't been read, or its HDR
    /// description isn't ready.
    pub fn deciding(&self) -> bool {
        self.policy.may_be_hdr() && (!self.feedback.settled() || self.building.is_some())
    }

    /// Notes whether the frame being drawn shows an HDR picture; whether
    /// that's a change, for the window's colour to be worked out again.
    pub fn set_hdr_pictures(&mut self, shown: bool) -> bool {
        let changed = self.hdr_pictures != shown;
        self.hdr_pictures = shown;
        changed
    }

    /// Whether the surface carries an image description.
    pub fn described(&self) -> bool {
        self.described
    }

    fn request(
        &mut self,
        request: FeedbackRequest,
        surface: &ObjectId,
        qh: &QueueHandle<WaylandClientStatePtr>,
    ) {
        if let FeedbackRequest::GetPreferred(generation) = request {
            self.feedback_object.get_preferred(
                qh,
                DescriptionData {
                    surface: surface.clone(),
                    kind: DescriptionKind::Preferred(generation),
                },
            );
        }
    }

    /// Carries a pending description change out, before the frame it goes
    /// with is committed.
    pub fn before_commit(
        &mut self,
        manager: Option<&manager_v1::WpColorManagerV1>,
        wl_surface: &wayland_client::protocol::wl_surface::WlSurface,
        qh: &QueueHandle<WaylandClientStatePtr>,
    ) {
        let Some(change) = self.pending.take() else {
            return;
        };
        match change {
            SurfaceChange::Describe(description) => {
                if self.surface.is_none()
                    && let Some(manager) = manager
                {
                    self.surface = Some(manager.get_surface(wl_surface, qh, ()));
                }
                if let Some(surface) = &self.surface {
                    surface
                        .set_image_description(&description, manager_v1::RenderIntent::Perceptual);
                    self.described = true;
                }
                // Copied by the surface: no longer needed.
                description.destroy();
            }
            SurfaceChange::Unset => {
                if let Some(surface) = &self.surface {
                    surface.unset_image_description();
                }
                self.described = false;
            }
        }
    }

    pub fn destroy(&mut self) {
        if let Some((description, ..)) = self.building.take() {
            description.destroy();
        }
        if let Some(SurfaceChange::Describe(description)) = self.pending.take() {
            description.destroy();
        }
        if let Some(surface) = self.surface.take() {
            surface.destroy();
        }
        self.feedback_object.destroy();
    }
}

impl WaylandWindowStatePtr {
    /// The compositor says the surface's display changed.
    pub(crate) fn colour_preferred_changed(&self) {
        let mut state = self.state.borrow_mut();
        let surface = state.surface.id();
        let qh = state.globals.qh.clone();
        if let Some(colour) = state.colour.as_mut() {
            let request = colour.feedback.changed();
            colour.request(request, &surface, &qh);
        }
    }

    fn colour_description_ready(
        &self,
        description: &description_v1::WpImageDescriptionV1,
        kind: DescriptionKind,
    ) {
        let mut state = self.state.borrow_mut();
        let surface = state.surface.id();
        let qh = state.globals.qh.clone();
        let Some(colour) = state.colour.as_mut() else {
            description.destroy();
            return;
        };
        match kind {
            DescriptionKind::Preferred(generation) => {
                if let Some(FeedbackRequest::GetInformation(generation)) =
                    colour.feedback.ready(generation)
                {
                    description.get_information(
                        &qh,
                        InfoData {
                            surface,
                            generation,
                        },
                    );
                }
                description.destroy();
            }
            DescriptionKind::Output(serial) => {
                let Some((_, wanted, _)) = colour
                    .building
                    .take_if(|(_, _, building)| *building == serial)
                else {
                    // Superseded.
                    description.destroy();
                    return;
                };
                if let Some(SurfaceChange::Describe(old)) = colour.pending.take() {
                    old.destroy();
                }
                colour.pending = Some(SurfaceChange::Describe(description.clone()));
                drop(state);
                self.apply_colour(wanted);
                self.colour_decided();
            }
        }
    }

    fn colour_description_failed(
        &self,
        description: &description_v1::WpImageDescriptionV1,
        kind: DescriptionKind,
    ) {
        description.destroy();
        let mut state = self.state.borrow_mut();
        let Some(colour) = state.colour.as_mut() else {
            return;
        };
        match kind {
            DescriptionKind::Preferred(generation) => colour.feedback.failed(generation),
            DescriptionKind::Output(serial) => {
                if colour
                    .building
                    .take_if(|(_, _, building)| *building == serial)
                    .is_some()
                {
                    log::warn!("The compositor refused Skaera's HDR description; staying SDR");
                }
            }
        }
        drop(state);
        self.colour_decided();
    }

    fn colour_info(&self, generation: u64, event: InfoEvent) {
        if let Some(colour) = self.state.borrow_mut().colour.as_mut() {
            colour.feedback.info(generation, event);
        }
    }

    fn colour_info_done(&self, generation: u64) {
        let preferred = {
            let mut state = self.state.borrow_mut();
            let Some(colour) = state.colour.as_mut() else {
                return;
            };
            colour.feedback.done(generation)
        };
        if let Some(preferred) = preferred {
            log::info!("Display for this window: {preferred:?}");
            self.reconsider_colour();
            self.colour_decided();
        }
    }

    /// Draws the window's first frame if it was held for its colour
    /// (`hold_first_frame`) and that's now known.
    fn colour_decided(&self) {
        let deciding = self
            .state
            .borrow()
            .colour
            .as_ref()
            .is_some_and(|colour| colour.deciding());
        if !deciding {
            self.release_first_frame();
        }
    }

    /// Works out the window's colour from its display, and moves to it:
    /// at once for SDR; for HDR, once the compositor has the description
    /// its frames will carry.
    pub(super) fn reconsider_colour(&self) {
        let mut state = self.state.borrow_mut();
        let qh = state.globals.qh.clone();
        let manager = state.globals.colour_manager.clone();
        let surface = state.surface.id();
        let Some(colour) = state.colour.as_mut() else {
            return;
        };
        let mut wanted = decide(colour.feedback.preferred(), colour.policy);
        if !colour.hdr_pictures {
            wanted = without_hdr(wanted);
        }
        if !wanted.hdr {
            if let Some((description, ..)) = colour.building.take() {
                description.destroy();
            }
            if wanted != colour.applied {
                drop(state);
                self.apply_colour(wanted);
            }
            return;
        }
        if wanted == colour.applied
            || colour
                .building
                .as_ref()
                .is_some_and(|(_, building, _)| *building == wanted)
        {
            return;
        }
        let (Some(manager), Some(luminances)) = (
            manager,
            colour
                .feedback
                .preferred()
                .as_ref()
                .and_then(output_luminances),
        ) else {
            return;
        };
        if let Some((description, ..)) = colour.building.take() {
            description.destroy();
        }
        colour.serial += 1;
        let description = describe_hdr_frames(&manager, luminances, &qh, surface, colour.serial);
        colour.building = Some((description, wanted, colour.serial));
    }

    /// Draws the window in `colour` from the next frame on, with the
    /// surface's description changed alongside, and tells the app.
    fn apply_colour(&self, colour: DisplayColour) {
        let mut state = self.state.borrow_mut();
        let output = if colour.hdr {
            let white = 1.0 / colour.headroom();
            OutputColour::Hdr {
                white,
                headroom: colour.headroom(),
            }
        } else {
            OutputColour::Sdr
        };
        let drawn = state.renderer.set_output(output);
        let Some(window_colour) = state.colour.as_mut() else {
            return;
        };
        if matches!(drawn, OutputColour::Sdr) && colour.hdr {
            // The frames couldn't be HDR after all.
            if let Some(SurfaceChange::Describe(description)) = window_colour.pending.take() {
                description.destroy();
            }
            return;
        }
        if !colour.hdr && (window_colour.described || window_colour.pending.is_some()) {
            if let Some(SurfaceChange::Describe(description)) = window_colour.pending.take() {
                description.destroy();
            }
            window_colour.pending = Some(SurfaceChange::Unset);
        }
        log::info!("Window drawn in {colour:?}");
        window_colour.applied = colour;
        drop(state);
        let mut callbacks = self.callbacks.borrow_mut();
        if let Some(changed) = callbacks.display_colour_changed.as_mut() {
            changed();
        }
    }
}

/// The description of HDR frames: extended linear light, BT.2020, spanning
/// the display's luminances (so reference white is `white` in the frame).
fn describe_hdr_frames(
    manager: &manager_v1::WpColorManagerV1,
    luminances: Luminances,
    qh: &QueueHandle<WaylandClientStatePtr>,
    surface: ObjectId,
    serial: u64,
) -> description_v1::WpImageDescriptionV1 {
    let creator = manager.create_parametric_creator(qh, ());
    creator.set_tf_named(manager_v1::TransferFunction::ExtLinear);
    creator.set_primaries_named(manager_v1::Primaries::Bt2020);
    creator.set_luminances(
        (luminances.min * 10_000.0).round() as u32,
        luminances.max as u32,
        luminances.reference as u32,
    );
    creator.create(
        qh,
        DescriptionData {
            surface,
            kind: DescriptionKind::Output(serial),
        },
    )
}

fn window_for(
    this: &mut WaylandClientStatePtr,
    surface: &ObjectId,
) -> Option<WaylandWindowStatePtr> {
    let client = this.get_client();
    let mut state = client.borrow_mut();
    get_window(&mut state, surface)
}

impl Dispatch<feedback_v1::WpColorManagementSurfaceFeedbackV1, ObjectId> for WaylandClientStatePtr {
    fn event(
        this: &mut Self,
        _: &feedback_v1::WpColorManagementSurfaceFeedbackV1,
        event: feedback_v1::Event,
        surface: &ObjectId,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if matches!(
            event,
            feedback_v1::Event::PreferredChanged { .. }
                | feedback_v1::Event::PreferredChanged2 { .. }
        ) && let Some(window) = window_for(this, surface)
        {
            window.colour_preferred_changed();
        }
    }
}

impl Dispatch<description_v1::WpImageDescriptionV1, DescriptionData> for WaylandClientStatePtr {
    fn event(
        this: &mut Self,
        description: &description_v1::WpImageDescriptionV1,
        event: description_v1::Event,
        data: &DescriptionData,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(window) = window_for(this, &data.surface) else {
            description.destroy();
            return;
        };
        match event {
            description_v1::Event::Ready { .. } | description_v1::Event::Ready2 { .. } => {
                window.colour_description_ready(description, data.kind);
            }
            description_v1::Event::Failed { msg, .. } => {
                log::info!("Image description failed: {msg}");
                window.colour_description_failed(description, data.kind);
            }
            _ => {}
        }
    }
}

impl Dispatch<info_v1::WpImageDescriptionInfoV1, InfoData> for WaylandClientStatePtr {
    fn event(
        this: &mut Self,
        _: &info_v1::WpImageDescriptionInfoV1,
        event: info_v1::Event,
        data: &InfoData,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(window) = window_for(this, &data.surface) else {
            return;
        };
        let generation = data.generation;
        match event {
            info_v1::Event::TfNamed { tf } => {
                window.colour_info(generation, InfoEvent::Transfer(transfer(tf)));
            }
            info_v1::Event::TfPower { .. } => {
                window.colour_info(generation, InfoEvent::Transfer(Transfer::Sdr));
            }
            info_v1::Event::Luminances {
                min_lum,
                max_lum,
                reference_lum,
            } => window.colour_info(
                generation,
                InfoEvent::Luminances(Luminances {
                    min: min_lum as f32 / 10_000.0,
                    max: max_lum as f32,
                    reference: reference_lum as f32,
                }),
            ),
            info_v1::Event::TargetLuminance { max_lum, .. } => {
                window.colour_info(generation, InfoEvent::TargetMax(max_lum as f32));
            }
            info_v1::Event::Done => window.colour_info_done(generation),
            // An ICC profile comes as a descriptor, closed as it's dropped.
            _ => {}
        }
    }
}

wayland_client::delegate_noop!(WaylandClientStatePtr: ignore creator_v1::WpImageDescriptionCreatorParamsV1);
wayland_client::delegate_noop!(WaylandClientStatePtr: ignore surface_v1::WpColorManagementSurfaceV1);
