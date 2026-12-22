//! Swift/Kotlin entry point. Each call runs on a host worker with its own SQLite handle.
//! Page payloads point to local files, so decoded image buffers stay on the host.
use rread_core::{Layout, Library, Location, SyncConfig};
use std::path::PathBuf;

uniffi::setup_scaffolding!();

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum ReaderError {
    #[error("{message}")]
    Failed { message: String },
}
fn error(e: impl std::fmt::Display) -> ReaderError {
    ReaderError::Failed {
        message: format!("{e:#}"),
    }
}
type Result<T> = std::result::Result<T, ReaderError>;

#[derive(uniffi::Object)]
pub struct MobileLibrary {
    root: PathBuf,
}
impl MobileLibrary {
    fn open(&self) -> Result<Library> {
        Library::open(&self.root).map_err(error)
    }
}
#[uniffi::export]
impl MobileLibrary {
    #[uniffi::constructor]
    pub fn new(root: String) -> Self {
        Self { root: root.into() }
    }
    pub fn list_books(&self) -> Result<String> {
        serde_json::to_string(&self.open()?.books().map_err(error)?).map_err(error)
    }
    pub fn import_book(&self, path: String) -> Result<String> {
        Ok(self.open()?.import(path).map_err(error)?.id)
    }
    pub fn page(
        &self,
        id: String,
        part: Option<u32>,
        offset: u32,
        columns: u32,
        rows: u32,
    ) -> Result<String> {
        let db = self.open()?;
        let at = match part {
            Some(part) => Location { part, offset },
            None => db.book(&id).map_err(error)?.position,
        };
        let page = db
            .page(
                &id,
                at,
                Layout {
                    columns: columns as usize,
                    rows: rows as usize,
                },
            )
            .map_err(error)?;
        db.displayed(&id, at, &page, part.is_some())
            .map_err(error)?;
        serde_json::to_string(&page).map_err(error)
    }
    pub fn contents(&self, id: String) -> Result<String> {
        serde_json::to_string(&self.open()?.contents(&id).map_err(error)?).map_err(error)
    }
    pub fn bookmarks(&self, id: String) -> Result<String> {
        serde_json::to_string(&self.open()?.marks(&id).map_err(error)?).map_err(error)
    }
    pub fn toggle_bookmark(&self, id: String, part: u32, offset: u32, label: String) -> Result<()> {
        self.open()?
            .toggle_mark(&id, Location { part, offset }, &label)
            .map_err(error)
    }
    pub fn sync_library(&self, server: String, token: String) -> Result<String> {
        serde_json::to_string(
            &self
                .open()?
                .sync(&SyncConfig { server, token })
                .map_err(error)?,
        )
        .map_err(error)
    }
    pub fn send_reading(&self, server: String, token: String, id: String) -> Result<()> {
        self.open()?
            .send_reading(&SyncConfig { server, token }, &id)
            .map_err(error)
    }
    pub fn cover(&self, id: String) -> Result<Option<Vec<u8>>> {
        let db = self.open()?;
        db.cover(&db.book(&id).map_err(error)?).map_err(error)
    }
    pub fn resolve(&self, id: String, use_local: bool) -> Result<()> {
        self.open()?.resolve(&id, use_local).map_err(error)
    }
}
