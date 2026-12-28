# iOS: a plan

Skaera's `hello`, `text_input` and `calendar` run on a phone with iOS 27.2, drawn with
Metal, and text is typed with iOS's own keyboard. Henday builds for one too, and opens in
the simulator. Points marked *not verified*
are expected from reading, not tried.

- [Goal](#goal)
- [Scope](#scope)
- [Rules](#rules)
- [What would change](#what-would-change)
- [Building without a Mac](#building-without-a-mac)
- [Stages](#stages)
- [Risks](#risks)
- [Open questions](#open-questions)

## Goal

Run [Henday](https://github.com/Mars7x/Henday), the calendar, on an iPhone from the
same code as on Linux, with Skaera's own look. It's for personal devices, not the
App Store.

Henday is the first app because it already works at a phone's width, has no other
programs to run, and keeps little that is Linux's: its passwords, in the desktop's
keyring, and its alerts, through the portal.

Skaera's examples come before it: `hello`, then `text_input`, then `calendar`, which is
a whole calendar of sample events with no account or network.

## Scope

In:

- One full-screen window, upright and sideways, light and dark
- Touch, scrolling, pinching and the on-screen keyboard
- Text in every language, and pictures
- The clipboard, links, passwords and notifications, as Henday needs them. The last two are
  `skaera::ios::keychain` and `skaera::ios::notices`. iOS stops an app that's not on the
  screen, so notifications are set ahead of time
- VoiceOver

Out:

- The App Store and TestFlight
- Several windows, and tabs dragged out into windows
- Jellyfiche, Cubby and Frogspawn. An iOS app can't manage other apps' files or run
  other programs
- HDR, video frames from other programs, blur behind windows, and pointer lock
- An Apple look. Skaera's [design guidelines](hig.md) hold on iOS too

All of it is drawn a little larger than iOS's points say, about an eighth on most phones, so
that words and buttons are near the size they are in iOS's own apps. It's as much as leaves
an app 360 points across, the narrowest the guidelines design for. On its side a phone has
little height, so there it's drawn at iOS's points.

The focus ring and hover stay as they are. They show only with a keyboard or pointer.

## Rules

- Linux comes first. Nothing merges to `main` that makes it slower or its code harder to
  follow.
- The platform is picked when an app is built, never as it runs.
- Checks for iOS sit where crates join, not in widgets or apps.
- The first stages are rough and stay on this branch. What proves itself is then done
  again properly, in small commits that are each tested on Linux.

## What would change

| Part | Now | With iOS | On Linux |
| --- | --- | --- | --- |
| Platform | `skaera-wayland` implements the traits in `skaera::platform` | A `skaera-ios` crate implements them with UIKit | Not compiled |
| Touch | Gestures are read in `skaera-wayland`'s `touch.rs` | Moved to `skaera-core`, for both | Same behaviour |
| Desktop settings | `skaera-widgets` asks the portal | It asks the platform. iOS gives text size, contrast and reduced motion | Must still be read early in the start |
| Fonts | Found through fontconfig. Inter comes with the widgets | iOS's own fonts for other scripts and emoji | None |
| Pictures | Decoded in sandboxed worker processes | Decoded in the app, as iOS apps can't start processes | The sandbox stays as strict |
| Window edges | None | Safe areas for the camera and home bar, and room for the keyboard | Always zero |
| Keyboard | Wayland's text input | Shown and hidden with the focused field, and told what kind of field it is | None |
| Drawing | Blade with Vulkan, into images for the compositor | Blade with Metal, into the screen's layer | See below |
| Accessibility | `accesskit_unix` | AccessKit's iOS adapter | None |
| Saving | As an app quits | As it leaves the screen too, as iOS may end it without warning | None |

### Drawing

This is the largest change to code that Linux uses.

- `BladeRenderer` owns the images it hands to the compositor (`frames.rs`). Drawing a
  scene has to be separated from where the frame goes.
- Buffers shared by other programs (dma-buf, `SharedImage`) are imported in the same
  `draw`. They would be left out on iOS.
- Blade's Metal backend was removed from `vendor/`. It's in the tag
  `upstream/gpui-0.2.2`, about 2,700 lines. It lacks what Skaera's copy has gained,
  such as shaders compiled ahead of time and bindings used again.
- The shaders are WGSL. The build script would write Metal's language as well, with
  `naga`.

`scroll_bench` is run before and after. If Linux is slower, the change doesn't merge.

### Henday

- Passwords go in iOS's Keychain. If other apps would need the same, it belongs in
  Skaera.
- iOS stops an app that isn't on screen, so alerts have to be handed to the system ahead
  of time.
- The system's time zones can be read, in `/usr/share/zoneinfo`, as on Linux.
- Syncing in the background is left out at first. It syncs when it's opened.

### Files

`cx.prompt_for_paths` and `cx.prompt_for_new_path` show the picker of iOS's own Files app
(`crates/skaera-ios/src/files.rs`).

- A file that's opened is a copy, and the original is left alone.
- To save, iOS is given an empty file to place, as it wants one that's written already and
  an app is told where to write. The app writes over it where it's put.
- Opening an app's own kind of file from Files or Mail isn't here yet.

### Typing

An unseen view over the window is what iOS types into (`UITextInput`, in
`crates/skaera-ios/src/typing.rs`). It asks the field that has the focus, so every
`TextInput` works without knowing of iOS.

- Corrections, dictation and languages written in steps, such as Japanese, are iOS's.
- A finger held on the space bar carries the caret freely, up and down too. A faint caret
  shows where it will land.
- Selecting by touch and its Cut, Copy and Paste are Skaera's own, the same as on Linux.
  There is no magnifier.
- Emoji are drawn by Core Text from the font's own file. Apple keeps them in a form that
  swash can't read. All other text is drawn as on Linux.
- Touches are timed by when they happened. As a keyboard comes up the app is busy for a
  moment, and a quick second tap was taken for a hold.
- The keyboard comes up over a bar that floats at the page's foot, which stays where it is.
- Keys on the screen don't show where the focus is, and menus list no shortcuts.
- As the keyboard slides, a page that's held (`Window::hold_page`) is laid out once, for the
  most room there is on the way. A sheet over it goes with the keyboard by itself
  (`Window::slide_over_keyboard`). iOS says where the keyboard is, not where it will be once
  the frame shows, so that is worked out (`keyboard_top.rs`).
- A tap outside the field puts the keyboard away, but not while a menu is open
  (`Window::hold_keyboard`).
- iOS says a wrong height for a few frames as it swaps one keyboard for another. The page
  waits for one that stands (`keyboard_top.rs`).

## Building without a Mac

1. A GitHub workflow on a Mac runner builds the app and packs it as an unsigned `.ipa`.
   [Standard runners are free for public repositories](https://docs.github.com/en/actions/reference/runners/github-hosted-runners).
2. The file is downloaded, then signed and installed from Linux.
   [iloader](https://github.com/nab138/iloader) has builds for ARM Linux and takes any
   `.ipa`.

Both steps work: the blank app was built, signed with an Apple account, and opened this
way. A build takes about three minutes.

- Rust's [iOS targets](https://doc.rust-lang.org/rustc/platform-support/apple-ios.html)
  need the SDK that comes with Xcode.
- [Xcode's licence](https://www.apple.com/legal/sla/docs/xcode.pdf) doesn't allow its SDK
  on computers that aren't Apple's, so the app isn't built on Linux.
- With a free Apple account an app
  [expires after 7 days](https://developer.apple.com/support/compare-memberships/) and is
  installed again.
- `cargo check --target aarch64-apple-ios -p skaera-examples --example hello` works on
  Linux without the SDK, and catches most mistakes before a push.
- On the runner, `examples/ios/Taps.swift` uses the app in the simulator: it taps, leaves,
  comes back and turns the phone, and keeps a picture of each step. It can't show how
  touch feels.

## Stages

Each stage ends with something to see on a real phone. Stop at any that fails.

| Stage | What's made | What proves it |
| --- | --- | --- |
| 1. The route (done) | A blank iOS app in Rust, without Skaera, and the workflow that builds it | It opens on the phone |
| 2. A window (done) | `hello`, drawn with Metal | The button counts taps, words are sharp, and it survives leaving and coming back |
| 3. Typing (done) | `text_input`, with the keyboard, safe areas and other languages | A sentence typed with corrections, a Japanese word, and an emoji. The field stays above the keyboard |
| 4. Decide (go on) | A look at the feel, the size of the change and the upkeep | Go on, or stop here |
| 5. Tidy up (done) | The shared changes done properly, starting with touch and settings | All tests pass, and Linux's `scroll_bench` and start time are no slower |
| 6. A whole app (being tried) | The `calendar` example, and tabs along the foot as a floating pill at phone width, on Linux too | It scrolls smoothly and every page, menu and sheet works by touch |
| 7. Henday (begun) | Passwords, alerts and saving | A week of daily use, with nothing lost |
| 8. VoiceOver | AccessKit's iOS adapter | Henday can be used without looking |

The touch and settings changes in stage 5 make Linux's code tidier, so they're worth doing
even if stage 4 says stop.

## Risks

- **Slow testing.** Every try is a push, a build, a download and an install.
- **Two GPU backends.** Each later change to drawing has to work on both, and Metal can't
  be tested here.
- **Pictures without a sandbox.** A harmful picture would be decoded inside the app. The
  decoders are Rust, which helps. Henday shows few pictures from outside.
- **Upkeep.** Each new iOS and Xcode can break the build or the way it's installed.
- **Unofficial signing.** Installing from Linux relies on tools Apple doesn't support.
- **Precedent.** Zed closed
  [a port of GPUI to iOS](https://github.com/zed-industries/zed/pull/43655) unmerged, having
  no use of its own for it. It ran in the simulator, with the on-screen keyboard unfinished.

## Open questions

- What's the oldest iOS to support? The blank app is built for 15, and tried on 27.2.
- Does AccessKit's iOS adapter work with the version of AccessKit used here?
  *Not verified.*
- Can cosmic-text draw all of iOS's fonts? Latin and Japanese are right, and emoji take
  Core Text. Other scripts are *not verified*.
- Does a free account allow everything Henday needs, such as the Keychain and alerts?
  *Not verified.*
- Does drawing at 120 Hz need anything beyond asking for it in `Info.plist`?
  *Not verified.*
- Does Flatpak's build download the Apple crates that `Cargo.lock` would list?
  *Not verified.*
