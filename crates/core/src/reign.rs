//! Reign is opt-in. Remembering an account and creating a device pairing
//! are separate choices. The library holds no token, secret or login URL.
mod device;
mod link;
pub use link::LinkPreview;
mod vault;
use anyhow::{Context, Result, ensure};
pub use device::{Device, DeviceInfo};
use reign_client::{
    NativeClient, NativeLogin, TokenResponse, Tokens, TrustedServer,
    route::{self, Codec, Mode, Open, Protection},
};
use rime_protocol::{Catalog, reign::*};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};
use tokio::runtime::Runtime;
pub use vault::Vault;

#[derive(Default, Clone, Copy)]
pub struct LoginOptions {
    pub remember: bool,
    pub tcp_only: bool,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
enum Endpoint {
    Direct(TrustedServer),
    Paired {
        key: String,
        pin: String,
        root: String,
        address: String,
    },
}
impl Endpoint {
    fn address(&self) -> &str {
        match self {
            Self::Direct(v) => v.address(),
            Self::Paired { address, .. } => address,
        }
    }
}

fn runtime() -> Result<Runtime> {
    Ok(tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?)
}
fn normalize_pin(value: &str) -> Result<String> {
    let pin = value.trim().to_ascii_lowercase();
    ensure!(
        rime_protocol::valid_id(&pin),
        "请填写管理员提供的 64 位 SHA-256 指纹"
    );
    Ok(pin)
}

struct Challenge {
    rt: Runtime,
    client: NativeClient,
    pending: NativeLogin,
    target: Endpoint,
    options: LoginOptions,
}
pub struct Login {
    pub issuer: String,
    pub app: String,
    pub permissions: Vec<String>,
    pub address: String,
    challenge: Mutex<Option<Challenge>>,
}
impl Login {
    pub fn fingerprint(address: &str) -> Result<String> {
        let address = address.trim();
        ensure!(address.len() <= 512, "请检查 Route 入口地址");
        Ok(runtime()?
            .block_on(NativeClient::discover(address))?
            .fingerprint())
    }

    /// The pin comes from the operator, not from the discovery response.
    pub fn start(address: &str, pin: &str, client_id: &str, options: LoginOptions) -> Result<Self> {
        ensure!(CLIENTS.contains(&client_id), "无效的 Rime 客户端");
        let address = address.trim();
        ensure!(address.len() <= 512, "请检查 Route 入口地址");
        let pin = normalize_pin(pin)?;
        let rt = runtime()?;
        let link = reign_client::ServerLink::new(address, &pin)?;
        // Only new accounts enter here. Restore reuses the vault's complete
        // TrustedServer and never takes the root or target from the input form.
        let client = rt.block_on(NativeClient::from_server_link(&link, client_id, None))?;
        let server = client.server().clone();
        Self::begin(rt, client, Endpoint::Direct(server), client_id, options)
    }

    fn begin(
        rt: Runtime,
        client: NativeClient,
        target: Endpoint,
        client_id: &str,
        options: LoginOptions,
    ) -> Result<Self> {
        let client = client.tcp_only(options.tcp_only);
        let scopes = SCOPES
            .into_iter()
            .filter(|s| *s != "offline_access" || options.remember)
            .collect::<Vec<_>>();
        let pending = rt
            .block_on(client.begin(&scopes))
            .context("无法获取 Rime 授权，请检查 Reign 版本和服务状态")?;
        let grant = &pending.consent;
        ensure!(
            grant.client_id == client_id && !grant.issuer.is_empty(),
            "授权来源不正确"
        );
        Ok(Self {
            issuer: grant.issuer.clone(),
            app: grant.name.clone(),
            address: target.address().to_owned(),
            permissions: grant
                .permissions
                .iter()
                .map(|p| format!("{} ({})", p.label, p.id))
                .collect(),
            challenge: Mutex::new(Some(Challenge {
                rt,
                client,
                pending,
                target,
                options,
            })),
        })
    }

    pub fn approve(&self, user: &str, password: String) -> Result<SyncConfig> {
        let password = zeroize::Zeroizing::new(password);
        ensure!(
            !user.trim().is_empty() && !password.is_empty(),
            "请输入账号和密码"
        );
        let Challenge {
            rt,
            client,
            pending,
            target,
            options,
        } = self
            .challenge
            .lock()
            .map_err(|_| anyhow::anyhow!("授权已关闭"))?
            .take()
            .context("本次授权已结束，请重新核对入口")?;
        let client_id = pending.consent.client_id.clone();
        let mut password = password;
        let tokens = rt
            .block_on(pending.approve(user.trim(), std::mem::take(&mut *password)))
            .context("Reign 登录失败，请检查账号、密码或重新获取授权")?;
        let info = rt.block_on(discover(&client, &tokens, &self.issuer));
        let (name, partition) = match info {
            Ok(info) if tokens.refresh_token().is_some() == options.remember => info,
            result => {
                let _ = rt.block_on(client.revoke(&tokens));
                result?;
                anyhow::bail!("授权期限与保持登录选项不一致")
            }
        };
        let credentials = Credential::new(tokens)?;
        Ok(SyncConfig {
            issuer: self.issuer.clone(),
            name,
            partition,
            inner: Arc::new(Session {
                client_id,
                client: OnceLock::from(client),
                target,
                tcp_only: options.tcp_only,
                runtime: rt,
                pairing: None,
                credentials: Mutex::new(Some(credentials)),
            }),
        })
    }

    pub fn cancel(&self) {
        if let Ok(mut item) = self.challenge.lock()
            && let Some(c) = item.take()
        {
            let _ = c.rt.block_on(c.pending.cancel());
        }
    }
}

async fn discover(
    client: &NativeClient,
    tokens: &Tokens,
    issuer: &str,
) -> Result<(String, String)> {
    let connection = client
        .connect(tokens)
        .await
        .context("无法连接 Reign 的 Route 入口")?;
    async fn core(connection: &route::Connection, op: &str, value: Value) -> Result<Value> {
        let open = Open::new(
            "core",
            1,
            op,
            Mode::Unary,
            Codec::Json,
            Protection::Transport,
            5000,
        );
        let data = connection.unary(open, value.to_string()).await?;
        Ok(serde_json::from_slice(&data)?)
    }
    let result = async {
        let profile: reign_client::Profile =
            serde_json::from_value(core(&connection, "identity.get", json!({})).await?)?;
        ensure!(
            profile.issuer == issuer && !profile.sub.is_empty(),
            "账号来源与入口不一致"
        );
        let services = core(&connection, "services.list", json!({})).await?;
        ensure!(
            services["services"]
                .as_array()
                .is_some_and(|list| list.iter().any(|v| v["service_id"] == SERVICE
                    && v["api_major"] == API
                    && v["status"] == "ready"
                    && v["operations"].as_array().is_some_and(|ops| OPERATIONS
                        .iter()
                        .all(|op| ops.iter().any(|v| v == op))))),
            "请在 Reign 服务中心启用 Rime，并授予书库读写权限"
        );
        let spaces = core(&connection, "spaces.list", json!({"service_id":SERVICE})).await?;
        let space = spaces["spaces"]
            .as_array()
            .filter(|v| v.len() == 1)
            .and_then(|v| v[0]["space_id"].as_str())
            .filter(|s| !s.is_empty())
            .context("未找到唯一的个人空间")?;
        let name = if profile.display_name.is_empty() {
            profile.username
        } else {
            format!("{} (@{})", profile.display_name, profile.username)
        };
        Ok((name, partition(issuer, &profile.sub, space)))
    }
    .await;
    connection.close();
    result
}

struct Credential {
    tokens: Tokens,
    renew_at: Instant,
    saved: Option<vault::Binding>,
    verify_identity: bool,
}
impl Credential {
    fn new(tokens: Tokens) -> Result<Self> {
        let ttl = tokens.expires_in().context("授权缺少有效期")?;
        ensure!(
            !ttl.is_zero() && ttl <= Duration::from_secs(900),
            "无效的 Reign 授权期限"
        );
        let margin = if tokens.refresh_token().is_some() {
            65
        } else {
            0
        };
        Ok(Self {
            tokens,
            saved: None,
            verify_identity: false,
            renew_at: Instant::now() + ttl.saturating_sub(Duration::from_secs(margin)),
        })
    }
}
struct Session {
    client_id: String,
    client: OnceLock<NativeClient>,
    target: Endpoint,
    tcp_only: bool,
    pairing: Option<(PathBuf, Arc<dyn Vault>)>,
    runtime: Runtime,
    credentials: Mutex<Option<Credential>>,
}

#[derive(Clone)]
pub struct SyncConfig {
    pub issuer: String,
    pub name: String,
    partition: String,
    inner: Arc<Session>,
}

impl SyncConfig {
    pub fn address(&self) -> &str {
        self.inner.target.address()
    }
    pub fn renewable(&self) -> bool {
        self.inner.credentials.lock().is_ok_and(|c| {
            c.as_ref()
                .is_some_and(|c| c.tokens.refresh_token().is_some())
        })
    }

    pub fn logout(&self) -> Result<()> {
        let session = &self.inner;
        let old = session
            .credentials
            .lock()
            .map_err(|_| anyhow::anyhow!("登录状态不可用"))?
            .take();
        if let Some(old) = old {
            let cleared = old.saved.map(|s| s.clear()).transpose();
            session
                .client()
                .and_then(|client| session.runtime.block_on(client.revoke(&old.tokens)))
                .map_err(|_| {
                    anyhow::anyhow!("已退出本机，未能撤销远端授权，请在 Reign「我的账号」中撤销")
                })?;
            cleared?;
        }
        Ok(())
    }
}

impl Session {
    // Restoring a paused account must not contact the directory or the server.
    fn client(&self) -> Result<&NativeClient> {
        if let Some(client) = self.client.get() {
            return Ok(client);
        }
        let client = match &self.target {
            Endpoint::Direct(trust) => NativeClient::new(trust.clone(), &self.client_id)?,
            Endpoint::Paired { .. } => {
                let (root, vault) = self.pairing.as_ref().context("请在本机重新配对")?;
                Device::restore(
                    &self.runtime,
                    root,
                    vault.clone(),
                    &self.client_id,
                    &self.target,
                )?
            }
        };
        let _ = self.client.set(client.tcp_only(self.tcp_only));
        self.client.get().context("无法恢复 Reign 客户端")
    }
    /// A rotated token replaces the old value while the lock is held. An
    /// ambiguous refresh leaves no reusable token. Never replay a failed write.
    fn authenticated<T>(
        &self,
        connection: Option<&route::Connection>,
        call: impl FnOnce(&Tokens) -> Result<T>,
    ) -> Result<T> {
        let mut state = self
            .credentials
            .lock()
            .map_err(|_| anyhow::anyhow!("请重新登录 Reign"))?;
        if state.as_ref().is_some_and(|c| Instant::now() >= c.renew_at) {
            let client = self.client()?;
            if let Some(binding) = state.as_ref().and_then(|c| c.saved.as_ref()) {
                binding.rotating()?;
            }
            let old = state.take().context("请重新登录 Reign")?;
            let token = old.tokens.refresh_token().context("请重新登录 Reign")?;
            let fresh = match self.runtime.block_on(client.refresh(token.secret())) {
                Ok(fresh) => fresh,
                Err(error) => {
                    if let Some(binding) = old.saved {
                        let _ = binding.clear();
                    }
                    return Err(error);
                }
            };
            let mut next = Credential::new(fresh)?;
            if let Some(mut saved) = old.saved {
                if let Err(e) = saved.renewed(&next.tokens) {
                    let _ = saved.clear();
                    let _ = self.runtime.block_on(client.revoke(&next.tokens));
                    return Err(e);
                }
                next.verify_identity = old.verify_identity;
                next.saved = Some(saved);
            }
            *state = Some(next);
            if let Some(conn) = connection {
                self.runtime
                    .block_on(client.reauthenticate(conn, &state.as_ref().unwrap().tokens))?;
            }
        }
        let current = state.as_mut().context("请重新登录 Reign")?;
        if current.verify_identity {
            let binding = current.saved.as_ref().context("请重新登录 Reign")?;
            binding.verify(self, &current.tokens)?;
            current.verify_identity = false;
        }
        let result = call(&current.tokens);
        if result
            .as_ref()
            .err()
            .and_then(|e| e.downcast_ref::<route::Code>())
            .is_some_and(|code| matches!(code, route::Code::Unauthenticated | route::Code::Revoked))
        {
            if let Some(saved) = state.take().and_then(|c| c.saved) {
                let _ = saved.clear();
            }
            anyhow::bail!("授权已失效，请重新登录 Reign");
        }
        result
    }
}

pub(crate) struct Remote {
    pub base: String,
    cfg: SyncConfig,
    connection: route::Connection,
}
impl Drop for Remote {
    fn drop(&mut self) {
        self.connection.close();
    }
}

impl Remote {
    pub fn new(cfg: &SyncConfig) -> Result<Self> {
        let s = &cfg.inner;
        let connection = s
            .authenticated(None, |tokens| {
                s.runtime.block_on(s.client()?.connect(tokens))
            })
            .context("无法连接 Reign，请检查账号入口和授权")?;
        Ok(Self {
            base: format!("reign:{}", cfg.partition),
            cfg: cfg.clone(),
            connection,
        })
    }
    pub fn raw(&self, operation: &str, bytes: Vec<u8>) -> Result<route::Bytes> {
        let s = &self.cfg.inner;
        let codec = if binary(operation) {
            Codec::Bytes
        } else {
            Codec::Json
        };
        let mut open = Open::new(
            SERVICE,
            API,
            operation,
            Mode::Unary,
            codec,
            Protection::Transport,
            60_000,
        );
        if operation == "progress.put" {
            let progress: Change<rime_protocol::Progress> = serde_json::from_slice(&bytes)?;
            open.idempotency_key = Some(progress.value.op);
        }
        s.authenticated(Some(&self.connection), |_| {
            Ok(s.runtime.block_on(self.connection.unary(open, bytes))?)
        })
    }
    pub fn request<R: DeserializeOwned>(
        &self,
        operation: &str,
        value: impl Serialize,
    ) -> Result<R> {
        Ok(serde_json::from_slice(
            &self.raw(operation, serde_json::to_vec(&value)?)?,
        )?)
    }
    pub fn change<R: DeserializeOwned>(
        &self,
        operation: &str,
        id: &str,
        value: impl Serialize,
    ) -> Result<R> {
        self.request(
            operation,
            Change {
                book: id.to_owned(),
                value,
            },
        )
    }
    pub fn catalog(&self, after: i64) -> Result<Catalog> {
        self.request("catalog.list", after)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_untrusted_addresses_and_missing_operator_pins() {
        for url in [
            "http://localhost:8780",
            "https://example.org",
            "route://user:password@localhost",
            "route://localhost/?token=secret",
            "javascript:alert(1)",
        ] {
            assert!(
                Login::start(url, &"0".repeat(64), "rime-desktop", Default::default()).is_err()
            );
        }
        assert!(
            Login::start(
                "route://example.org",
                "",
                "rime-desktop",
                Default::default()
            )
            .is_err()
        );
        assert!(
            Login::start(
                "route://example.org",
                &"0".repeat(64),
                "foreign",
                Default::default()
            )
            .is_err()
        );
    }
}

#[cfg(test)]
mod integration;
