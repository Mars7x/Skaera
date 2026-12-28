//! Notifications. iOS asks the person once whether the app may show any, and shows those
//! set for later by itself, with the app closed too.

use crate::uikit::UIResponder;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObject};
use objc2::{MainThreadMarker, MainThreadOnly, class, define_class, msg_send};
use objc2_foundation::{NSArray, NSString};
use std::cell::OnceCell;
use std::ffi::{c_int, c_ulong, c_void};
use std::time::Duration;

#[link(name = "UserNotifications", kind = "framework")]
unsafe extern "C" {}

unsafe extern "C" {
    static _NSConcreteGlobalBlock: c_void;
}

/// A notification, to show at once or later.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    /// Another with the same one takes its place.
    pub id: String,
    pub title: String,
    pub body: String,
    /// How long until it's shown; at once, unless more than nothing.
    pub after: Duration,
}

// `UNAuthorizationOptions`: a sound and an alert.
const MAY_SOUND_AND_ALERT: usize = 1 << 1 | 1 << 2;
// `UNNotificationPresentationOptions`: a sound, a banner, and in the list.
const SOUND_BANNER_AND_LIST: usize = 1 << 1 | 1 << 3 | 1 << 4;

/// A block that holds nothing, as the compiler lays one out. `objc2` makes them with a
/// crate of its own, which isn't worth having for the one.
#[repr(C)]
struct Block<F> {
    isa: *const c_void,
    flags: c_int,
    reserved: c_int,
    call: F,
    about: &'static About,
}

#[repr(C)]
struct About {
    reserved: c_ulong,
    size: c_ulong,
}

/// `BLOCK_IS_GLOBAL`: it's never copied or let go of.
const GLOBAL: c_int = 1 << 28;

type Answer = extern "C" fn(*mut c_void, Bool, *mut AnyObject);

// SAFETY: it's never written to, and what it calls touches nothing shared.
unsafe impl Sync for Block<Answer> {}

static ABOUT: About = About {
    reserved: 0,
    size: size_of::<Block<Answer>>() as c_ulong,
};

static ANSWERED: Block<Answer> = Block {
    isa: &raw const _NSConcreteGlobalBlock,
    flags: GLOBAL,
    reserved: 0,
    call: answered,
    about: &ABOUT,
};

extern "C" fn answered(_: *mut c_void, may: Bool, _: *mut AnyObject) {
    if !may.as_bool() {
        log::info!("notifications aren't allowed");
    }
}

/// The centre notifications go through.
fn centre() -> Retained<AnyObject> {
    // SAFETY: the method's own types.
    unsafe { msg_send![class!(UNUserNotificationCenter), currentNotificationCenter] }
}

/// Asks the person whether the app may show notifications, the first time. Ask when they
/// first want one, and not as the app opens.
pub fn ask() {
    let block: *const Block<Answer> = &ANSWERED;
    // SAFETY: the block is laid out as iOS expects and lasts for good. A block is an
    // object, and passed as one.
    unsafe {
        let block = &*block.cast::<AnyObject>();
        let _: () = msg_send![
            &*centre(),
            requestAuthorizationWithOptions: MAY_SOUND_AND_ALERT,
            completionHandler: block
        ];
    }
}

/// Shows `notice`, or sets it for later.
pub fn show(notice: &Notice) {
    // SAFETY: the methods' own types. A trigger needs more than nothing, and none is at
    // once. The handler may be nil.
    unsafe {
        let content: Retained<AnyObject> = msg_send![class!(UNMutableNotificationContent), new];
        let _: () = msg_send![&*content, setTitle: &*NSString::from_str(&notice.title)];
        let _: () = msg_send![&*content, setBody: &*NSString::from_str(&notice.body)];
        let sound: Retained<AnyObject> = msg_send![class!(UNNotificationSound), defaultSound];
        let _: () = msg_send![&*content, setSound: &*sound];
        let after = notice.after.as_secs_f64();
        let trigger: Option<Retained<AnyObject>> = match after > 0. {
            true => msg_send![
                class!(UNTimeIntervalNotificationTrigger),
                triggerWithTimeInterval: after,
                repeats: false
            ],
            false => None,
        };
        let request: Retained<AnyObject> = msg_send![
            class!(UNNotificationRequest),
            requestWithIdentifier: &*NSString::from_str(&notice.id),
            content: &*content,
            trigger: trigger.as_deref()
        ];
        let handler: Option<&AnyObject> = None;
        let _: () = msg_send![
            &*centre(),
            addNotificationRequest: &*request,
            withCompletionHandler: handler
        ];
    }
}

/// Takes back those set for later. iOS keeps the 64 that come first, so an app sets the
/// next ones again each time they change.
pub fn take_back_all() {
    // SAFETY: the method's own types.
    let _: () = unsafe { msg_send![&*centre(), removeAllPendingNotificationRequests] };
}

/// Takes back those set for later that are called `ids`.
pub fn take_back(ids: &[String]) {
    let ids: Vec<_> = ids.iter().map(|id| NSString::from_str(id)).collect();
    let ids = NSArray::from_retained_slice(&ids);
    // SAFETY: the method's own types.
    let _: () = unsafe {
        msg_send![&*centre(), removePendingNotificationRequestsWithIdentifiers: &*ids]
    };
}

define_class!(
    // SAFETY: `UIResponder` asks nothing of its subclasses, and there's no `Drop`.
    #[unsafe(super(UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SkaeraNotices"]
    struct Shower;

    impl Shower {
        // Without it, iOS shows nothing while the app is open.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_show(&self, _: &AnyObject, _: &AnyObject, answer: &AnyObject) {
            let block: *const AnyObject = answer;
            // SAFETY: iOS passes a block that takes the options, laid out as every block is.
            unsafe {
                let block = block.cast::<Block<extern "C" fn(*const c_void, usize)>>();
                ((*block).call)(block.cast(), SOUND_BANNER_AND_LIST);
            }
        }
    }
);

thread_local! {
    /// The centre doesn't keep it.
    static SHOWER: OnceCell<Retained<Shower>> = const { OnceCell::new() };
}

/// Has notifications show while the app is open too. Once, as it launches.
pub(crate) fn show_while_open(main: MainThreadMarker) {
    SHOWER.with(|shower| {
        let shower = shower.get_or_init(|| {
            // SAFETY: the method's own types.
            unsafe { msg_send![Shower::alloc(main), init] }
        });
        // SAFETY: the method's own types; it has the method that iOS looks for.
        let _: () = unsafe { msg_send![&*centre(), setDelegate: &**shower] };
    });
}
