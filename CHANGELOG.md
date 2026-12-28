# Changelog

What changed in each release, newest first. While a release's number starts with 0, the
middle number goes up when an app may have to change, and the last one when it doesn't.

## Unreleased

### Fixed

- Buttons, tabs, ticks and calendar days press in as a finger lands on them. On a quick tap
  nothing moved until it lifted. In something that scrolls, or a page or sheet that
  a swipe takes away, they wait until the finger has stayed still for 60 ms. So do rows
  and pictures, which waited 100 ms.
- A finger held on a control keeps it pressed in, as holding the mouse does. Lifting after a
  long hold clicks, where there's no menu for the hold to open.

## 0.1.0

The first release: what an app needs to draw its window and everything in it, on Linux with
Wayland. It works, and apps are built with it, but names and defaults may still change.

- Widgets for a whole app: header bars, sidebars, tabs, buttons, text fields, menus,
  dialogs, lists, grids, calendars, settings pages and more
- Layouts that change from desktop to phone size on their own
- Touch, touchpad and mouse, with swipes between pages, tabs that can be dragged to another
  window, and movement on three shared springs
- Light and dark styles that follow the desktop, with its accent colour and reduced motion
- Full keyboard use, and names and roles for screen readers
- Text in every language, including right-to-left scripts and colour emoji
- Pictures in PNG, JPEG, WebP, GIF, SVG, ICO and JPEG XL, decoded in locked-down helper
  processes, and HDR pictures on HDR displays
- The desktop's portals: files, links, settings, the camera and notifications
- An icon set of its own, Skaera Icons

### Known problems

- Another program on your computer could cut an app off from the desktop with a malformed
  message ([RUSTSEC-2026-0724](https://rustsec.org/advisories/RUSTSEC-2026-0724)). It
  comes from `zbus`, which Skaera and AccessKit use to talk to the desktop.
