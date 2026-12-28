//! A blank iOS app: one window with a few lines about the phone it's on. It
//! proves an app in Rust can be built, signed and opened without a Mac, before
//! any of Skaera is involved (docs/ios.md, stage 1). It's to be thrown away.
//!
//! It speaks to UIKit through the Objective-C runtime alone, so there's
//! nothing else to go wrong.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::fs;
use std::io::Read as _;
use std::path::Path;
use std::ptr::{null, null_mut};

type Id = *mut c_void;
type Sel = *const c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct Rect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn objc_getProtocol(name: *const c_char) -> Id;
    fn objc_allocateClassPair(parent: Id, name: *const c_char, extra: usize) -> Id;
    fn objc_registerClassPair(class: Id);
    fn class_addMethod(class: Id, name: Sel, body: *const c_void, types: *const c_char) -> bool;
    fn class_addProtocol(class: Id, protocol: Id) -> bool;
    fn sel_registerName(name: *const c_char) -> Sel;
    fn objc_msgSend();
}

#[cfg_attr(target_vendor = "apple", link(name = "UIKit", kind = "framework"))]
unsafe extern "C" {
    fn UIApplicationMain(argc: c_int, argv: *mut *mut c_char, app: Id, delegate: Id) -> c_int;
}

unsafe extern "C" {
    fn sysctlbyname(
        name: *const c_char,
        old: *mut c_void,
        old_len: *mut usize,
        new: *mut c_void,
        new_len: usize,
    ) -> c_int;
}

/// Sends a message, with the types of what it takes and gives.
macro_rules! send {
    ($to:expr, $name:expr $(, $value:expr => $type:ty)* ; $gives:ty) => {{
        // SAFETY: the types are the method's own, from UIKit's documentation.
        unsafe {
            let call: unsafe extern "C" fn(Id, Sel $(, $type)*) -> $gives =
                std::mem::transmute(objc_msgSend as *const c_void);
            call($to, sel_registerName($name.as_ptr()) $(, $value)*)
        }
    }};
}

fn class(name: &CStr) -> Id {
    // SAFETY: a name that ends in a zero.
    unsafe { objc_getClass(name.as_ptr()) }
}

fn string(text: &str) -> Id {
    let text = CString::new(text).unwrap_or_default();
    send!(class(c"NSString"), c"stringWithUTF8String:", text.as_ptr() => *const c_char; Id)
}

/// Makes a class of our own that UIKit can find by its name.
fn register(name: &CStr, protocol: &CStr, method: Option<(&CStr, *const c_void, &CStr)>) {
    // SAFETY: the class is new, and changed only before it's registered.
    unsafe {
        let new = objc_allocateClassPair(class(c"UIResponder"), name.as_ptr(), 0);
        assert!(!new.is_null(), "{name:?} is taken");
        let protocol = objc_getProtocol(protocol.as_ptr());
        if !protocol.is_null() {
            class_addProtocol(new, protocol);
        }
        if let Some((method, body, types)) = method {
            class_addMethod(new, sel_registerName(method.as_ptr()), body, types.as_ptr());
        }
        objc_registerClassPair(new);
    }
}

/// `scene:willConnectToSession:options:`, where the window is made.
extern "C" fn connect(_: Id, _: Sel, scene: Id, _session: Id, _options: Id) {
    let screen = send!(scene, c"screen"; Id);
    let bounds = send!(screen, c"bounds"; Rect);
    let scale = send!(screen, c"scale"; f64);
    let rate = send!(screen, c"maximumFramesPerSecond"; isize);
    let words = format!(
        "Skaera\n\nThis app is in Rust, and was built without a Mac.\n\n{}\n{} by {} points, at {scale}x and {rate} Hz\n\n{}\n\n{}",
        phone(),
        bounds.width,
        bounds.height,
        fonts(),
        time_zones(),
    );
    println!("{words}");

    let colours = class(c"UIColor");
    let controller = send!(class(c"UIViewController"), c"new"; Id);
    let view = send!(controller, c"view"; Id);
    let background = send!(colours, c"systemBackgroundColor"; Id);
    send!(view, c"setBackgroundColor:", background => Id; ());

    let frame = send!(view, c"bounds"; Rect);
    let inside = Rect { x: 24., y: 0., width: frame.width - 48., height: frame.height };
    let label = send!(class(c"UILabel"), c"alloc"; Id);
    let label = send!(label, c"initWithFrame:", inside => Rect; Id);
    send!(label, c"setNumberOfLines:", 0 => isize; ());
    // Centred (1), and as wide and tall as the view is (2 and 16).
    send!(label, c"setTextAlignment:", 1 => isize; ());
    send!(label, c"setAutoresizingMask:", 18 => usize; ());
    send!(label, c"setText:", string(&words) => Id; ());
    send!(view, c"addSubview:", label => Id; ());

    // Never released: the window lasts as long as the app.
    let window = send!(class(c"UIWindow"), c"alloc"; Id);
    let window = send!(window, c"initWithWindowScene:", scene => Id; Id);
    send!(window, c"setRootViewController:", controller => Id; ());
    send!(window, c"makeKeyAndVisible"; ());
}

/// The model and the version of iOS.
fn phone() -> String {
    let mut model = [0u8; 64];
    let mut length = model.len();
    // SAFETY: it writes at most `length` bytes, and what it writes ends in a zero.
    let read = unsafe {
        sysctlbyname(
            c"hw.machine".as_ptr(),
            model.as_mut_ptr().cast(),
            &mut length,
            null_mut(),
            0,
        )
    };
    let model = match CStr::from_bytes_until_nul(&model) {
        Ok(model) if read == 0 => model.to_string_lossy().into_owned(),
        _ => "Unknown model".into(),
    };
    let device = send!(class(c"UIDevice"), c"currentDevice"; Id);
    let version = send!(device, c"systemVersion"; Id);
    let version = send!(version, c"UTF8String"; *const c_char);
    if version.is_null() {
        return model;
    }
    // SAFETY: a string of the system's, copied at once.
    let version = unsafe { CStr::from_ptr(version) }.to_string_lossy();
    format!("{model}, iOS {version}")
}

/// Whether the system's fonts can be read as files, as cosmic-text needs.
fn fonts() -> String {
    let (mut read, mut refused, mut emoji) = (0, 0, false);
    let mut folders = vec![Path::new("/System/Library/Fonts").to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            let ending = path.extension().and_then(|ending| ending.to_str());
            if !matches!(ending, Some("ttf" | "ttc" | "otf")) {
                continue;
            }
            if starts(&path).is_some() {
                read += 1;
                emoji |= path.to_string_lossy().contains("Emoji");
            } else {
                refused += 1;
            }
        }
    }
    let emoji = if emoji { "with" } else { "without" };
    format!("Font files: {read} can be read, {refused} can't, {emoji} emoji")
}

/// Whether the system's time zones can be, as Henday needs.
fn time_zones() -> String {
    let found = ["/usr/share/zoneinfo", "/var/db/timezone/zoneinfo"]
        .into_iter()
        .find(|folder| starts(&Path::new(folder).join("Europe/London")) == Some(*b"TZif"));
    match found {
        Some(folder) => format!("Time zones: in {folder}"),
        None => "Time zones: can't be read".into(),
    }
}

/// A file's first four bytes.
fn starts(path: &Path) -> Option<[u8; 4]> {
    let mut start = [0; 4];
    fs::File::open(path).ok()?.read_exact(&mut start).ok()?;
    Some(start)
}

fn main() {
    register(c"SkaeraBlankApp", c"UIApplicationDelegate", None);
    register(
        c"SkaeraBlankScene",
        c"UIWindowSceneDelegate",
        Some((
            c"scene:willConnectToSession:options:",
            connect as *const c_void,
            c"v@:@@@",
        )),
    );
    let mut arguments = [null::<c_char>().cast_mut()];
    // SAFETY: the first thing asked of UIKit, on the main thread. It never returns.
    unsafe {
        UIApplicationMain(0, arguments.as_mut_ptr(), null_mut(), string("SkaeraBlankApp"));
    }
}
