//! The edit UIKit expects, in UTF-16 offsets.
use std::ops::Range;

pub fn replace(text: &mut String, range: Range<usize>, new: &str) -> Range<usize> {
    // Ordinary Latin text has the same offsets in both encodings. Avoid
    // building two complete copies on the main thread for each key.
    let start = if text.is_ascii() {
        let start = range.start.min(text.len());
        text.replace_range(start..range.end.clamp(start, text.len()), new);
        start
    } else {
        let mut units: Vec<u16> = text.encode_utf16().collect();
        let start = range.start.min(units.len());
        let end = range.end.clamp(start, units.len());
        units.splice(start..end, new.encode_utf16());
        *text = String::from_utf16_lossy(&units);
        start
    };
    let caret = start + new.encode_utf16().count();
    caret..caret
}
