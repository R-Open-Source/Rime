use super::*;
use rime_core::{Login, SyncConfig};
use std::time::Duration;

struct SystemVault;

impl SystemVault {
    fn entry(key: &str) -> Result<keyring::Entry> {
        Ok(keyring::Entry::new(
            "io.github.ayasukaran.rread.reign",
            key,
        )?)
    }
}

impl rime_core::Vault for SystemVault {
    fn read(&self, key: &str) -> Result<Vec<u8>> {
        Ok(Self::entry(key)?.get_secret()?)
    }
    fn write(&self, key: &str, data: &[u8]) -> Result<()> {
        Self::entry(key)?.set_secret(data)?;
        Ok(())
    }
    fn delete(&self, key: &str) -> Result<()> {
        match Self::entry(key)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Command {
    Open,
    Account,
    Login,
    Enable,
    Pause,
    Remember,
    Logout,
    Close,
}

pub(super) struct Connection {
    pub config: Option<SyncConfig>,
    pub account: Option<SyncConfig>,
    pub shown: bool,
    pub remembered: bool,
    pub saving: bool,
    pub login: Option<Arc<Login>>,
    pub error: String,
    pub status: String,
    pub issuer: search::Search,
    pub active: bool,
    queued: bool,
    generation: u64,
    since: Option<std::time::Instant>,
}
impl Connection {
    pub fn connected_and_idle(&self) -> bool {
        self.config.is_some() && !self.active && !self.saving
    }
    pub fn new() -> Self {
        Self {
            config: None,
            account: None,
            shown: false,
            remembered: false,
            saving: false,
            login: None,
            error: String::new(),
            status: String::new(),
            issuer: search::Search::selected("http://localhost:8780"),
            active: false,
            queued: false,
            generation: 0,
            since: None,
        }
    }
    fn pause(&mut self) {
        self.generation += 1;
        self.config = None;
        self.status.clear();
        self.since = None;
        self.queued = false;
    }
}
impl Reader {
    pub(super) fn restore_account(&mut self, cx: &mut Context<Self>) {
        if !self.root.join("library.sqlite3").is_file() {
            return;
        }
        self.sync.saving = true;
        let root = self.root.clone();
        let task = cx.background_spawn(async move {
            SyncConfig::restore(&root, "rime-desktop", Arc::new(SystemVault))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |s, cx| {
                s.sync.saving = false;
                match result {
                    Ok(Some((account, enabled))) => {
                        s.sync.account = Some(account.clone());
                        s.sync.remembered = true;
                        s.sync.issuer.blur();
                        if enabled {
                            s.sync.config = Some(account);
                            s.schedule(cx);
                        }
                    }
                    Err(e) => s.notice = e.to_string(),
                    _ => {}
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn account_preferences(&mut self, cmd: Command, cx: &mut Context<Self>) {
        let Some(account) = self.sync.account.clone() else {
            return;
        };
        let remember = self.sync.remembered ^ matches!(cmd, Command::Remember);
        let enable = match cmd {
            Command::Enable => true,
            Command::Pause => false,
            _ => self.sync.config.is_some(),
        };
        self.sync.saving = true;
        self.sync.error.clear();
        let root = self.root.clone();
        let task = cx.background_spawn(async move {
            if remember {
                account.remember(&root, Arc::new(SystemVault), enable)
            } else {
                account.forget()
            }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |s, cx| {
                s.sync.saving = false;
                match result {
                    Ok(()) => {
                        s.sync.remembered = remember;
                        if matches!(cmd, Command::Enable) {
                            s.sync.shown = false;
                            s.sync.config = s.sync.account.clone();
                            s.synchronize(cx);
                        } else if matches!(cmd, Command::Pause) {
                            s.sync.pause();
                        }
                    }
                    Err(e) => {
                        s.sync.error = e.to_string();
                        if !s.sync.shown {
                            s.notice = e.to_string();
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn account_command(&mut self, cmd: Command, cx: &mut Context<Self>) {
        use Command::*;
        if self.sync.saving && !matches!(cmd, Close) {
            return;
        }
        match cmd {
            Open if self.sync.config.is_some() => self.synchronize(cx),
            Open | Account => {
                self.sync.error.clear();
                self.sync.shown = true;
                self.sync.issuer.editing = self.sync.account.is_none();
                self.sync.issuer.select_all();
            }
            Login
                if self.sync.shown && self.sync.account.is_none() && self.sync.login.is_none() =>
            {
                self.sync.error.clear();
                match rime_core::Login::start(&self.sync.issuer.value, "rime-desktop", false) {
                    Err(e) => self.sync.error = e.to_string(),
                    Ok(login) => {
                        self.sync.issuer.blur();
                        cx.open_url(&login.url);
                        let login = Arc::new(login);
                        self.sync.login = Some(login.clone());
                        let request = login.clone();
                        let task = cx.background_spawn(async move { request.finish() });
                        cx.spawn(async move |this, cx| {
                            let result = task.await;
                            this.update(cx, |s, cx| {
                                if !s
                                    .sync
                                    .login
                                    .as_ref()
                                    .is_some_and(|active| Arc::ptr_eq(active, &login))
                                {
                                    if let Ok(account) = result {
                                        cx.background_spawn(async move {
                                            let _ = account.logout();
                                        })
                                        .detach();
                                    }
                                    return;
                                }
                                s.sync.login = None;
                                match result {
                                    Ok(account) => s.sync.account = Some(account),
                                    Err(e) => {
                                        s.sync.error = e.to_string();
                                        s.sync.issuer.editing = true;
                                    }
                                }
                                cx.notify()
                            })
                            .ok();
                        })
                        .detach();
                    }
                }
            }
            Enable | Pause | Remember if !self.sync.active => self.account_preferences(cmd, cx),
            Logout if !self.sync.active => {
                self.sync.remembered = false;
                self.sync.error.clear();
                self.sync.pause();
                self.sync.shown = false;
                if let Some(account) = self.sync.account.take() {
                    let task = cx.background_spawn(async move { account.logout() });
                    cx.spawn(async move |this, cx| {
                        let result = task.await;
                        this.update(cx, |s, cx| {
                            s.notice = match result {
                                Ok(()) => "已退出 Reign，本地书库已保留".into(),
                                Err(e) => e.to_string(),
                            };
                            cx.notify();
                        })
                        .ok();
                    })
                    .detach();
                }
            }
            Close => {
                if let Some(login) = self.sync.login.take() {
                    login.cancel();
                }
                self.sync.shown = false;
                self.sync.issuer.blur();
            }
            _ => {}
        }
        cx.notify();
    }
    pub(super) fn schedule(&mut self, cx: &mut Context<Self>) {
        if self.sync.config.is_none() {
            return;
        }
        self.sync.generation += 1;
        let generation = self.sync.generation;
        let start = self.sync.since.get_or_insert_with(std::time::Instant::now);
        let delay = if self.reading.is_none() || start.elapsed().as_secs() >= 15 {
            0
        } else {
            2
        };
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(delay))
                .await;
            this.update(cx, |s, cx| {
                if s.sync.generation == generation {
                    s.synchronize(cx)
                }
            })
            .ok();
        })
        .detach();
    }
    pub(super) fn synchronize(&mut self, cx: &mut Context<Self>) {
        if self.updates.installing() || self.sync.saving {
            return;
        }
        let Some(cfg) = self.sync.config.clone() else {
            return;
        };
        if self.sync.active {
            self.sync.queued = true;
            return;
        }
        self.sync.since = None;
        self.sync.active = true;
        self.sync.status = "正在同步…".into();
        let root = self.root.clone();
        let current = self.reading.as_ref().map(|r| r.book.id.clone());
        let progress = self.progress.clone();
        let task = cx.background_spawn(async move {
            progress.flush(&root)?;
            let mut library = Library::open(root)?;
            let report = if let Some(id) = current {
                library.send_reading(&cfg, &id)?;
                None
            } else {
                Some(library.sync(&cfg)?)
            };
            Ok::<_, anyhow::Error>((report, library.inventory()?))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |s, cx| {
                s.sync.active = false;
                match result {
                    Err(e) => s.sync.status = format!("待同步 · {e}"),
                    Ok((report, books)) => {
                        if let Some(reader) = &mut s.reading
                            && let Some(b) = books.iter().find(|b| b.id == reader.book.id)
                        {
                            reader.book.conflict = b.conflict;
                        }
                        if s.popup
                            .as_ref()
                            .is_some_and(|p| !books.iter().any(|b| b.id == p.book.id && !b.trashed))
                        {
                            s.popup = None;
                            s.name = Default::default();
                        }
                        // A concurrent local edit schedules a follow-up sync. Do
                        // not replace the newer UI with its older snapshot.
                        if !s.busy && !s.sync.queued {
                            if s.undo
                                .as_ref()
                                .is_some_and(|id| !books.iter().any(|b| b.id == *id && b.trashed))
                            {
                                s.undo = None;
                                s.notice.clear();
                            }
                            if s.filter == 4
                                && !books.iter().any(|b| b.trashed)
                                && s.books.iter().any(|b| b.trashed && b.cloud_only)
                            {
                                s.filter = 0;
                                s.search = Default::default();
                                s.shelf_page = 0;
                                s.notice = "已恢复到书架".into();
                            }
                            s.books = books;
                        }
                        s.sync.status = match report {
                            Some(r) if r.annotations_pending => {
                                "待同步 · 批注已保存在本机，请升级同步服务".into()
                            }
                            Some(r) if r.shelf_conflicts > 0 => {
                                s.notice = "其他设备已修改这本书，已保留服务器上的较新版本".into();
                                s.undo = None;
                                "已同步 · 书架有更新".into()
                            }
                            Some(r) if r.conflicts > 0 => {
                                format!("{} 本书需要选择续读位置", r.conflicts)
                            }
                            Some(r) => {
                                format!("已同步 · 上传 {} 本，下载 {} 本", r.uploaded, r.downloaded)
                            }
                            None => "阅读记录已发送".into(),
                        };
                    }
                }
                if std::mem::take(&mut s.sync.queued) {
                    s.synchronize(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }
}
