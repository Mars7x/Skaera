//! Files dragged or copied from one sandboxed app to another.

use crate::{Options, Result, connection};
use std::os::fd::AsFd;
use zbus::{
    Message,
    export::serde::Serialize,
    zvariant::{DynamicType, Fd},
};

async fn call(method: &str, body: &(impl Serialize + DynamicType)) -> Result<Message> {
    let connection = connection().await?;
    let name = Some("org.freedesktop.portal.Documents");
    let path = "/org/freedesktop/portal/documents";
    let interface = Some("org.freedesktop.portal.FileTransfer");
    Ok(connection.call_method(name, path, interface, method, body).await?)
}

/// Files on offer to whoever is given its key.
#[derive(Debug)]
pub struct Transfer {
    key: String,
}

impl Transfer {
    /// Starts one, to only read, that ends once its files are taken.
    pub async fn start() -> Result<Transfer> {
        let options = Options::from([("writable", false.into()), ("autostop", true.into())]);
        let key = call("StartTransfer", &(options,)).await?;
        let key = key.body().deserialize()?;
        Ok(Transfer { key })
    }

    /// Resolve a key offered by another app into local paths granted by
    /// the document portal. A one-shot key is consumed on retrieval.
    pub async fn retrieve(key: &str) -> Result<Vec<String>> {
        let reply = call("RetrieveFiles", &(key, Options::new())).await?;
        Ok(reply.body().deserialize()?)
    }

    /// What another app takes the files with.
    pub fn key(&self) -> &str {
        &self.key
    }

    pub async fn add(&self, files: &[impl AsFd]) -> Result<()> {
        let files: Vec<Fd<'_>> = files.iter().map(|file| file.as_fd().into()).collect();
        call("AddFiles", &(&self.key, files, Options::new())).await?;
        Ok(())
    }

    pub async fn stop(&self) -> Result<()> {
        call("StopTransfer", &(&self.key,)).await?;
        Ok(())
    }
}
