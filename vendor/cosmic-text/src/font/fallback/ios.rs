// SPDX-License-Identifier: MIT OR Apache-2.0

use unicode_script::Script;

use super::Fallback;

/// A platform-specific font fallback list, for iOS: fonts every iPhone has. One that's
/// missing is only passed over.
#[derive(Debug)]
pub struct PlatformFallback;

impl Fallback for PlatformFallback {
    fn common_fallback(&self) -> &[&'static str] {
        &["Apple Color Emoji", "Helvetica Neue", "Arial", "Menlo", "Apple Symbols"]
    }

    fn forbidden_fallback(&self) -> &[&'static str] {
        // Draws a box for every character there is.
        &[".LastResort", "LastResort"]
    }

    fn script_fallback(&self, script: Script, locale: &str) -> &[&'static str] {
        match script {
            Script::Arabic => &["Geeza Pro"],
            Script::Bengali => &["Kohinoor Bangla", "Bangla Sangam MN"],
            Script::Devanagari => &["Kohinoor Devanagari", "Devanagari Sangam MN"],
            Script::Gujarati => &["Kohinoor Gujarati", "Gujarati Sangam MN"],
            Script::Gurmukhi => &["Mukta Mahee", "Gurmukhi MN"],
            Script::Han | Script::Bopomofo => han(locale),
            Script::Hangul => &["Apple SD Gothic Neo"],
            Script::Hebrew => &["Arial Hebrew"],
            Script::Hiragana | Script::Katakana => &["Hiragino Sans"],
            Script::Kannada => &["Noto Sans Kannada", "Kannada Sangam MN"],
            Script::Khmer => &["Khmer Sangam MN"],
            Script::Lao => &["Lao Sangam MN"],
            Script::Malayalam => &["Malayalam Sangam MN"],
            Script::Myanmar => &["Noto Sans Myanmar"],
            Script::Oriya => &["Noto Sans Oriya"],
            Script::Sinhala => &["Sinhala Sangam MN"],
            Script::Tamil => &["Tamil Sangam MN"],
            Script::Telugu => &["Kohinoor Telugu", "Telugu Sangam MN"],
            Script::Thai => &["Thonburi"],
            Script::Tibetan => &["Kailasa"],
            _ => &[],
        }
    }
}

/// The same characters are drawn differently from place to place.
fn han(locale: &str) -> &'static [&'static str] {
    if locale.starts_with("ja") {
        &["Hiragino Sans", "PingFang SC"]
    } else if locale.starts_with("zh-HK") || locale.starts_with("zh-Hant-HK") {
        &["PingFang HK", "PingFang SC"]
    } else if locale.starts_with("zh-TW") || locale.starts_with("zh-Hant") {
        &["PingFang TC", "PingFang SC"]
    } else {
        &["PingFang SC"]
    }
}
