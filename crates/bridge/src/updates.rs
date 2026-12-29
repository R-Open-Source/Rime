use super::{ReaderError, Result};
use rime_core::updates::{self, CURRENT, Target};
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

fn failure(e: impl std::fmt::Display) -> ReaderError {
    ReaderError::Failed {
        detail: e.to_string(),
    }
}

#[derive(uniffi::Object)]
pub struct ReleaseUpdate {
    update: updates::Update,
    received: AtomicU64,
    cancel: AtomicBool,
}

#[uniffi::export]
pub fn software_version() -> String {
    CURRENT.into()
}

#[uniffi::export]
pub fn check_software_update(previews: bool, spatial: bool) -> Result<Option<Arc<ReleaseUpdate>>> {
    let target = if spatial {
        Target::Pico
    } else {
        Target::Android
    };
    Ok(updates::check(CURRENT, previews, target)
        .map_err(failure)?
        .map(|update| {
            Arc::new(ReleaseUpdate {
                update,
                received: AtomicU64::new(0),
                cancel: AtomicBool::new(false),
            })
        }))
}

#[uniffi::export]
impl ReleaseUpdate {
    pub fn tag(&self) -> String {
        self.update.tag().into()
    }
    pub fn page(&self) -> String {
        self.update.page()
    }
    pub fn size_bytes(&self) -> i64 {
        self.update.size() as i64
    }
    pub fn received_bytes(&self) -> i64 {
        self.received.load(Ordering::Relaxed) as i64
    }
    pub fn prepare_download(&self) {
        self.cancel.store(false, Ordering::Relaxed);
        self.received.store(0, Ordering::Relaxed);
    }
    pub fn cancel_update(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
    pub fn download_update(&self, cache: String) -> Result<()> {
        self.update
            .download(Path::new(&cache), |bytes| {
                self.received.store(bytes, Ordering::Relaxed);
                !self.cancel.load(Ordering::Relaxed)
            })
            .map(|_| ())
            .map_err(failure)
    }
    pub fn verify_update(&self, cache: String) -> Result<String> {
        let cache = Path::new(&cache);
        self.update.verified_file(cache).map_err(failure)?;
        Ok(self.update.path(cache).to_string_lossy().into_owned())
    }
}
