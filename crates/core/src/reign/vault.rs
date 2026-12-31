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
use zeroize::Zeroizing;

pub trait Vault: Send + Sync {
    fn read(&self, key: &str) -> Result<Vec<u8>>;
    fn write(&self, key: &str, record: &[u8]) -> Result<()>;
    fn delete(&self, key: &str) -> Result<()>;
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    target: Endpoint,
    tcp_only: bool,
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
        let bytes = Zeroizing::new(serde_json::to_vec(&self.record)?);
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
                .block_on(discover(session.client()?, tokens, &self.record.issuer))?;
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
        ensure!(
            login.tokens.refresh_token().is_some(),
            "需要退出账号后勾选「保持登录」并重新授权"
        );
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
        if let Some(existing) = marker(root)? {
            // If a backup restored only the UUID or the key was lost, a new
            // explicit sign-in may replace that dangling reference. Leave it
            // intact until the new vault entry has actually been saved.
            ensure!(
                Uuid::parse_str(&existing).is_ok() && vault.read(&existing).is_err(),
                "本机已有其他登录，请先退出"
            );
        }
        let saved = Binding {
            root: root.to_owned(),
            key: Uuid::new_v4().to_string(),
            vault,
            _lock: lock,
            record: Record {
                target: self.inner.target.clone(),
                tcp_only: self.inner.tcp_only,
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
        // Reading a locked keychain can fail temporarily. Keep the reference
        // intact and let a later launch retry without losing the user's grant.
        let read = if Uuid::parse_str(&key).is_ok() {
            Some(Zeroizing::new(vault.read(&key).map_err(|_| {
                anyhow::anyhow!("无法读取系统凭据，请解锁后重新打开 Rime，或重新登录")
            })?))
        } else {
            None
        };
        let original_key = key.clone();
        let result = (|| -> Result<_> {
            if let Some(id) = key.strip_prefix("rotating:") {
                if Uuid::parse_str(id).is_ok()
                    && let Ok(data) = vault.read(id)
                    && let Ok(account) = serde_json::from_slice::<Record>(&Zeroizing::new(data))
                    && account.client == client_id
                {
                    let _ = vault.delete(id);
                }
                anyhow::bail!("上次刷新登录时中断，请重新登录 Reign");
            }
            let bytes = read.context("无效的账号引用")?;
            let record: Record = serde_json::from_slice(&bytes).map_err(|_| {
                // A pre-v3 browser token has no verified Route trust anchor.
                // Never replay it against a newly supplied address.
                // A modified database marker must never erase a device key.
                if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes)
                    && value.get("target").is_none()
                    && value.get("tokens").is_some()
                    && value["client"] == client_id
                {
                    let _ = vault.delete(&key);
                }
                anyhow::anyhow!("旧授权无法用于 Route，请核对指纹后重新登录 Reign")
            })?;
            ensure!(
                record.client == client_id && rime_protocol::valid_id(&record.partition),
                "本机凭据与应用不匹配"
            );
            ensure!(
                record.tokens.refresh_token().is_some(),
                "上次授权无法续期，请重新登录"
            );
            let target = record.target.clone();
            let tcp_only = record.tcp_only;
            let pairing =
                matches!(target, Endpoint::Paired { .. }).then(|| (root.to_owned(), vault.clone()));
            if let Endpoint::Direct(ref server) = target {
                NativeClient::new(server.clone(), client_id)?;
            }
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
                        client: OnceLock::new(),
                        target,
                        tcp_only,
                        pairing,
                        runtime,
                        credentials: Mutex::new(Some(credentials)),
                    }),
                },
                enabled,
            )))
        })();
        if result.is_err() {
            Library::open(root)?.db.execute(
                "DELETE FROM settings WHERE key=? AND val=?",
                [MARKER, &original_key],
            )?;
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
