//! The little of UIKit used here, by its Objective-C names: the classes ours
//! come from are declared, and the rest are plain objects.

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{MainThreadOnly, class, extern_class, extern_protocol, msg_send};
use objc2_foundation::NSString;
use skaera_core::WindowAppearance;
use std::ffi::{c_char, c_int};

extern_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    pub struct UIResponder;
);

extern_class!(
    #[unsafe(super(UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    pub struct UIView;
);

extern_class!(
    /// A place in a field's text.
    #[unsafe(super(NSObject))]
    pub struct UITextPosition;
);

extern_class!(
    /// A part of a field's text.
    #[unsafe(super(NSObject))]
    pub struct UITextRange;
);

extern_protocol!(
    /// What the keyboard types into. What we answer is in the class itself.
    #[allow(clippy::missing_safety_doc)]
    pub unsafe trait UITextInput {}
);

extern_protocol!(
    /// The app's delegate. What we answer is in the class itself.
    #[allow(clippy::missing_safety_doc)]
    pub unsafe trait UIApplicationDelegate {}
);

extern_protocol!(
    /// A scene's delegate: the app's one place on the screen.
    #[allow(clippy::missing_safety_doc)]
    pub unsafe trait UIWindowSceneDelegate {}
);

#[link(name = "UIKit", kind = "framework")]
unsafe extern "C" {
    pub fn UIAccessibilityIsReduceTransparencyEnabled() -> objc2::runtime::Bool;
    /// Runs the app, and never returns.
    pub fn UIApplicationMain(
        argc: c_int,
        argv: *mut *mut c_char,
        app: Option<&NSString>,
        delegate: Option<&NSString>,
    ) -> c_int;
}

/// `UIApplication.sharedApplication`, once the app runs.
pub fn application() -> Option<Retained<AnyObject>> {
    // SAFETY: the method's own types.
    unsafe { msg_send![class!(UIApplication), sharedApplication] }
}

/// Whether something with traits (a scene, a view) is light or dark.
pub fn appearance_of(object: &AnyObject) -> WindowAppearance {
    // SAFETY: the methods' own types, on something with traits.
    let style: isize = unsafe {
        let traits: Retained<AnyObject> = msg_send![object, traitCollection];
        msg_send![&*traits, userInterfaceStyle]
    };
    match style {
        2 => WindowAppearance::Dark,
        _ => WindowAppearance::Light,
    }
}
