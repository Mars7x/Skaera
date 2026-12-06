//! Provides a [calloop] event source from [XDG Desktop Portal] events
//!
//! This module uses the [ashpd] crate

use ashpd::desktop::settings::{ColorScheme, Settings};
use calloop::channel::Channel;
use calloop::{EventSource, Poll, PostAction, Readiness, Token, TokenFactory};
use smol::stream::StreamExt;

use crate::{BackgroundExecutor, CursorBlink, WindowAppearance};

pub enum Event {
    WindowAppearance(WindowAppearance),
    #[cfg_attr(feature = "x11", allow(dead_code))]
    CursorTheme(String),
    #[cfg_attr(feature = "x11", allow(dead_code))]
    CursorSize(u32),
    /// Skiff: how a caret blinks changed.
    CursorBlink(CursorBlink),
}

pub struct XDPEventSource {
    channel: Channel<Event>,
}

impl XDPEventSource {
    pub fn new(executor: &BackgroundExecutor) -> Self {
        let (sender, channel) = calloop::channel::channel();

        let background = executor.clone();

        executor
            .spawn(async move {
                let settings = Settings::new().await?;

                if let Ok(initial_appearance) = settings.color_scheme().await {
                    sender.send(Event::WindowAppearance(WindowAppearance::from_native(
                        initial_appearance,
                    )))?;
                }
                if let Ok(initial_theme) = settings
                    .read::<String>("org.gnome.desktop.interface", "cursor-theme")
                    .await
                {
                    sender.send(Event::CursorTheme(initial_theme))?;
                }

                // If u32 is used here, it throws invalid type error
                if let Ok(initial_size) = settings
                    .read::<i32>("org.gnome.desktop.interface", "cursor-size")
                    .await
                {
                    sender.send(Event::CursorSize(initial_size as u32))?;
                }

                if let Ok(mut cursor_theme_changed) = settings
                    .receive_setting_changed_with_args(
                        "org.gnome.desktop.interface",
                        "cursor-theme",
                    )
                    .await
                {
                    let sender = sender.clone();
                    background
                        .spawn(async move {
                            while let Some(theme) = cursor_theme_changed.next().await {
                                let theme = theme?;
                                sender.send(Event::CursorTheme(theme))?;
                            }
                            anyhow::Ok(())
                        })
                        .detach();
                }

                if let Ok(mut cursor_size_changed) = settings
                    .receive_setting_changed_with_args::<i32>(
                        "org.gnome.desktop.interface",
                        "cursor-size",
                    )
                    .await
                {
                    let sender = sender.clone();
                    background
                        .spawn(async move {
                            while let Some(size) = cursor_size_changed.next().await {
                                let size = size?;
                                sender.send(Event::CursorSize(size as u32))?;
                            }
                            anyhow::Ok(())
                        })
                        .detach();
                }

                // Skiff: any of the caret's blink settings changing, each
                // read as the type the desktop keeps it in.
                macro_rules! watch_blink {
                    ($key:literal, $type:ty) => {
                        if let Ok(mut changed) = settings
                            .receive_setting_changed_with_args::<$type>(
                                "org.gnome.desktop.interface",
                                $key,
                            )
                            .await
                        {
                            let sender = sender.clone();
                            background
                                .spawn(async move {
                                    let settings = Settings::new().await?;
                                    while changed.next().await.is_some() {
                                        if let Some(blink) = read_cursor_blink(&settings).await {
                                            sender.send(Event::CursorBlink(blink))?;
                                        }
                                    }
                                    anyhow::Ok(())
                                })
                                .detach();
                        }
                    };
                }
                watch_blink!("cursor-blink", bool);
                watch_blink!("cursor-blink-time", i32);
                watch_blink!("cursor-blink-timeout", i32);

                let mut appearance_changed = settings.receive_color_scheme_changed().await?;
                while let Some(scheme) = appearance_changed.next().await {
                    sender.send(Event::WindowAppearance(WindowAppearance::from_native(
                        scheme,
                    )))?;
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
/// answer arrives. Waits at most 250 ms; what the portal hasn't answered by
/// then the event source sends when it does.
pub fn initial_settings() -> InitialSettings {
    let ask = async {
        let Ok(settings) = Settings::new().await else {
            return None;
        };
        let appearance = settings
            .color_scheme()
            .await
            .ok()
            .map(WindowAppearance::from_native);
        let cursor_blink = read_cursor_blink(&settings).await;
        Some(InitialSettings {
            appearance,
            cursor_blink,
        })
    };
    let give_up = async {
        smol::Timer::after(std::time::Duration::from_millis(250)).await;
        None
    };
    smol::block_on(smol::future::or(ask, give_up)).unwrap_or(InitialSettings {
        appearance: None,
        cursor_blink: None,
    })
}

/// How GNOME blinks a caret (`org.gnome.desktop.interface`), `None` where
/// the desktop doesn't say.
async fn read_cursor_blink(settings: &Settings<'_>) -> Option<CursorBlink> {
    const INTERFACE: &str = "org.gnome.desktop.interface";
    let enabled = settings.read::<bool>(INTERFACE, "cursor-blink").await.ok()?;
    let mut blink = CursorBlink {
        enabled,
        ..CursorBlink::default()
    };
    if let Ok(time) = settings.read::<i32>(INTERFACE, "cursor-blink-time").await
        && time > 0
    {
        blink.period = std::time::Duration::from_millis(time as u64);
    }
    if let Ok(timeout) = settings
        .read::<i32>(INTERFACE, "cursor-blink-timeout")
        .await
    {
        // GTK blinks for good at its largest value.
        blink.timeout = (timeout > 0 && timeout < i32::MAX)
            .then(|| std::time::Duration::from_secs(timeout as u64));
    }
    Some(blink)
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

impl WindowAppearance {
    fn from_native(cs: ColorScheme) -> WindowAppearance {
        match cs {
            ColorScheme::PreferDark => WindowAppearance::Dark,
            ColorScheme::PreferLight => WindowAppearance::Light,
            ColorScheme::NoPreference => WindowAppearance::Light,
        }
    }

    #[cfg_attr(any(target_os = "linux", target_os = "freebsd"), allow(dead_code))]
    fn set_native(&mut self, cs: ColorScheme) {
        *self = Self::from_native(cs);
    }
}
