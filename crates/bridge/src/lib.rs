//! Swift/Kotlin entry point. Each call runs on a host worker with its own SQLite handle.
//! Page payloads point to local files, so decoded image buffers stay on the host.
use rime_core::{Layout, Library, Location, SyncConfig};
use std::path::PathBuf;

uniffi::setup_scaffolding!();

// Only direct Android and PICO builds export the GitHub update API.
// Host-generated Swift bindings and the iOS library must agree.
#[cfg(all(feature = "android-updates", not(target_os = "ios")))]
mod updates;

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum ReaderError {
    #[error("{detail}")]
    Failed { detail: String },
}
fn error(e: impl std::fmt::Display) -> ReaderError {
    ReaderError::Failed {
        detail: format!("{e:#}"),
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
    pub fn list_shelf(&self) -> Result<String> {
        serde_json::to_string(&self.open()?.inventory().map_err(error)?).map_err(error)
    }
    pub fn rename_book(&self, id: String, title: String) -> Result<()> {
        self.open()?.rename_book(&id, &title).map_err(error)
    }
    pub fn set_trashed(&self, id: String, trashed: bool) -> Result<()> {
        self.open()?.set_trashed(&id, trashed).map_err(error)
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
        let (at, moved) = match part {
            Some(part) => (Location { part, offset }, true),
            None => {
                let book = db.book(&id).map_err(error)?;
                if book.format == "epub" && !book.dirty && book.revision == 0 {
                    let anchor = db.outline(&book).map_err(error)?.open_at(&book, None);
                    (anchor, anchor != book.position)
                } else {
                    (book.position, false)
                }
            }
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
        db.displayed(&id, at, &page, moved).map_err(error)?;
        serde_json::to_string(&page).map_err(error)
    }
    pub fn contents(&self, id: String) -> Result<String> {
        let db = self.open()?;
        let book = db.book(&id).map_err(error)?;
        let outline = db.outline(&book).map_err(error)?;
        let entries = outline
            .items
            .iter()
            .enumerate()
            .map(|(index, (part, _))| (*part, outline.name(index), index < outline.front))
            .collect::<Vec<_>>();
        serde_json::to_string(&entries).map_err(error)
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
