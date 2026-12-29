use super::*;
use rime_core::SyncConfig;
use std::time::Duration;

fn environment_config(get: impl Fn(&str) -> Option<String>) -> Option<SyncConfig> {
    let server = get("RIME_SERVER");
    let token = get("RIME_TOKEN");
    let (server, token) = if server.is_none() && token.is_none() {
        (get("RREAD_SERVER")?, get("RREAD_TOKEN")?)
    } else {
        (server?, token?)
    };
    Some(SyncConfig { server, token })
}

pub(super) struct Connection {
    pub config: Option<SyncConfig>,
    pub pending: Option<SyncConfig>,
    pub status: String,
    active: bool,
    queued: bool,
    generation: u64,
    since: Option<std::time::Instant>,
}
impl Connection {
    pub fn active(&self) -> bool {
        self.active
    }
    pub fn connected_and_idle(&self) -> bool {
        self.config.is_some() && !self.active
    }
    pub fn disconnect(&mut self) {
        if self.connected_and_idle() {
            self.generation += 1;
            self.config = None;
            self.pending = None;
            self.status.clear();
            self.since = None;
            self.queued = false;
        }
    }
    pub fn new() -> Self {
        // Never pair a token from one configuration with the other server.
        let config = environment_config(|key| std::env::var(key).ok());
        Self {
            config,
            pending: None,
            status: String::new(),
            active: false,
            queued: false,
            generation: 0,
            since: None,
        }
    }
}
impl Reader {
    pub(super) fn connect(&mut self, cx: &mut Context<Self>) {
        if self.sync.config.is_some() {
            self.synchronize(cx);
            return;
        }
        let choice = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择同步配置 JSON".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = choice.await {
                let result = (|| -> Result<SyncConfig> {
                    let path = paths.first().context("未选择配置")?;
                    ensure!(
                        path.is_file() && path.metadata()?.len() <= 16384,
                        "请选择小于 16 KiB 的 JSON 配置"
                    );
                    let cfg: SyncConfig = serde_json::from_slice(&std::fs::read(path)?)
                        .context("JSON 需包含 server 和 token")?;
                    ensure!(
                        cfg.server.len() <= 260 && !cfg.server.chars().any(char::is_control),
                        "无效的服务器地址"
                    );
                    Ok(cfg)
                })();
                this.update(cx, |s, cx| {
                    match result {
                        Ok(cfg) => s.sync.pending = Some(cfg),
                        Err(e) => s.notice = format!("{e:#}"),
                    }
                    cx.notify()
                })
                .ok();
            }
        })
        .detach();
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
        if self.updates.installing() {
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

#[cfg(test)]
mod tests {
    use super::environment_config;

    #[test]
    fn sync_uses_one_complete_pair_across_rename() {
        let read = |env: &[(&str, &str)]| {
            environment_config(|key| {
                env.iter()
                    .find(|(k, _)| *k == key)
                    .map(|(_, v)| v.to_string())
            })
        };
        let mut vars = vec![
            ("RREAD_SERVER", "previous"),
            ("RREAD_TOKEN", "previous-key"),
        ];
        assert_eq!(read(&vars).unwrap().server, "previous");
        vars.push(("RIME_SERVER", "current"));
        assert!(read(&vars).is_none());
        vars.push(("RIME_TOKEN", "current-key"));
        let config = read(&vars).unwrap();
        assert_eq!(config.server, "current");
        assert_eq!(config.token, "current-key");
        vars.remove(2);
        assert!(read(&vars).is_none());
    }
}
