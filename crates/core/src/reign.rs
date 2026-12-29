//! Reign is opt-in. Only an explicit request to remember this device enables
//! system credential storage. The library holds no token or login URL.
mod vault;
use anyhow::{Context, Result, ensure};
use reign_client::{
    ReignClient, TokenResponse, Tokens,
    route::{self, Codec, Mode, Open, Protection},
};
use rime_protocol::{Catalog, reign::*};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};
use tokio::runtime::Runtime;
pub use vault::Vault;

pub struct Login {
    pub url: String,
    pub code: Option<String>,
    cancel: route::CancellationToken,
    result: Mutex<Option<mpsc::Receiver<Result<SyncConfig>>>>,
}

impl Login {
    /// Begin on a worker. The SDK owns the browser PKCE callback or device polling.
    pub fn start(issuer: &str, client_id: &str, device: bool) -> Result<Self> {
        ensure!(CLIENTS.contains(&client_id), "无效的 Rime 客户端");
        let issuer = issuer.trim().trim_end_matches('/').to_owned();
        ensure!(
            issuer.len() <= 512 && !issuer.chars().any(char::is_control),
            "请输入有效的 Reign 入口地址"
        );
        let client = ReignClient::new(&issuer, client_id)?;
        let client_id = client_id.to_owned();
        let cancel = route::CancellationToken::new();
        let stop = cancel.clone();
        let (prompts, prompt) = mpsc::channel::<(String, Option<String>)>();
        let (done, result) = mpsc::channel();
        std::thread::Builder::new().name("rime-reign-login".into()).spawn(move || {
            let authorize=|| -> Result<SyncConfig> {
                let rt=tokio::runtime::Builder::new_current_thread().enable_all().build()?;
                let tokens=rt.block_on(async {
                    tokio::select! {
                        _=stop.cancelled()=>anyhow::bail!("已取消登录"),
                        result=async {
                            if device {
                                client.device_login(&SCOPES, |url, code| {
                                    let _=prompts.send((url.into(),Some(code.into())));
                                }).await
                            } else {
                                client.browser_login(&SCOPES, |url| {
                                    prompts.send((url.into(),None)).map_err(|_|anyhow::anyhow!("登录已关闭"))
                                }).await
                            }
                        }=>result
                    }
                })?;
                let info=rt.block_on(discover(&client,&tokens,&issuer));
                let (name,partition)=match info {
                    Ok(info) if !stop.is_cancelled()=>info,
                    other=>{
                        let _=rt.block_on(client.revoke(&tokens));
                        other?;
                        anyhow::bail!("已取消登录")
                    }
                };
                Ok(SyncConfig{ issuer, name, partition, inner:Arc::new(Session {
                    client_id,client, runtime:rt, credentials:Mutex::new(Some(Credential::new(tokens)?)),
                })})
            };
            if let Err(mpsc::SendError(Ok(account)))=done.send(authorize()) {
                let _=account.logout();
            }
        })?;
        let (url, code) = match prompt.recv_timeout(Duration::from_secs(25)) {
            Ok(p) => p,
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                result.recv().context("Reign 登录已关闭")??;
                anyhow::bail!("Reign 未返回授权入口");
            }
            Err(_) => {
                cancel.cancel();
                anyhow::bail!("等待 Reign 登录入口超时");
            }
        };
        Ok(Self {
            url,
            code,
            cancel,
            result: Mutex::new(Some(result)),
        })
    }

    pub fn finish(&self) -> Result<SyncConfig> {
        let rx = self
            .result
            .lock()
            .map_err(|_| anyhow::anyhow!("登录已关闭"))?
            .take()
            .context("登录请求已使用")?;
        rx.recv().context("登录已关闭")?
    }

    pub fn cancel(&self) {
        self.cancel.cancel()
    }
}

impl Drop for Login {
    fn drop(&mut self) {
        self.cancel();
    }
}

async fn discover(client: &ReignClient, tokens: &Tokens, issuer: &str) -> Result<(String, String)> {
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
            tokens.refresh_token().is_some() && ttl <= Duration::from_secs(900),
            "需要 Reign 离线访问授权"
        );
        Ok(Self {
            tokens,
            saved: None,
            verify_identity: false,
            renew_at: Instant::now() + ttl.saturating_sub(Duration::from_secs(65)),
        })
    }
}
struct Session {
    client_id: String,
    client: ReignClient,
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
                .runtime
                .block_on(session.client.revoke(&old.tokens))
                .map_err(|_| {
                    anyhow::anyhow!("已退出本机，未能撤销远端授权，请在 Reign「我的账号」中撤销")
                })?;
            cleared?;
        }
        Ok(())
    }
}

impl Session {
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
            // An unavailable portal should not discard the saved login. Only
            // consume a refresh token after a successful endpoint discovery.
            if let Some(binding) = state.as_ref().and_then(|c| c.saved.as_ref()) {
                self.runtime
                    .block_on(self.client.route_config())
                    .context("Reign 入口暂不可用")?;
                binding.rotating()?;
            }
            let old = state.take().context("请重新登录 Reign")?;
            let token = old.tokens.refresh_token().context("请重新登录 Reign")?;
            let fresh = match self.runtime.block_on(self.client.refresh(token.secret())) {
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
                    let _ = self.runtime.block_on(self.client.revoke(&next.tokens));
                    return Err(e);
                }
                next.verify_identity = old.verify_identity;
                next.saved = Some(saved);
            }
            *state = Some(next);
            if let Some(conn) = connection {
                self.runtime.block_on(
                    self.client
                        .reauthenticate(conn, &state.as_ref().unwrap().tokens),
                )?;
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
            .authenticated(None, |tokens| s.runtime.block_on(s.client.connect(tokens)))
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
    fn rejects_non_local_cleartext_and_foreign_clients() {
        for url in [
            "http://192.0.2.1:8780",
            "http://user:pass@localhost:8780",
            "http://localhost:8780/path",
            "https://example.org/?token=a",
            "javascript:alert(1)",
        ] {
            assert!(Login::start(url, "rime-desktop", false).is_err());
        }
        assert!(Login::start("https://example.org", "foreign", true).is_err());
    }
    #[test]
    fn browser_can_cancel_before_authorization() -> Result<()> {
        let login = Login::start("http://localhost:8780", "rime-desktop", false)?;
        assert!(
            login
                .url
                .starts_with("http://localhost:8780/oauth/authorize?")
        );
        assert!(login.url.contains("code_challenge_method=S256"));
        login.cancel();
        assert!(login.finish().is_err());
        Ok(())
    }
}

#[cfg(test)]
mod integration;
