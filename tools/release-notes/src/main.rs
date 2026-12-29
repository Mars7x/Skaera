//! Writes what a release's page on GitHub says, laid out the same for Skaera and every app
//! built with it.
//!
//! ```sh
//! release-notes v2026.12.27 [FOLDER]
//! ```
//!
//! Run from the project's root. FOLDER has an app's downloads; Skaera has none. An app has a
//! Flatpak for each kind of computer, and may have an .ipa for iPhones. Everything comes from
//! what the project already has:
//!
//! - README.md: its name, the line under that, and the list after "You need:"
//! - CHANGELOG.md: the release's entry. Its first paragraph sums it up, and a list after that is
//!   what's in a first release; "Added", "Changed", "Removed" and "Fixed" are what's new;
//!   "Moving to this release" and "Known problems" have parts of their own. Under any other
//!   heading are details, which the page leaves to the changelog.
//! - Cargo.toml and rust-toolchain.toml: the Skaera it's built with, and the Rust it's written
//!   for. An app's Flatpak is built with the Rust that Flathub has that day.
//! - CHANGELOG.md and Git's tags: the release before
//!
//! A part with nothing to say is left out. It fails if the changelog has nothing new for the
//! release, or an app's download is missing.
//!
//! It's one file that needs only Rust's standard library, as an app's workflow fetches it from
//! here and builds it with `rustc`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

const NEW: [&str; 4] = ["Added", "Changed", "Removed", "Fixed"];
const OWN: [&str; 2] = ["Moving to this release", "Known problems"];
const COMPUTERS: [(&str, &str); 2] =
    [("x86_64", "Most PCs (Intel and AMD)"), ("aarch64", "64-bit ARM")];
const SKAERA: &str = "https://github.com/Mars7x/Skaera";
const SIGNING: &str = "The `.ipa` isn't signed. Install it with something that signs it with your \
    own Apple account, such as [iloader](https://github.com/nab138/iloader). With a free account \
    it has to be installed again every 7 days.";

type Failed = Box<dyn std::error::Error>;

fn main() -> Result<(), Failed> {
    let given: Vec<String> = env::args().skip(1).collect();
    let (tag, folder) = match &given[..] {
        [tag] => (tag, None),
        [tag, folder] => (tag, Some(Path::new(folder))),
        _ => return Err("release-notes TAG [FOLDER]".into()),
    };
    let project = Project {
        readme: read("README.md"),
        changelog: read("CHANGELOG.md"),
        cargo: read("Cargo.toml"),
        toolchain: read("rust-toolchain.toml"),
        tags: ran("git", &["tag".as_ref(), "--list".as_ref(), "v*".as_ref()])?
            .lines()
            .map(str::to_owned)
            .collect(),
        downloads: folder.map_or(Ok(Vec::new()), downloads)?,
    };
    println!("{}", project.page(tag)?);
    Ok(())
}

/// What the page is written from.
struct Project {
    readme: String,
    changelog: String,
    cargo: String,
    toolchain: String,
    tags: Vec<String>,
    downloads: Vec<Download>,
}

struct Download {
    name: String,
    bytes: u64,
    sha256: String,
}

impl Project {
    fn page(&self, tag: &str) -> Result<String, Failed> {
        let version = tag.trim_start_matches('v');
        let name = between(&self.readme, "<h1 align=\"center\">", "</h1>")
            .ok_or("The name in README.md wasn't found")?;
        let about = between(&self.readme, "<p align=\"center\">", "</p>")
            .ok_or("The line under the name in README.md wasn't found")?;
        let needs = needs(&self.readme).ok_or("What it needs in README.md wasn't found")?;
        let repository = format!("https://github.com/Mars7x/{name}");

        let (_, releases) = split(&self.changelog, "## ");
        let entry = under(&releases, version)
            .ok_or_else(|| format!("CHANGELOG.md has nothing for {tag}"))?;
        let (first, headings) = split(entry, "### ");
        let mut parts = vec![about.to_owned()];

        // A first paragraph sums the release up; a list after it, or alone, is what's new.
        let list = first.lines().position(|line| line.starts_with("- "));
        let lines: Vec<&str> = first.lines().collect();
        let (summary, items) = lines.split_at(list.unwrap_or(lines.len()));
        let summary = summary.join("\n").trim().to_owned();
        if !summary.is_empty() {
            parts.push(summary);
        }
        let mut new = Vec::new();
        if !items.is_empty() {
            new.push(items.join("\n"));
        }
        for group in NEW {
            new.extend(under(&headings, group).map(|text| format!("### {group}\n\n{text}")));
        }
        if new.is_empty() {
            let groups = NEW.join(", ");
            return Err(format!("CHANGELOG.md has nothing under {groups} for {tag}").into());
        }
        let before = self.earlier(version, &releases);
        let title = if before.is_some() { "What's new" } else { "What's in it" };
        parts.push(format!("## {title}\n\n{}", new.join("\n\n")));
        let changes = format!("{repository}/blob/{tag}/CHANGELOG.md");
        if headings.iter().any(|(name, _)| !NEW.contains(name) && !OWN.contains(name)) {
            parts.push(format!("The [changelog]({changes}) has the rest."));
        }

        let skaera = skaera(&self.cargo);
        parts.push(match skaera {
            Some(_) => self.install(name, &repository, tag, &needs)?,
            None => {
                let name = name.to_lowercase();
                format!(
                    "## Use it\n\nPut this in your app's `Cargo.toml`:\n\n```toml\n[dependencies]\n\
                     {name} = {{ git = \"{repository}\", tag = \"{tag}\" }}\n```\n\n\
                     You need:\n\n{needs}"
                )
            }
        });
        for heading in OWN {
            parts.extend(under(&headings, heading).map(|text| format!("## {heading}\n\n{text}")));
        }

        let rust = between(&self.toolchain, "channel = \"", "\"")
            .ok_or("The version of Rust wasn't found")?;
        let mut details = vec![match skaera {
            Some(skaera) => format!(
                "- Built with [Skaera {skaera}]({SKAERA}/releases/tag/v{skaera}), from code \
                 written for Rust {rust}"
            ),
            None => format!("- Made and tested with Rust {rust}"),
        }];
        let mut everything = format!("- [Changelog]({changes})");
        if let Some(before) = before {
            let since = before.trim_start_matches('v');
            let compared = format!("{repository}/compare/{before}...{tag}");
            everything.push_str(&format!(", and [every change since {since}]({compared})"));
        }
        details.push(everything);
        if !self.downloads.is_empty() {
            let sums = self.downloads.iter().map(|file| format!("{}  {}", file.sha256, file.name));
            let sums = sums.collect::<Vec<_>>().join("\n");
            details.push(format!("- SHA-256 checksums:\n\n```\n{sums}\n```"));
        }
        parts.push(format!("## Details\n\n{}", details.join("\n")));
        Ok(on_the_web(&parts.join("\n\n"), &repository, tag))
    }

    /// The release before: the newest older one in the changelog that has a tag.
    fn earlier(&self, version: &str, releases: &[(&str, &str)]) -> Option<&str> {
        let version = number(version)?;
        self.tags
            .iter()
            .filter_map(|tag| Some((number(tag.strip_prefix('v')?)?, tag.as_str())))
            .filter(|(older, tag)| {
                *older < version && releases.iter().any(|(name, _)| *name == &tag[1..])
            })
            .max()
            .map(|(_, tag)| tag)
    }

    /// How an app is installed, from its downloads.
    fn install(
        &self,
        name: &str,
        repository: &str,
        tag: &str,
        needs: &str,
    ) -> Result<String, Failed> {
        let mut rows = Vec::new();
        let mut row = |device: &str, file: &Download| {
            let link = format!("{repository}/releases/download/{tag}/{}", file.name);
            let size = (file.bytes as f64 / 1e6).round().max(1.);
            rows.push(format!("| {device} | [{}]({link}), {size} MB |", file.name));
        };
        for (arch, computer) in COMPUTERS {
            let mut built = self.downloads.iter().filter(|file| file.name.contains(arch)).peekable();
            if built.peek().is_none() {
                return Err(format!("There's no download for {arch}").into());
            }
            built.for_each(|file| row(computer, file));
        }
        let phone = |file: &&Download| file.name.ends_with(".ipa");
        self.downloads.iter().filter(phone).for_each(|file| row("iPhone, iOS 15 or later", file));
        let (device, open, you, signing) = match self.downloads.iter().any(|file| phone(&file)) {
            true => ("device", "Open the Flatpak", "On a computer you", format!("\n\n{SIGNING}")),
            false => ("computer", "Open the file", "You", String::new()),
        };
        let (rows, name) = (rows.join("\n"), name.to_lowercase());
        let flathub = "- `flatpak`, with what the app runs on from Flathub, which is added if it \
                       isn't there";
        let needs = needs.lines().map(|line| if line == "- `flatpak`" { flathub } else { line });
        let needs = needs.collect::<Vec<_>>().join("\n");
        Ok(format!(
            "## Install\n\n| Your {device} | Download |\n| --- | --- |\n{rows}\n\n\
             {open}, or run this where you saved it:\n\n\
             ```sh\nflatpak install --user {name}-$(uname -m).flatpak\n```\n\n\
             {you} need:\n\n{needs}{signing}"
        ))
    }
}

/// What's in a file of the project's, or nothing where it has none.
fn read(path: &str) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

/// What a command says.
fn ran(command: &str, words: &[&std::ffi::OsStr]) -> Result<String, Failed> {
    let out = Command::new(command).args(words).output()?;
    match out.status.success() {
        true => Ok(String::from_utf8(out.stdout)?),
        false => Err(format!("{command}: {}", String::from_utf8_lossy(&out.stderr)).into()),
    }
}

/// The files in a folder, by name.
fn downloads(folder: &Path) -> Result<Vec<Download>, Failed> {
    let files = fs::read_dir(folder)?.map(|file| Ok(file?.path()));
    let mut files = files.collect::<Result<Vec<PathBuf>, std::io::Error>>()?;
    files.sort();
    let file = |path: PathBuf| {
        let sum = ran("sha256sum", &["--".as_ref(), path.as_os_str()])?;
        Ok(Download {
            name: path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            bytes: fs::metadata(&path)?.len(),
            sha256: sum.split_whitespace().next().unwrap_or_default().to_owned(),
        })
    };
    files.into_iter().map(file).collect()
}

/// What's between `start`, at the start of a line, and `end`, at that line's.
fn between<'a>(text: &'a str, start: &str, end: &str) -> Option<&'a str> {
    text.lines().find_map(|line| line.strip_prefix(start)?.strip_suffix(end))
}

/// The list after "You need:".
fn needs(readme: &str) -> Option<String> {
    let (_, after) = readme.split_once("\nYou need:\n\n")?;
    let list = after.lines().take_while(|line| line.starts_with("- ") || line.starts_with("  "));
    let list = list.collect::<Vec<_>>().join("\n");
    (!list.is_empty()).then_some(list)
}

/// The Skaera an app is built with.
fn skaera(cargo: &str) -> Option<&str> {
    let line = cargo
        .lines()
        .find(|line| line.starts_with("skaera = {") && line.contains("Mars7x/Skaera\""))?;
    Some(line.split_once("tag = \"v")?.1.split_once('"')?.0)
}

/// What comes before the first heading that starts with `marks`, and what's under each.
fn split<'a>(text: &'a str, marks: &str) -> (&'a str, Vec<(&'a str, &'a str)>) {
    let mut at = 0;
    let mut headings = Vec::new();
    for line in text.split_inclusive('\n') {
        if let Some(name) = line.strip_prefix(marks) {
            headings.push((at, at + line.len(), name.trim_end_matches('\n')));
        }
        at += line.len();
    }
    let ends = headings.iter().skip(1).map(|(start, ..)| *start).chain([text.len()]);
    let first = headings.first().map_or(text.len(), |(start, ..)| *start);
    let under = headings.iter().zip(ends).map(|((_, start, name), end)| {
        (*name, text[*start..end].trim())
    });
    (text[..first].trim(), under.collect())
}

/// What's under a heading, if anything is.
fn under<'a>(headings: &[(&str, &'a str)], name: &str) -> Option<&'a str> {
    let (_, text) = headings.iter().find(|(heading, _)| *heading == name)?;
    (!text.is_empty()).then_some(*text)
}

/// A version's numbers, for finding the newer of two.
fn number(version: &str) -> Option<Vec<u32>> {
    version.split('.').map(|part| part.parse().ok()).collect()
}

/// `text` as GitHub shows it on a release's page, which keeps line breaks and has no folder for a
/// link to start from.
fn on_the_web(text: &str, repository: &str, tag: &str) -> String {
    let mut page = String::new();
    let (mut fenced, mut joins) = (false, false);
    for line in text.lines() {
        let fence = line.starts_with("```");
        if fenced || fence {
            page.push('\n');
            page.push_str(line);
            fenced ^= fence;
            joins = false;
            continue;
        }
        let words = line.trim_start_matches([' ', '\t']);
        if joins && !words.is_empty() && !starts_a_block(words) {
            page.push(' ');
            page.push_str(&linked(words, repository, tag));
        } else {
            page.push('\n');
            page.push_str(&linked(line, repository, tag));
        }
        joins = line.ends_with(|end: char| !end.is_whitespace());
    }
    page.split_off(1)
}

/// Whether a line is a heading, a quote, or an item or row of its own, rather than more of the
/// one before.
fn starts_a_block(line: &str) -> bool {
    let digits = line.trim_start_matches(|c: char| c.is_ascii_digit());
    line.starts_with(['-', '*', '#', '|', '>'])
        || digits.len() < line.len() && digits.starts_with(". ")
}

/// A line whose links to the project's own files go to them on GitHub.
fn linked(line: &str, repository: &str, tag: &str) -> String {
    let mut parts = line.split("](");
    let mut linked = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        linked.push_str("](");
        if !["http:", "https:", "#", ")"].iter().any(|start| part.starts_with(start)) {
            linked.push_str(&format!("{repository}/blob/{tag}/"));
        }
        linked.push_str(part);
    }
    linked
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> Project {
        Project {
            readme: "<h1 align=\"center\">Henday</h1>\n\n<p align=\"center\">A calendar.</p>\n\n\
                     You need:\n\n- a desktop\n- `flatpak`\n- a keyring, such as\n  KWallet\n\n\
                     Then open it.\n"
                .into(),
            changelog: "# Changelog\n\n## 2026.12.28\n\nIt runs on\niPhones.\n\n### Added\n\n\
                        - One thing, said in\n  [a file](docs/usage.md)\n- Another\n\n\
                        ### Inside\n\n- A detail\n\n### Known problems\n\n- One.\n\n\
                        ## 2026.12.9\n\n- The first\n"
                .into(),
            cargo: "skaera = { git = \"https://github.com/Mars7x/Skaera\", tag = \"v0.2.0\" }".into(),
            toolchain: "[toolchain]\nchannel = \"1.100.0\"\n".into(),
            tags: ["v2026.12.9", "v2026.12.28", "v2026.12.10", "vold"].map(str::to_owned).into(),
            downloads: ["Henday.ipa", "henday-aarch64.flatpak", "henday-x86_64.flatpak"]
                .map(|name| Download { name: name.into(), bytes: 2_600_000, sha256: "0f".into() })
                .into(),
        }
    }

    #[test]
    fn a_page_says_whats_new_and_how_to_install_it() {
        let page = project().page("v2026.12.28").unwrap();
        assert!(page.starts_with("A calendar.\n\nIt runs on iPhones.\n\n## What's new\n\n### Added\n\n"));
        let at = "https://github.com/Mars7x/Henday";
        for part in [
            &format!("- One thing, said in [a file]({at}/blob/v2026.12.28/docs/usage.md)\n- Another\n"),
            &format!("The [changelog]({at}/blob/v2026.12.28/CHANGELOG.md) has the rest."),
            "| Your device | Download |",
            &format!("| 64-bit ARM | [henday-aarch64.flatpak]({at}/releases/download/v2026.12.28/henday-aarch64.flatpak), 3 MB |"),
            "\n```sh\nflatpak install --user henday-$(uname -m).flatpak\n```\n",
            "On a computer you need:\n\n- a desktop\n- `flatpak`, with what",
            "- a keyring, such as KWallet\n",
            "The `.ipa` isn't signed.",
            "## Known problems\n\n- One.\n",
            "Built with [Skaera 0.2.0]",
            // By their numbers, and only one the changelog has.
            "[every change since 2026.12.9]",
            "```\n0f  Henday.ipa\n0f  henday-aarch64.flatpak\n",
        ] {
            assert!(page.contains(part), "{part:?} isn't in:\n{page}");
        }
        assert!(!page.contains("A detail"));
    }

    #[test]
    fn a_first_release_lists_whats_in_it() {
        let page = project().page("v2026.12.9").unwrap();
        assert!(page.contains("## What's in it\n\n- The first\n"), "{page}");
        assert!(!page.contains("every change since"));
    }

    #[test]
    fn it_fails_with_nothing_new_or_a_download_missing() {
        let mut project = project();
        assert!(project.page("v2026.12.29").is_err());
        project.downloads.pop();
        assert!(project.page("v2026.12.28").unwrap_err().to_string().contains("x86_64"));
    }
}
