# Skaera Accents

A GNOME Shell extension that draws the Shell's accent (its toggles, the
focus ring, highlights) in Skaera's colours. Each of the ten swatches on
the Appearance page of GNOME's Settings stands for one of Skaera's named
accents, the same pairs Skaera apps use (`style::GNOME_ACCENTS`):

| Swatch | Accent |
|---|---|
| Blue | Cerulean |
| Teal | Turquoise |
| Green | Jade |
| Yellow | Lime |
| Orange | Amber |
| Red | Coral |
| Pink | Rose |
| Purple | Lavender |
| Slate | Cornflower |
| Brown (Ubuntu) | Graphite |

The swatches drawn in Settings keep GNOME's colours: an extension runs in
the Shell, not in Settings. High Contrast keeps GNOME's own colours.

Install it for your user, then log out and back in (Wayland can't restart
the Shell in place):

```bash
cp -r gnome-extension/skaera-accents@mars7x.github.io ~/.local/share/gnome-shell/extensions/
gnome-extensions enable skaera-accents@mars7x.github.io
```

For GNOME Shell 51. When `style::ACCENTS` changes, change `ACCENTS` in
`extension.js` with it.
