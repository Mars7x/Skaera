//! Files as `file:` addresses and back, and links as the portal takes them.

use std::{
    ffi::OsString,
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
};

/// `bytes` with each that `keep` says no to as `%` and its two digits.
fn escaped(bytes: &[u8], keep: impl Fn(u8) -> bool) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &byte in bytes {
        if keep(byte) {
            out.push(char::from(byte));
        } else {
            out.push('%');
            for digit in [byte >> 4, byte & 15] {
                out.push(char::from(b"0123456789ABCDEF"[usize::from(digit)]));
            }
        }
    }
    out
}

/// The `file:` address of a full path.
pub fn from_path(path: &Path) -> Option<String> {
    let keep = |byte: u8| byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte);
    path.is_absolute()
        .then(|| format!("file://{}", escaped(path.as_os_str().as_bytes(), keep)))
}

/// The path a `file:` address is of, if it's on this computer.
pub fn to_path(uri: &str) -> Option<PathBuf> {
    let scheme = uri.get(..5)?;
    if !scheme.eq_ignore_ascii_case("file:") {
        return None;
    }
    let rest = &uri[5..];
    // What's after either isn't the path's.
    let rest = rest.split(['?', '#']).next()?;
    let path = match rest.strip_prefix("//") {
        Some(rest) => {
            let (host, _) = rest.split_once('/')?;
            if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
                return None;
            }
            &rest[host.len()..]
        }
        None => rest,
    };
    if !path.starts_with('/') {
        return None;
    }
    let mut out = Vec::with_capacity(path.len());
    let mut bytes = path.bytes();
    while let Some(byte) = bytes.next() {
        if byte != b'%' {
            out.push(byte);
            continue;
        }
        let mut digit = || char::from(bytes.next()?).to_digit(16);
        let byte = (digit()? << 4 | digit()?) as u8;
        // No path has one, and what's after it would be lost.
        if byte == 0 {
            return None;
        }
        out.push(byte);
    }
    Some(PathBuf::from(OsString::from_vec(out)))
}

/// A link as the portal takes one, with what can't be in it as it is (a
/// space, an accented letter) escaped, or `None` if it isn't a link.
pub fn link(text: &str) -> Option<String> {
    let text = text.trim();
    let (scheme, rest) = text.split_once(':')?;
    let mut letters = scheme.bytes();
    let starts = letters.next()?.is_ascii_alphabetic();
    let goes_on = letters.all(|byte| byte.is_ascii_alphanumeric() || b"+-.".contains(&byte));
    if !starts || !goes_on || rest.is_empty() || rest.contains(char::is_control) {
        return None;
    }
    let keep = |byte: u8| byte.is_ascii_graphic() && !b"\"<>\\^`{|}".contains(&byte);
    Some(escaped(text.as_bytes(), keep))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_comes_back_as_it_was() {
        for path in ["/", "/a b/é%20#?.txt", "/tmp/日本", "/x/\n\"'"] {
            let uri = from_path(Path::new(path)).unwrap();
            assert!(uri.is_ascii() && !uri.contains([' ', '#', '?', '\n']), "{uri}");
            assert_eq!(to_path(&uri).unwrap(), Path::new(path));
        }
        // Names needn't be text.
        let odd = PathBuf::from(OsString::from_vec(b"/a\xff".to_vec()));
        assert_eq!(from_path(&odd).unwrap(), "file:///a%FF");
        assert_eq!(to_path("file:///a%FF").unwrap(), odd);
        assert_eq!(from_path(Path::new("a")), None);
    }

    #[test]
    fn only_this_computers_files_have_a_path() {
        let path = |uri| to_path(uri).map(|path| path.display().to_string());
        assert_eq!(path("file:///a").as_deref(), Some("/a"));
        assert_eq!(path("FILE://localhost/a").as_deref(), Some("/a"));
        assert_eq!(path("file:/a").as_deref(), Some("/a"));
        assert_eq!(path("file:///a?b#c").as_deref(), Some("/a"));
        for uri in [
            "file://server/a",
            "https://a/b",
            "/a",
            "file:",
            "file:a",
            "file://",
            "file:///a%",
            "file:///a%2",
            "file:///a%zz",
            "file:///a%00b",
            "fil€:///a",
        ] {
            assert_eq!(path(uri), None, "{uri}");
        }
    }

    #[test]
    fn links_are_escaped_and_anything_else_refused() {
        let same = "https://example.com/a?b=c&d=%20#e";
        assert_eq!(link(same).as_deref(), Some(same));
        let spaced = link(" https://example.com/a b/é ").unwrap();
        assert_eq!(spaced, "https://example.com/a%20b/%C3%A9");
        assert!(link("mailto:a@example.com").is_some());
        for text in ["", "example.com", ":a", "1a:b", "https:", "a b:c", "a:b\nc"] {
            assert_eq!(link(text), None, "{text}");
        }
    }
}
