use super::*;
use rime_core::{Device, DeviceInfo, LinkPreview, Login, LoginOptions, SyncConfig};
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
    Submit,
    Back,
    Probe,
    Pair,
    Direct,
    CopyKey,
    ForgetDevice,
    ConfirmForget,
    OnlyTcp,
    Enable,
    Pause,
    Remember,
    Logout,
    Close,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Field {
    Server,
    Pin,
    Invitation,
    Username,
    Password,
}

struct Pairing {
    device: Device,
    info: DeviceInfo,
}

enum Step {
    Probe(String, String),
    Key(Pairing),
    Begun(Arc<Login>),
    Authorized(SyncConfig),
    Unpaired,
}
impl Step {
    fn discard(self) {
        match self {
            Self::Begun(login) => login.cancel(),
            Self::Authorized(account) => {
                let _ = account.logout();
            }
            _ => {}
        }
    }
}

pub(super) struct Connection {
    pub config: Option<SyncConfig>,
    pub account: Option<SyncConfig>,
    pub shown: bool,
    pub remembered: bool,
    pub saving: bool,
    pub login: Option<Arc<Login>>,
    pub review: Option<LinkPreview>,
    pub error: String,
    pub status: String,
    pub entry: Field,
    fields: [search::Search; 5],
    pub fingerprint: Option<(String, String)>,
    pairing: Option<Pairing>,
    pub tcp_only: bool,
    pub confirm_forget: bool,
    pub connecting: bool,
    attempt: u64,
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
            review: None,
            error: String::new(),
            status: String::new(),
            entry: Field::Server,
            fields: [
                Field::Server,
                Field::Pin,
                Field::Invitation,
                Field::Username,
                Field::Password,
            ]
            .map(search::Search::for_login),
            fingerprint: None,
            pairing: None,
            tcp_only: false,
            confirm_forget: false,
            connecting: false,
            attempt: 0,
            active: false,
            queued: false,
            generation: 0,
            since: None,
        }
    }
    pub fn field(&self, field: Field) -> &search::Search {
        &self.fields[field as usize]
    }
    pub fn input(&mut self) -> &mut search::Search {
        &mut self.fields[self.entry as usize]
    }
    pub fn focus(&mut self, field: Field) {
        if self.entry != field {
            self.input().blur();
        }
        self.entry = field;
        self.input().editing = true;
    }
    pub fn has_link(&self) -> bool {
        self.field(Field::Server).value.contains('#')
            || self
                .field(Field::Invitation)
                .value
                .trim()
                .starts_with("route://")
    }
    fn preview_link(&self) -> Result<LinkPreview> {
        let server = self.field(Field::Server).value.trim();
        let offer = self.field(Field::Invitation).value.trim();
        anyhow::ensure!(
            server.is_empty() || offer.is_empty(),
            "连接链接不能与其他入口或配对文件混用"
        );
        let link = if server.is_empty() { offer } else { server };
        LinkPreview::parse(link, &self.field(Field::Pin).value, self.pairing.is_some())
    }
    pub fn paired(&self) -> Option<&DeviceInfo> {
        self.pairing.as_ref().map(|p| &p.info)
    }
    pub fn tab(&mut self, reverse: bool) {
        use Field::*;
        let fields: &[Field] = if self.login.is_some() {
            &[Username, Password]
        } else if self.pairing.is_some() {
            &[Invitation, Server, Pin]
        } else {
            &[Server, Pin]
        };
        let ix = fields.iter().position(|f| *f == self.entry).unwrap_or(0);
        self.focus(fields[(ix + if reverse { fields.len() - 1 } else { 1 }) % fields.len()]);
        self.input().select_all();
    }
    fn reset(&mut self, field: Field) {
        self.fields[field as usize] = search::Search::for_login(field);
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
                        s.sync.input().blur();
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

    fn connect_step(
        &mut self,
        cx: &mut Context<Self>,
        work: impl FnOnce() -> Result<Step> + Send + 'static,
    ) {
        self.sync.attempt += 1;
        let attempt = self.sync.attempt;
        self.sync.connecting = true;
        self.sync.error.clear();
        self.sync.input().blur();
        let job = cx.background_spawn(async move { work() });
        cx.spawn(async move |this, cx| {
            let mut answer = Some(job.await);
            let _ = this.update(cx, |s, cx| {
                let state = &mut s.sync;
                if state.attempt != attempt || !state.shown {
                    return;
                }
                state.connecting = false;
                match answer.take().unwrap() {
                    Ok(Step::Probe(address, pin)) => {
                        state.fingerprint = Some((address, pin));
                        state.focus(Field::Pin);
                    }
                    Ok(Step::Key(pair)) => {
                        state.reset(Field::Server);
                        state.reset(Field::Pin);
                        state.reset(Field::Invitation);
                        state.fingerprint = None;
                        state.focus(Field::Invitation);
                        state.pairing = Some(pair);
                    }
                    Ok(Step::Unpaired) => {
                        state.pairing = None;
                        state.confirm_forget = false;
                        state.reset(Field::Server);
                        state.reset(Field::Invitation);
                        state.reset(Field::Pin);
                        state.focus(Field::Server);
                    }
                    Ok(Step::Begun(login)) => {
                        if state.pairing.is_some() {
                            state.reset(Field::Server);
                        }
                        state.login = Some(login);
                        state.reset(Field::Password);
                        state.reset(Field::Invitation);
                        state.reset(Field::Pin);
                        state.focus(Field::Username);
                    }
                    Ok(Step::Authorized(account)) => {
                        state.remembered = account.renewable();
                        state.account = Some(account);
                        state.login = None;
                        state.pairing = None;
                        state.reset(Field::Username);
                        state.reset(Field::Server);
                        state.fingerprint = None;
                    }
                    Err(error) => {
                        state.error = error.to_string();
                        state.login = None;
                        state.focus(if state.pairing.is_some() {
                            Field::Invitation
                        } else {
                            Field::Server
                        });
                    }
                }
                cx.notify()
            });
            if let Some(Ok(stale)) = answer {
                cx.background_spawn(async move { stale.discard() }).detach();
            }
        })
        .detach();
    }

    pub(super) fn account_command(&mut self, cmd: Command, cx: &mut Context<Self>) {
        use Command::*;
        if (self.sync.saving || self.sync.connecting) && !matches!(cmd, Close) {
            return;
        }
        match cmd {
            Open if self.sync.config.is_some() => self.synchronize(cx),
            Open | Account => {
                self.sync.error.clear();
                self.sync.shown = true;
                if self.sync.account.is_none() {
                    self.sync.focus(Field::Server);
                    self.sync.input().select_all();
                }
            }
            Probe | Login
                if self.sync.shown
                    && self.sync.login.is_none()
                    && self.sync.review.is_none()
                    && self.sync.has_link() =>
            {
                self.sync.error.clear();
                match self.sync.preview_link() {
                    Ok(link) => {
                        self.sync.input().blur();
                        self.sync.review = Some(link);
                    }
                    Err(e) => self.sync.error = e.to_string(),
                }
            }
            Probe if self.sync.shown && self.sync.login.is_none() => {
                let address = self.sync.field(Field::Server).value.trim().to_owned();
                if !address.starts_with("route://") {
                    self.sync.error = "请输入 route:// 开头的服务器地址".into();
                } else {
                    self.connect_step(cx, move || {
                        let pin = rime_core::Login::fingerprint(&address)?;
                        Ok(Step::Probe(address, pin))
                    });
                }
            }
            Pair if self.sync.pairing.is_some() => return,
            Pair if self.sync.shown && self.sync.account.is_none() => {
                let root = self.root.clone();
                self.connect_step(cx, move || {
                    let device = Device::open(&root, "rime-desktop", Arc::new(SystemVault))?;
                    let info = device.info()?;
                    Ok(Step::Key(Pairing { device, info }))
                });
            }
            Direct if self.sync.pairing.is_some() => {
                self.sync.pairing = None;
                self.sync.confirm_forget = false;
                self.sync.error.clear();
                for field in [Field::Server, Field::Pin, Field::Invitation] {
                    self.sync.reset(field);
                }
                self.sync.focus(Field::Server);
            }
            CopyKey => {
                if let Some(info) = self.sync.paired() {
                    cx.write_to_clipboard(ClipboardItem::new_string(info.public.clone()));
                }
            }
            ForgetDevice => self.sync.confirm_forget = !self.sync.confirm_forget,
            ConfirmForget if self.sync.confirm_forget => {
                if let Some(pair) = self.sync.pairing.as_ref() {
                    let device = pair.device.clone();
                    self.connect_step(cx, move || {
                        device.unpair()?;
                        Ok(Step::Unpaired)
                    });
                }
            }
            OnlyTcp => self.sync.tcp_only = !self.sync.tcp_only,
            Remember if self.sync.account.is_none() && self.sync.login.is_none() => {
                self.sync.remembered = !self.sync.remembered
            }
            Login
                if self.sync.shown && self.sync.account.is_none() && self.sync.login.is_none() =>
            {
                let options = LoginOptions {
                    remember: self.sync.remembered,
                    tcp_only: self.sync.tcp_only,
                };
                let (addr, pin, offer) = match self.sync.review.take() {
                    Some(link) => (link.address, link.fingerprint, link.offer),
                    None => (
                        self.sync.field(Field::Server).value.trim().to_owned(),
                        self.sync.field(Field::Pin).value.clone(),
                        self.sync.field(Field::Invitation).value.clone(),
                    ),
                };
                let device = self.sync.pairing.as_ref().map(|p| p.device.clone());
                if device.is_none() && !addr.starts_with("route://") {
                    self.sync.error = "请输入 route:// 开头的服务器地址".into();
                } else {
                    self.connect_step(cx, move || {
                        let login = match device {
                            Some(d) => d.login(&offer, &pin, &addr, options)?,
                            None => rime_core::Login::start(&addr, &pin, "rime-desktop", options)?,
                        };
                        Ok(Step::Begun(Arc::new(login)))
                    });
                }
            }
            Submit if self.sync.login.is_some() => {
                let name = self.sync.field(Field::Username).value.clone();
                if name.trim().is_empty() || self.sync.field(Field::Password).value.is_empty() {
                    self.sync.error = "请输入账号和密码".into();
                    self.sync.focus(if name.trim().is_empty() {
                        Field::Username
                    } else {
                        Field::Password
                    });
                } else {
                    let auth = self.sync.login.as_ref().unwrap().clone();
                    let password =
                        std::mem::take(&mut self.sync.fields[Field::Password as usize].value);
                    self.sync.reset(Field::Password);
                    let root = self.root.clone();
                    self.connect_step(cx, move || {
                        let account = auth.approve(&name, password)?;
                        if account.renewable()
                            && let Err(e) = account.remember(&root, Arc::new(SystemVault), false)
                        {
                            let _ = account.logout();
                            return Err(e);
                        }
                        Ok(Step::Authorized(account))
                    });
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
            Back if self.sync.review.is_some() => {
                self.sync.review = None;
                self.sync.focus(if self.sync.pairing.is_some() {
                    Field::Invitation
                } else {
                    Field::Server
                });
            }
            Back | Close => {
                self.sync.review = None;
                self.sync.attempt += 1;
                self.sync.connecting = false;
                self.sync.confirm_forget = false;
                self.sync.error.clear();
                if let Some(login) = self.sync.login.take() {
                    cx.background_spawn(async move { login.cancel() }).detach();
                }
                self.sync.reset(Field::Password);
                self.sync.reset(Field::Username);
                self.sync.reset(Field::Pin);
                self.sync.reset(Field::Invitation);
                self.sync.focus(Field::Server);
                if matches!(cmd, Close) {
                    self.sync.shown = false;
                    self.sync.reset(Field::Server);
                    self.sync.input().blur();
                    self.sync.pairing = None;
                    self.sync.fingerprint = None;
                    if self.sync.account.is_none() {
                        self.sync.remembered = false;
                    }
                } else if self.sync.pairing.is_some() {
                    let root = self.root.clone();
                    self.connect_step(cx, move || {
                        let device = Device::open(&root, "rime-desktop", Arc::new(SystemVault))?;
                        let info = device.info()?;
                        Ok(Step::Key(Pairing { device, info }))
                    });
                }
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
