//! Updates are independent from the library and its sync queue.
use super::*;
use rime_core::updates::{self as feed, CURRENT, Target, Update};
use serde::{Deserialize, Serialize};
use std::{
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
mod install;

const HOUR: u64 = 3600;
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Command {
    Open,
    Check,
    Close,
    Later,
    Automatic,
    Background,
    Previews,
    Download,
    Cancel,
    Install,
    Details,
    Reveal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(super) enum Phase {
    #[default]
    Idle,
    Checking,
    Current,
    Available,
    Downloading,
    Ready,
    Installing,
    Failed,
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Preferences {
    pub automatic: bool,
    pub background: bool,
    pub previews: bool,
    checked: u64,
    failed: bool,
    // A hint for the next launch, never a trusted update URL or digest.
    pending: Option<String>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            automatic: true,
            background: false,
            previews: feed::preview_build(),
            checked: 0,
            failed: false,
            pending: None,
        }
    }
}
impl Preferences {
    fn load(root: &Path) -> Self {
        let file = root.join("updates.json");
        std::fs::symlink_metadata(&file)
            .ok()
            .filter(|m| m.is_file() && m.len() <= 2048)
            .and_then(|_| std::fs::read(file).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }
    fn save(&self, root: &Path) -> Result<()> {
        let mut out = tempfile::NamedTempFile::new_in(root)?;
        serde_json::to_writer(&mut out, self)?;
        out.persist(root.join("updates.json"))?;
        Ok(())
    }
    fn due(&self, at: u64) -> bool {
        self.automatic
            && (self.checked == 0
                || at < self.checked
                || at - self.checked >= if self.failed { HOUR } else { 24 * HOUR })
    }
}

#[derive(Default)]
pub(super) struct Updater {
    pub prefs: Preferences,
    pub shown: bool,
    pub banner: bool,
    startup_window: Option<WindowHandle<Reader>>,
    pub phase: Phase,
    pub candidate: Option<Update>,
    pub error: String,
    bytes: Arc<AtomicU64>,
    cancel: Arc<AtomicBool>,
}
impl Updater {
    pub fn load(root: &Path) -> Self {
        let prefs = Preferences::load(root);
        Self {
            prefs,
            ..Default::default()
        }
    }

    pub fn has_update(&self) -> bool {
        self.candidate.is_some()
            || (self.prefs.automatic
                && self
                    .prefs
                    .pending
                    .as_deref()
                    .is_some_and(|tag| feed::valid_tag(tag) && tag != CURRENT))
    }

    pub fn received(&self) -> u64 {
        self.bytes.load(Ordering::Relaxed)
    }
    pub fn working(&self) -> bool {
        matches!(
            self.phase,
            Phase::Downloading | Phase::Checking | Phase::Installing
        )
    }
    pub fn installing(&self) -> bool {
        self.phase == Phase::Installing
    }
    pub fn save(&mut self, root: &Path) {
        if self.prefs.save(root).is_err() {
            self.error = "无法保存更新偏好".into();
        }
    }
}

fn cache(root: &Path) -> PathBuf {
    root.join("updates")
}

/// Only remove files matching this platform's own update naming convention.
fn tidy(root: &Path, keep: Option<&Path>) {
    let Some(t) = Target::desktop() else { return };
    let dir = cache(root);
    if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return;
    }
    let Ok(entries) = dir.read_dir() else { return };
    for f in entries.flatten() {
        let p = f.path();
        if Some(p.as_path()) == keep || !f.file_type().is_ok_and(|m| m.is_file()) {
            continue;
        }
        let n = f.file_name();
        let n = n.to_string_lossy();
        let ours = n
            .strip_suffix(&format!("-{}", t.asset()))
            .is_some_and(feed::valid_tag);
        let expired = n.starts_with(".rime-fetch-")
            && f.metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|ts| ts.elapsed().ok())
                .is_some_and(|age| age.as_secs() > 86400);
        if ours || expired {
            let _ = std::fs::remove_file(p);
        }
    }
}

impl Reader {
    pub(super) fn start_updater(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if cx.is_test() {
            return;
        }
        let this = cx.weak_entity();
        w.on_window_should_close(cx, move |_, app| {
            !this
                .upgrade()
                .is_some_and(|r| r.read(app).updates.installing())
        });
        if install::restarting() {
            self.updates.startup_window = w.window_handle().downcast();
        }
        if cfg!(rime_sparkle) || cfg!(debug_assertions) {
            return;
        }
        if self.updates.startup_window.is_none() {
            self.clear_installed_package(cx);
        }
        // One low-frequency timer while the reader is open. No background service.
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(4)).await;
            loop {
                if this
                    .update(cx, |s, cx| {
                        if s.updates.startup_window.is_none()
                            && s.updates.prefs.due(now())
                            && !s.updates.working()
                        {
                            s.check_update(false, cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_secs(HOUR))
                    .await;
            }
        })
        .detach();
    }

    fn clear_installed_package(&mut self, cx: &mut Context<Self>) {
        if self.updates.prefs.pending.as_deref() == Some(CURRENT) {
            self.updates.prefs.pending = None;
            self.updates.prefs.checked = 0;
            self.updates.save(&self.root);
            let root = self.root.clone();
            cx.background_spawn(async move { tidy(&root, None) })
                .detach();
        }
    }

    // A hidden or covered window may get no display frames. Acknowledge in
    // the app's event loop after the library job succeeds, even in background.
    // Until then the original process must retain its validated archive.
    pub(super) fn finish_upgrade(&mut self, cx: &mut Context<Self>) {
        let Some(window) = self.updates.startup_window.take() else {
            return;
        };
        if !self.notice.is_empty() {
            return;
        }
        App::defer(cx, move |app| {
            window
                .update(app, |s, w, cx| {
                    if let Ok(exe) = std::env::current_exe()
                        && install::startup(&exe).is_some()
                    {
                        s.clear_installed_package(cx);
                        if let Some(id) = install::resume_book()
                            && s.books
                                .iter()
                                .any(|b| b.id == id && !b.trashed && !b.cloud_only)
                        {
                            s.perform(Action::Open(id), w, cx);
                        } else {
                            s.notice = format!("已更新到 {}", CURRENT.trim_start_matches('v'));
                        }
                        cx.notify();
                    }
                })
                .ok();
        });
    }

    fn check_update(&mut self, manual: bool, cx: &mut Context<Self>) {
        if self.updates.working() || cfg!(rime_sparkle) {
            return;
        }
        if cx.is_test() {
            self.updates.phase = Phase::Current;
            self.updates.candidate = None;
            return;
        }
        let previews = self.updates.prefs.previews;
        let root = self.root.clone();
        self.updates.error.clear();
        self.updates.phase = Phase::Checking;
        cx.notify();
        let work = cx.background_spawn(async move {
            let target = Target::desktop().context("此平台暂未提供安装包")?;
            let release = feed::check(CURRENT, previews, target)?;
            let file = release.as_ref().map(|u| u.path(&cache(&root)));
            tidy(&root, file.as_deref());
            let ready = release
                .as_ref()
                .map(|u| u.cached(&cache(&root)))
                .transpose()?
                .unwrap_or(false);
            Ok::<_, anyhow::Error>((release, ready))
        });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            this.update(cx, |s, cx| {
                let u = &mut s.updates;
                u.prefs.checked = now();
                u.prefs.failed = result.is_err();
                let mut download = false;
                match result {
                    Err(e) => {
                        u.error = e.to_string();
                        u.phase = Phase::Failed;
                        u.candidate = None;
                        u.banner = false;
                    }
                    Ok((None, _)) => {
                        u.phase = Phase::Current;
                        u.candidate = None;
                        u.prefs.pending = None;
                        u.banner = false;
                    }
                    Ok((Some(found), ready)) => {
                        let fresh = u.prefs.pending.as_deref() != Some(found.tag());
                        u.prefs.pending = Some(found.tag().into());
                        u.phase = if ready {
                            Phase::Ready
                        } else {
                            Phase::Available
                        };
                        download = !ready && u.prefs.automatic && u.prefs.background;
                        u.banner = !manual && !u.shown && (fresh || ready);
                        u.candidate = Some(found);
                    }
                }
                u.save(&s.root);
                if download {
                    s.download_update(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn download_update(&mut self, cx: &mut Context<Self>) {
        let u = &mut self.updates;
        let Some(package) = u.candidate.clone() else {
            return;
        };
        if u.working() {
            return;
        }
        u.phase = Phase::Downloading;
        u.error.clear();
        u.bytes = Default::default();
        u.cancel = Default::default();
        let cancel = u.cancel.clone();
        let counter = u.bytes.clone();
        let root = cache(&self.root);
        let work = cx.background_spawn(async move {
            package.download(&root, |n| {
                counter.store(n, Ordering::Relaxed);
                !cancel.load(Ordering::Relaxed)
            })
        });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            this.update(cx, |s, cx| {
                let u = &mut s.updates;
                match result {
                    Ok(_) => {
                        u.phase = Phase::Ready;
                        u.banner = !u.shown;
                    }
                    Err(_) if u.cancel.load(Ordering::Relaxed) => u.phase = Phase::Available,
                    Err(e) => {
                        u.phase = Phase::Available;
                        u.error = e.to_string();
                        u.banner = !u.shown;
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        // Refresh progress only while a visible update view needs it.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                if !this
                    .update(cx, |s, cx| {
                        if s.updates.phase != Phase::Downloading {
                            return false;
                        }
                        if s.updates.shown || (s.updates.banner && s.reading.is_none()) {
                            cx.notify();
                        }
                        true
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
        })
        .detach();
    }

    fn install_update(&mut self, cx: &mut Context<Self>) {
        if self.updates.phase != Phase::Ready || cx.is_test() {
            return;
        }
        let Some(candidate) = self.updates.candidate.clone() else {
            return;
        };
        if self.busy || self.syncing() || self.editing_note() || self.popup.is_some() {
            self.updates.error = "请等当前操作完成后再重启".into();
            return;
        }
        let progress = self.progress.clone();
        let book = self.reading.as_ref().map(|r| r.book.id.clone());
        let root = self.root.clone();
        self.updates.phase = Phase::Installing;
        self.updates.error.clear();
        self.busy = true;
        let work = cx.background_spawn(async move {
            let cache = cache(&root);
            let result = progress
                .flush(&root)
                .context("未能保存进度，更新已暂停")
                .and_then(|_| install::install(&candidate, &cache, book.as_deref()));
            let retry = result.is_err() && candidate.verified_file(&cache).is_err();
            (result, retry)
        });
        cx.spawn(async move |this, cx| {
            let (result, retry) = work.await;
            this.update(cx, |s, cx| match result {
                Ok(()) => cx.quit(),
                Err(e) => {
                    s.busy = false;
                    s.updates.phase = if retry {
                        Phase::Available
                    } else {
                        Phase::Ready
                    };
                    s.updates.error = if retry {
                        "安装包已丢失或发生变化，请重新下载".into()
                    } else {
                        e.to_string()
                    };
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn update_action(&mut self, command: Command, cx: &mut Context<Self>) {
        if self.account_open() {
            return;
        }
        let u = &mut self.updates;
        if u.installing() {
            return;
        }
        match command {
            Command::Open => {
                if self.popup.is_some() || self.tools.overlay.is_some() {
                    return;
                }
                self.tools.query.blur();
                self.search.blur();
                if let Some(flow) = &mut self.flow {
                    flow.copy_menu = None;
                }
                u.shown = true;
                u.banner = false;
                if u.candidate.is_none() {
                    self.check_update(true, cx);
                }
            }
            Command::Check => self.check_update(true, cx),
            Command::Close => u.shown = false,
            Command::Later => u.banner = false,
            Command::Details => cx.open_url(
                &u.candidate
                    .as_ref()
                    .map_or_else(|| feed::RELEASES.into(), Update::page),
            ),
            Command::Reveal => {
                if let Some(update) = &u.candidate {
                    cx.reveal_path(&update.path(&cache(&self.root)));
                }
            }
            Command::Download => self.download_update(cx),
            Command::Cancel => u.cancel.store(true, Ordering::Relaxed),
            Command::Install => self.install_update(cx),
            Command::Automatic | Command::Background | Command::Previews => {
                if u.working() || (command == Command::Background && !u.prefs.automatic) {
                    return;
                }
                match command {
                    Command::Automatic => u.prefs.automatic = !u.prefs.automatic,
                    Command::Background => u.prefs.background = !u.prefs.background,
                    Command::Previews => {
                        u.prefs.previews = !u.prefs.previews;
                        u.prefs.pending = None;
                        u.prefs.checked = 0;
                    }
                    _ => unreachable!(),
                }
                u.save(&self.root);
                if command == Command::Previews {
                    self.check_update(true, cx);
                } else if u.prefs.automatic && u.prefs.background && u.phase == Phase::Available {
                    self.download_update(cx);
                }
            }
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests;
