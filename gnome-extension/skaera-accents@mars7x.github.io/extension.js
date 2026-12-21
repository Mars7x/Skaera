// Draws GNOME Shell's accent in Skaera's colours.
//
// The Shell draws its accent from one of GNOME's fixed swatches. This takes
// the stylesheet the Shell has chosen (its light or dark variant), puts the
// Skaera colour paired with the chosen swatch in place of the accent, and
// loads the result as the Shell's theme; it follows the swatch and the
// colour scheme as they change. Skaera apps pair the swatches the same way
// (skaera-widgets' `style::GNOME_ACCENTS`), so the Shell and the apps agree.
//
// Off, or under High Contrast, which keeps GNOME's own colours, the Shell's
// theme is left as it was.
//
// It also tells apps the accent through the XDG desktop portal
// (portal.js), once the portal is set to ask it (README.md).

import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import St from 'gi://St';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {AccentPortal} from './portal.js';

const A = St.SystemAccentColor;

// Each swatch's Skaera accent: [name, dark shade, its label, light shade,
// its label]. Keep in step with skaera-widgets' `style::ACCENTS` and
// `style::GNOME_ACCENTS`; the labels are `style::on_accent`.
const ACCENTS = new Map([
    [A.BLUE, ['Cerulean', '#469cdf', '#ffffff', '#3b7db1', '#ffffff']],
    [A.TEAL, ['Turquoise', '#84c7ba', '#000000', '#179084', '#ffffff']],
    [A.GREEN, ['Jade', '#5c9f84', '#ffffff', '#3e9065', '#ffffff']],
    [A.YELLOW, ['Lime', '#a5e956', '#000000', '#538f34', '#ffffff']],
    [A.ORANGE, ['Amber', '#dea645', '#000000', '#ad8522', '#ffffff']],
    [A.RED, ['Coral', '#d36d63', '#ffffff', '#cd6056', '#ffffff']],
    [A.PINK, ['Rose', '#e16e89', '#ffffff', '#ac4a5b', '#ffffff']],
    [A.PURPLE, ['Lavender', '#a388bf', '#ffffff', '#9373ba', '#ffffff']],
    [A.SLATE, ['Cornflower', '#7a87c9', '#ffffff', '#616fc3', '#ffffff']],
    [A.BROWN, ['Graphite', '#737b85', '#ffffff', '#616a76', '#ffffff']],
]);

// The stylesheet the Shell itself would load: its session's, in the light
// or dark variant, found where the Shell looks for it.
function shellStylesheet() {
    const name = Main.sessionMode.stylesheetName;
    const variant = Main.getStyleVariant();
    const names = variant ? [name.replace('.css', `-${variant}.css`), name] : [name];
    for (const n of names) {
        const candidates = [Gio.File.new_for_uri(`resource:///org/gnome/shell/theme/${n}`)];
        for (const dir of GLib.get_system_data_dirs())
            candidates.push(Gio.File.new_for_path(GLib.build_filenamev([dir, 'gnome-shell', 'theme', n])));
        const found = candidates.find(file => file.query_exists(null));
        if (found)
            return [found, variant];
    }
    return [null, variant];
}

export default class SkaeraAccents extends Extension {
    enable() {
        this._settings = St.Settings.get();
        this._previous = Main.getThemeStylesheet();
        this._signals = ['notify::accent-color', 'notify::color-scheme', 'notify::high-contrast']
            .map(signal => this._settings.connect(signal, () => this._queue()));
        this._cache = GLib.build_filenamev([GLib.get_user_cache_dir(), this.uuid]);
        // The accent apps get: the colour itself, not a scheme's shade (Skaera
        // apps find it among their accents and take their own shade).
        this._portal = new AccentPortal(() => ACCENTS.get(this._settings?.accentColor)?.[1] ?? null);
        this._accentChanged = this._settings.connect('notify::accent-color', () => this._portal.changed());
        this._apply();
    }

    disable() {
        for (const id of this._signals ?? [])
            this._settings.disconnect(id);
        this._signals = null;
        this._settings.disconnect(this._accentChanged);
        this._portal.destroy();
        this._portal = null;
        if (this._idle)
            GLib.source_remove(this._idle);
        this._idle = 0;
        // Back to the theme there was before.
        Main.setThemeStylesheet(this._previous?.get_path() ?? null);
        Main.loadTheme();
        this._settings = null;
    }

    // After the Shell has loaded its own stylesheet for the change.
    _queue() {
        if (this._idle)
            return;
        this._idle = GLib.idle_add(GLib.PRIORITY_LOW, () => {
            this._idle = 0;
            this._apply();
            return GLib.SOURCE_REMOVE;
        });
    }

    _apply() {
        const accent = ACCENTS.get(this._settings.accentColor);
        const [source, variant] = shellStylesheet();
        if (!accent || !source || this._settings.highContrast) {
            Main.setThemeStylesheet(this._previous?.get_path() ?? null);
            Main.loadTheme();
            return;
        }
        const [name, dark, darkLabel, light, lightLabel] = accent;
        const [colour, label] = variant === 'light' ? [light, lightLabel] : [dark, darkLabel];
        try {
            const [, bytes] = source.load_contents(null);
            const css = new TextDecoder().decode(bytes)
                .replaceAll('-st-accent-fg-color', label)
                .replaceAll('-st-accent-color', colour);
            GLib.mkdir_with_parents(this._cache, 0o700);
            const path = GLib.build_filenamev([this._cache, `gnome-shell-${name.toLowerCase()}-${variant || 'default'}.css`]);
            GLib.file_set_contents(path, css);
            Main.setThemeStylesheet(path);
            Main.loadTheme();
        } catch (e) {
            logError(e, 'Skaera Accents: could not recolour the Shell');
        }
    }
}
