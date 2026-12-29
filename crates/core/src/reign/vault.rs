//! An opaque UUID is the only reference in the book database. Issuer and
//! credentials must come from the same protected record, never an editable URL.
use super::*;
use crate::Library;
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use std::{
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
};
use uuid::Uuid;

pub trait Vault: Send + Sync {
    fn read(&self, key: &str) -> Result<Vec<u8>>;
    fn write(&self, key: &str, record: &[u8]) -> Result<()>;
    fn delete(&self, key: &str) -> Result<()>;
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    issuer: String,
    client: String,
    name: String,
    partition: String,
    enabled: bool,
    tokens: Tokens,
}

pub(super) struct Binding {
    root: PathBuf,
    key: String,
    vault: Arc<dyn Vault>,
    _lock: File,
    record: Record,
}

const MARKER: &str = "reign-account-v1";

fn marker(root: &Path) -> Result<Option<String>> {
    if !root.join("library.sqlite3").is_file() {
        return Ok(None);
    }
    Ok(Library::open(root)?
        .db
        .query_row("SELECT val FROM settings WHERE key=?", [MARKER], |r| {
            r.get(0)
        })
        .optional()?)
}

impl Binding {
    fn lock(root: &Path) -> Result<File> {
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(root.join("account.lock"))?;
        lock.try_lock()
            .context("另一窗口正在使用此书库的 Reign 登录")?;
        Ok(lock)
    }
    fn point(&self, active: bool) -> Result<()> {
        let value = if active {
            self.key.clone()
        } else {
            format!("rotating:{}", self.key)
        };
        Library::open(&self.root)?.db.execute(
            "INSERT OR REPLACE INTO settings(key,val) VALUES(?,?)",
            [MARKER, &value],
        )?;
        Ok(())
    }
    fn write(&self) -> Result<()> {
        let bytes = serde_json::to_vec(&self.record)?;
        self.vault
            .write(&self.key, &bytes)
            .map_err(|_| anyhow::anyhow!("系统凭据库不可用，无法保持登录"))?;
        Ok(())
    }
    pub(super) fn clear(&self) -> Result<()> {
        Library::open(&self.root)?
            .db
            .execute("DELETE FROM settings WHERE key=?", [MARKER])?;
        self.vault
            .delete(&self.key)
            .map_err(|_| anyhow::anyhow!("已关闭自动登录，系统凭据库清理失败"))
    }
    // Before exchanging a single-use refresh token, commit an unusable marker.
    // A crash or ambiguous response cannot cause a replay on next launch.
    pub(super) fn rotating(&self) -> Result<()> {
        self.point(false)
    }
    pub(super) fn verify(&self, session: &Session, tokens: &Tokens) -> Result<()> {
        let (_, owner) =
            session
                .runtime
                .block_on(discover(&session.client, tokens, &self.record.issuer))?;
        ensure!(
            self.record.partition == owner,
            "Reign 账号或空间已变化，已停止同步"
        );
        Ok(())
    }
    pub(super) fn renewed(&mut self, tokens: &Tokens) -> Result<()> {
        self.record.tokens = tokens.clone();
        self.write()?;
        self.point(true)
    }
}

impl SyncConfig {
    pub fn remember(&self, root: &Path, vault: Arc<dyn Vault>, enabled: bool) -> Result<()> {
        let mut state = self
            .inner
            .credentials
            .lock()
            .map_err(|_| anyhow::anyhow!("登录状态不可用"))?;
        let login = state.as_mut().context("请重新登录 Reign")?;
        if let Some(saved) = &mut login.saved {
            let prior = saved.record.enabled;
            saved.record.enabled = enabled;
            if let Err(error) = saved.write() {
                saved.record.enabled = prior;
                return Err(error);
            }
            return Ok(());
        }
        let lock = Binding::lock(root)?;
        ensure!(marker(root)?.is_none(), "本机已有其他登录，请先退出");
        let saved = Binding {
            root: root.to_owned(),
            key: Uuid::new_v4().to_string(),
            vault,
            _lock: lock,
            record: Record {
                issuer: self.issuer.clone(),
                client: self.inner.client_id.clone(),
                name: self.name.clone(),
                partition: self.partition.clone(),
                enabled,
                tokens: login.tokens.clone(),
            },
        };
        saved.write()?;
        if let Err(e) = saved.point(true) {
            let _ = saved.vault.delete(&saved.key);
            return Err(e);
        }
        login.saved = Some(saved);
        Ok(())
    }

    /// Restoring a paused account is local-only. The first actual sync will
    /// rotate the credential and check the server-issued identity again.
    pub fn restore(
        root: &Path,
        client_id: &str,
        vault: Arc<dyn Vault>,
    ) -> Result<Option<(Self, bool)>> {
        ensure!(CLIENTS.contains(&client_id), "无效的 Rime 客户端");
        let Some(key) = marker(root)? else {
            return Ok(None);
        };
        let lock = Binding::lock(root)?;
        ensure!(marker(root)?.as_ref() == Some(&key), "登录状态已变化");
        let result = (|| -> Result<_> {
            if let Some(id) = key.strip_prefix("rotating:") {
                if Uuid::parse_str(id).is_ok() {
                    let _ = vault.delete(id);
                }
                anyhow::bail!("上次刷新登录时中断，请重新登录 Reign");
            }
            ensure!(Uuid::parse_str(&key).is_ok(), "无效的账号引用");
            let bytes = vault
                .read(&key)
                .map_err(|_| anyhow::anyhow!("无法读取系统凭据，请重新登录 Reign"))?;
            let record: Record = serde_json::from_slice(&bytes)
                .map_err(|_| anyhow::anyhow!("凭据无效，请重新登录 Reign"))?;
            ensure!(
                record.client == client_id && rime_protocol::valid_id(&record.partition),
                "本机凭据与应用不匹配"
            );
            let client = ReignClient::new(&record.issuer, client_id)?;
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?;
            let mut credentials = Credential::new(record.tokens.clone())?;
            credentials.renew_at = Instant::now();
            credentials.verify_identity = true;
            let enabled = record.enabled;
            let (issuer, name, partition) = (
                record.issuer.clone(),
                record.name.clone(),
                record.partition.clone(),
            );
            credentials.saved = Some(Binding {
                root: root.to_owned(),
                key,
                vault,
                _lock: lock,
                record,
            });
            Ok(Some((
                Self {
                    issuer,
                    name,
                    partition,
                    inner: Arc::new(Session {
                        client_id: client_id.to_owned(),
                        client,
                        runtime,
                        credentials: Mutex::new(Some(credentials)),
                    }),
                },
                enabled,
            )))
        })();
        if result.is_err() {
            Library::open(root)?
                .db
                .execute("DELETE FROM settings WHERE key=?", [MARKER])?;
        }
        result
    }

    pub fn forget(&self) -> Result<()> {
        let mut state = self
            .inner
            .credentials
            .lock()
            .map_err(|_| anyhow::anyhow!("登录状态不可用"))?;
        if let Some(saved) = state.as_mut().and_then(|c| c.saved.take()) {
            saved.clear()?;
        }
        Ok(())
    }
}
