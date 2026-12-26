//! The desktop's settings: its colour scheme, accent, contrast and more.

use crate::{DESKTOP, DESKTOP_PATH, OwnedValue, Result, Value, call, proxy};
use futures_lite::{Stream, StreamExt};
use std::collections::HashMap;

const SETTINGS: &str = "org.freedesktop.portal.Settings";

/// A namespace's settings, by key.
pub type Namespace = HashMap<String, OwnedValue>;

/// Every setting in `namespaces`, in one call.
pub async fn read(namespaces: &[&str]) -> Result<HashMap<String, Namespace>> {
    let all = call(SETTINGS, "ReadAll", &(namespaces,)).await?;
    Ok(all.body().deserialize()?)
}

/// A setting that changed.
#[derive(Debug)]
pub struct Changed {
    pub namespace: String,
    pub key: String,
    pub value: OwnedValue,
}

/// Every setting as it changes, from now on.
pub async fn changes() -> Result<impl Stream<Item = Changed> + Send + Unpin> {
    let settings = proxy(DESKTOP, DESKTOP_PATH.to_owned(), SETTINGS).await?;
    let changes = settings.receive_signal("SettingChanged").await?;
    Ok(changes.filter_map(|change| {
        let (namespace, key, value) = change.body().deserialize().ok()?;
        Some(Changed {
            namespace,
            key,
            value,
        })
    }))
}

/// What's in `value`: some portals wrap a setting in one more of them.
pub fn plain<'a>(value: &'a OwnedValue) -> &'a Value<'a> {
    let mut value: &Value<'a> = value;
    while let Value::Value(inner) = value {
        value = inner;
    }
    value
}

/// The desktop's colour scheme (`org.freedesktop.appearance color-scheme`):
/// whether it prefers dark, or `None` for a value that isn't one.
pub fn is_dark(scheme: &OwnedValue) -> Option<bool> {
    Some(u32::try_from(plain(scheme)).ok()? == 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wrapped_setting_is_read_too() {
        let once = OwnedValue::try_from(Value::new(1u32)).unwrap();
        assert_eq!(is_dark(&once), Some(true));
        let twice = OwnedValue::try_from(Value::Value(Box::new(Value::new(1u32)))).unwrap();
        assert_eq!(is_dark(&twice), Some(true));
        let light = OwnedValue::try_from(Value::new(2u32)).unwrap();
        assert_eq!(is_dark(&light), Some(false));
        let wrong = OwnedValue::try_from(Value::new("dark")).unwrap();
        assert_eq!(is_dark(&wrong), None);
    }
}
