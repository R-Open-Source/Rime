//! Direct-download builds only. Catalogs, assets and checksums come from
//! one public GitHub repository. No library connection or access token is used.
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::path::{Path, PathBuf};

mod github;
pub use github::check;

pub const RELEASES: &str = "https://github.com/R-Open-Source/Rime/releases";
pub const CURRENT: &str = match option_env!("RIME_RELEASE_TAG") {
    Some(tag) => tag,
    None => include_str!("../../PREVIEW").trim_ascii(),
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    MacArm,
    MacIntel,
    LinuxArm,
    LinuxIntel,
    WindowsIntel,
    Android,
    Pico,
}

impl Target {
    pub fn desktop() -> Option<Self> {
        Some(match (std::env::consts::OS, std::env::consts::ARCH) {
            ("macos", "aarch64") => Self::MacArm,
            ("macos", "x86_64") => Self::MacIntel,
            ("linux", "aarch64") => Self::LinuxArm,
            ("linux", "x86_64") => Self::LinuxIntel,
            ("windows", "x86_64") => Self::WindowsIntel,
            _ => return None,
        })
    }
    pub fn asset(self) -> &'static str {
        #[cfg(feature = "online")]
        match self {
            Self::MacArm => "Rime-macos-aarch64.zip",
            Self::MacIntel => "Rime-macos-x86_64.zip",
            Self::LinuxArm => "Rime-linux-aarch64.zip",
            Self::LinuxIntel => "Rime-linux-x86_64.zip",
            Self::WindowsIntel => "Rime-windows-x86_64.zip",
            Self::Android => "Rime-Android-arm64.apk",
            Self::Pico => "Rime-PICO-Space-Pro-arm64.apk",
        }
        #[cfg(not(feature = "online"))]
        match self {
            Self::MacArm => "Rime-Offline-macos-aarch64.zip",
            Self::MacIntel => "Rime-Offline-macos-x86_64.zip",
            Self::LinuxArm => "Rime-Offline-linux-aarch64.zip",
            Self::LinuxIntel => "Rime-Offline-linux-x86_64.zip",
            Self::WindowsIntel => "Rime-Offline-windows-x86_64.zip",
            Self::Android => "Rime-Offline-Android-arm64.apk",
            Self::Pico => "Rime-Offline-PICO-Space-Pro-arm64.apk",
        }
    }
}

// Only two channels are published by this project. A final release
// sorts after every preview of that version, including preview.10.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Channel {
    Preview(u32),
    Stable,
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Version(u32, u32, u32, Channel);

impl Version {
    fn parse(tag: &str) -> Option<Self> {
        fn number(s: &str) -> Option<u32> {
            let n: u32 = s.parse().ok()?;
            (n.to_string() == s).then_some(n)
        }
        let version = tag.strip_prefix('v')?;
        let (version, channel) = match version.split_once("-preview.") {
            Some((v, ordinal)) => {
                let n = number(ordinal)?;
                if n == 0 {
                    return None;
                }
                (v, Channel::Preview(n))
            }
            None => (version, Channel::Stable),
        };
        let mut parts = version.split('.');
        let v = Self(
            number(parts.next()?)?,
            number(parts.next()?)?,
            number(parts.next()?)?,
            channel,
        );
        parts.next().is_none().then_some(v)
    }
}

pub fn valid_tag(tag: &str) -> bool {
    Version::parse(tag).is_some()
}

pub fn preview_build() -> bool {
    CURRENT.contains("-preview.")
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Clone, Debug, Deserialize)]
struct Asset {
    name: String,
    id: u64,
    state: String,
    size: u64,
    digest: Option<String>,
    browser_download_url: String,
}

impl Asset {
    fn validate(&self, tag: &str, limit: u64) -> Result<()> {
        ensure!(
            self.state == "uploaded" && self.id != 0 && (1..=limit).contains(&self.size),
            "安装包未上传完毕或大小异常"
        );
        ensure!(
            self.browser_download_url == format!("{RELEASES}/download/{tag}/{}", self.name),
            "下载地址不属于此版本"
        );
        ensure!(
            rime_protocol::valid_id(self.hash()),
            "GitHub 未提供有效的 SHA-256"
        );
        Ok(())
    }

    fn hash(&self) -> &str {
        self.digest
            .as_deref()
            .and_then(|d| d.strip_prefix("sha256:"))
            .unwrap_or("")
    }
}

// Construction is private. Only an authenticated HTTPS catalog can produce a
// candidate. Persist the verified archive, never a user-editable download URL.
#[derive(Debug, Clone)]
pub struct Update {
    tag: String,
    package: Asset,
    sums: Asset,
}

impl Update {
    pub fn tag(&self) -> &str {
        &self.tag
    }
    pub fn size(&self) -> u64 {
        self.package.size
    }
    pub fn page(&self) -> String {
        format!("{RELEASES}/tag/{}", self.tag)
    }
    pub fn filename(&self) -> &str {
        &self.package.name
    }
    pub fn path(&self, cache: &Path) -> PathBuf {
        cache.join(format!("{}-{}", self.tag, self.filename()))
    }
}

fn select(
    entries: Vec<Release>,
    installed: &str,
    previews: bool,
    target: Target,
) -> Result<Option<Update>> {
    let current = Version::parse(installed).context("无法识别当前版本")?;
    let chosen = entries
        .into_iter()
        .filter_map(|r| {
            let v = Version::parse(&r.tag_name)?;
            let preview = matches!(v.3, Channel::Preview(_));
            if r.draft
                || r.prerelease != preview
                || (preview && !previews)
                || v <= current
                || !r.assets.iter().any(|a| a.name == target.asset())
            {
                return None;
            }
            Some((v, r))
        })
        .max_by(|a, b| a.0.cmp(&b.0));
    let Some((_, release)) = chosen else {
        return Ok(None);
    };
    let find = |name: &str, limit| -> Result<Asset> {
        let mut matches = release.assets.iter().filter(|a| a.name == name);
        let asset = matches.next().context("发布包缺少校验文件")?;
        ensure!(matches.next().is_none(), "发布包中存在重名文件");
        asset.validate(&release.tag_name, limit)?;
        Ok(asset.clone())
    };
    let package = find(target.asset(), 128 << 20)?;
    let sums = find("SHA256SUMS", 64 << 10)?;
    Ok(Some(Update {
        tag: release.tag_name,
        package,
        sums,
    }))
}

#[cfg(test)]
mod tests;
