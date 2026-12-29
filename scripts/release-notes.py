#!/usr/bin/env python3
"""Writes what a release's page on GitHub says, laid out the same for Skaera and
every app built with it.

    release-notes.py v2026.12.27 [FOLDER]

Run from the project's root. FOLDER has an app's downloads; Skaera has none. An app has
a Flatpak for each kind of computer, and may have an .ipa for iPhones.
Everything comes from what the project already has:

- README.md: its name, the line under that, and the list after "You need:"
- CHANGELOG.md: the release's entry. Its first paragraph sums it up, and a list after
  that is what's in a first release; "Added", "Changed", "Removed" and "Fixed" are
  what's new; "Moving to this release" and
  "Known problems" have parts of their own. Under any other heading are details,
  which the page leaves to the changelog.
- Cargo.toml and rust-toolchain.toml: the Skaera it's built with, and the Rust it's
  written for. An app's Flatpak is built with the Rust that Flathub has that day.
- CHANGELOG.md and Git's tags: the release before

A part with nothing to say is left out. It fails if the changelog has nothing new
for the release, or an app's download is missing.
"""

import hashlib
import pathlib
import re
import subprocess
import sys

NEW = ["Added", "Changed", "Removed", "Fixed"]
OWN = ["Moving to this release", "Known problems"]
COMPUTERS = [("x86_64", "Most PCs (Intel and AMD)"), ("aarch64", "64-bit ARM")]


def git(*words: str) -> str:
    return subprocess.run(["git", *words], capture_output=True, text=True, check=True).stdout


def read(path: str) -> str:
    file = pathlib.Path(path)
    return file.read_text() if file.exists() else ""


def found(pattern: str, text: str, what: str) -> str:
    match = re.search(pattern, text, re.M)
    if not match:
        sys.exit(f"{what} wasn't found")
    return match[1]


def split(text: str, marks: str) -> tuple[str, dict[str, str]]:
    """What comes before the first heading of that level, and what's under each."""
    first, *rest = re.split(rf"^{marks} (.+)$", text, flags=re.M)
    return first.strip(), {name: under.strip() for name, under in zip(rest[::2], rest[1::2])}


def earlier(tag: str, changelog: dict[str, str]) -> str | None:
    """The release before: the newest older one in the changelog that has a tag."""

    def number(name: str) -> tuple[int, ...]:
        return tuple(int(part) for part in name.removeprefix("v").split("."))

    tags = [old for old in git("tag", "--list", "v*").split() if re.fullmatch(r"v[\d.]+\d", old)]
    older = [old for old in tags if old[1:] in changelog and number(old) < number(tag)]
    return max(older, key=number, default=None)


def on_the_web(text: str, repository: str, tag: str) -> str:
    """As GitHub shows it on a release's page, which keeps line breaks and has no
    folder for a link to start from."""
    fenced = re.split(r"(^```.*?^```$)", text, flags=re.M | re.S)
    for at in range(0, len(fenced), 2):
        lines = re.sub(r"(?<=\S)\n[ \t]*(?![-*#|>]|\d+\. )(?=\S)", " ", fenced[at])
        fenced[at] = re.sub(r"\]\((?!https?:|#)([^)]+)\)", rf"]({repository}/blob/{tag}/\1)", lines)
    return "".join(fenced)


def main() -> None:
    if len(sys.argv) not in (2, 3):
        sys.exit("release-notes.py TAG [FOLDER]")
    tag = sys.argv[1]
    readme, cargo = read("README.md"), read("Cargo.toml")
    name = found(r'^<h1 align="center">(.+)</h1>$', readme, "The name in README.md")
    about = found(r'^<p align="center">(.+)</p>$', readme, "The line under the name in README.md")
    repository = f"https://github.com/Mars7x/{name}"
    needs = found(r"^You need:\n\n((?:- .+\n(?:  .+\n)*)+)", readme, "What it needs in README.md")
    flathub = "- `flatpak`, with what the app runs on from Flathub, which is added if it isn't there\n"
    needs = re.sub(r"^- `flatpak`\n", flathub, needs, flags=re.M)

    changelog = split(read("CHANGELOG.md"), "##")[1]
    if not changelog.get(tag.removeprefix("v")):
        sys.exit(f"CHANGELOG.md has nothing for {tag}")
    first, headings = split(changelog[tag.removeprefix("v")], "###")
    parts = [about]

    # A first paragraph sums the release up; a list after it, or alone, is what's new.
    start = re.search(r"^- ", first, re.M)
    summary, items = (first[: start.start()].strip(), first[start.start() :]) if start else (first, "")
    before = earlier(tag, changelog)
    if summary:
        parts.append(summary)
    new = [items] if items else []
    new += [f"### {group}\n\n{headings[group]}" for group in NEW if headings.get(group)]
    if not new:
        sys.exit(f"CHANGELOG.md has nothing under {', '.join(NEW)} for {tag}")
    parts.append(("## What's new\n\n" if before else "## What's in it\n\n") + "\n\n".join(new))
    changes = f"{repository}/blob/{tag}/CHANGELOG.md"
    if set(headings) - set(NEW) - set(OWN):
        parts.append(f"The [changelog]({changes}) has the rest.")

    folder = pathlib.Path(sys.argv[2]) if len(sys.argv) == 3 else None
    files = sorted(folder.iterdir()) if folder else []
    skaera = re.search(r'^skaera = \{.*Mars7x/Skaera".*tag = "v([^"]+)"', cargo, re.M)
    if skaera:
        rows = []

        def row(device: str, file: pathlib.Path) -> None:
            link = f"{repository}/releases/download/{tag}/{file.name}"
            size = max(1, round(file.stat().st_size / 1e6))
            rows.append(f"| {device} | [{file.name}]({link}), {size} MB |")

        for arch, computer in COMPUTERS:
            built = [file for file in files if arch in file.name]
            if not built:
                sys.exit(f"There's no download for {arch}")
            for file in built:
                row(computer, file)
        phone = [file for file in files if file.suffix == ".ipa"]
        for file in phone:
            row("iPhone, iOS 15 or later", file)
        table = "\n".join([f"| Your {'device' if phone else 'computer'} | Download |", "| --- | --- |", *rows])
        run = f"flatpak install --user {name.lower()}-$(uname -m).flatpak"
        signing = ("\n\nThe `.ipa` isn't signed. Install it with something that signs it with your own Apple "
                   "account, such as [iloader](https://github.com/nab138/iloader). With a free account it "
                   "has to be installed again every 7 days.")
        flatpak = "Open the Flatpak" if phone else "Open the file"
        parts.append(f"## Install\n\n{table}\n\n{flatpak}, or run this where you saved it:\n\n"
                     f"```sh\n{run}\n```\n\n{'On a computer you' if phone else 'You'} need:\n\n{needs.strip()}"
                     f"{signing if phone else ''}")
    else:
        line = f'{name.lower()} = {{ git = "{repository}", tag = "{tag}" }}'
        parts.append(f"## Use it\n\nPut this in your app's `Cargo.toml`:\n\n```toml\n[dependencies]\n"
                     f"{line}\n```\n\nYou need:\n\n{needs.strip()}")

    parts += [f"## {heading}\n\n{headings[heading]}" for heading in OWN if headings.get(heading)]

    details = []
    rust = found(r'^channel = "(.+)"$', read("rust-toolchain.toml"), "The version of Rust")
    if skaera:
        page = f"https://github.com/Mars7x/Skaera/releases/tag/v{skaera[1]}"
        details.append(f"- Built with [Skaera {skaera[1]}]({page}), from code written for Rust {rust}")
    else:
        details.append(f"- Made and tested with Rust {rust}")
    everything = f"- [Changelog]({changes})"
    if before:
        since = f"{repository}/compare/{before}...{tag}"
        everything += f", and [every change since {before[1:]}]({since})"
    details.append(everything)
    if files:
        sums = [f"{hashlib.sha256(file.read_bytes()).hexdigest()}  {file.name}" for file in files]
        details.append("- SHA-256 checksums:\n\n```\n" + "\n".join(sums) + "\n```")
    parts.append("## Details\n\n" + "\n".join(details))
    print(on_the_web("\n\n".join(parts), repository, tag))


main()
