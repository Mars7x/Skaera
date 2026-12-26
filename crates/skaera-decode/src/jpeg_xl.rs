//! JPEG XL, through `jxl` (jxl-rs), including animation and HDR. Only with
//! the `jpeg-xl` feature: an app that never shows one can leave its decoder
//! out, which is about 900 KB.

use crate::{
    DecodeError, DecodeTarget, DecodedImage, HdrFrames, ImageColorSpace, ImageInfo,
    decode::{finish, frame_delay, raster_info, too_long},
    decode_hdr::{HdrSource, finish_frame},
    hdr::{self, Primaries},
    resize,
};
use image::{Delay, Frame, RgbaImage};
use jxl::api::{
    AlphaMode, Event, JxlColorEncoding, JxlColorProfile, JxlDecoder, JxlDecoderOptions,
    JxlOutputBuffer, JxlPixelFormat, JxlPrimaries, JxlTransferFunction, JxlWhitePoint,
};
use smallvec::SmallVec;
use std::time::Duration;

fn error_of(error: jxl::error::Error) -> DecodeError {
    DecodeError::Invalid(format!("JPEG XL: {error}"))
}

/// Runs `decoder` until it has read the picture's header. The whole file is
/// in `input`, so running out means it's cut short.
fn basic_info(decoder: &mut JxlDecoder, input: &mut &[u8]) -> Result<(), DecodeError> {
    loop {
        match decoder.process(input, None, None).map_err(error_of)? {
            Event::BasicInfo => return Ok(()),
            Event::NeedMoreInput { .. } => {
                return Err(DecodeError::Invalid("JPEG XL file cut short".into()));
            }
            _ => {}
        }
    }
}

/// Reads its size without decoding its pixels.
pub(crate) fn probe(bytes: &[u8]) -> Result<ImageInfo, DecodeError> {
    let mut decoder = JxlDecoder::new(JxlDecoderOptions::default());
    let mut input = bytes;
    basic_info(&mut decoder, &mut input)?;
    let (width, height) = decoder.basic_info().expect("after BasicInfo").size;
    Ok(raster_info(width as u32, height as u32))
}

/// JPEG XL through jxl-rs, with every frame of an animation.
///
/// Decoded at full size, then scaled: jxl-rs can't decode at a reduced
/// size yet (libjxl/jxl-rs#857). A thumbnail could stop after the first,
/// 1:8 pass (the LF image) once it can, which would save most of the work
/// for small covers.
///
/// HDR pictures (PQ, HLG, or linear light above SDR white, by a simple
/// colour encoding) go to [`decode_in_hdr`], which decodes them
/// in float. An HDR picture described by an ICC profile is converted to sRGB
/// like any other profile, so its highlights clip.
pub(crate) fn decode(
    bytes: &[u8],
    target: DecodeTarget,
    every_frame: bool,
) -> Result<DecodedImage, DecodeError> {
    let mut options = JxlDecoderOptions::default();
    // The renderer takes straight alpha.
    options.alpha_mode = AlphaMode::Unpremultiplied;
    let mut decoder = JxlDecoder::new(options);
    let mut input = bytes;
    basic_info(&mut decoder, &mut input)?;

    let basic_info = decoder.basic_info().expect("after BasicInfo");
    let animated = every_frame && basic_info.animation.is_some();
    if let Some(source) = decoder.embedded_color_profile().and_then(|profile| {
        hdr_source(profile, basic_info.tone_mapping.intensity_target)
    }) {
        return decode_in_hdr(bytes, source, target, every_frame);
    }
    let (width, height) = basic_info.size;
    let extra_channels = basic_info.extra_channels.len();
    // Alpha comes interleaved in the RGBA buffer; any other extra channels
    // (depth, spot colours) are left out.
    decoder
        .set_pixel_format(JxlPixelFormat::rgba8(extra_channels))
        .map_err(error_of)?;
    let icc = decoder
        .output_color_profile()
        .and_then(profile_to_convert);

    let info = raster_info(width as u32, height as u32);
    let (out_width, out_height) = target.size_for(&info);
    let mut frames = SmallVec::new();
    // The size is the file's claim: held to the memory limit before it's
    // allocated.
    let mut full = vec![0u8; crate::within_memory_limit(width, height, 4)?];
    loop {
        match decoder.process(&mut input, None, None).map_err(error_of)? {
            Event::FrameHeader => {
                let duration = decoder.frame_header().and_then(|header| header.duration);
                let more = loop {
                    let mut buffers = [JxlOutputBuffer::new(&mut full, height, width * 4)];
                    match decoder
                        .process(&mut input, Some(&mut buffers), None)
                        .map_err(error_of)?
                    {
                        Event::FrameComplete { has_more_frames } => break has_more_frames,
                        Event::NeedMoreInput { .. } => {
                            return Err(DecodeError::Invalid("JPEG XL file cut short".into()));
                        }
                        _ => {}
                    }
                };
                // Scaled from the buffer as it is, which the next frame is
                // decoded over; at full size, the last frame's (or the only
                // one wanted) is kept rather than copied.
                let size = (width as u32, height as u32);
                let last = !more || !every_frame;
                let scaled = if last && size == (out_width, out_height) {
                    RgbaImage::from_raw(size.0, size.1, std::mem::take(&mut full))
                        .expect("sized to the picture")
                } else {
                    resize::resize_rgba_raw(&full, size, (out_width, out_height), false)
                };
                let delay = delay_of(duration, animated);
                frames.push(Frame::from_parts(
                    finish(scaled, icc.as_deref()),
                    0,
                    0,
                    delay,
                ));
                if too_long(frames.len(), (out_width, out_height), 4) {
                    frames.truncate(1);
                    break;
                }
                if !more || !every_frame {
                    break;
                }
            }
            Event::Complete => break,
            Event::NeedMoreInput { .. } => {
                return Err(DecodeError::Invalid("JPEG XL file cut short".into()));
            }
            Event::BasicInfo | Event::FrameComplete { .. } => {}
        }
    }
    if frames.is_empty() {
        return Err(DecodeError::Invalid("a JPEG XL file without frames".into()));
    }
    Ok(DecodedImage {
        frames,
        info,
        color_space: ImageColorSpace::Srgb,
        hdr: None,
    })
}

/// The ICC profile to convert a JPEG XL decoder's output from, or `None`
/// when it's already sRGB (as lossy, XYB-encoded files are by default).
fn profile_to_convert(profile: &JxlColorProfile) -> Option<Vec<u8>> {
    let srgb = |grey| JxlColorProfile::Simple(JxlColorEncoding::srgb(grey));
    if profile.same_color_encoding(&srgb(false)) || profile.same_color_encoding(&srgb(true)) {
        return None;
    }
    profile.try_as_icc().map(|icc| icc.into_owned())
}

/// A JPEG XL frame's delay from its duration in milliseconds: an
/// animation's held to [`frame_delay`]'s rule as GIF's and WebP's are (a
/// missing or zero duration is 100 ms), a still's 0.
fn delay_of(duration: Option<f64>, animated: bool) -> Delay {
    if !animated {
        return Delay::from_numer_denom_ms(0, 1);
    }
    let duration = duration
        .and_then(|ms| Duration::try_from_secs_f64(ms / 1000.).ok())
        .unwrap_or_default();
    frame_delay(Delay::from_saturating_duration(duration))
}

/// The HDR encoding a JPEG XL's colour profile describes, if it's HDR:
/// PQ or HLG, or linear light with an intensity target above SDR's
/// (255 cd/m², JPEG XL's default). ICC profiles aren't looked into.
fn hdr_source(
    profile: &JxlColorProfile,
    intensity_target: f32,
) -> Option<HdrSource> {
    let (primaries, white, transfer) = match profile {
        JxlColorProfile::Simple(JxlColorEncoding::RgbColorSpace {
            white_point,
            primaries,
            transfer_function,
            ..
        }) => (Some(primaries), white_point, transfer_function),
        JxlColorProfile::Simple(JxlColorEncoding::GrayscaleColorSpace {
            white_point,
            transfer_function,
            ..
        }) => (None, white_point, transfer_function),
        _ => return None,
    };
    let space = match transfer {
        JxlTransferFunction::PQ => ImageColorSpace::Pq,
        JxlTransferFunction::HLG => ImageColorSpace::Hlg,
        JxlTransferFunction::Linear if intensity_target > 255.0 => ImageColorSpace::LinearExtended,
        _ => return None,
    };
    let white = match white {
        JxlWhitePoint::D65 => hdr::D65,
        JxlWhitePoint::DCI => (0.314, 0.351),
        JxlWhitePoint::E => (1.0 / 3.0, 1.0 / 3.0),
        JxlWhitePoint::Chromaticity { wx, wy } => (*wx, *wy),
    };
    let rgb = match primaries {
        // Grey: any primaries with its white point give the same result.
        None => Primaries::BT2020.rgb,
        Some(JxlPrimaries::SRGB) => Primaries::BT709.rgb,
        Some(JxlPrimaries::BT2100) => Primaries::BT2020.rgb,
        Some(JxlPrimaries::P3) => Primaries::DISPLAY_P3.rgb,
        Some(JxlPrimaries::Chromaticities {
            rx,
            ry,
            gx,
            gy,
            bx,
            by,
        }) => [(*rx, *ry), (*gx, *gy), (*bx, *by)],
    };
    Some(HdrSource {
        space,
        primaries: Primaries { rgb, white },
        linear_nits: intensity_target,
    })
}

/// An HDR JPEG XL (its profile is `source`), every frame of it or the
/// first, in 32-bit float from jxl-rs, which leaves PQ and HLG encoded.
fn decode_in_hdr(
    bytes: &[u8],
    source: HdrSource,
    target: DecodeTarget,
    every_frame: bool,
) -> Result<DecodedImage, DecodeError> {
    let mut options = JxlDecoderOptions::default();
    options.alpha_mode = AlphaMode::Unpremultiplied;
    let mut decoder = JxlDecoder::new(options);
    let mut input = bytes;
    loop {
        match decoder.process(&mut input, None, None).map_err(error_of)? {
            Event::BasicInfo => break,
            Event::NeedMoreInput { .. } => {
                return Err(DecodeError::Invalid("JPEG XL file cut short".into()));
            }
            _ => {}
        }
    }
    let basic_info = decoder.basic_info().expect("after BasicInfo");
    let animated = every_frame && basic_info.animation.is_some();
    let (width, height) = basic_info.size;
    let extra_channels = basic_info.extra_channels.len();
    decoder
        .set_pixel_format(JxlPixelFormat::rgba_f32(extra_channels))
        .map_err(error_of)?;
    // Float output keeps the picture's own encoding when it's a simple
    // one, which an HDR profile is; anything else isn't what was planned.
    let output = decoder.output_color_profile().cloned();
    if output.as_ref().and_then(|p| p.transfer_function()) != basic_transfer(source.space).as_ref()
    {
        return Err(DecodeError::Invalid(
            "JPEG XL: HDR output in an unexpected colour space".into(),
        ));
    }

    let info = ImageInfo {
        width: width as u32,
        height: height as u32,
        vector: false,
    };
    let out_size = target.size_for(&info);
    let mut frames = SmallVec::new();
    let mut linear = Vec::new();
    let mut full = vec![0f32; crate::within_memory_limit(width, height, 16)?];
    loop {
        match decoder.process(&mut input, None, None).map_err(error_of)? {
            Event::FrameHeader => {
                let duration = decoder.frame_header().and_then(|header| header.duration);
                let more = loop {
                    let bytes: &mut [u8] = bytemuck::cast_slice_mut(&mut full);
                    let mut buffers = [JxlOutputBuffer::new(bytes, height, width * 16)];
                    match decoder
                        .process(&mut input, Some(&mut buffers), None)
                        .map_err(error_of)?
                    {
                        Event::FrameComplete { has_more_frames } => break has_more_frames,
                        Event::NeedMoreInput { .. } => {
                            return Err(DecodeError::Invalid("JPEG XL file cut short".into()));
                        }
                        _ => {}
                    }
                };
                let mut pixels = if more && every_frame {
                    full.clone()
                } else {
                    std::mem::take(&mut full)
                };
                let peak = source.linearize(&mut pixels);
                let delay = delay_of(duration, animated);
                linear.push((pixels, peak, delay));
                // They're scaled once all are here: till then they take what
                // the picture does, however small it's wanted.
                if too_long(linear.len(), (width as u32, height as u32), 16) {
                    linear.truncate(1);
                    break;
                }
                if !more || !every_frame {
                    break;
                }
            }
            Event::Complete => break,
            Event::NeedMoreInput { .. } => {
                return Err(DecodeError::Invalid("JPEG XL file cut short".into()));
            }
            Event::BasicInfo | Event::FrameComplete { .. } => {}
        }
    }
    if linear.is_empty() {
        return Err(DecodeError::Invalid("a JPEG XL file without frames".into()));
    }
    // One peak for the whole animation, so its frames tone map alike.
    let peak = linear.iter().map(|(_, peak, _)| *peak).fold(1.0, f32::max);
    let mut hdr_frames = SmallVec::new();
    for (pixels, _, delay) in linear {
        let (frame, hdr_frame) =
            finish_frame(&pixels, (info.width, info.height), out_size, peak, delay);
        frames.push(frame);
        hdr_frames.push(hdr_frame);
    }
    Ok(DecodedImage {
        frames,
        info,
        color_space: source.space,
        hdr: Some(HdrFrames {
            frames: hdr_frames,
            peak,
        }),
    })
}

fn basic_transfer(space: ImageColorSpace) -> Option<JxlTransferFunction> {
    match space {
        ImageColorSpace::Pq => Some(JxlTransferFunction::PQ),
        ImageColorSpace::Hlg => Some(JxlTransferFunction::HLG),
        ImageColorSpace::LinearExtended => Some(JxlTransferFunction::Linear),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color;
    use jxl::api::RenderingIntent;

    #[test]
    fn jxl_output_is_converted_unless_it_is_already_srgb() {
        let srgb = JxlColorProfile::Simple(JxlColorEncoding::srgb(false));
        assert!(profile_to_convert(&srgb).is_none());
        let p3 = JxlColorProfile::Simple(JxlColorEncoding::RgbColorSpace {
            white_point: JxlWhitePoint::D65,
            primaries: JxlPrimaries::P3,
            transfer_function: JxlTransferFunction::SRGB,
            rendering_intent: RenderingIntent::Relative,
        });
        let icc = profile_to_convert(&p3).expect("P3 needs converting");
        // The profile jxl-rs writes is one moxcms converts from.
        let mut pixels = vec![200, 100, 50, 255];
        assert!(color::convert_to_srgb(&mut pixels, &icc));
        assert!(
            pixels[0] > 200 && pixels[1] < 100 && pixels[2] < 50,
            "{pixels:?}"
        );
    }

    #[test]
    fn jxl_animations_keep_to_the_shortest_delay_as_gifs_do() {
        let ms = |delay: Delay| Duration::from(delay).as_millis();
        assert_eq!(ms(delay_of(None, true)), 100);
        assert_eq!(ms(delay_of(Some(0.), true)), 100);
        assert_eq!(ms(delay_of(Some(10.), true)), 100);
        assert_eq!(ms(delay_of(Some(-5.), true)), 100);
        assert_eq!(ms(delay_of(Some(f64::NAN), true)), 100);
        assert_eq!(ms(delay_of(Some(40.), true)), 40);
        // A still's delay means nothing; it's 0, as other stills' are.
        assert_eq!(ms(delay_of(Some(40.), false)), 0);
    }
}
