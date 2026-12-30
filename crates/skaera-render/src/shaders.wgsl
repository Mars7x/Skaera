fn color_brightness(color: vec3<f32>) -> f32 {
    // REC. 601 luminance coefficients for perceived brightness
    return dot(color, vec3<f32>(0.30, 0.59, 0.11));
}

fn light_on_dark_contrast(enhancedContrast: f32, color: vec3<f32>) -> f32 {
    let brightness = color_brightness(color);
    let multiplier = saturate(4.0 * (0.75 - brightness));
    return enhancedContrast * multiplier;
}

fn enhance_contrast(alpha: f32, k: f32) -> f32 {
    return alpha * (k + 1.0) / (alpha * k + 1.0);
}

fn apply_alpha_correction(a: f32, b: f32, g: vec4<f32>) -> f32 {
    let brightness_adjustment = g.x * b + g.y;
    let correction = brightness_adjustment * a + (g.z * b + g.w);
    return a + a * (1.0 - a) * correction;
}

fn apply_contrast_and_gamma_correction(sample: f32, color: vec3<f32>, enhanced_contrast_factor: f32, gamma_ratios: vec4<f32>) -> f32 {
    let enhanced_contrast = light_on_dark_contrast(enhanced_contrast_factor, color);
    let brightness = color_brightness(color);

    let contrasted = enhance_contrast(sample, enhanced_contrast);
    return apply_alpha_correction(contrasted, brightness, gamma_ratios);
}

struct GlobalParams {
    viewport_size: vec2<f32>,
    premultiplied_alpha: u32,
    // 1 when the frame is HDR: see "output" below.
    hdr_output: u32,
    output_white: f32,
    output_headroom: f32,
    pad0: u32,
    pad1: u32,
}

var<uniform> globals: GlobalParams;
var<uniform> gamma_ratios: vec4<f32>;
var<uniform> grayscale_enhanced_contrast: f32;
var t_sprite: texture_2d<f32>;
var s_sprite: sampler;

const M_PI_F: f32 = 3.1415926;
const GRAYSCALE_FACTORS: vec3<f32> = vec3<f32>(0.2126, 0.7152, 0.0722);

struct Bounds {
    origin: vec2<f32>,
    size: vec2<f32>,
}

struct Corners {
    top_left: f32,
    top_right: f32,
    bottom_right: f32,
    bottom_left: f32,
}

// What may be drawn: a rectangle, clipped in the vertex stage, with
// rounded corners, clipped per fragment.
struct ContentMask {
    bounds: Bounds,
    corner_radii: Corners,
    // The rounded shape the radii belong to (see ContentMask).
    corner_bounds: Bounds,
}

struct Edges {
    top: f32,
    right: f32,
    bottom: f32,
    left: f32,
}

struct Hsla {
    h: f32,
    s: f32,
    l: f32,
    a: f32,
}

struct LinearColorStop {
    color: Hsla,
    percentage: f32,
}

struct Background {
    // 0u is Solid
    // 1u is LinearGradient
    // 2u is PatternSlash
    // 3u is RadialLight
    tag: u32,
    // 0u is sRGB linear color
    // 1u is Oklab color
    color_space: u32,
    solid: Hsla,
    gradient_angle_or_pattern_height: f32,
    colors: array<LinearColorStop, 2>,
    // How much a gradient's alpha varies from pixel to pixel.
    dither: f32,
}

struct AtlasTextureId {
    index: u32,
    kind: u32,
}

struct AtlasBounds {
    origin: vec2<i32>,
    size: vec2<i32>,
}

struct AtlasTile {
    texture_id: AtlasTextureId,
    tile_id: u32,
    padding: u32,
    bounds: AtlasBounds,
}

struct TransformationMatrix {
    rotation_scale: mat2x2<f32>,
    translation: vec2<f32>,
}

fn to_device_position_impl(position: vec2<f32>) -> vec4<f32> {
    let device_position = position / globals.viewport_size * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0);
    return vec4<f32>(device_position, 0.0, 1.0);
}

fn to_device_position(unit_vertex: vec2<f32>, bounds: Bounds) -> vec4<f32> {
    let position = unit_vertex * vec2<f32>(bounds.size) + bounds.origin;
    return to_device_position_impl(position);
}

fn to_device_position_transformed(unit_vertex: vec2<f32>, bounds: Bounds, transform: TransformationMatrix) -> vec4<f32> {
    let position = unit_vertex * vec2<f32>(bounds.size) + bounds.origin;
    //Note: Rust side stores it as row-major, so transposing here
    let transformed = transpose(transform.rotation_scale) * position + transform.translation;
    return to_device_position_impl(transformed);
}

// A unit vertex moved one device pixel outward from `size`. Quads and images
// shade their own antialiased edge from a signed distance field, but only the
// pixels inside their rasterized rectangle are shaded: at a fractional
// position the half-covered pixels just past the right and bottom edges were
// never drawn, and those edges looked clipped. One pixel more on every side
// lets the field fade them; pixels further out get no coverage.
fn expand_unit_vertex(unit_vertex: vec2<f32>, size: vec2<f32>) -> vec2<f32> {
    let safe = max(size, vec2<f32>(1e-4));
    return (unit_vertex * (safe + 2.0) - 1.0) / safe;
}

fn to_tile_position(unit_vertex: vec2<f32>, tile: AtlasTile) -> vec2<f32> {
  let atlas_size = vec2<f32>(textureDimensions(t_sprite, 0));
  return (vec2<f32>(tile.bounds.origin) + unit_vertex * vec2<f32>(tile.bounds.size)) / atlas_size;
}

fn distance_from_clip_rect_impl(position: vec2<f32>, clip_bounds: Bounds) -> vec4<f32> {
    let tl = position - clip_bounds.origin;
    let br = clip_bounds.origin + clip_bounds.size - position;
    return vec4<f32>(tl.x, br.x, tl.y, br.y);
}

fn distance_from_clip_rect(unit_vertex: vec2<f32>, bounds: Bounds, clip_bounds: Bounds) -> vec4<f32> {
    let position = unit_vertex * vec2<f32>(bounds.size) + bounds.origin;
    return distance_from_clip_rect_impl(position, clip_bounds);
}

fn distance_from_clip_rect_transformed(unit_vertex: vec2<f32>, bounds: Bounds, clip_bounds: Bounds, transform: TransformationMatrix) -> vec4<f32> {
    let position = unit_vertex * vec2<f32>(bounds.size) + bounds.origin;
    let transformed = transpose(transform.rotation_scale) * position + transform.translation;
    return distance_from_clip_rect_impl(transformed, clip_bounds);
}

// https://gamedev.stackexchange.com/questions/92015/optimized-linear-to-srgb-glsl
fn srgb_to_linear(srgb: vec3<f32>) -> vec3<f32> {
    let cutoff = srgb < vec3<f32>(0.04045);
    let higher = pow((srgb + vec3<f32>(0.055)) / vec3<f32>(1.055), vec3<f32>(2.4));
    let lower = srgb / vec3<f32>(12.92);
    return select(higher, lower, cutoff);
}

fn linear_to_srgb(linear: vec3<f32>) -> vec3<f32> {
    let cutoff = linear < vec3<f32>(0.0031308);
    let higher = vec3<f32>(1.055) * pow(linear, vec3<f32>(1.0 / 2.4)) - vec3<f32>(0.055);
    let lower = linear * vec3<f32>(12.92);
    return select(higher, lower, cutoff);
}

/// Convert a linear color to sRGBA space.
fn linear_to_srgba(color: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(linear_to_srgb(color.rgb), color.a);
}

/// Convert a sRGBA color to linear space.
fn srgba_to_linear(color: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(srgb_to_linear(color.rgb), color.a);
}

/// Hsla to linear RGBA conversion.
fn hsla_to_rgba(hsla: Hsla) -> vec4<f32> {
    let h = hsla.h * 6.0; // Now, it's an angle but scaled in [0, 6) range
    let s = hsla.s;
    let l = hsla.l;
    let a = hsla.a;

    let c = (1.0 - abs(2.0 * l - 1.0)) * s;
    let x = c * (1.0 - abs(h % 2.0 - 1.0));
    let m = l - c / 2.0;
    var color = vec3<f32>(m);

    if (h >= 0.0 && h < 1.0) {
        color.r += c;
        color.g += x;
    } else if (h >= 1.0 && h < 2.0) {
        color.r += x;
        color.g += c;
    } else if (h >= 2.0 && h < 3.0) {
        color.g += c;
        color.b += x;
    } else if (h >= 3.0 && h < 4.0) {
        color.g += x;
        color.b += c;
    } else if (h >= 4.0 && h < 5.0) {
        color.r += x;
        color.b += c;
    } else {
        color.r += c;
        color.b += x;
    }

    return vec4<f32>(color, a);
}

/// Convert a linear sRGB to Oklab space.
/// Reference: https://bottosson.github.io/posts/oklab/#converting-from-linear-srgb-to-oklab
fn linear_srgb_to_oklab(color: vec4<f32>) -> vec4<f32> {
	let l = 0.4122214708 * color.r + 0.5363325363 * color.g + 0.0514459929 * color.b;
	let m = 0.2119034982 * color.r + 0.6806995451 * color.g + 0.1073969566 * color.b;
	let s = 0.0883024619 * color.r + 0.2817188376 * color.g + 0.6299787005 * color.b;

	let l_ = pow(l, 1.0 / 3.0);
	let m_ = pow(m, 1.0 / 3.0);
	let s_ = pow(s, 1.0 / 3.0);

	return vec4<f32>(
		0.2104542553 * l_ + 0.7936177850 * m_ - 0.0040720468 * s_,
		1.9779984951 * l_ - 2.4285922050 * m_ + 0.4505937099 * s_,
		0.0259040371 * l_ + 0.7827717662 * m_ - 0.8086757660 * s_,
		color.a
	);
}

/// Convert an Oklab color to linear sRGB space.
fn oklab_to_linear_srgb(color: vec4<f32>) -> vec4<f32> {
	let l_ = color.r + 0.3963377774 * color.g + 0.2158037573 * color.b;
	let m_ = color.r - 0.1055613458 * color.g - 0.0638541728 * color.b;
	let s_ = color.r - 0.0894841775 * color.g - 1.2914855480 * color.b;

	let l = l_ * l_ * l_;
	let m = m_ * m_ * m_;
	let s = s_ * s_ * s_;

	return vec4<f32>(
		4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
		-1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
		-0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
		color.a
	);
}

fn over(below: vec4<f32>, above: vec4<f32>) -> vec4<f32> {
    let alpha = above.a + below.a * (1.0 - above.a);
    let color = (above.rgb * above.a + below.rgb * below.a * (1.0 - above.a)) / alpha;
    return vec4<f32>(color, alpha);
}

// A standard gaussian function, used for weighting samples
// A box shadow's blur radius is CSS's: the Gaussian's standard deviation is
// half of it (CSS Backgrounds 3, "box-shadow"). Taken as the deviation
// itself, as GPUI did, every shadow spread twice as far as it was written.
fn shadow_sigma(blur_radius: f32) -> f32 {
    return 0.5 * blur_radius;
}

fn gaussian(x: f32, sigma: f32) -> f32{
    return exp(-(x * x) / (2.0 * sigma * sigma)) / (sqrt(2.0 * M_PI_F) * sigma);
}

// This approximates the error function, needed for the gaussian integral
fn erf(v: vec2<f32>) -> vec2<f32> {
    let s = sign(v);
    let a = abs(v);
    let r1 = 1.0 + (0.278393 + (0.230389 + (0.000972 + 0.078108 * a) * a) * a) * a;
    let r2 = r1 * r1;
    return s - s / (r2 * r2);
}

fn blur_along_x(x: f32, y: f32, sigma: f32, corner: f32, half_size: vec2<f32>) -> f32 {
  let delta = min(half_size.y - corner - abs(y), 0.0);
  let curved = half_size.x - corner + sqrt(max(0.0, corner * corner - delta * delta));
  let integral = 0.5 + 0.5 * erf((x + vec2<f32>(-curved, curved)) * (sqrt(0.5) / sigma));
  return integral.y - integral.x;
}

// Selects corner radius based on quadrant.
fn pick_corner_radius(center_to_point: vec2<f32>, radii: Corners) -> f32 {
    if (center_to_point.x < 0.0) {
        if (center_to_point.y < 0.0) {
            return radii.top_left;
        } else {
            return radii.bottom_left;
        }
    } else {
        if (center_to_point.y < 0.0) {
            return radii.top_right;
        } else {
            return radii.bottom_right;
        }
    }
}

// Signed distance of the point to the quad's border - positive outside the
// border, and negative inside.
//
// See comments on similar code using `quad_sdf_impl` in `fs_quad` for
// explanation.
// Something turned by an angle, in radians clockwise: the box round it is
// its bounds. A point in that box turned back to where it was before the
// turn, and what the bounds were then, from its width over its height.
struct TurnedBack {
    point: vec2<f32>,
    bounds: Bounds,
}
fn turned_back(point: vec2<f32>, round: Bounds, ratio: f32, angle: f32) -> TurnedBack {
    if (angle == 0.0) {
        return TurnedBack(point, round);
    }
    let c = cos(angle);
    let s = sin(angle);
    let width = round.size.x / (abs(c) + abs(s) / ratio);
    let size = vec2<f32>(width, width / ratio);
    let center = round.origin + round.size / 2.0;
    let off = point - center;
    let back = vec2<f32>(off.x * c + off.y * s, off.y * c - off.x * s);
    return TurnedBack(center + back, Bounds(center - size / 2.0, size));
}

fn quad_sdf(point: vec2<f32>, bounds: Bounds, corner_radii: Corners) -> f32 {
    let half_size = bounds.size / 2.0;
    let center = bounds.origin + half_size;
    let center_to_point = point - center;
    let corner_radius = pick_corner_radius(center_to_point, corner_radii);
    let corner_to_point = abs(center_to_point) - half_size;
    let corner_center_to_point = corner_to_point + corner_radius;
    return quad_sdf_impl(corner_center_to_point, corner_radius);
}

fn quad_sdf_impl(corner_center_to_point: vec2<f32>, corner_radius: f32) -> f32 {
    if (corner_radius == 0.0) {
        // Fast path for unrounded corners.
        return max(corner_center_to_point.x, corner_center_to_point.y);
    } else {
        // Signed distance of the point from a quad that is inset by corner_radius.
        // It is negative inside this quad, and positive outside.
        let signed_distance_to_inset_quad =
            // 0 inside the inset quad, and positive outside.
            length(max(vec2<f32>(0.0), corner_center_to_point)) +
            // 0 outside the inset quad, and negative inside.
            min(0.0, max(corner_center_to_point.x, corner_center_to_point.y));

        return signed_distance_to_inset_quad - corner_radius;
    }
}

// Abstract away the final color transformation based on the
// target alpha compositing mode.
// How much of the pixel at `point` lies within the mask's rounded corners;
// the rectangle itself is clipped in the vertex stage.
fn content_mask_coverage(point: vec2<f32>, mask: ContentMask) -> f32 {
    let r = mask.corner_radii;
    if (max(max(r.top_left, r.top_right), max(r.bottom_right, r.bottom_left)) == 0.0) {
        return 1.0;
    }
    return saturate(0.5 - quad_sdf(point, mask.corner_bounds, r));
}

// --- output: SDR or HDR frames --- //
//
// Everything is drawn and blended as sRGB-encoded values, in SDR and HDR
// alike, so the interface (blending, text, glass) is the same in both. An
// SDR frame (8-bit) takes those values as they are. In HDR the scene is
// drawn into a 16-bit float target in the same encoding, and `fs_output`
// then converts it to the frame: linear light with BT.2020 primaries, where
// reference white is `output_white`. HDR pictures reach that target
// encoded through the same curve, extended past 1.0 (and below 0, for
// colours outside sRGB's gamut), so their highlights survive to the frame.
// The Rust mirror of the encoding, with its tests, is `render/colour.rs`.

const BT709_TO_BT2020: mat3x3<f32> = mat3x3<f32>(
    vec3<f32>(0.6274039, 0.06909732, 0.01639144),
    vec3<f32>(0.32928303, 0.91954035, 0.088013254),
    vec3<f32>(0.043313086, 0.011362307, 0.8955953),
);
const BT2020_TO_BT709: mat3x3<f32> = mat3x3<f32>(
    vec3<f32>(1.6604911, -0.12455054, -0.018150765),
    vec3<f32>(-0.5876411, 1.1329, -0.10057883),
    vec3<f32>(-0.07284991, -0.008349406, 1.1187296),
);

// The curve an SDR frame is shown with: Mutter reads sRGB as gamma 2.2,
// so decoding with it makes the interface match every other SDR window.
const SDR_GAMMA: f32 = 2.2;

// The curve both ways, mirrored below 0 and unbounded above 1.
fn encode_extended(linear: vec3<f32>) -> vec3<f32> {
    return sign(linear) * pow(abs(linear), vec3<f32>(1.0 / SDR_GAMMA));
}
fn decode_extended(encoded: vec3<f32>) -> vec3<f32> {
    return sign(encoded) * pow(abs(encoded), vec3<f32>(SDR_GAMMA));
}

fn blend_color(color: vec4<f32>, alpha_factor: f32) -> vec4<f32> {
    let alpha = color.a * alpha_factor;
    let multiplier = select(1.0, alpha, globals.premultiplied_alpha != 0u);
    return vec4<f32>(color.rgb * multiplier, alpha);
}

// Where tone mapping's shoulder starts, as a share of the headroom.
const TONE_MAP_KNEE: f32 = 0.6;

// Fits a linear value from a picture whose brightest is `peak` (over
// reference white) onto a frame that shows up to `headroom`. The mirror of
// `skaera_decode::hdr::tone_map_value`, which explains it.
fn tone_map_value(x: f32, peak: f32, headroom_asked: f32) -> f32 {
    let headroom = max(headroom_asked, 1.0);
    if (peak <= headroom) {
        return min(x, headroom);
    }
    let knee = TONE_MAP_KNEE * headroom;
    if (x <= knee) {
        return x;
    }
    let span = headroom - knee;
    let white = (peak - knee) / span;
    let u = min((x - knee) / span, white);
    let r = u * (1.0 + u / (white * white)) / (1.0 + u);
    return knee + span * r;
}

// Tone maps by the brightest channel, keeping the hue.
fn tone_map(c: vec3<f32>, peak: f32, headroom: f32) -> vec3<f32> {
    let m = max(c.r, max(c.g, c.b));
    if (m <= 0.0) {
        return c;
    }
    return c * (tone_map_value(m, peak, headroom) / m);
}

// An HDR picture's texel (linear BT.2020, 1.0 at reference white, straight
// alpha) as the target takes it: at its true brightness in HDR, up to the
// headroom; tone mapped into an SDR frame (which only happens for a
// frame or so after the window leaves an HDR display: in SDR, pictures
// draw their 8-bit frames).
fn blend_hdr_color(color: vec4<f32>, peak: f32, alpha_factor: f32) -> vec4<f32> {
    let alpha = color.a * alpha_factor;
    let linear = max(color.rgb, vec3<f32>(0.0));
    var rgb: vec3<f32>;
    if (globals.hdr_output != 0u) {
        // Encoded as the interface is, past 1.0 for highlights: `fs_output`
        // decodes it back exactly.
        rgb = encode_extended(BT2020_TO_BT709 * tone_map(linear, peak, globals.output_headroom));
    } else {
        rgb = linear_to_srgb(saturate(BT2020_TO_BT709 * tone_map(linear, peak, 1.0)));
    }
    let multiplier = select(1.0, alpha, globals.premultiplied_alpha != 0u);
    return vec4<f32>(rgb * multiplier, alpha);
}


struct GradientColor {
    solid: vec4<f32>,
    color0: vec4<f32>,
    color1: vec4<f32>,
}

fn prepare_gradient_color(tag: u32, color_space: u32,
    solid: Hsla, colors: array<LinearColorStop, 2>) -> GradientColor {
    var result = GradientColor();

    if (tag == 0u || tag == 2u || tag == 3u) {
        result.solid = hsla_to_rgba(solid);
    } else if (tag == 1u) {
        // The hsla_to_rgba is returns a linear sRGB color
        result.color0 = hsla_to_rgba(colors[0].color);
        result.color1 = hsla_to_rgba(colors[1].color);

        // Prepare color space in vertex for avoid conversion
        // in fragment shader for performance reasons
        if (color_space == 0u) {
            // sRGB
            result.color0 = linear_to_srgba(result.color0);
            result.color1 = linear_to_srgba(result.color1);
        } else if (color_space == 1u) {
            // Oklab
            result.color0 = linear_srgb_to_oklab(result.color0);
            result.color1 = linear_srgb_to_oklab(result.color1);
        }
    }

    return result;
}

// Interleaved gradient noise, 0 to 1, fixed to the pixel: what breaks up the
// steps of a soft gradient in 8 bits, too fine to see as grain.
fn pixel_noise(position: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(floor(position), vec2<f32>(0.06711056, 0.00583715))));
}

fn gradient_color(background: Background, position: vec2<f32>, bounds: Bounds,
    solid_color: vec4<f32>, color0: vec4<f32>, color1: vec4<f32>) -> vec4<f32> {
    var background_color = vec4<f32>(0.0);

    switch (background.tag) {
        default: {
            return solid_color;
        }
        case 1u: {
            // Linear gradient background.
            // -90 degrees to match the CSS gradient angle.
            let angle = background.gradient_angle_or_pattern_height;
            let radians = (angle % 360.0 - 90.0) * M_PI_F / 180.0;
            var direction = vec2<f32>(cos(radians), sin(radians));
            let stop0_percentage = background.colors[0].percentage;
            let stop1_percentage = background.colors[1].percentage;

            // Expand the short side to be the same as the long side
            if (bounds.size.x > bounds.size.y) {
                direction.y *= bounds.size.y / bounds.size.x;
            } else {
                direction.x *= bounds.size.x / bounds.size.y;
            }

            // Get the t value for the linear gradient with the color stop percentages.
            let half_size = bounds.size / 2.0;
            let center = bounds.origin + half_size;
            let center_to_point = position - center;
            var t = dot(center_to_point, direction) / length(direction);
            // Check the direct to determine the use x or y
            if (abs(direction.x) > abs(direction.y)) {
                t = (t + half_size.x) / bounds.size.x;
            } else {
                t = (t + half_size.y) / bounds.size.y;
            }

            // Adjust t based on the stop percentages
            t = (t - stop0_percentage) / (stop1_percentage - stop0_percentage);
            t = clamp(t, 0.0, 1.0);

            switch (background.color_space) {
                default: {
                    background_color = srgba_to_linear(mix(color0, color1, t));
                }
                case 1u: {
                    let oklab_color = mix(color0, color1, t);
                    background_color = oklab_to_linear_srgb(oklab_color);
                }
            }
            if (background.dither > 0.0 && globals.hdr_output == 0u) {
                // Keep both endpoints exact, including an almost invisible
                // shadow animating out. Fixed pixel noise cannot shimmer.
                let room = min(background_color.a, 1.0 - background_color.a);
                let amount = min(background.dither, 2.0 * room);
                background_color.a += (pixel_noise(position) - 0.5) * amount;
            }
        }
        case 2u: {
            let gradient_angle_or_pattern_height = background.gradient_angle_or_pattern_height;
            let pattern_width = (gradient_angle_or_pattern_height / 65535.0f) / 255.0f;
            let pattern_interval = (gradient_angle_or_pattern_height % 65535.0f) / 255.0f;
            let pattern_height = pattern_width + pattern_interval;
            let stripe_angle = M_PI_F / 4.0;
            let pattern_period = pattern_height * sin(stripe_angle);
            let rotation = mat2x2<f32>(
                cos(stripe_angle), -sin(stripe_angle),
                sin(stripe_angle), cos(stripe_angle)
            );
            let relative_position = position - bounds.origin;
            let rotated_point = rotation * relative_position;
            let pattern = rotated_point.x % pattern_period;
            let distance = min(pattern, pattern_period - pattern) - pattern_period * (pattern_width / pattern_height) /  2.0f;
            background_color = solid_color;
            background_color.a *= saturate(0.5 - distance);
        }
        case 3u: {
            // A round light: all of it in the middle, and none at the edge.
            let half_size = bounds.size / 2.0;
            let out = length((position - bounds.origin - half_size) / half_size);
            let left = saturate(1.0 - out);
            let lit = left * left;
            background_color = solid_color;
            background_color.a *= lit;
            if (globals.hdr_output == 0u && background_color.a > 0.0) {
                // One level of noise once it's blended, in every channel.
                let noise = (pixel_noise(position) - 0.5) / 255.0;
                let page = hsla_to_rgba(background.colors[0].color).rgb;
                let more = background_color.rgb - page;
                var light = background_color.rgb * background_color.a;
                var alpha = background_color.a;
                // A GPU may round what it leaves of the page by itself, which
                // goes down a level all at once, in a ring. So all of the page is
                // left, and the light only added, which takes this little alpha.
                // Where it's darker than the page, as little of that goes as has
                // to, in whole levels mixed from pixel to pixel, and the light
                // makes up for the level it is.
                if (globals.premultiplied_alpha != 0u) {
                    let least = max(-more / max(page, vec3<f32>(0.001)), vec3<f32>(0.0));
                    let gone = max(least.r, max(least.g, least.b)) * background_color.a;
                    alpha = 0.0001;
                    if (gone > 0.0) {
                        let other = pixel_noise(position + vec2<f32>(47.0, 17.0));
                        alpha = min((floor(gone * 255.0 + other) + 1.0) / 255.0, 1.0);
                    }
                    light = more * background_color.a + page * alpha;
                }
                light = max(light + noise, vec3<f32>(0.0));
                background_color = vec4<f32>(light / alpha, alpha);
            }
        }
    }

    return background_color;
}

// --- quads --- //

struct Quad {
    order: u32,
    border_style: u32,
    bounds: Bounds,
    content_mask: ContentMask,
    background: Background,
    border_color: Hsla,
    corner_radii: Corners,
    border_widths: Edges,
}
var<storage, read> b_quads: array<Quad>;

struct QuadVarying {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat) border_color: vec4<f32>,
    @location(1) @interpolate(flat) quad_id: u32,
    // TODO: use `clip_distance` once Naga supports it
    @location(2) clip_distances: vec4<f32>,
    @location(3) @interpolate(flat) background_solid: vec4<f32>,
    @location(4) @interpolate(flat) background_color0: vec4<f32>,
    @location(5) @interpolate(flat) background_color1: vec4<f32>,
}

@vertex
fn vs_quad(@builtin(vertex_index) vertex_id: u32, @builtin(instance_index) instance_id: u32) -> QuadVarying {
    let quad = b_quads[instance_id];
    let unit_vertex = expand_unit_vertex(
        vec2<f32>(f32(vertex_id & 1u), 0.5 * f32(vertex_id & 2u)),
        vec2<f32>(quad.bounds.size),
    );

    var out = QuadVarying();
    out.position = to_device_position(unit_vertex, quad.bounds);

    let gradient = prepare_gradient_color(
        quad.background.tag,
        quad.background.color_space,
        quad.background.solid,
        quad.background.colors
    );
    out.background_solid = gradient.solid;
    out.background_color0 = gradient.color0;
    out.background_color1 = gradient.color1;
    out.border_color = hsla_to_rgba(quad.border_color);
    out.quad_id = instance_id;
    out.clip_distances = distance_from_clip_rect(unit_vertex, quad.bounds, quad.content_mask.bounds);
    return out;
}

@fragment
fn fs_quad(input: QuadVarying) -> @location(0) vec4<f32> {
    // Alpha clip first, since we don't have `clip_distance`.
    if (any(input.clip_distances < vec4<f32>(0.0))) {
        return vec4<f32>(0.0);
    }

    let quad = b_quads[input.quad_id];
    let clip = content_mask_coverage(input.position.xy, quad.content_mask);

    let background_color = gradient_color(quad.background, input.position.xy, quad.bounds,
        input.background_solid, input.background_color0, input.background_color1);

    let unrounded = quad.corner_radii.top_left == 0.0 &&
        quad.corner_radii.bottom_left == 0.0 &&
        quad.corner_radii.top_right == 0.0 &&
        quad.corner_radii.bottom_right == 0.0;

    // Fast path when the quad is not rounded and doesn't have any border.
    // Quads are rasterized a pixel beyond their bounds for antialiasing, so
    // even here coverage falls off at the edges: filled whole, the margin
    // painted a pixel too far, showing as tabs where the clip met it.
    if (quad.border_widths.top == 0.0 &&
            quad.border_widths.left == 0.0 &&
            quad.border_widths.right == 0.0 &&
            quad.border_widths.bottom == 0.0 &&
            unrounded) {
        let inside = input.position.xy - quad.bounds.origin;
        let edge = min(inside, quad.bounds.size - inside);
        let coverage = saturate(min(edge.x, edge.y) + 0.5);
        return blend_color(background_color, coverage * clip);
    }

    let size = quad.bounds.size;
    let half_size = size / 2.0;
    let point = input.position.xy - quad.bounds.origin;
    let center_to_point = point - half_size;

    // Signed distance field threshold for inclusion of pixels. 0.5 is the
    // minimum distance between the center of the pixel and the edge.
    let antialias_threshold = 0.5;

    // Radius of the nearest corner
    let corner_radius = pick_corner_radius(center_to_point, quad.corner_radii);

    // Width of the nearest borders
    let border = vec2<f32>(
        select(
            quad.border_widths.right,
            quad.border_widths.left,
            center_to_point.x < 0.0),
        select(
            quad.border_widths.bottom,
            quad.border_widths.top,
            center_to_point.y < 0.0));

    // 0-width borders are reduced so that `inner_sdf >= antialias_threshold`.
    // The purpose of this is to not draw antialiasing pixels in this case.
    let reduced_border =
        vec2<f32>(select(border.x, -antialias_threshold, border.x == 0.0),
                  select(border.y, -antialias_threshold, border.y == 0.0));

    // Vector from the corner of the quad bounds to the point, after mirroring
    // the point into the bottom right quadrant. Both components are <= 0.
    let corner_to_point = abs(center_to_point) - half_size;

    // Vector from the point to the center of the rounded corner's circle, also
    // mirrored into bottom right quadrant.
    let corner_center_to_point = corner_to_point + corner_radius;

    // Whether the nearest point on the border is rounded
    let is_near_rounded_corner =
            corner_center_to_point.x >= 0 &&
            corner_center_to_point.y >= 0;

    // Vector from straight border inner corner to point.
    let straight_border_inner_corner_to_point = corner_to_point + reduced_border;

    // Whether the point is beyond the inner edge of the straight border.
    let is_beyond_inner_straight_border =
            straight_border_inner_corner_to_point.x > 0 ||
            straight_border_inner_corner_to_point.y > 0;

    // Whether the point is far enough inside the quad, such that the pixels are
    // not affected by the straight border.
    let is_within_inner_straight_border =
        straight_border_inner_corner_to_point.x < -antialias_threshold &&
        straight_border_inner_corner_to_point.y < -antialias_threshold;

    // Fast path for points that must be part of the background.
    //
    // This could be optimized further for large rounded corners by including
    // points in an inscribed rectangle, or some other quick linear check.
    // However, that might negatively impact performance in the case of
    // reasonable sizes for rounded corners.
    if (is_within_inner_straight_border && !is_near_rounded_corner) {
        return blend_color(background_color, clip);
    }

    // Signed distance of the point to the outside edge of the quad's border. It
    // is positive outside this edge, and negative inside.
    let outer_sdf = quad_sdf_impl(corner_center_to_point, corner_radius);

    // Approximate signed distance of the point to the inside edge of the quad's
    // border. It is negative outside this edge (within the border), and
    // positive inside.
    //
    // This is not always an accurate signed distance:
    // * The rounded portions with varying border width use an approximation of
    //   nearest-point-on-ellipse.
    // * When it is quickly known to be outside the edge, -1.0 is used.
    var inner_sdf = 0.0;
    if (corner_center_to_point.x <= 0 || corner_center_to_point.y <= 0) {
        // Fast paths for straight borders.
        inner_sdf = -max(straight_border_inner_corner_to_point.x,
                         straight_border_inner_corner_to_point.y);
    } else if (is_beyond_inner_straight_border) {
        // Fast path for points that must be outside the inner edge.
        inner_sdf = -1.0;
    } else if (reduced_border.x == reduced_border.y) {
        // Fast path for circular inner edge.
        inner_sdf = -(outer_sdf + reduced_border.x);
    } else {
        let ellipse_radii = max(vec2<f32>(0.0), corner_radius - reduced_border);
        inner_sdf = quarter_ellipse_sdf(corner_center_to_point, ellipse_radii);
    }

    // Negative when inside the border
    let border_sdf = max(inner_sdf, outer_sdf);

    var color = background_color;
    if (border_sdf < antialias_threshold) {
        var border_color = input.border_color;

        // Dashed border logic when border_style == 1
        if (quad.border_style == 1) {
            // Position along the perimeter in "dash space", where each dash
            // period has length 1
            var t = 0.0;

            // Total number of dash periods, so that the dash spacing can be
            // adjusted to evenly divide it
            var max_t = 0.0;

            // Border width is proportional to dash size. This is the behavior
            // used by browsers, but also avoids dashes from different segments
            // overlapping when dash size is smaller than the border width.
            //
            // Dash pattern: (2 * border width) dash, (1 * border width) gap
            let dash_length_per_width = 2.0;
            let dash_gap_per_width = 1.0;
            let dash_period_per_width = dash_length_per_width + dash_gap_per_width;

            // Since the dash size is determined by border width, the density of
            // dashes varies. Multiplying a pixel distance by this returns a
            // position in dash space - it has units (dash period / pixels). So
            // a dash velocity of (1 / 10) is 1 dash every 10 pixels.
            var dash_velocity = 0.0;

            // Dividing this by the border width gives the dash velocity
            let dv_numerator = 1.0 / dash_period_per_width;

            if (unrounded) {
                // When corners aren't rounded, the dashes are separately laid
                // out on each straight line, rather than around the whole
                // perimeter. This way each line starts and ends with a dash.
                let is_horizontal =
                        corner_center_to_point.x <
                        corner_center_to_point.y;

                // When applying dashed borders to just some, not all, the sides.
                // The way we chose border widths above sometimes comes with a 0 width value.
                // So we choose again to avoid division by zero.
                // TODO: A better solution exists taking a look at the whole file.
                // this does not fix single dashed borders at the corners
                let dashed_border = vec2<f32>(
                        max(
                            quad.border_widths.bottom,
                            quad.border_widths.top,
                        ),
                        max(
                            quad.border_widths.right,
                            quad.border_widths.left,
                        )
                   );

                let border_width = select(dashed_border.y, dashed_border.x, is_horizontal);
                dash_velocity = dv_numerator / border_width;
                t = select(point.y, point.x, is_horizontal) * dash_velocity;
                max_t = select(size.y, size.x, is_horizontal) * dash_velocity;
            } else {
                // When corners are rounded, the dashes are laid out clockwise
                // around the whole perimeter.

                let r_tr = quad.corner_radii.top_right;
                let r_br = quad.corner_radii.bottom_right;
                let r_bl = quad.corner_radii.bottom_left;
                let r_tl = quad.corner_radii.top_left;

                let w_t = quad.border_widths.top;
                let w_r = quad.border_widths.right;
                let w_b = quad.border_widths.bottom;
                let w_l = quad.border_widths.left;

                // Straight side dash velocities
                let dv_t = select(dv_numerator / w_t, 0.0, w_t <= 0.0);
                let dv_r = select(dv_numerator / w_r, 0.0, w_r <= 0.0);
                let dv_b = select(dv_numerator / w_b, 0.0, w_b <= 0.0);
                let dv_l = select(dv_numerator / w_l, 0.0, w_l <= 0.0);

                // Straight side lengths in dash space
                let s_t = (size.x - r_tl - r_tr) * dv_t;
                let s_r = (size.y - r_tr - r_br) * dv_r;
                let s_b = (size.x - r_br - r_bl) * dv_b;
                let s_l = (size.y - r_bl - r_tl) * dv_l;

                let corner_dash_velocity_tr = corner_dash_velocity(dv_t, dv_r);
                let corner_dash_velocity_br = corner_dash_velocity(dv_b, dv_r);
                let corner_dash_velocity_bl = corner_dash_velocity(dv_b, dv_l);
                let corner_dash_velocity_tl = corner_dash_velocity(dv_t, dv_l);

                // Corner lengths in dash space
                let c_tr = r_tr * (M_PI_F / 2.0) * corner_dash_velocity_tr;
                let c_br = r_br * (M_PI_F / 2.0) * corner_dash_velocity_br;
                let c_bl = r_bl * (M_PI_F / 2.0) * corner_dash_velocity_bl;
                let c_tl = r_tl * (M_PI_F / 2.0) * corner_dash_velocity_tl;

                // Cumulative dash space upto each segment
                let upto_tr = s_t;
                let upto_r = upto_tr + c_tr;
                let upto_br = upto_r + s_r;
                let upto_b = upto_br + c_br;
                let upto_bl = upto_b + s_b;
                let upto_l = upto_bl + c_bl;
                let upto_tl = upto_l + s_l;
                max_t = upto_tl + c_tl;

                if (is_near_rounded_corner) {
                    let radians = atan2(corner_center_to_point.y,
                                        corner_center_to_point.x);
                    let corner_t = radians * corner_radius;

                    if (center_to_point.x >= 0.0) {
                        if (center_to_point.y < 0.0) {
                            dash_velocity = corner_dash_velocity_tr;
                            // Subtracted because radians is pi/2 to 0 when
                            // going clockwise around the top right corner,
                            // since the y axis has been flipped
                            t = upto_r - corner_t * dash_velocity;
                        } else {
                            dash_velocity = corner_dash_velocity_br;
                            // Added because radians is 0 to pi/2 when going
                            // clockwise around the bottom-right corner
                            t = upto_br + corner_t * dash_velocity;
                        }
                    } else {
                        if (center_to_point.y >= 0.0) {
                            dash_velocity = corner_dash_velocity_bl;
                            // Subtracted because radians is pi/2 to 0 when
                            // going clockwise around the bottom-left corner,
                            // since the x axis has been flipped
                            t = upto_l - corner_t * dash_velocity;
                        } else {
                            dash_velocity = corner_dash_velocity_tl;
                            // Added because radians is 0 to pi/2 when going
                            // clockwise around the top-left corner, since both
                            // axis were flipped
                            t = upto_tl + corner_t * dash_velocity;
                        }
                    }
                } else {
                    // Straight borders
                    let is_horizontal =
                            corner_center_to_point.x <
                            corner_center_to_point.y;
                    if (is_horizontal) {
                        if (center_to_point.y < 0.0) {
                            dash_velocity = dv_t;
                            t = (point.x - r_tl) * dash_velocity;
                        } else {
                            dash_velocity = dv_b;
                            t = upto_bl - (point.x - r_bl) * dash_velocity;
                        }
                    } else {
                        if (center_to_point.x < 0.0) {
                            dash_velocity = dv_l;
                            t = upto_tl - (point.y - r_tl) * dash_velocity;
                        } else {
                            dash_velocity = dv_r;
                            t = upto_r + (point.y - r_tr) * dash_velocity;
                        }
                    }
                }
            }

            let dash_length = dash_length_per_width / dash_period_per_width;
            let desired_dash_gap = dash_gap_per_width / dash_period_per_width;

            // Straight borders should start and end with a dash, so max_t is
            // reduced to cause this.
            max_t -= select(0.0, dash_length, unrounded);
            if (max_t >= 1.0) {
                // Adjust dash gap to evenly divide max_t.
                let dash_count = floor(max_t);
                let dash_period = max_t / dash_count;
                border_color.a *= dash_alpha(
                    t,
                    dash_period,
                    dash_length,
                    dash_velocity,
                    antialias_threshold);
            } else if (unrounded) {
                // When there isn't enough space for the full gap between the
                // two start / end dashes of a straight border, reduce gap to
                // make them fit.
                let dash_gap = max_t - dash_length;
                if (dash_gap > 0.0) {
                    let dash_period = dash_length + dash_gap;
                    border_color.a *= dash_alpha(
                        t,
                        dash_period,
                        dash_length,
                        dash_velocity,
                        antialias_threshold);
                }
            }
        }

        // Blend the border on top of the background and then linearly interpolate
        // between the two as we slide inside the background. Mixed
        // premultiplied: mixed straight, a border over a clear fill (a focus
        // ring, an outline) took the clear fill's black as well as its
        // alpha, so its inner edge came out as the square of its coverage, a
        // dark, stepped fringe round every rounded corner.
        let blended_border = over(background_color, border_color);
        let mixed = mix(
            vec4<f32>(background_color.rgb * background_color.a, background_color.a),
            vec4<f32>(blended_border.rgb * blended_border.a, blended_border.a),
            saturate(antialias_threshold - inner_sdf));
        color = vec4<f32>(select(vec3<f32>(0.0), mixed.rgb / mixed.a, mixed.a > 0.0), mixed.a);
    }

    return blend_color(color, saturate(antialias_threshold - outer_sdf) * clip);
}

// Returns the dash velocity of a corner given the dash velocity of the two
// sides, by returning the slower velocity (larger dashes).
//
// Since 0 is used for dash velocity when the border width is 0 (instead of
// +inf), this returns the other dash velocity in that case.
//
// An alternative to this might be to appropriately interpolate the dash
// velocity around the corner, but that seems overcomplicated.
fn corner_dash_velocity(dv1: f32, dv2: f32) -> f32 {
    if (dv1 == 0.0) {
        return dv2;
    } else if (dv2 == 0.0) {
        return dv1;
    } else {
        return min(dv1, dv2);
    }
}

// Returns alpha used to render antialiased dashes.
// `t` is within the dash when `fmod(t, period) < length`.
fn dash_alpha(t: f32, period: f32, length: f32, dash_velocity: f32, antialias_threshold: f32) -> f32 {
    let half_period = period / 2;
    let half_length = length / 2;
    // Value in [-half_period, half_period].
    // The dash is in [-half_length, half_length].
    let centered = fmod(t + half_period - half_length, period) - half_period;
    // Signed distance for the dash, negative values are inside the dash.
    let signed_distance = abs(centered) - half_length;
    // Antialiased alpha based on the signed distance.
    return saturate(antialias_threshold - signed_distance / dash_velocity);
}

// This approximates distance to the nearest point to a quarter ellipse in a way
// that is sufficient for anti-aliasing when the ellipse is not very eccentric.
// The components of `point` are expected to be positive.
//
// Negative on the outside and positive on the inside.
fn quarter_ellipse_sdf(point: vec2<f32>, radii: vec2<f32>) -> f32 {
    // Scale the space to treat the ellipse like a unit circle.
    let circle_vec = point / radii;
    let unit_circle_sdf = length(circle_vec) - 1.0;
    // Approximate up-scaling of the length by using the average of the radii.
    //
    // TODO: A better solution would be to use the gradient of the implicit
    // function for an ellipse to approximate a scaling factor.
    return unit_circle_sdf * (radii.x + radii.y) * -0.5;
}

// Modulus that has the same sign as `a`.
fn fmod(a: f32, b: f32) -> f32 {
    return a - b * trunc(a / b);
}

// --- shadows --- //

struct Shadow {
    order: u32,
    blur_radius: f32,
    bounds: Bounds,
    corner_radii: Corners,
    content_mask: ContentMask,
    color: Hsla,
    element_bounds: Bounds,
}
var<storage, read> b_shadows: array<Shadow>;

struct ShadowVarying {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat) color: vec4<f32>,
    @location(1) @interpolate(flat) shadow_id: u32,
    //TODO: use `clip_distance` once Naga supports it
    @location(3) clip_distances: vec4<f32>,
}

@vertex
fn vs_shadow(@builtin(vertex_index) vertex_id: u32, @builtin(instance_index) instance_id: u32) -> ShadowVarying {
    let unit_vertex = vec2<f32>(f32(vertex_id & 1u), 0.5 * f32(vertex_id & 2u));
    var shadow = b_shadows[instance_id];

    let margin = 3.0 * shadow_sigma(shadow.blur_radius);
    // Set the bounds of the shadow and adjust its size based on the shadow's
    // spread radius to achieve the spreading effect
    shadow.bounds.origin -= vec2<f32>(margin);
    shadow.bounds.size += 2.0 * vec2<f32>(margin);

    var out = ShadowVarying();
    out.position = to_device_position(unit_vertex, shadow.bounds);
    out.color = hsla_to_rgba(shadow.color);
    out.shadow_id = instance_id;
    out.clip_distances = distance_from_clip_rect(unit_vertex, shadow.bounds, shadow.content_mask.bounds);
    return out;
}

@fragment
fn fs_shadow(input: ShadowVarying) -> @location(0) vec4<f32> {
    // Alpha clip first, since we don't have `clip_distance`.
    if (any(input.clip_distances < vec4<f32>(0.0))) {
        return vec4<f32>(0.0);
    }

    let shadow = b_shadows[input.shadow_id];

    // Drawn only outside the element's border box, as in CSS: fully inside
    // is skipped, and the box's antialiased edge takes its share away.
    let element_distance = quad_sdf(input.position.xy, shadow.element_bounds, shadow.corner_radii);
    let outside = saturate(0.5 + element_distance);
    if (outside <= 0.0) {
        return vec4<f32>(0.0);
    }

    let half_size = shadow.bounds.size / 2.0;
    let center = shadow.bounds.origin + half_size;
    let center_to_point = input.position.xy - center;

    let corner_radius = pick_corner_radius(center_to_point, shadow.corner_radii);
    let sigma = shadow_sigma(shadow.blur_radius);

    // The signal is only non-zero in a limited range, so don't waste samples
    let low = center_to_point.y - half_size.y;
    let high = center_to_point.y + half_size.y;
    let start = clamp(-3.0 * sigma, low, high);
    let end = clamp(3.0 * sigma, low, high);

    // Accumulate samples (we can get away with surprisingly few samples)
    let step = (end - start) / 4.0;
    var y = start + step * 0.5;
    var alpha = 0.0;
    for (var i = 0; i < 4; i += 1) {
        let blur = blur_along_x(center_to_point.x, center_to_point.y - y,
            sigma, corner_radius, half_size);
        alpha +=  blur * gaussian(y, sigma) * step;
        y += step;
    }

    return blend_color(input.color, alpha * outside
        * content_mask_coverage(input.position.xy, shadow.content_mask));
}

// --- path rasterization --- //

struct PathRasterizationVertex {
    xy_position: vec2<f32>,
    st_position: vec2<f32>,
    fill: u32,
    pad: u32,
}

struct PathFill {
    color: Background,
    bounds: Bounds,
    gradient_bounds: Bounds,
    content_mask: ContentMask,
}

var<storage, read> b_path_vertices: array<PathRasterizationVertex>;
var<storage, read> b_path_fills: array<PathFill>;

struct PathRasterizationVarying {
    @builtin(position) position: vec4<f32>,
    @location(0) st_position: vec2<f32>,
    @location(1) fill: u32,
    //TODO: use `clip_distance` once Naga supports it
    @location(3) clip_distances: vec4<f32>,
}

@vertex
fn vs_path_rasterization(@builtin(vertex_index) vertex_id: u32) -> PathRasterizationVarying {
    let v = b_path_vertices[vertex_id];

    var out = PathRasterizationVarying();
    out.position = to_device_position_impl(v.xy_position);
    out.st_position = v.st_position;
    out.fill = v.fill;
    out.clip_distances = distance_from_clip_rect_impl(v.xy_position, b_path_fills[v.fill].bounds);
    return out;
}

@fragment
fn fs_path_rasterization(input: PathRasterizationVarying) -> @location(0) vec4<f32> {
    let dx = dpdx(input.st_position);
    let dy = dpdy(input.st_position);
    if (any(input.clip_distances < vec4<f32>(0.0))) {
        return vec4<f32>(0.0);
    }

    let v = b_path_fills[input.fill];
    let background = v.color;
    // Gradients span the whole path; `bounds` is only the clip rectangle.
    let bounds = v.gradient_bounds;

    var alpha: f32;
    if (length(vec2<f32>(dx.x, dy.x)) < 0.001) {
        // If the gradient is too small, return a solid color.
        alpha = 1.0;
    } else {
        let gradient = 2.0 * input.st_position.xx * vec2<f32>(dx.x, dy.x) - vec2<f32>(dx.y, dy.y);
        let f = input.st_position.x * input.st_position.x - input.st_position.y;
        let distance = f / length(gradient);
        alpha = saturate(0.5 - distance);
    }
    let gradient_color = prepare_gradient_color(
        background.tag,
        background.color_space,
        background.solid,
        background.colors,
    );
    let color = gradient_color(background, input.position.xy, bounds,
        gradient_color.solid, gradient_color.color0, gradient_color.color1);
    let masked = alpha * content_mask_coverage(input.position.xy, v.content_mask);
    return vec4<f32>(color.rgb * color.a * masked, color.a * masked);
}

// --- paths --- //

struct PathSprite {
    bounds: Bounds,
}
var<storage, read> b_path_sprites: array<PathSprite>;
// Where in the frame the path texture's top left is: it holds only the
// batch's bounds.
var<uniform> path_origin: vec2<f32>;

struct PathVarying {
    @builtin(position) position: vec4<f32>,
    @location(0) texture_coords: vec2<f32>,
}

@vertex
fn vs_path(@builtin(vertex_index) vertex_id: u32, @builtin(instance_index) instance_id: u32) -> PathVarying {
    let unit_vertex = vec2<f32>(f32(vertex_id & 1u), 0.5 * f32(vertex_id & 2u));
    let sprite = b_path_sprites[instance_id];
    // Don't apply content mask because it was already accounted for when rasterizing the path.
    let device_position = to_device_position(unit_vertex, sprite.bounds);
    // For screen-space intermediate texture, convert screen position to texture coordinates
    let screen_position = sprite.bounds.origin + unit_vertex * sprite.bounds.size;
    let texture_coords = (screen_position - path_origin) / vec2<f32>(textureDimensions(t_sprite, 0));

    var out = PathVarying();
    out.position = device_position;
    out.texture_coords = texture_coords;

    return out;
}

@fragment
fn fs_path(input: PathVarying) -> @location(0) vec4<f32> {
    let sample = textureSample(t_sprite, s_sprite, input.texture_coords);
    return sample;
}

// --- underlines --- //

struct Underline {
    order: u32,
    pad: u32,
    bounds: Bounds,
    content_mask: ContentMask,
    color: Hsla,
    thickness: f32,
    wavy: u32,
}
var<storage, read> b_underlines: array<Underline>;

struct UnderlineVarying {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat) color: vec4<f32>,
    @location(1) @interpolate(flat) underline_id: u32,
    //TODO: use `clip_distance` once Naga supports it
    @location(3) clip_distances: vec4<f32>,
}

@vertex
fn vs_underline(@builtin(vertex_index) vertex_id: u32, @builtin(instance_index) instance_id: u32) -> UnderlineVarying {
    let unit_vertex = vec2<f32>(f32(vertex_id & 1u), 0.5 * f32(vertex_id & 2u));
    let underline = b_underlines[instance_id];

    var out = UnderlineVarying();
    out.position = to_device_position(unit_vertex, underline.bounds);
    out.color = hsla_to_rgba(underline.color);
    out.underline_id = instance_id;
    out.clip_distances = distance_from_clip_rect(unit_vertex, underline.bounds, underline.content_mask.bounds);
    return out;
}

@fragment
fn fs_underline(input: UnderlineVarying) -> @location(0) vec4<f32> {
    const WAVE_FREQUENCY: f32 = 2.0;
    const WAVE_HEIGHT_RATIO: f32 = 0.8;

    // Alpha clip first, since we don't have `clip_distance`.
    if (any(input.clip_distances < vec4<f32>(0.0))) {
        return vec4<f32>(0.0);
    }

    let underline = b_underlines[input.underline_id];
    let clip = content_mask_coverage(input.position.xy, underline.content_mask);
    if ((underline.wavy & 0xFFu) == 0u)
    {
        return blend_color(input.color, input.color.a * clip);
    }

    let half_thickness = underline.thickness * 0.5;

    let st = (input.position.xy - underline.bounds.origin) / underline.bounds.size.y - vec2<f32>(0.0, 0.5);
    let frequency = M_PI_F * WAVE_FREQUENCY * underline.thickness / underline.bounds.size.y;
    let amplitude = (underline.thickness * WAVE_HEIGHT_RATIO) / underline.bounds.size.y;

    let sine = sin(st.x * frequency) * amplitude;
    let dSine = cos(st.x * frequency) * amplitude * frequency;
    let distance = (st.y - sine) / sqrt(1.0 + dSine * dSine);
    let distance_in_pixels = distance * underline.bounds.size.y;
    let distance_from_top_border = distance_in_pixels - half_thickness;
    let distance_from_bottom_border = distance_in_pixels + half_thickness;
    let alpha = saturate(0.5 - max(-distance_from_bottom_border, distance_from_top_border));
    return blend_color(input.color, alpha * input.color.a * clip);
}

// --- monochrome sprites --- //

struct MonochromeSprite {
    order: u32,
    pad: u32,
    bounds: Bounds,
    content_mask: ContentMask,
    color: Hsla,
    tile: AtlasTile,
    transformation: TransformationMatrix,
}
var<storage, read> b_mono_sprites: array<MonochromeSprite>;

struct MonoSpriteVarying {
    @builtin(position) position: vec4<f32>,
    @location(0) tile_position: vec2<f32>,
    @location(1) @interpolate(flat) color: vec4<f32>,
    @location(2) @interpolate(flat) sprite_id: u32,
    @location(3) clip_distances: vec4<f32>,
}

@vertex
fn vs_mono_sprite(@builtin(vertex_index) vertex_id: u32, @builtin(instance_index) instance_id: u32) -> MonoSpriteVarying {
    let unit_vertex = vec2<f32>(f32(vertex_id & 1u), 0.5 * f32(vertex_id & 2u));
    let sprite = b_mono_sprites[instance_id];

    var out = MonoSpriteVarying();
    out.position = to_device_position_transformed(unit_vertex, sprite.bounds, sprite.transformation);

    out.tile_position = to_tile_position(unit_vertex, sprite.tile);
    out.color = hsla_to_rgba(sprite.color);
    out.sprite_id = instance_id;
    out.clip_distances = distance_from_clip_rect_transformed(unit_vertex, sprite.bounds, sprite.content_mask.bounds, sprite.transformation);
    return out;
}

@fragment
fn fs_mono_sprite(input: MonoSpriteVarying) -> @location(0) vec4<f32> {
    // Clamp to this tile's texel centers, as polychrome sprites do: an icon
    // or glyph at a fractional position must never sample its neighbour.
    let tile = b_mono_sprites[input.sprite_id].tile;
    let atlas_size = vec2<f32>(textureDimensions(t_sprite, 0));
    let uv_min = (vec2<f32>(tile.bounds.origin) + vec2<f32>(0.5)) / atlas_size;
    let uv_max = (vec2<f32>(tile.bounds.origin + tile.bounds.size) - vec2<f32>(0.5)) / atlas_size;
    let sample = textureSample(t_sprite, s_sprite, clamp(input.tile_position, uv_min, uv_max)).r;
    let alpha_corrected = apply_contrast_and_gamma_correction(sample, input.color.rgb, grayscale_enhanced_contrast, gamma_ratios);

    // Alpha clip after using the derivatives.
    if (any(input.clip_distances < vec4<f32>(0.0))) {
        return vec4<f32>(0.0);
    }

    let mask = b_mono_sprites[input.sprite_id].content_mask;
    let clip = content_mask_coverage(input.position.xy, mask);
    // convert to srgb space as the rest of the code (output swapchain) expects that
    return blend_color(input.color, alpha_corrected * clip);
}

// --- polychrome sprites --- //

struct PolychromeSprite {
    order: u32,
    // An HDR picture's peak; 0 for an 8-bit sRGB one.
    hdr_peak: f32,
    grayscale: u32,
    opacity: f32,
    bounds: Bounds,
    content_mask: ContentMask,
    corner_radii: Corners,
    tile: AtlasTile,
    angle: f32,
    pad: u32,
}
var<storage, read> b_poly_sprites: array<PolychromeSprite>;

struct PolySpriteVarying {
    @builtin(position) position: vec4<f32>,
    @location(0) tile_position: vec2<f32>,
    @location(1) @interpolate(flat) sprite_id: u32,
    @location(3) clip_distances: vec4<f32>,
}

@vertex
fn vs_poly_sprite(@builtin(vertex_index) vertex_id: u32, @builtin(instance_index) instance_id: u32) -> PolySpriteVarying {
    let sprite = b_poly_sprites[instance_id];
    let unit_vertex = expand_unit_vertex(
        vec2<f32>(f32(vertex_id & 1u), 0.5 * f32(vertex_id & 2u)),
        vec2<f32>(sprite.bounds.size),
    );

    var out = PolySpriteVarying();
    out.position = to_device_position(unit_vertex, sprite.bounds);
    out.tile_position = to_tile_position(unit_vertex, sprite.tile);
    out.sprite_id = instance_id;
    out.clip_distances = distance_from_clip_rect(unit_vertex, sprite.bounds, sprite.content_mask.bounds);
    return out;
}

@fragment
fn fs_poly_sprite(input: PolySpriteVarying) -> @location(0) vec4<f32> {
    // Clamp to this tile's texel centers, not the whole atlas. Fractional
    // bounds and downscaling must never sample a neighbouring cached image.
    let tile = b_poly_sprites[input.sprite_id].tile;
    let atlas_size = vec2<f32>(textureDimensions(t_sprite, 0));
    let uv_min = (vec2<f32>(tile.bounds.origin) + vec2<f32>(0.5)) / atlas_size;
    let uv_max = (vec2<f32>(tile.bounds.origin + tile.bounds.size) - vec2<f32>(0.5)) / atlas_size;
    let sprite = b_poly_sprites[input.sprite_id];
    let shape = vec2<f32>(tile.bounds.size);
    let turned = turned_back(input.position.xy, sprite.bounds, shape.x / shape.y, sprite.angle);
    var place = input.tile_position;
    if (sprite.angle != 0.0) {
        let within = (turned.point - turned.bounds.origin) / turned.bounds.size;
        place = to_tile_position(within, tile);
    }
    let sample = textureSample(t_sprite, s_sprite, clamp(place, uv_min, uv_max));
    // Alpha clip after using the derivatives.
    if (any(input.clip_distances < vec4<f32>(0.0))) {
        return vec4<f32>(0.0);
    }

    let distance = quad_sdf(turned.point, turned.bounds, sprite.corner_radii);

    var color = sample;
    if ((sprite.grayscale & 0xFFu) != 0u) {
        let grayscale = dot(color.rgb, GRAYSCALE_FACTORS);
        color = vec4<f32>(vec3<f32>(grayscale), sample.a);
    }
    let clip = content_mask_coverage(input.position.xy, sprite.content_mask);
    let coverage = sprite.opacity * saturate(0.5 - distance) * clip;
    if (sprite.hdr_peak > 0.0) {
        return blend_hdr_color(color, sprite.hdr_peak, coverage);
    }
    return blend_color(color, coverage);
}

// --- surfaces --- //

struct SurfaceParams {
    bounds: Bounds,
    content_mask: ContentMask,
    corner_radii: Corners,
    opacity: f32,
    // 0 premultiplied, 1 straight, 2 none: the fourth channel means nothing.
    alpha: u32,
    grayscale: u32,
    hdr_peak: f32,
}

var<uniform> surface_locals: SurfaceParams;
var s_surface: sampler;

struct SurfaceVarying {
    @builtin(position) position: vec4<f32>,
    @location(0) texture_position: vec2<f32>,
    @location(3) clip_distances: vec4<f32>,
}

@vertex
fn vs_surface(@builtin(vertex_index) vertex_id: u32) -> SurfaceVarying {
    let unit_vertex = vec2<f32>(f32(vertex_id & 1u), 0.5 * f32(vertex_id & 2u));

    var out = SurfaceVarying();
    out.position = to_device_position(unit_vertex, surface_locals.bounds);
    out.texture_position = unit_vertex;
    out.clip_distances = distance_from_clip_rect(unit_vertex, surface_locals.bounds, surface_locals.content_mask.bounds);
    return out;
}

// An imported BGRA frame (another process's dma-buf), premultiplied
// as Chromium and the compositor keep it.
var t_surface: texture_2d<f32>;

@fragment
fn fs_surface_rgba(input: SurfaceVarying) -> @location(0) vec4<f32> {
    let sample = textureSampleLevel(t_surface, s_surface, input.texture_position, 0.0);
    return surface_color(input, sample);
}

// RGBA8 or linear BT.2020 RGBA32Float in coherent storage. Sample at texel centers,
// clamping to the edge exactly as the regular surface sampler does.
var<storage, read> b_mapped_pixels: array<u32>;
var<uniform> mapped_extent: vec2<u32>;

fn mapped_texel(pixel: vec2<u32>) -> vec4<f32> {
    let i = pixel.y * mapped_extent.x + pixel.x;
    if (surface_locals.hdr_peak > 0.0) {
        let base = 4u * i;
        let rgba = vec4<u32>(b_mapped_pixels[base], b_mapped_pixels[base + 1u],
                             b_mapped_pixels[base + 2u], b_mapped_pixels[base + 3u]);
        return bitcast<vec4<f32>>(rgba);
    }
    return unpack4x8unorm(b_mapped_pixels[i]);
}

@fragment
fn fs_mapped_surface(input: SurfaceVarying) -> @location(0) vec4<f32> {
    let extent = vec2<f32>(mapped_extent);
    let last = mapped_extent - vec2<u32>(1u);
    let point = clamp(input.texture_position * extent - vec2<f32>(0.5),
                      vec2<f32>(0.0), vec2<f32>(last));
    let bounds = surface_locals.bounds;
    if (all(bounds.size == extent) && all(fract(bounds.origin) == vec2<f32>(0.0))) {
        // A pixel-aligned 1:1 draw needs only a single texel.
        return surface_color(input, mapped_texel(vec2<u32>(round(point))));
    }
    let lo = vec2<u32>(point);
    let hi = min(lo + vec2<u32>(1u), last);
    let t = fract(point);
    let top = mix(mapped_texel(lo), mapped_texel(vec2<u32>(hi.x, lo.y)), t.x);
    let bottom = mix(mapped_texel(vec2<u32>(lo.x, hi.y)), mapped_texel(hi), t.x);
    return surface_color(input, mix(top, bottom, t.y));
}

fn surface_color(input: SurfaceVarying, sample: vec4<f32>) -> vec4<f32> {
    if (any(input.clip_distances < vec4<f32>(0.0))) {
        return vec4<f32>(0.0);
    }
    if (surface_locals.alpha == 1u) {
        var color = sample;
        if (surface_locals.grayscale != 0u) {
            color = vec4<f32>(vec3<f32>(dot(color.rgb, GRAYSCALE_FACTORS)), color.a);
        }
        let distance = quad_sdf(input.position.xy, surface_locals.bounds, surface_locals.corner_radii);
        let clip = content_mask_coverage(input.position.xy, surface_locals.content_mask);
        let coverage = surface_locals.opacity * saturate(0.5 - distance) * clip;
        if (surface_locals.hdr_peak > 0.0) {
            if (globals.hdr_output != 0u) {
                return blend_hdr_color(color, surface_locals.hdr_peak, coverage);
            }
            // On an SDR display: compress highlights after the primaries
            // conversion, keeping hue above the 0.75 knee.
            var rgb = BT2020_TO_BT709 * color.rgb;
            let peak = max(rgb.r, max(rgb.g, rgb.b));
            if (peak > 0.75) {
                rgb *= (1.0 - 0.0625 / (peak - 0.5)) / peak;
            }
            color = vec4<f32>(linear_to_srgb(saturate(rgb)), color.a);
        }
        return blend_color(color, coverage);
    }
    // Premultiplied, so coverage scales every channel.
    var color = sample;
    if (surface_locals.alpha == 2u) {
        color.a = 1.0;
    }
    let clip = content_mask_coverage(input.position.xy, surface_locals.content_mask);
    let clipped = color * surface_locals.opacity * clip;
    if (globals.premultiplied_alpha != 0u) {
        return clipped;
    }
    return vec4<f32>(clipped.rgb / max(clipped.a, 0.0001), clipped.a);
}

// --- video --- //
//
// A decoder's frame: brightness, and colour at half the size. The numbers
// are `VideoColour::conversion`'s.

struct VideoParams {
    // Brightness: offset and scale. Colour: scale and centre.
    levels: vec4<f32>,
    // Cr to red, Cb and Cr from green, Cb to blue.
    matrix: vec4<f32>,
    // 0 as the interface is, 1 PQ, 2 HLG.
    curve: u32,
    // 0 BT.709, 1 BT.2020, 2 Display P3.
    primaries: u32,
    // Quarter turns clockwise.
    turn: u32,
    angle: f32,
}
var<uniform> video: VideoParams;
var t_luma: texture_2d<f32>;
var t_chroma: texture_2d<f32>;

const P3_TO_BT709: mat3x3<f32> = mat3x3<f32>(
    vec3<f32>(1.2249402, -0.0420570, -0.0196376),
    vec3<f32>(-0.2249402, 1.0420570, -0.0786360),
    vec3<f32>(0.0, 0.0, 1.0982736),
);

// PQ (SMPTE ST 2084), 1.0 at reference white.
fn pq_to_linear(code: vec3<f32>) -> vec3<f32> {
    let p = pow(saturate(code), vec3<f32>(1.0 / 78.84375));
    let up = max(p - vec3<f32>(0.8359375), vec3<f32>(0.0));
    let down = vec3<f32>(18.8515625) - 18.6875 * p;
    return pow(up / down, vec3<f32>(1.0 / 0.1593017578125)) * (10000.0 / 203.0);
}
// HLG (BT.2100) as a display of 1000 cd/m² shows it.
fn hlg_to_linear(code: vec3<f32>) -> vec3<f32> {
    let c = saturate(code);
    let low = c * c / 3.0;
    let high = (exp((c - vec3<f32>(0.55991073)) / 0.17883277) + vec3<f32>(0.28466892)) / 12.0;
    let scene = select(high, low, c <= vec3<f32>(0.5));
    let bright = dot(scene, vec3<f32>(0.2627, 0.6780, 0.0593));
    return scene * pow(max(bright, 1e-6), 0.2) * (1000.0 / 203.0);
}

// Where in the picture a place in its turned bounds is.
fn video_place(place: vec2<f32>) -> vec2<f32> {
    switch (video.turn) {
        case 1u: { return vec2<f32>(place.y, 1.0 - place.x); }
        case 2u: { return vec2<f32>(1.0) - place; }
        case 3u: { return vec2<f32>(1.0 - place.y, place.x); }
        default: { return place; }
    }
}

@fragment
fn fs_video(input: SurfaceVarying) -> @location(0) vec4<f32> {
    if (any(input.clip_distances < vec4<f32>(0.0))) {
        return vec4<f32>(0.0);
    }
    let size = vec2<f32>(textureDimensions(t_luma));
    let sideways = (video.turn & 1u) == 1u;
    let upright = select(size, size.yx, sideways);
    let turned = turned_back(input.position.xy, surface_locals.bounds, upright.x / upright.y, video.angle);
    var within = input.texture_position;
    if (video.angle != 0.0) {
        within = (turned.point - turned.bounds.origin) / turned.bounds.size;
    }
    let place = video_place(within);
    let shown = select(turned.bounds.size, turned.bounds.size.yx, sideways);
    // Drawn smaller than it is, each pixel is an average of those it covers:
    // one sample alone would shimmer as it moves.
    let ratio = size / max(shown, vec2<f32>(1.0));
    let n = vec2<u32>(clamp(ceil(ratio - vec2<f32>(0.01)), vec2<f32>(1.0), vec2<f32>(4.0)));
    var y = 0.0;
    for (var j = 0u; j < n.y; j++) {
        for (var i = 0u; i < n.x; i++) {
            let off = (vec2<f32>(f32(i), f32(j)) + 0.5) / vec2<f32>(n) - 0.5;
            y += textureSampleLevel(t_luma, s_surface, place + off * ratio / size, 0.0).r;
        }
    }
    y /= f32(n.x * n.y);
    // Colour sits on even columns, a quarter of its own pixel to the left.
    let half_size = vec2<f32>(textureDimensions(t_chroma));
    let c = textureSampleLevel(t_chroma, s_surface, place + vec2<f32>(0.25 / half_size.x, 0.0), 0.0).rg
        - vec2<f32>(video.levels.w);
    let bright = (y - video.levels.x) * video.levels.y;
    let cb = c.x * video.levels.z;
    let cr = c.y * video.levels.z;
    let rgb = vec3<f32>(
        bright + video.matrix.x * cr,
        bright - video.matrix.y * cb - video.matrix.z * cr,
        bright + video.matrix.w * cb,
    );
    let distance = quad_sdf(turned.point, turned.bounds, surface_locals.corner_radii);
    let clip = content_mask_coverage(input.position.xy, surface_locals.content_mask);
    let coverage = surface_locals.opacity * saturate(0.5 - distance) * clip;
    if (video.curve == 1u) {
        return blend_hdr_color(vec4<f32>(pq_to_linear(rgb), 1.0), surface_locals.hdr_peak, coverage);
    }
    if (video.curve == 2u) {
        return blend_hdr_color(vec4<f32>(hlg_to_linear(rgb), 1.0), surface_locals.hdr_peak, coverage);
    }
    var color = saturate(rgb);
    if (video.primaries == 1u) {
        color = linear_to_srgb(saturate(BT2020_TO_BT709 * srgb_to_linear(color)));
    } else if (video.primaries == 2u) {
        color = linear_to_srgb(saturate(P3_TO_BT709 * srgb_to_linear(color)));
    }
    return blend_color(vec4<f32>(color, 1.0), coverage);
}

// --- backdrop blur --- //
//
// See backdrop.rs. Boxes are in level-0 atlas texels; at a level with
// `scale` (1/2^level) a box starts at origin * scale (whole texels: origins
// are aligned) and ends at (origin + size) * scale, its mirror edge, inside
// the last of its ceil(size * scale) texels.

struct BlurParams {
    src_size: vec2<f32>,
    dst_size: vec2<f32>,
    direction: vec2<f32>,
    src_scale: f32,
    dst_scale: f32,
    sigma: f32,
    taps: u32,
    pad: vec2<u32>,
}
var<uniform> blur_params: BlurParams;
var t_blur: texture_2d<f32>;
var t_backdrop_copy: texture_2d<f32>;
var s_blur: sampler;

struct BlurRegion {
    origin: vec2<f32>,
    size: vec2<f32>,
}
var<storage, read> b_blur_regions: array<BlurRegion>;

struct BlurVarying {
    @builtin(position) position: vec4<f32>,
    // The source box's edges, and where the destination box starts.
    @location(0) @interpolate(flat) src_min: vec2<f32>,
    @location(1) @interpolate(flat) src_max: vec2<f32>,
    @location(2) @interpolate(flat) dst_origin: vec2<f32>,
}

@vertex
fn vs_blur(@builtin(vertex_index) vertex_id: u32, @builtin(instance_index) instance_id: u32) -> BlurVarying {
    let unit_vertex = vec2<f32>(f32(vertex_id & 1u), 0.5 * f32(vertex_id & 2u));
    let region = b_blur_regions[instance_id];
    let dst_origin = region.origin * blur_params.dst_scale;
    let dst_size = ceil(region.size * blur_params.dst_scale);
    let position = dst_origin + unit_vertex * dst_size;

    var out = BlurVarying();
    out.position = vec4<f32>(position / blur_params.dst_size * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
    out.src_min = region.origin * blur_params.src_scale;
    out.src_max = (region.origin + region.size) * blur_params.src_scale;
    out.dst_origin = dst_origin;
    return out;
}

// Reflects `x` into [lo, hi] as often as it takes (mirror edge mode), then
// keeps it on the box's outermost texel centers so a bilinear fetch never
// reads past the box.
fn mirror_into(x: vec2<f32>, lo: vec2<f32>, hi: vec2<f32>) -> vec2<f32> {
    let extent = max(hi - lo, vec2<f32>(1e-3));
    let period = 2.0 * extent;
    var u = x - lo;
    u = u - period * floor(u / period);
    u = select(u, period - u, u > extent);
    let inner_lo = min(lo + 0.5, (lo + hi) * 0.5);
    let inner_hi = max(hi - 0.5, (lo + hi) * 0.5);
    return clamp(lo + u, inner_lo, inner_hi);
}

fn blur_sample(input: BlurVarying, position: vec2<f32>) -> vec4<f32> {
    let mirrored = mirror_into(position, input.src_min, input.src_max);
    return textureSampleLevel(t_blur, s_blur, mirrored / blur_params.src_size, 0.0);
}

// The destination texel's center, in source texels.
fn blur_center(input: BlurVarying) -> vec2<f32> {
    let ratio = blur_params.src_scale / blur_params.dst_scale;
    return input.src_min + (input.position.xy - input.dst_origin) * ratio;
}

// Halves the source: the dual-Kawase down filter, a 4×4-texel tent from
// one bilinear sample at the center and four at the diagonals.
@fragment
fn fs_blur_down(input: BlurVarying) -> @location(0) vec4<f32> {
    let center = blur_center(input);
    var sum = blur_sample(input, center) * 4.0;
    sum += blur_sample(input, center + vec2<f32>(-1.0, -1.0));
    sum += blur_sample(input, center + vec2<f32>(1.0, -1.0));
    sum += blur_sample(input, center + vec2<f32>(-1.0, 1.0));
    sum += blur_sample(input, center + vec2<f32>(1.0, 1.0));
    return sum / 8.0;
}

// One direction of a separable Gaussian, at the source's level. Pairs of
// texels share one bilinear fetch, weighted by their sum.
@fragment
fn fs_blur_gaussian(input: BlurVarying) -> @location(0) vec4<f32> {
    let center = blur_center(input);
    let direction = blur_params.direction;
    let k = -0.5 / (blur_params.sigma * blur_params.sigma);
    let taps = i32(blur_params.taps);
    var sum = blur_sample(input, center);
    var total = 1.0;
    for (var i = 1; i <= taps; i += 2) {
        let w0 = exp(f32(i * i) * k);
        let w1 = select(0.0, exp(f32((i + 1) * (i + 1)) * k), i + 1 <= taps);
        let weight = w0 + w1;
        let offset = (f32(i) * w0 + f32(i + 1) * w1) / weight;
        sum += (blur_sample(input, center + direction * offset)
            + blur_sample(input, center - direction * offset)) * weight;
        total += 2.0 * weight;
    }
    return sum / total;
}

struct BackdropParams {
    texture_size: vec2<f32>,
    scale: f32,
    pad: u32,
}
var<uniform> backdrop_params: BackdropParams;

struct BackdropInstance {
    bounds: Bounds,
    content_mask: ContentMask,
    corner_radii: Corners,
    frame_origin: vec2<f32>,
    atlas_origin: vec2<f32>,
    region_size: vec2<f32>,
    opacity: f32,
    dither: f32,
    saturation: f32,
    pad: f32,
}
var<storage, read> b_backdrops: array<BackdropInstance>;

struct BackdropVarying {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat) backdrop_id: u32,
    @location(1) clip_distances: vec4<f32>,
}

@vertex
fn vs_backdrop(@builtin(vertex_index) vertex_id: u32, @builtin(instance_index) instance_id: u32) -> BackdropVarying {
    let backdrop = b_backdrops[instance_id];
    let unit_vertex = expand_unit_vertex(
        vec2<f32>(f32(vertex_id & 1u), 0.5 * f32(vertex_id & 2u)),
        vec2<f32>(backdrop.bounds.size),
    );

    var out = BackdropVarying();
    out.position = to_device_position(unit_vertex, backdrop.bounds);
    out.backdrop_id = instance_id;
    out.clip_distances = distance_from_clip_rect(unit_vertex, backdrop.bounds, backdrop.content_mask.bounds);
    return out;
}

// Written without blending: the blurred copy where the rounded box covers
// the pixel, mixed with the unblurred copy by the rest of the coverage and
// by opacity. Pixels the box doesn't touch are left alone.
@fragment
fn fs_backdrop(input: BackdropVarying) -> @location(0) vec4<f32> {
    if (any(input.clip_distances < vec4<f32>(0.0))) {
        discard;
    }
    let backdrop = b_backdrops[input.backdrop_id];
    let distance = quad_sdf(input.position.xy, backdrop.bounds, backdrop.corner_radii);
    let coverage = saturate(0.5 - distance) * backdrop.opacity
        * content_mask_coverage(input.position.xy, backdrop.content_mask);
    if (coverage <= 0.0) {
        discard;
    }

    let atlas_position = input.position.xy - backdrop.frame_origin + backdrop.atlas_origin;
    // The quad reaches a pixel past the box for its antialiased edge; a
    // pixel there that the box's copy doesn't hold is left as it is. (Read,
    // it took the atlas's next row: another backdrop's copy, or nothing,
    // drawn as a line along the box's edge.)
    let texel = floor(atlas_position);
    if (any(texel < backdrop.atlas_origin)
        || any(texel >= backdrop.atlas_origin + backdrop.region_size)) {
        discard;
    }
    let original = textureLoad(t_backdrop_copy, vec2<i32>(texel), 0);

    let scale = backdrop_params.scale;
    let lo = backdrop.atlas_origin * scale;
    let hi = (backdrop.atlas_origin + backdrop.region_size) * scale;
    let position = clamp(atlas_position * scale, min(lo + 0.5, (lo + hi) * 0.5), max(hi - 0.5, (lo + hi) * 0.5));
    let sample_color = textureSampleLevel(t_blur, s_blur, position / backdrop_params.texture_size, 0.0);
    let grey = vec3<f32>(dot(sample_color.rgb, GRAYSCALE_FACTORS));
    let blurred = vec4<f32>(mix(grey, sample_color.rgb, backdrop.saturation), sample_color.a);

    // The blur is worked in half floats; writing it to the 8-bit frame
    // rounds a soft gradient into bands, which a level of noise from pixel to
    // pixel dithers away: a level once the tint over it has shrunk it (the
    // backdrop's `dither` allows for that). It goes no further than black and
    // white, which stay clean. HDR's target is half floats too, and needs none.
    let noise = pixel_noise(input.position.xy) - 0.5;
    let room = 2.0 * min(blurred.rgb, max(vec3<f32>(1.0) - blurred.rgb, vec3<f32>(0.0)));
    let amount = min(vec3<f32>(backdrop.dither / 255.0), room);
    let dither = select(noise * amount, vec3<f32>(0.0), globals.hdr_output != 0u);
    let dithered = vec4<f32>(blurred.rgb + dither, blurred.a);

    return mix(original, dithered, coverage);
}

// --- output: an HDR frame from the scene drawn in encoded values --- //

var t_output: texture_2d<f32>;

struct OutputVarying {
    @builtin(position) position: vec4<f32>,
}

// One triangle covering the frame.
@vertex
fn vs_output(@builtin(vertex_index) vertex_id: u32) -> OutputVarying {
    let uv = vec2<f32>(f32((vertex_id << 1u) & 2u), f32(vertex_id & 2u));
    var out = OutputVarying();
    out.position = vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
    return out;
}

// Each pixel decoded from the encoded target, with its alpha as it was
// (premultiplied in a transparent window), converted to BT.2020 and scaled
// to reference white. Written without blending.
@fragment
fn fs_output(input: OutputVarying) -> @location(0) vec4<f32> {
    let encoded = textureLoad(t_output, vec2<i32>(floor(input.position.xy)), 0);
    let premultiplied = globals.premultiplied_alpha != 0u;
    let a = encoded.a;
    var straight = encoded.rgb;
    if (premultiplied) {
        straight = select(vec3<f32>(0.0), encoded.rgb / a, a > 0.0);
    }
    let linear = BT709_TO_BT2020 * decode_extended(straight) * globals.output_white;
    return vec4<f32>(select(linear, linear * a, premultiplied), a);
}
