//! One device key per local library and Reign client ID. Store the encrypted
//! invitation, device key and highest accepted directory version together in
//! the platform vault. No decrypted backend address is written to the library.
use super::*;
use crate::Library;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use reign_client::{DirectoryCheckpoint, DirectoryOptions};
use route::address::{VersionMark, generate_device_key};
use rusqlite::OptionalExtension;
use std::{
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
};
use uuid::Uuid;
use zeroize::{Zeroize, Zeroizing};

#[derive(Clone)]
pub struct Device {
    root: PathBuf,
    vault: Arc<dyn Vault>,
    key: String,
    client_id: String,
}

pub struct DeviceInfo {
    pub public: String,
    pub address: String,
    pub online: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct State {
    client: String,
    public: String,
    secret: String,
    link: Option<Link>,
}
impl Drop for State {
    fn drop(&mut self) {
        self.secret.zeroize()
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Link {
    offer: String,
    pin: String,
    mark: VersionMark,
    online: bool,
}
impl Link {
    fn check(&self, pin: &str, next: &VersionMark) -> Result<()> {
        ensure!(
            self.pin.eq_ignore_ascii_case(pin) && self.mark.id == next.id,
            "设备已绑定其他入口，请先解除配对"
        );
        ensure!(
            next.version > self.mark.version || *next == self.mark,
            "目录版本回退或冲突"
        );
        Ok(())
    }
}

fn lock(root: &Path) -> Result<File> {
    let file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join("pairing.lock"))?;
    file.try_lock()
        .context("设备配对正在其他窗口更新，请重试")?;
    Ok(file)
}

impl Device {
    fn marker(client: &str) -> String {
        format!("reign-pair-v1-{client}")
    }

    /// Called only after the user explicitly chooses device pairing.
    pub fn open(root: &Path, client_id: &str, vault: Arc<dyn Vault>) -> Result<Self> {
        ensure!(CLIENTS.contains(&client_id), "无效的 Rime 客户端");
        let library = Library::open(root)?;
        let _lock = lock(root)?;
        let marker = Self::marker(client_id);
        let prior: Option<String> = library
            .db
            .query_row("SELECT val FROM settings WHERE key=?", [&marker], |r| {
                r.get(0)
            })
            .optional()?;
        let device = Self {
            root: root.to_owned(),
            vault,
            key: prior.clone().unwrap_or_else(|| Uuid::new_v4().to_string()),
            client_id: client_id.into(),
        };
        if prior.is_none() {
            let key = runtime()?.block_on(generate_device_key())?;
            device.write(&State {
                client: client_id.into(),
                secret: B64.encode(&key.secret),
                public: reign_client::device_public_key(&key.public),
                link: None,
            })?;
            if let Err(e) = library.db.execute(
                "INSERT INTO settings(key,val) VALUES(?,?)",
                [&marker, &device.key],
            ) {
                let _ = device.vault.delete(&device.key);
                return Err(e.into());
            }
        }
        device.read()?;
        Ok(device)
    }

    fn read(&self) -> Result<State> {
        Uuid::parse_str(&self.key)?;
        let sealed = Zeroizing::new(
            self.vault
                .read(&self.key)
                .map_err(|_| anyhow::anyhow!("系统凭据库中没有可用的设备配对"))?,
        );
        let state: State =
            serde_json::from_slice(&sealed).map_err(|_| anyhow::anyhow!("设备配对记录无效"))?;
        ensure!(state.client == self.client_id, "设备配对与客户端不匹配");
        Ok(state)
    }
    fn write(&self, state: &State) -> Result<()> {
        let data = Zeroizing::new(serde_json::to_vec(state)?);
        self.vault
            .write(&self.key, &data)
            .map_err(|_| anyhow::anyhow!("无法在系统凭据库保存设备配对"))
    }
    pub fn info(&self) -> Result<DeviceInfo> {
        let state = self.read()?;
        Ok(DeviceInfo {
            public: state.public.clone(),
            address: state
                .link
                .as_ref()
                .map_or_else(String::new, |link| format!("route://id/{}", link.mark.id)),
            online: state.link.as_ref().is_some_and(|l| l.online),
        })
    }

    pub fn unpair(&self) -> Result<()> {
        let _lock = lock(&self.root)?;
        let db = Library::open(&self.root)?;
        let marker = Self::marker(&self.client_id);
        self.vault.delete(&self.key)?;
        db.db.execute(
            "DELETE FROM settings WHERE key=? AND val=?",
            [&marker, &self.key],
        )?;
        Ok(())
    }

    pub fn login(
        &self,
        offer: &str,
        pin: &str,
        address: &str,
        options: LoginOptions,
    ) -> Result<Login> {
        let rt = runtime()?;
        let (client, pin) = self.client(&rt, offer, pin, address)?;
        let target = Endpoint::Paired {
            key: self.key.clone(),
            pin,
            root: client.server().fingerprint().into(),
            address: client.server().address().into(),
        };
        Login::begin(rt, client, target, &self.client_id, options)
    }

    pub(super) fn restore(
        rt: &Runtime,
        root: &Path,
        vault: Arc<dyn Vault>,
        client_id: &str,
        target: &Endpoint,
    ) -> Result<NativeClient> {
        let Endpoint::Paired {
            key,
            pin,
            root: expected,
            address,
        } = target
        else {
            anyhow::bail!("无效配对")
        };
        let device = Self {
            root: root.to_owned(),
            vault,
            key: key.clone(),
            client_id: client_id.to_owned(),
        };
        let (client, _) = device.client(rt, "", pin, address)?;
        ensure!(
            client.server().fingerprint() == expected,
            "Reign 信任根改变，请重新配对"
        );
        Ok(client)
    }

    fn client(
        &self,
        rt: &Runtime,
        offer: &str,
        pin: &str,
        address: &str,
    ) -> Result<(NativeClient, String)> {
        let state = self.read()?;
        let previous = state.link.as_ref();
        let pin = pin.trim();
        let supplied = !offer.trim().is_empty();
        let pin = if !supplied && pin.is_empty() {
            previous.context("请先导入设备配对文件")?.pin.clone()
        } else {
            normalize_pin(pin)?
        };
        if let Some(old) = previous {
            ensure!(old.pin == pin, "配对指纹与已绑定的入口不一致");
        }
        let offer = if supplied {
            offer.trim().to_owned()
        } else {
            previous.context("请先导入设备配对文件")?.offer.clone()
        };
        ensure!(offer.len() <= 16384, "设备配对文件超过 16 KiB");
        let address = address.trim();
        let checkpoint = Checkpoint {
            device: self.clone(),
            pin: pin.clone(),
            offer: offer.clone(),
        };
        let secret = Zeroizing::new(B64.decode(&state.secret)?);
        let (client, mark) = rt.block_on(NativeClient::paired_with_directory(
            offer.as_bytes(),
            &pin,
            &secret,
            previous.map(|x| &x.mark),
            &self.client_id,
            (!address.is_empty()).then_some(address),
            DirectoryOptions {
                legacy_directory: None,
                checkpoint: Some(Arc::new(checkpoint.clone())),
            },
        ))?;
        checkpoint.persist(mark, client.online_directory().is_some())?;
        Ok((client, pin))
    }
}

#[derive(Clone)]
struct Checkpoint {
    device: Device,
    pin: String,
    offer: String,
}
impl Checkpoint {
    fn persist(&self, mark: VersionMark, online: bool) -> Result<()> {
        let _lock = lock(&self.device.root)?;
        let mut state = self.device.read()?;
        if let Some(old) = &state.link {
            old.check(&self.pin, &mark)?;
            ensure!(!old.online || online, "不能绕过已绑定的在线目录");
            if old.mark == mark && old.offer == self.offer && old.online == online {
                return Ok(());
            }
        }
        state.link = Some(Link {
            offer: self.offer.clone(),
            pin: self.pin.clone(),
            mark,
            online,
        });
        self.device.write(&state)
    }
}
#[route::async_trait]
impl DirectoryCheckpoint for Checkpoint {
    async fn save(&self, mark: VersionMark) -> Result<()> {
        let sink = self.clone();
        tokio::task::spawn_blocking(move || sink.persist(mark, true)).await?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuses_old_or_conflicting_marks() {
        let mark = VersionMark {
            id: "one".into(),
            version: 5,
            digest: Some("a".into()),
        };
        let link = Link {
            offer: String::new(),
            pin: "verified".into(),
            mark: mark.clone(),
            online: true,
        };
        assert!(link.check("verified", &mark).is_ok());
        assert!(link.check("other", &mark).is_err());
        assert!(
            link.check(
                "verified",
                &VersionMark {
                    version: 4,
                    ..mark.clone()
                }
            )
            .is_err()
        );
        assert!(
            link.check(
                "verified",
                &VersionMark {
                    digest: None,
                    ..mark.clone()
                }
            )
            .is_err()
        );
        assert!(
            link.check("verified", &VersionMark { version: 6, ..mark })
                .is_ok()
        );
    }
}
