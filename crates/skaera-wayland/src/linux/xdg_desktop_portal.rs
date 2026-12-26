//! Provides a [calloop] event source from [XDG Desktop Portal] events
//!
//! Read through `skaera-portal`.

use calloop::channel::Channel;
use calloop::{EventSource, Poll, PostAction, Readiness, Token, TokenFactory};
use futures_lite::StreamExt;
use skaera_portal::settings::{self, Changed, Namespace, plain};
use std::{collections::HashMap, time::Duration};

use skaera_core::{BackgroundExecutor, CursorBlink, WindowAppearance};

pub enum Event {
    WindowAppearance(WindowAppearance),
    CursorTheme(String),
    CursorSize(u32),
    /// How a caret blinks changed.
    CursorBlink(CursorBlink),
}

/// Where the portal keeps the colour scheme.
const APPEARANCE: &str = "org.freedesktop.appearance";
const COLOUR_SCHEME: &str = "color-scheme";
/// Where GNOME keeps the pointer's look and how a caret blinks.
const INTERFACE: &str = "org.gnome.desktop.interface";
const CURSOR_THEME: &str = "cursor-theme";
const CURSOR_SIZE: &str = "cursor-size";

type Settings = HashMap<String, Namespace>;

/// One setting, if it's there and of the kind it should be.
fn setting<'a, T: TryFrom<&'a skaera_portal::Value<'a>>>(
    settings: &'a Settings,
    namespace: &str,
    key: &str,
) -> Option<T> {
    T::try_from(plain(settings.get(namespace)?.get(key)?)).ok()
}

/// What the desktop prefers: light where it doesn't say.
fn appearance(settings: &Settings) -> Option<WindowAppearance> {
    let scheme = settings.get(APPEARANCE)?.get(COLOUR_SCHEME)?;
    Some(if settings::is_dark(scheme)? {
        WindowAppearance::Dark
    } else {
        WindowAppearance::Light
    })
}

/// How GNOME blinks a caret, `None` where the desktop doesn't say.
fn cursor_blink(settings: &Settings) -> Option<CursorBlink> {
    let mut blink = CursorBlink {
        enabled: setting(settings, INTERFACE, "cursor-blink")?,
        ..CursorBlink::default()
    };
    if let Some(time) = setting::<i32>(settings, INTERFACE, "cursor-blink-time")
        && time > 0
    {
        blink.period = Duration::from_millis(time as u64);
    }
    if let Some(timeout) = setting::<i32>(settings, INTERFACE, "cursor-blink-timeout") {
        // GTK blinks for good at its largest value.
        blink.timeout = (timeout > 0 && timeout < i32::MAX)
            .then(|| Duration::from_secs(timeout as u64));
    }
    Some(blink)
}

/// What `key` in `namespace` having changed means, with every setting as it
/// is now.
fn event(settings: &Settings, namespace: &str, key: &str) -> Option<Event> {
    match (namespace, key) {
        (APPEARANCE, COLOUR_SCHEME) => appearance(settings).map(Event::WindowAppearance),
        (INTERFACE, CURSOR_THEME) => {
            let theme: &str = setting(settings, INTERFACE, CURSOR_THEME)?;
            Some(Event::CursorTheme(theme.to_owned()))
        }
        (INTERFACE, CURSOR_SIZE) => {
            let size: i32 = setting(settings, INTERFACE, CURSOR_SIZE)?;
            Some(Event::CursorSize(size as u32))
        }
        // Any of the caret's three.
        (INTERFACE, key) if key.starts_with("cursor-blink") => {
            cursor_blink(settings).map(Event::CursorBlink)
        }
        _ => None,
    }
}

pub struct XDPEventSource {
    channel: Channel<Event>,
}

impl XDPEventSource {
    pub fn new(executor: &BackgroundExecutor) -> Self {
        let (sender, channel) = calloop::channel::channel();
        executor
            .spawn(async move {
                // Listening before reading, so a change between the two
                // isn't lost.
                let mut changes = settings::changes().await?;
                let mut now = settings::read(&[APPEARANCE, INTERFACE]).await?;
                for (namespace, key) in [
                    (APPEARANCE, COLOUR_SCHEME),
                    (INTERFACE, CURSOR_THEME),
                    (INTERFACE, CURSOR_SIZE),
                ] {
                    if let Some(event) = event(&now, namespace, key) {
                        sender.send(event)?;
                    }
                }
                while let Some(Changed {
                    namespace,
                    key,
                    value,
                }) = changes.next().await
                {
                    // Only what's asked for is kept, however much changes.
                    if namespace != APPEARANCE && namespace != INTERFACE {
                        continue;
                    }
                    let keys = now.entry(namespace.clone()).or_default();
                    keys.insert(key.clone(), value);
                    if let Some(event) = event(&now, &namespace, &key) {
                        sender.send(event)?;
                    }
                }
                anyhow::Ok(())
            })
            .detach();
        Self { channel }
    }
}

/// The desktop's settings a window needs from its first frame: its colour
/// scheme and how a caret blinks.
pub struct InitialSettings {
    pub appearance: Option<WindowAppearance>,
    pub cursor_blink: Option<CursorBlink>,
}

/// The desktop's settings, asked for before any window opens, so the first
/// frame is drawn with them rather than with defaults until the portal's
/// answer arrives: all in one call. Waits at most 250 ms; what the portal
/// hasn't answered by then the event source sends when it does.
pub fn initial_settings() -> InitialSettings {
    let ask = async { settings::read(&[APPEARANCE, INTERFACE]).await.ok() };
    let give_up = async {
        async_io::Timer::after(Duration::from_millis(250)).await;
        None
    };
    let settings = skaera_portal::wait(futures_lite::future::or(ask, give_up)).unwrap_or_default();
    InitialSettings {
        appearance: appearance(&settings),
        cursor_blink: cursor_blink(&settings),
    }
}

impl EventSource for XDPEventSource {
    type Event = Event;
    type Metadata = ();
    type Ret = ();
    type Error = anyhow::Error;

    fn process_events<F>(
        &mut self,
        readiness: Readiness,
        token: Token,
        mut callback: F,
    ) -> Result<PostAction, Self::Error>
    where
        F: FnMut(Self::Event, &mut Self::Metadata) -> Self::Ret,
    {
        self.channel.process_events(readiness, token, |evt, _| {
            if let calloop::channel::Event::Msg(msg) = evt {
                (callback)(msg, &mut ())
            }
        })?;

        Ok(PostAction::Continue)
    }

    fn register(
        &mut self,
        poll: &mut Poll,
        token_factory: &mut TokenFactory,
    ) -> calloop::Result<()> {
        self.channel.register(poll, token_factory)?;

        Ok(())
    }

    fn reregister(
        &mut self,
        poll: &mut Poll,
        token_factory: &mut TokenFactory,
    ) -> calloop::Result<()> {
        self.channel.reregister(poll, token_factory)?;

        Ok(())
    }

    fn unregister(&mut self, poll: &mut Poll) -> calloop::Result<()> {
        self.channel.unregister(poll)?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use skaera_portal::{OwnedValue, Value};

    fn owned<'a>(value: impl Into<Value<'a>>) -> OwnedValue {
        OwnedValue::try_from(value.into()).unwrap()
    }

    #[test]
    fn a_change_says_what_it_means() {
        let interface = Namespace::from([
            ("cursor-blink".to_owned(), owned(true)),
            ("cursor-blink-time".to_owned(), owned(1000i32)),
            ("cursor-blink-timeout".to_owned(), owned(i32::MAX)),
            (CURSOR_THEME.to_owned(), owned("Adwaita")),
            // Not the kind it should be.
            (CURSOR_SIZE.to_owned(), owned("large")),
        ]);
        let look = Namespace::from([(COLOUR_SCHEME.to_owned(), owned(1u32))]);
        let settings = Settings::from([
            (INTERFACE.to_owned(), interface),
            (APPEARANCE.to_owned(), look),
        ]);
        let event = |namespace, key| event(&settings, namespace, key);
        assert!(matches!(
            event(APPEARANCE, COLOUR_SCHEME),
            Some(Event::WindowAppearance(WindowAppearance::Dark))
        ));
        assert!(matches!(
            event(INTERFACE, CURSOR_THEME),
            Some(Event::CursorTheme(theme)) if theme == "Adwaita"
        ));
        assert!(event(INTERFACE, CURSOR_SIZE).is_none());
        assert!(event(INTERFACE, "clock-format").is_none());
        let Some(Event::CursorBlink(blink)) = event(INTERFACE, "cursor-blink-time") else {
            panic!("the caret's blink changed");
        };
        assert_eq!(blink.period, Duration::from_secs(1));
        assert_eq!(blink.timeout, None);
        // A desktop that says nothing leaves the defaults.
        assert!(appearance(&Settings::new()).is_none());
        assert!(cursor_blink(&Settings::new()).is_none());
    }
}
