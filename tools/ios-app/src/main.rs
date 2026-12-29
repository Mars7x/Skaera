//! Puts a program built for iOS into an app, on a Mac.
//!
//! ```sh
//! ios-app target/aarch64-apple-ios/release/henday packaging/ios/Info.plist out
//! ```
//!
//! Run from the project's root. Built for a phone, it's `out/Henday.ipa`, unsigned: whoever
//! installs it signs it. Built for the simulator (`aarch64-apple-ios-sim`), it's
//! `out/Henday.app`, signed for this Mac alone.
//!
//! Info.plist says all there is to say of the app, and what it's called (`CFBundleName`). In it,
//! these stand for what's known only now:
//!
//! - `PLATFORM`: what it's built for, `iPhoneOS` or `iPhoneSimulator`
//! - `VERSION`: the version in Cargo.toml
//! - `NAME`: the program's name, and `ID`, at an id's end, the same as an id may have it
//!
//! An `Icon.xcassets` beside it has the app's icon, called `AppIcon`.
//!
//! It's one file that needs only Rust's standard library, as an app's workflow fetches it from
//! here and builds it with `rustc`.

use std::ffi::OsStr;
use std::path::Path;
use std::process::Command;
use std::{env, fs};

type Failed = Box<dyn std::error::Error>;

fn main() -> Result<(), Failed> {
    let given: Vec<_> = env::args_os().skip(1).collect();
    let [program, plist, folder] = &given[..] else {
        return Err("ios-app PROGRAM INFO.PLIST FOLDER".into());
    };
    let (program, plist, folder) = (Path::new(program), Path::new(plist), Path::new(folder));
    let name = program.file_name().and_then(OsStr::to_str).ok_or("the program has no name")?;
    let simulator = program.iter().any(|part| part.to_string_lossy().ends_with("-ios-sim"));
    let platform = if simulator { "iPhoneSimulator" } else { "iPhoneOS" };
    let said = fs::read_to_string(plist).map_err(|why| format!("{}: {why}", plist.display()))?;
    let info = filled(&said, name, platform, || {
        version(&fs::read_to_string("Cargo.toml").ok()?).map(str::to_owned)
    })?;
    let called = value(&info, "CFBundleName").ok_or("Info.plist has no CFBundleName")?;

    // An .ipa is a zip of a folder called Payload.
    let payload = folder.join("Payload");
    let within = if simulator { folder } else { &payload };
    let app = within.join(format!("{called}.app"));
    if app.exists() {
        fs::remove_dir_all(&app)?;
    }
    fs::create_dir_all(&app)?;
    fs::copy(program, app.join(name))?;
    run("strip", ["-x".as_ref(), app.join(name).as_os_str()])?;
    let written = app.join("Info.plist");
    fs::write(&written, &info)?;
    let icons = plist.with_file_name("Icon.xcassets");
    if icons.exists() {
        let oldest = value(&info, "MinimumOSVersion").ok_or("Info.plist has no MinimumOSVersion")?;
        icon(&icons, &app, platform, oldest, &folder.join("icon.plist"))?;
    }
    run("plutil", ["-lint".as_ref(), written.as_os_str()])?;
    if simulator {
        let [force, sign, nobody] = ["--force", "--sign", "-"].map(OsStr::new);
        return run("codesign", [force, sign, nobody, app.as_os_str()]);
    }
    let ipa = format!("{called}.ipa");
    if folder.join(&ipa).exists() {
        fs::remove_file(folder.join(&ipa))?;
    }
    done("zip", Command::new("zip").current_dir(folder).args(["-qr", &ipa, "Payload"]))?;
    fs::remove_dir_all(&payload)?;
    done("unzip", Command::new("unzip").current_dir(folder).args(["-l", &ipa]))
}

/// The icon, light and dark. What it's called goes in Info.plist, by way of `part`.
fn icon(icons: &Path, app: &Path, platform: &str, oldest: &str, part: &Path) -> Result<(), Failed> {
    let mut actool = Command::new("xcrun");
    actool.arg("actool").arg(icons).arg("--compile").arg(app);
    actool.args(["--app-icon", "AppIcon", "--platform", &platform.to_lowercase()]);
    actool.args(["--minimum-deployment-target", oldest]);
    actool.args(["--target-device", "iphone", "--target-device", "ipad", "--errors", "--warnings"]);
    actool.arg("--output-partial-info-plist").arg(part);
    done("actool", &mut actool)?;
    if !app.join("Assets.car").exists() {
        return Err("actool made no Assets.car".into());
    }
    let merge = format!("Merge {}", part.display());
    let info = app.join("Info.plist");
    run("/usr/libexec/PlistBuddy", ["-c".as_ref(), merge.as_ref(), info.as_os_str()])?;
    Ok(fs::remove_file(part)?)
}

/// Info.plist with what's known only now.
fn filled(
    said: &str,
    name: &str,
    platform: &str,
    version: impl FnOnce() -> Option<String>,
) -> Result<String, Failed> {
    let mut info = said
        .replace(">PLATFORM<", &format!(">{platform}<"))
        .replace(">NAME<", &format!(">{name}<"))
        // An app's id has no underscores.
        .replace(".ID<", &format!(".{}<", name.replace('_', "-")));
    if info.contains(">VERSION<") {
        let version = version().ok_or("Cargo.toml has no version")?;
        info = info.replace(">VERSION<", &format!(">{version}<"));
    }
    Ok(info)
}

/// What Info.plist has for `key`.
fn value<'a>(info: &'a str, key: &str) -> Option<&'a str> {
    let (_, after) = info.split_once(&format!("<key>{key}</key>"))?;
    let (value, _) = after.trim_start().strip_prefix("<string>")?.split_once("</string>")?;
    Some(value)
}

/// The version Cargo.toml has first, which is the package's own.
fn version(cargo: &str) -> Option<&str> {
    cargo.lines().find_map(|line| line.strip_prefix("version = \"")?.strip_suffix('"'))
}

fn run<'a>(tool: &str, given: impl IntoIterator<Item = &'a OsStr>) -> Result<(), Failed> {
    done(tool, Command::new(tool).args(given))
}

/// Runs `command`, which `tool` is, and fails if it did.
fn done(tool: &str, command: &mut Command) -> Result<(), Failed> {
    let ended = command.status().map_err(|why| format!("{tool}: {why}"))?;
    if ended.success() { Ok(()) } else { Err(format!("{tool} failed: {ended}").into()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INFO: &str = "<key>CFBundleName</key><string>NAME</string>\n\
        <key>CFBundleIdentifier</key>\n\t<string>io.github.Mars7x.Skaera.ID</string>\n\
        <array><string>PLATFORM</string></array>";

    #[test]
    fn info_says_what_was_built() {
        let info = filled(INFO, "text_input", "iPhoneOS", || None).unwrap();
        assert_eq!(value(&info, "CFBundleName"), Some("text_input"));
        assert_eq!(value(&info, "CFBundleIdentifier"), Some("io.github.Mars7x.Skaera.text-input"));
        assert!(info.contains("<string>iPhoneOS</string>"));
        assert_eq!(value(&info, "MinimumOSVersion"), None);
    }

    #[test]
    fn the_version_is_cargos() {
        let said = "<key>CFBundleShortVersionString</key><string>VERSION</string>";
        let cargo = "[package]\nname = \"henday\"\nversion = \"2026.12.29\"\n[dependencies]\n";
        let found = || version(cargo).map(str::to_owned);
        let info = filled(said, "henday", "iPhoneOS", found).unwrap();
        assert_eq!(value(&info, "CFBundleShortVersionString"), Some("2026.12.29"));
        assert!(filled(said, "henday", "iPhoneOS", || None).is_err());
    }
}
