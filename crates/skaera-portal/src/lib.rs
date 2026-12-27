//! The desktop portals Skaera and its apps use: how a sandboxed app asks the
//! desktop for a file, to open a link, for its settings, for the camera, or
//! to show a notification.
//!
//! Only what's used, straight over D-Bus with `zbus`, which accessibility
//! brings anyway. Each interface's page is at
//! <https://flatpak.github.io/xdg-desktop-portal/docs/api-reference.html>.

mod files;
pub mod settings;
mod transfer;
pub mod uri;

pub use files::{Filter, OpenFiles, SaveFile};
pub use transfer::Transfer;
pub use zbus::zvariant::{OwnedValue, Value};

use futures_lite::StreamExt;
use std::{
    collections::HashMap,
    fmt,
    os::fd::{AsFd, OwnedFd},
    sync::{
        OnceLock,
        atomic::{AtomicU32, Ordering},
    },
};
use zbus::{
    Connection, Message, Proxy,
    export::serde::Serialize,
    names::ErrorName,
    proxy::CacheProperties,
    zvariant::{self, DynamicType, Fd},
};

const DESKTOP: &str = "org.freedesktop.portal.Desktop";
const DESKTOP_PATH: &str = "/org/freedesktop/portal/desktop";

/// A portal's options or answers, by name.
pub(crate) type Options<'a> = HashMap<&'a str, Value<'a>>;
pub(crate) type Answers = HashMap<String, OwnedValue>;

pub type Result<T> = std::result::Result<T, Error>;

/// Why a portal didn't do it.
#[derive(Debug)]
pub enum Error {
    /// The desktop has no such portal.
    Missing,
    /// Whoever was asked closed the question or said no.
    Cancelled,
    /// Anything else.
    Bus(zbus::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Missing => f.write_str("the desktop has no such portal"),
            Error::Cancelled => f.write_str("cancelled"),
            Error::Bus(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Bus(error) => Some(error),
            _ => None,
        }
    }
}

impl From<zbus::Error> for Error {
    fn from(error: zbus::Error) -> Self {
        match &error {
            zbus::Error::MethodError(name, ..) if is_missing(name) => Error::Missing,
            _ => Error::Bus(error),
        }
    }
}

impl From<zvariant::Error> for Error {
    fn from(error: zvariant::Error) -> Self {
        Error::Bus(error.into())
    }
}

/// Whether a call failed with `name` because nothing's there to answer it.
fn is_missing(name: &ErrorName<'_>) -> bool {
    let name = name.as_str().strip_prefix("org.freedesktop.DBus.Error.");
    matches!(
        name,
        Some(
            "ServiceUnknown"
                | "NameHasNoOwner"
                | "UnknownInterface"
                | "UnknownMethod"
                | "UnknownObject"
        )
    )
}

/// The app's one connection to the session's bus.
async fn connection() -> Result<Connection> {
    static CONNECTION: OnceLock<Connection> = OnceLock::new();
    if let Some(connection) = CONNECTION.get() {
        return Ok(connection.clone());
    }
    let connection = Connection::session().await?;
    // Another task may have been quicker meanwhile.
    Ok(CONNECTION.get_or_init(|| connection).clone())
}

/// Something at `path` on the bus. Its signals are only taken from whoever
/// owns `name`, not from any program that sends one like it.
async fn proxy(
    name: &'static str,
    path: String,
    interface: &'static str,
) -> Result<Proxy<'static>> {
    Ok(zbus::proxy::Builder::new(&connection().await?)
        .destination(name)?
        .path(path)?
        .interface(interface)?
        .cache_properties(CacheProperties::No)
        .build()
        .await?)
}

/// Calls the desktop portal's `method`, and what it returned.
pub(crate) async fn call(
    interface: &str,
    method: &str,
    body: &(impl Serialize + DynamicType),
) -> Result<Message> {
    let connection = connection().await?;
    let to = (Some(DESKTOP), DESKTOP_PATH, Some(interface));
    Ok(connection.call_method(to.0, to.1, to.2, method, body).await?)
}

/// A name for the next question, that no other has had.
fn token() -> String {
    static ASKED: AtomicU32 = AtomicU32::new(0);
    let number = ASKED.fetch_add(1, Ordering::Relaxed);
    format!("skaera_{}_{number}", std::process::id())
}

/// Calls a `method` that asks something and answers later, when whoever was
/// asked has. `body` is what to call it with, given its options with the
/// question's name in them.
pub(crate) async fn ask<'a, Body: Serialize + DynamicType>(
    interface: &str,
    method: &str,
    mut options: Options<'a>,
    body: impl FnOnce(Options<'a>) -> Body,
) -> Result<Answers> {
    let connection = connection().await?;
    let token = token();
    let me = connection.unique_name().map_or("", |name| name.as_str());
    let me = me.trim_start_matches(':').replace('.', "_");
    let path = format!("{DESKTOP_PATH}/request/{me}/{token}");
    options.insert("handle_token", token.into());
    // Listening before asking, so that no answer is too quick for it.
    let request = proxy(DESKTOP, path, "org.freedesktop.portal.Request").await?;
    let mut answers = request.receive_signal("Response").await?;
    call(interface, method, &body(options)).await?;
    let answer = answers.next().await.ok_or(Error::Cancelled)?;
    match answer.body().deserialize::<(u32, Answers)>()? {
        (0, answers) => Ok(answers),
        _ => Err(Error::Cancelled),
    }
}

const OPEN_URI: &str = "org.freedesktop.portal.OpenURI";

fn activation(token: Option<&str>) -> Options<'_> {
    let token = token.map(|token| ("activation_token", token.into()));
    token.into_iter().collect()
}

/// Has the desktop open a link in the app for it. `token` lets that app come
/// to the front.
pub async fn open_uri(uri: &str, token: Option<&str>) -> Result<()> {
    let body = |options| ("", uri, options);
    ask(OPEN_URI, "OpenURI", activation(token), body).await?;
    Ok(())
}

/// Has the desktop open a file in the app for it.
pub async fn open_file(file: impl AsFd, token: Option<&str>) -> Result<()> {
    let body = |options| ("", Fd::from(file.as_fd()), options);
    ask(OPEN_URI, "OpenFile", activation(token), body).await?;
    Ok(())
}

/// Has the desktop show a file in the folder it's in.
pub async fn show_file(file: impl AsFd, token: Option<&str>) -> Result<()> {
    let body = |options| ("", Fd::from(file.as_fd()), options);
    ask(OPEN_URI, "OpenDirectory", activation(token), body).await?;
    Ok(())
}

/// A way to the camera, over PipeWire. The desktop asks whoever's there the
/// first time an app wants one.
pub async fn camera() -> Result<OwnedFd> {
    const CAMERA: &str = "org.freedesktop.portal.Camera";
    ask(CAMERA, "AccessCamera", Options::new(), |options| (options,)).await?;
    let way = call(CAMERA, "OpenPipeWireRemote", &(Options::new(),)).await?;
    let way: zvariant::OwnedFd = way.body().deserialize()?;
    Ok(way.into())
}

/// Shows a notification, with `body` under its title unless that's empty.
/// Another with the same `id` takes its place.
pub async fn notify(id: &str, title: &str, body: &str) -> Result<()> {
    let mut said = Options::from([("title", title.into())]);
    if !body.is_empty() {
        said.insert("body", body.into());
    }
    let to = "org.freedesktop.portal.Notification";
    call(to, "AddNotification", &(id, said)).await?;
    Ok(())
}

/// Waits for one of these on the thread it's called from.
pub fn wait<T>(asked: impl Future<Output = T>) -> T {
    futures_lite::future::block_on(asked)
}
