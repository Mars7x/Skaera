//! Brings an app's `packaging/flatpak/cargo-sources.json` in line with its `Cargo.lock`.
//!
//! ```sh
//! cargo install --git https://github.com/Mars7x/Skaera flatpak-sources
//! flatpak-sources
//! ```
//!
//! Run from the app's root, whenever `Cargo.lock` changes. It uses no network, and prints the
//! crates it added and removed.
//!
//! The Flatpak is built offline, so it needs every package in the lock as a source, as
//! flatpak-builder-tools' generator for Cargo writes them: the crate's archive with its sum from
//! the lock, and a `.cargo-checksum.json`. Skaera is its Git repository, at the tag or commit the
//! lock has, and Cargo is told to find its crates there.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;

const LOCK: &str = "Cargo.lock";
const SOURCES: &str = "packaging/flatpak/cargo-sources.json";
const VENDOR: &str = "cargo/vendor/";
const SKAERA: &str = "https://github.com/Mars7x/Skaera";
const CONFIG: &str = r#"[source.vendored-sources]
directory = "cargo/vendor"

[source.crates-io]
replace-with = "vendored-sources"
"#;

type Failed = Box<dyn std::error::Error>;

fn main() -> Result<(), Failed> {
    let sources = sources(&read(LOCK)?)?;
    let (before, after) = (read(SOURCES)?, json(&sources));
    fs::write(SOURCES, &after)?;
    let (before, after) = (crates(&before), crates(&after));
    let said = |some: Vec<&str>| if some.is_empty() { "nothing".to_owned() } else { some.join(", ") };
    println!("added: {}", said(after.difference(&before).copied().collect()));
    println!("removed: {}", said(before.difference(&after).copied().collect()));
    Ok(())
}

fn read(path: &str) -> Result<String, String> {
    fs::read_to_string(path).map_err(|why| format!("{path}: {why}"))
}

/// One source, as flatpak-builder has it: its keys and what each says.
type Source = Vec<(&'static str, Says)>;

enum Says {
    Words(String),
    List(Vec<&'static str>),
}

impl<T: Into<String>> From<T> for Says {
    fn from(words: T) -> Self {
        Says::Words(words.into())
    }
}

/// Everything the packages in `lock` are built from.
fn sources(lock: &str) -> Result<Vec<Source>, Failed> {
    let mut crates = BTreeMap::new();
    let mut git = BTreeSet::new();
    for package in lock.split("[[package]]\n").skip(1) {
        // Cargo writes each value on a line of its own.
        let value = |name: &str| {
            package.lines().find_map(|line| {
                line.strip_prefix(name)?.strip_prefix(" = \"")?.strip_suffix('"')
            })
        };
        let Some(source) = value("source") else { continue };
        if !source.starts_with("registry+") {
            git.insert(source);
            continue;
        }
        let name = value("name").ok_or("a package has no name")?;
        let version = value("version").ok_or_else(|| format!("{name} has no version"))?;
        let sum = value("checksum").ok_or_else(|| format!("{name} has no checksum"))?;
        crates.insert(format!("{name}-{version}"), (name, sum));
    }

    let mut sources = Vec::new();
    for (key, (name, sum)) in crates {
        sources.push(vec![
            ("type", "archive".into()),
            ("archive-type", "tar-gzip".into()),
            ("url", format!("https://static.crates.io/crates/{name}/{key}.crate").into()),
            ("sha256", sum.into()),
            ("dest", format!("{VENDOR}{key}").into()),
        ]);
        sources.push(vec![
            ("type", "inline".into()),
            ("contents", format!(r#"{{"package": "{sum}", "files": {{}}}}"#).into()),
            ("dest", format!("{VENDOR}{key}").into()),
            ("dest-filename", ".cargo-checksum.json".into()),
        ]);
    }

    let [skaera] = Vec::from_iter(git)[..] else {
        return Err(format!("{LOCK} should have one Skaera, and nothing else from Git").into());
    };
    let pinned = skaera.strip_prefix(&format!("git+{SKAERA}?")).and_then(|pinned| {
        let (pinned, commit) = pinned.split_once('#')?;
        let (kind, name) = pinned.split_once('=')?;
        matches!(kind, "tag" | "rev").then_some((kind, name, commit))
    });
    let Some((kind, name, commit)) = pinned else {
        return Err(format!("{skaera} isn't a tag or a commit of {SKAERA}").into());
    };
    let mut repository = vec![("type", "git".into()), ("url", SKAERA.into())];
    if kind == "tag" {
        repository.push(("tag", name.into()));
    }
    repository.extend([("commit", commit.into()), ("dest", "cargo/skaera".into())]);
    sources.push(repository);
    // Cargo takes a folder of crates, each with a checksum file: the ones Skaera vendors join
    // its own.
    let commands = vec![
        "mv vendor/* crates/",
        r#"for crate in crates/*/; do echo '{"package":null,"files":{}}' > "$crate/.cargo-checksum.json"; done"#,
    ];
    sources.push(vec![
        ("type", "shell".into()),
        ("dest", "cargo/skaera".into()),
        ("commands", Says::List(commands)),
    ]);
    let config = format!(
        r#"{CONFIG}
[source."git+{SKAERA}?{kind}={name}"]
git = "{SKAERA}"
{kind} = "{name}"
replace-with = "skaera"

[source.skaera]
directory = "cargo/skaera/crates"
"#
    );
    sources.push(vec![
        ("type", "inline".into()),
        ("contents", config.into()),
        ("dest", "cargo".into()),
        ("dest-filename", "config".into()),
    ]);
    Ok(sources)
}

/// The sources as the file has them.
fn json(sources: &[Source]) -> String {
    let says = |says: &Says| match says {
        Says::Words(words) => quoted(words),
        Says::List(list) => {
            let list = list.iter().map(|words| format!("            {}", quoted(words)));
            format!("[\n{}\n        ]", list.collect::<Vec<_>>().join(",\n"))
        }
    };
    let sources = sources.iter().map(|source| {
        let keys = source.iter().map(|(key, value)| format!("        \"{key}\": {}", says(value)));
        format!("    {{\n{}\n    }}", keys.collect::<Vec<_>>().join(",\n"))
    });
    format!("[\n{}\n]\n", sources.collect::<Vec<_>>().join(",\n"))
}

/// `words` as JSON writes them. There's nothing in them beyond quotes, slashes and new lines that
/// it writes another way.
fn quoted(words: &str) -> String {
    let words = words.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n");
    format!("\"{words}\"")
}

/// The crates that a file of sources has.
fn crates(sources: &str) -> BTreeSet<&str> {
    let start = format!("\"dest\": \"{VENDOR}");
    let dest = |line: &'_ str| line.trim_start().starts_with(&start);
    let each = sources.lines().filter(|line| dest(line));
    each.filter_map(|line| line.split_once(VENDOR)?.1.split('"').next()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const CRATE: &str = "[[package]]\nname = \"libc\"\nversion = \"0.2.1\"\n\
        source = \"registry+https://github.com/rust-lang/crates.io-index\"\nchecksum = \"ab\"\n\n\
        [[package]]\nname = \"app\"\nversion = \"1.0.0\"\n\n";

    fn skaera(pinned: &str) -> String {
        format!("[[package]]\nname = \"skaera\"\nsource = \"git+{SKAERA}?{pinned}#0a\"\n\n")
    }

    #[test]
    fn a_lock_is_written_as_flatpak_builder_reads_it() {
        let text = json(&sources(&(CRATE.to_owned() + &skaera("tag=v1") + &skaera("tag=v1"))).unwrap());
        for part in [
            "[\n    {\n        \"type\": \"archive\",\n",
            "\"url\": \"https://static.crates.io/crates/libc/libc-0.2.1.crate\",\n        \"sha256\": \"ab\",",
            r#""contents": "{\"package\": \"ab\", \"files\": {}}","#,
            "\"tag\": \"v1\",\n        \"commit\": \"0a\",",
            "\"commands\": [\n            \"mv vendor/* crates/\",\n",
            r#"\ntag = \"v1\"\nreplace-with"#,
        ] {
            assert!(text.contains(part), "{part:?} isn't in:\n{text}");
        }
        assert!(text.ends_with("    }\n]\n"));
        assert_eq!(crates(&text), BTreeSet::from(["libc-0.2.1"]));
    }

    #[test]
    fn a_commit_has_no_tag() {
        let text = json(&sources(&skaera("rev=0a")).unwrap());
        assert!(!text.contains("\"tag\"") && text.contains(r#"\nrev = \"0a\"\n"#), "{text}");
    }

    #[test]
    fn only_one_skaera_is_taken() {
        assert!(sources(CRATE).is_err());
        assert!(sources(&(skaera("tag=v1") + &skaera("tag=v2"))).is_err());
        assert!(sources(&skaera("branch=main")).is_err());
        assert!(sources(&skaera("tag=v1").replace("Mars7x", "someone")).is_err());
    }
}
