// The accent, for the XDG desktop portal: a Settings backend
// (org.freedesktop.impl.portal.Settings) that has one setting,
// `org.freedesktop.appearance accent-color`, the Skaera colour paired with
// the chosen swatch. The portal asks it before GNOME's backend
// (skaera-portals.conf), so apps that read the accent from the portal get
// this colour; every other setting, and the accent with the extension off,
// comes from GNOME's.
//
// libadwaita apps take only their own accents, and snap this colour to the
// nearest of them.

import Gio from 'gi://Gio';
import GLib from 'gi://GLib';

export const BUS_NAME = 'org.freedesktop.impl.portal.desktop.skaera';
const OBJECT_PATH = '/org/freedesktop/portal/desktop';
const NAMESPACE = 'org.freedesktop.appearance';
const KEY = 'accent-color';
const NOT_FOUND = 'org.freedesktop.portal.Error.NotFound';

const XML = `<node>
  <interface name="org.freedesktop.impl.portal.Settings">
    <method name="ReadAll">
      <arg type="as" name="namespaces" direction="in"/>
      <arg type="a{sa{sv}}" name="value" direction="out"/>
    </method>
    <method name="Read">
      <arg type="s" name="namespace" direction="in"/>
      <arg type="s" name="key" direction="in"/>
      <arg type="v" name="value" direction="out"/>
    </method>
    <signal name="SettingChanged">
      <arg type="s" name="namespace"/>
      <arg type="s" name="key"/>
      <arg type="v" name="value"/>
    </signal>
    <property name="version" type="u" access="read"/>
  </interface>
</node>`;

// Whether `namespace` is asked for by `patterns`: none asks for all; a
// pattern may end in `*`.
function asked(patterns, namespace) {
    return patterns.length === 0 || patterns.some(p =>
        p.endsWith('*') ? namespace.startsWith(p.slice(0, -1)) : p === namespace);
}

// '#rrggbb' as the portal's (ddd), sRGB from 0 to 1.
function rgb(hex) {
    const n = parseInt(hex.slice(1), 16);
    return new GLib.Variant('(ddd)', [16, 8, 0].map(shift => ((n >> shift) & 255) / 255));
}

export class AccentPortal {
    // `accent()` is the colour to report, '#rrggbb', or null for none.
    constructor(accent) {
        this._accent = accent;
        this._object = Gio.DBusExportedObject.wrapJSObject(XML, this);
        this._object.export(Gio.DBus.session, OBJECT_PATH);
        this._name = Gio.bus_own_name_on_connection(Gio.DBus.session, BUS_NAME,
            Gio.BusNameOwnerFlags.NONE, null, null);
    }

    get version() {
        return 1;
    }

    ReadAll(namespaces) {
        const accent = this._accent();
        if (!accent || !asked(namespaces, NAMESPACE))
            return new GLib.Variant('(a{sa{sv}})', [{}]);
        return new GLib.Variant('(a{sa{sv}})', [{[NAMESPACE]: {[KEY]: rgb(accent)}}]);
    }

    ReadAsync([namespace, key], invocation) {
        const accent = this._accent();
        if (!accent || namespace !== NAMESPACE || key !== KEY) {
            invocation.return_dbus_error(NOT_FOUND, 'Requested setting not found');
            return;
        }
        invocation.return_value(new GLib.Variant('(v)', [rgb(accent)]));
    }

    // Tells the portal the accent changed. GNOME's backend tells it of the
    // change too, with GNOME's colour, and the portal passes both on, so
    // this waits for GNOME's to have gone first, and the apps keep this one.
    changed() {
        if (this._later)
            GLib.source_remove(this._later);
        this._later = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 400, () => {
            this._later = 0;
            const accent = this._accent();
            if (accent)
                this._object.emit_signal('SettingChanged',
                    new GLib.Variant('(ssv)', [NAMESPACE, KEY, rgb(accent)]));
            return GLib.SOURCE_REMOVE;
        });
    }

    destroy() {
        if (this._later)
            GLib.source_remove(this._later);
        this._later = 0;
        Gio.bus_unown_name(this._name);
        this._object.unexport();
    }
}
