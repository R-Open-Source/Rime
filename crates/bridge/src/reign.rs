//! Only present in Online builds. Native UI receives opaque handles, never tokens.
use super::{MobileLibrary, Result, error};
use rime_core::{Login, SyncConfig};
use std::sync::Arc;

#[derive(uniffi::Object)]
pub struct ReignLogin(Login);

#[uniffi::export]
impl ReignLogin {
    #[uniffi::constructor]
    pub fn new(issuer: String, platform: String) -> Result<Self> {
        let client = match platform.as_str() {
            "ios" => "rime-ios",
            "android" => "rime-android",
            "pico" => "rime-pico",
            _ => return Err(error("不支持的客户端")),
        };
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
