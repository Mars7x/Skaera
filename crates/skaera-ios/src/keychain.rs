//! Secrets in iOS's Keychain, such as an account's password. Only the app that kept one
//! can read it, and only once the phone was unlocked after it started. They don't leave
//! the phone: neither iCloud nor a backup restored elsewhere has them.
//!
//! Its calls block, briefly: keep them off the main thread.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_foundation::NSString;
use std::ffi::c_void;
use std::ptr::null_mut;

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    static kSecClass: &'static NSString;
    static kSecClassGenericPassword: &'static NSString;
    static kSecAttrService: &'static NSString;
    static kSecAttrAccount: &'static NSString;
    static kSecAttrAccessible: &'static NSString;
    static kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly: &'static NSString;
    static kSecValueData: &'static NSString;
    static kSecReturnData: &'static NSString;

    fn SecItemAdd(attributes: *const AnyObject, result: *mut *mut AnyObject) -> i32;
    fn SecItemCopyMatching(query: *const AnyObject, result: *mut *mut AnyObject) -> i32;
    fn SecItemDelete(query: *const AnyObject) -> i32;
}

const DONE: i32 = 0;
/// `errSecItemNotFound`.
const NOT_FOUND: i32 = -25300;

/// The Keychain said no, with its own number for why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeychainError(pub i32);

impl std::fmt::Display for KeychainError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "the Keychain answered {}", self.0)
    }
}

impl std::error::Error for KeychainError {}

/// What's asked for, as the dictionary the Keychain takes.
struct Query(Retained<AnyObject>);

impl Query {
    /// The secret called `name` among those of `service`, the app's id.
    fn new(service: &str, name: &str) -> Self {
        // SAFETY: the methods' own types, and constants that are always there.
        unsafe {
            let query = Query(msg_send![class!(NSMutableDictionary), dictionary]);
            query.set(kSecClass, kSecClassGenericPassword);
            query.set(kSecAttrService, &NSString::from_str(service));
            query.set(kSecAttrAccount, &NSString::from_str(name));
            query
        }
    }

    fn set(&self, key: &NSString, value: &AnyObject) {
        // SAFETY: the method's own types; the dictionary copies the key and keeps the value.
        let _: () = unsafe { msg_send![&*self.0, setObject: value, forKey: key] };
    }

    fn as_ptr(&self) -> *const AnyObject {
        &*self.0
    }
}

fn check(status: i32) -> Result<(), KeychainError> {
    match status {
        DONE => Ok(()),
        status => Err(KeychainError(status)),
    }
}

/// Keeps `secret` as `name`, in place of any before it.
pub fn keep(service: &str, name: &str, secret: &[u8]) -> Result<(), KeychainError> {
    forget(service, name)?;
    let query = Query::new(service, name);
    // SAFETY: the functions' and methods' own types. The data copies the bytes.
    unsafe {
        let bytes = secret.as_ptr().cast::<c_void>();
        let data: Retained<AnyObject> =
            msg_send![class!(NSData), dataWithBytes: bytes, length: secret.len()];
        query.set(kSecValueData, &data);
        query.set(kSecAttrAccessible, kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly);
        check(SecItemAdd(query.as_ptr(), null_mut()))
    }
}

/// The secret called `name`, if there's one.
pub fn find(service: &str, name: &str) -> Result<Option<Vec<u8>>, KeychainError> {
    let query = Query::new(service, name);
    // SAFETY: the functions' and methods' own types. What's found is ours to let go of.
    unsafe {
        let yes: Retained<AnyObject> = msg_send![class!(NSNumber), numberWithBool: true];
        query.set(kSecReturnData, &yes);
        let mut found = null_mut();
        match SecItemCopyMatching(query.as_ptr(), &mut found) {
            NOT_FOUND => return Ok(None),
            status => check(status)?,
        }
        let Some(data) = Retained::from_raw(found) else {
            return Ok(None);
        };
        let length: usize = msg_send![&*data, length];
        let mut secret = vec![0u8; length];
        let into = secret.as_mut_ptr().cast::<c_void>();
        let _: () = msg_send![&*data, getBytes: into, length: length];
        Ok(Some(secret))
    }
}

/// Forgets the secret called `name`. That there was none is fine.
pub fn forget(service: &str, name: &str) -> Result<(), KeychainError> {
    // SAFETY: the function's own types.
    match unsafe { SecItemDelete(Query::new(service, name).as_ptr()) } {
        NOT_FOUND => Ok(()),
        status => check(status),
    }
}
