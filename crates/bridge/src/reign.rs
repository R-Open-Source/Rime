//! Online only. Credentials cross the FFI boundary only in the platform vault callbacks.
use super::{MobileLibrary, Result, error};
use rime_core::{Login, SyncConfig};
use std::sync::Arc;

#[uniffi::export(callback_interface)]
pub trait AccountVault: Send + Sync {
    fn load(&self, key: String) -> Option<Vec<u8>>;
    fn save(&self, key: String, data: Vec<u8>) -> bool;
    fn erase(&self, key: String) -> bool;
}

struct MobileVault(Box<dyn AccountVault>);

impl rime_core::Vault for MobileVault {
    fn read(&self, key: &str) -> anyhow::Result<Vec<u8>> {
        self.0
            .load(key.to_owned())
            .ok_or_else(|| anyhow::anyhow!("系统凭据不可用"))
    }
    fn write(&self, key: &str, data: &[u8]) -> anyhow::Result<()> {
        anyhow::ensure!(self.0.save(key.to_owned(), data.to_vec()), "凭据写入失败");
        Ok(())
    }
    fn delete(&self, key: &str) -> anyhow::Result<()> {
        anyhow::ensure!(self.0.erase(key.to_owned()), "凭据移除失败");
        Ok(())
    }
}

#[derive(uniffi::Record)]
pub struct AccountState {
    pub account: Arc<ReignAccount>,
    pub enabled: bool,
}

fn client_id(platform: &str) -> Result<&'static str> {
    match platform {
        "ios" => Ok("rime-ios"),
        "android" => Ok("rime-android"),
        "pico" => Ok("rime-pico"),
        _ => Err(error("不支持的客户端")),
    }
}

#[uniffi::export]
pub fn restore_account(
    library: Arc<MobileLibrary>,
    platform: String,
    vault: Box<dyn AccountVault>,
) -> Result<Option<AccountState>> {
    Ok(SyncConfig::restore(
        &library.root,
        client_id(&platform)?,
        Arc::new(MobileVault(vault)),
    )
    .map_err(error)?
    .map(|(cfg, enabled)| AccountState {
        account: Arc::new(ReignAccount(cfg)),
        enabled,
    }))
}

#[derive(uniffi::Object)]
pub struct ReignLogin(Login);

#[uniffi::export]
impl ReignLogin {
    #[uniffi::constructor]
    pub fn new(issuer: String, platform: String) -> Result<Self> {
        let client = client_id(&platform)?;
        Login::start(&issuer, client, platform == "pico")
            .map(Self)
            .map_err(error)
    }
    pub fn url(&self) -> String {
        self.0.url.clone()
    }
    pub fn code(&self) -> Option<String> {
        self.0.code.clone()
    }
    pub fn cancel(&self) {
        self.0.cancel()
    }
    pub fn finish(&self) -> Result<Arc<ReignAccount>> {
        self.0
            .finish()
            .map(|cfg| Arc::new(ReignAccount(cfg)))
            .map_err(error)
    }
}

#[derive(uniffi::Object)]
pub struct ReignAccount(SyncConfig);

#[uniffi::export]
impl ReignAccount {
    pub fn name(&self) -> String {
        self.0.name.clone()
    }
    pub fn issuer(&self) -> String {
        self.0.issuer.clone()
    }
    pub fn remember(
        &self,
        library: Arc<MobileLibrary>,
        vault: Box<dyn AccountVault>,
        enabled: bool,
    ) -> Result<()> {
        self.0
            .remember(&library.root, Arc::new(MobileVault(vault)), enabled)
            .map_err(error)
    }
    pub fn forget(&self) -> Result<()> {
        self.0.forget().map_err(error)
    }
    pub fn logout(&self) -> Result<()> {
        self.0.logout().map_err(error)
    }
    pub fn sync_library(&self, library: Arc<MobileLibrary>) -> Result<String> {
        let report = library.open()?.sync(&self.0).map_err(error)?;
        serde_json::to_string(&report).map_err(error)
    }
    pub fn send_reading(&self, library: Arc<MobileLibrary>, id: String) -> Result<()> {
        library.open()?.send_reading(&self.0, &id).map_err(error)
    }
}
