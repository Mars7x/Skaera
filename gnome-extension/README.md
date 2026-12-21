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

It also tells apps the accent through the XDG desktop portal: it is a
Settings backend with one setting, `org.freedesktop.appearance
accent-color`, the paired colour, which the portal asks before GNOME's
backend. Apps that draw the portal's colour as it is (Skaera apps, browsers,
Qt and Electron apps) draw it; libadwaita apps take only their own accents
and snap it to the nearest of them. Every other setting comes from GNOME.

Install it for your user, tell the portal of the backend (the one step that
needs root, as the portal looks for backends only in /usr/share) and to ask
it first, then log out and back in (Wayland can't restart the Shell in
place):

```bash
E=gnome-extension/skaera-accents@mars7x.github.io
mkdir -p ~/.local/share/gnome-shell/extensions/skaera-accents@mars7x.github.io
cp $E/metadata.json $E/extension.js $E/portal.js ~/.local/share/gnome-shell/extensions/skaera-accents@mars7x.github.io/
gnome-extensions enable skaera-accents@mars7x.github.io
sudo cp $E/skaera.portal /usr/share/xdg-desktop-portal/portals/
mkdir -p ~/.config/xdg-desktop-portal
cp $E/skaera-portals.conf ~/.config/xdg-desktop-portal/gnome-portals.conf
```

`skaera-portals.conf` is GNOME's own `gnome-portals.conf` with the Settings
line added; to undo, remove `~/.config/xdg-desktop-portal/gnome-portals.conf`.

For GNOME Shell 51. When `style::ACCENTS` changes, change `ACCENTS` in
`extension.js` with it.
