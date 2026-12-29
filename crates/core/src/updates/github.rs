use super::{Asset, Release, Target, Update, select};
use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::Duration,
};
use url::Url;

const API: &str = "https://api.github.com/repos/R-Open-Source/Rime/releases";
const JSON: &str = "application/vnd.github+json";
const BINARY: &str = "application/octet-stream";

// Finder-launched apps do not inherit terminal proxy settings. During a
// failed direct download, the regular github.com URL can use the user's
// configured macOS loopback HTTPS proxy. TLS and host checks still apply.
#[cfg(target_os = "macos")]
fn system_proxy() -> Option<ureq::Proxy> {
    if std::env::var_os("NO_PROXY").is_some() || std::env::var_os("no_proxy").is_some() {
        return None;
    }
    let command = std::process::Command::new("/usr/sbin/scutil")
        .arg("--proxy")
        .output()
        .ok()?;
    let text = std::str::from_utf8(&command.stdout).ok()?;
    let field = |name: &str| {
        text.lines().find_map(|line| {
            let (k, v) = line.trim().split_once(" : ")?;
            (k == name).then_some(v)
        })
    };
    let host = field("HTTPSProxy")?;
    if field("HTTPSEnable")? != "1" || !host.parse::<std::net::Ipv4Addr>().ok()?.is_loopback() {
        return None;
    }
    let port = field("HTTPSPort")?.parse::<u16>().ok()?;
    ureq::Proxy::builder(ureq::ProxyProtocol::Http)
        .host(host)
        .port(port)
        .build()
        .ok()
}

fn agent(timeout: u64, ipv4_retry: bool, fallback: bool) -> ureq::Agent {
    use ureq::config::IpFamily;
    let proxy = ureq::Proxy::try_from_env().or_else(|| {
        #[cfg(target_os = "macos")]
        if fallback {
            return system_proxy();
        }
        #[cfg(not(target_os = "macos"))]
        let _ = fallback;
        None
    });
    ureq::Agent::config_builder()
        .proxy(proxy)
        .ip_family(if ipv4_retry {
            IpFamily::Ipv4Only
        } else {
            IpFamily::Any
        })
        .user_agent("Rime-Update")
        .https_only(true)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(timeout)))
        .timeout_connect(Some(Duration::from_secs(9)))
        .timeout_per_read(Some(Duration::from_secs(30)))
        .build()
        .into()
}

fn retry_message(headers: &ureq::http::HeaderMap, now: u64) -> String {
    let value = |name: &str| -> Option<u64> { headers.get(name)?.to_str().ok()?.parse().ok() };
    let delay = value("retry-after").or_else(|| value("x-ratelimit-reset")?.checked_sub(now));
    if let Some(seconds @ 1..=86_400) = delay {
        format!(
            "GitHub 请求已达上限，约 {} 分钟后可重试",
            seconds.div_ceil(60)
        )
    } else {
        "GitHub 暂时限制了请求，请稍后再试".into()
    }
}

fn request(
    client: &ureq::Agent,
    url: &str,
    accept: &str,
) -> Result<ureq::http::Response<ureq::Body>> {
    let get = |agent: &ureq::Agent| agent.get(url).header("Accept", accept).call();
    let response = get(client)
        .or_else(|_| get(&agent(25, true, true)))
        .map_err(|_| anyhow::anyhow!("无法连接 GitHub，请检查网络后重试"))?;
    match response.status().as_u16() {
        403 | 429 => {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            bail!(retry_message(response.headers(), now))
        }
        _ => Ok(response),
    }
}

/// GitHub's /latest does not include previews. Never assume the first item
/// in the catalog is the newest release for this specific platform.
pub fn check(installed: &str, previews: bool, target: Target) -> Result<Option<Update>> {
    let client = agent(25, false, false);
    let mut response = request(&client, &format!("{API}?per_page=30"), JSON)?;
    ensure!(response.status().as_u16() == 200, "GitHub 发布列表暂不可用");
    let mut catalog: Vec<Release> = response
        .body_mut()
        .with_config()
        .limit(4 << 20)
        .read_json()
        .context("GitHub 发布列表不完整")?;
    if catalog.len() == 30 && !catalog.iter().any(|r| !r.draft && !r.prerelease) {
        let mut stable = request(&client, &format!("{API}/latest"), JSON)?;
        match stable.status().as_u16() {
            200 => catalog.push(
                stable
                    .body_mut()
                    .with_config()
                    .limit(512 << 10)
                    .read_json()?,
            ),
            404 => (),
            _ => bail!("GitHub 正式版本暂不可用"),
        }
    }
    select(catalog, installed, previews, target)
}

fn redirect(location: &str) -> Result<Url> {
    let u = Url::parse(location)?;
    ensure!(
        u.scheme() == "https"
            && u.username().is_empty()
            && u.password().is_none()
            && u.port().is_none()
            && u.fragment().is_none()
            && matches!(
                u.host_str(),
                Some("release-assets.githubusercontent.com" | "objects.githubusercontent.com")
            ),
        "拒绝非 GitHub 下载地址"
    );
    Ok(u)
}

fn fetch(
    asset: &Asset,
    mut progress: impl FnMut(u64) -> bool,
    mut output: impl Write,
) -> Result<()> {
    // The public asset API and the repository download link reach the same
    // asset. Only follow redirects to GitHub's release storage.
    let api = format!("{API}/assets/{}", asset.id);
    let mut received = 0u64;
    let mut hash = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut last = anyhow::anyhow!("GitHub 下载未完成");
    let mut retry_cdn = None;
    for attempt in 0..4 {
        ensure!(progress(received), "已取消下载");
        // A stalled IPv6 route can exhaust the connect budget on a dual
        // stack network. Retry once over IPv4 without changing TLS or DNS.
        // Start with a normal release URL, saving the anonymous API quota
        // for checks. A retry can reuse the same signed CDN redirect.
        let client = agent(15 * 60, attempt == 1, attempt == 1);
        let mut url = match attempt {
            0 | 1 => asset.browser_download_url.clone(),
            2 => retry_cdn.take().unwrap_or_else(|| api.clone()),
            _ => api.clone(),
        };
        let mut response = None;
        for _ in 0..4 {
            let mut req = client.get(&url).header("Accept", BINARY);
            if received != 0 {
                req = req.header("Range", format!("bytes={received}-"));
            }
            let resp = match req.call() {
                Ok(resp) => resp,
                Err(error) => {
                    last = if matches!(error, ureq::Error::Timeout(_)) {
                        anyhow::anyhow!("连接 GitHub 下载服务超时，请重试")
                    } else {
                        anyhow::anyhow!("无法连接 GitHub 下载服务，请检查网络")
                    };
                    break;
                }
            };
            match resp.status().as_u16() {
                301 | 302 | 303 | 307 | 308 => {
                    let location = resp
                        .headers()
                        .get("Location")
                        .context("缺少下载地址")?
                        .to_str()?;
                    url = redirect(location)?.into();
                    retry_cdn = Some(url.clone());
                }
                200 if received == 0 => {
                    response = Some(resp);
                    break;
                }
                206 if received > 0 => {
                    let range = format!("bytes {received}-{}/{}", asset.size - 1, asset.size);
                    ensure!(
                        resp.headers()
                            .get("Content-Range")
                            .and_then(|h| h.to_str().ok())
                            == Some(&range),
                        "续传位置不一致，请重新下载"
                    );
                    response = Some(resp);
                    break;
                }
                code => {
                    last = anyhow::anyhow!("GitHub 下载未完成（HTTP {code}）");
                    break;
                }
            }
        }
        let Some(resp) = response else { continue };
        let mut input = resp.into_body().into_reader();
        loop {
            ensure!(progress(received), "已取消下载");
            let n = match input.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(_) => {
                    last = anyhow::anyhow!("下载中断，请检查网络后重试");
                    break;
                }
            };
            ensure!(received + n as u64 <= asset.size, "安装包超出声明大小");
            output
                .write_all(&buf[..n])
                .context("无法写入更新缓存，请检查磁盘空间")?;
            hash.update(&buf[..n]);
            received += n as u64;
        }
        if received == asset.size {
            ensure!(
                format!("{:x}", hash.finalize()) == asset.hash(),
                "文件校验失败，请重新下载"
            );
            ensure!(progress(received), "已取消下载");
            return Ok(());
        }
    }
    Err(last)
}

fn verify_list(bytes: &[u8], asset: &Asset) -> Result<()> {
    let mut hashes = std::str::from_utf8(bytes)?
        .lines()
        .filter_map(|line| line.split_once("  "))
        .filter_map(|(sum, name)| (name == asset.name).then_some(sum));
    ensure!(
        hashes.next() == Some(asset.hash()) && hashes.next().is_none(),
        "发布清单与安装包不一致"
    );
    Ok(())
}

impl Update {
    /// An open handle keeps verification and extraction on the same file.
    pub fn verified_file(&self, cache: &Path) -> Result<File> {
        let path = self.path(cache);
        let meta = fs::symlink_metadata(&path)?;
        ensure!(
            meta.is_file() && meta.len() == self.size(),
            "安装包缺失或不完整"
        );
        let mut file = File::open(path)?;
        let mut hash = Sha256::new();
        let read = std::io::copy(&mut (&mut file).take(self.size() + 1), &mut hash)?;
        ensure!(
            read == self.size() && format!("{:x}", hash.finalize()) == self.package.hash(),
            "更新包已变化，请重新下载"
        );
        file.seek(SeekFrom::Start(0))?;
        Ok(file)
    }

    fn verify_manifest(&self, mut progress: impl FnMut(u64) -> bool) -> Result<()> {
        let mut sums = Vec::new();
        fetch(&self.sums, |_| progress(0), &mut sums)?;
        verify_list(&sums, &self.package)
    }

    /// A file name alone is not a receipt. A new session validates the
    /// manifest belonging to the current release before offering to restart.
    pub fn cached(&self, cache: &Path) -> Result<bool> {
        if self.verified_file(cache).is_err() {
            return Ok(false);
        }
        self.verify_manifest(|_| true)?;
        Ok(true)
    }

    pub fn download(&self, cache: &Path, mut progress: impl FnMut(u64) -> bool) -> Result<PathBuf> {
        ensure!(progress(0), "已取消下载");
        self.verify_manifest(&mut progress)?;
        fs::create_dir_all(cache).context("无法创建更新缓存")?;
        ensure!(fs::symlink_metadata(cache)?.is_dir(), "无效的更新缓存目录");
        let path = self.path(cache);
        if self.verified_file(cache).is_ok() {
            ensure!(progress(self.size()), "已取消下载");
            return Ok(path);
        }
        let mut file = tempfile::Builder::new()
            .prefix(".rime-fetch-")
            .tempfile_in(cache)?;
        fetch(&self.package, &mut progress, &mut file)?;
        file.as_file().sync_all()?;
        ensure!(progress(self.size()), "已取消下载");
        file.persist(&path).context("无法保存更新包")?;
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_limit_shows_a_bounded_wait_without_repeated_requests() {
        let mut headers = ureq::http::HeaderMap::new();
        headers.insert("x-ratelimit-reset", "181".parse().unwrap());
        assert!(retry_message(&headers, 120).contains("2 分钟"));
        assert!(!retry_message(&headers, 200).contains("分钟"));
        headers.insert("retry-after", "27".parse().unwrap());
        assert!(retry_message(&headers, 120).contains("1 分钟"));
    }

    #[test]
    fn only_github_https_redirects() {
        assert!(redirect("https://release-assets.githubusercontent.com/asset?stamp=1").is_ok());
        for location in [
            "http://objects.githubusercontent.com/asset",
            "https://objects.githubusercontent.com.evil.invalid/",
            "https://example.com@objects.githubusercontent.com/",
            "https://127.0.0.1/",
            "https://release-assets.githubusercontent.com:8443/a",
        ] {
            assert!(redirect(location).is_err());
        }
    }

    #[test]
    fn require_exactly_one_matching_checksum() -> Result<()> {
        let a = super::super::tests::asset("v0.1.5-preview.1", "Rime-linux-aarch64.zip", b"sample");
        let row = format!("{}  {}\n", a.hash(), a.name);
        verify_list(row.as_bytes(), &a)?;
        assert!(verify_list((row.clone() + &row).as_bytes(), &a).is_err());
        assert!(verify_list(row.replace("Rime-", "rime-server-").as_bytes(), &a).is_err());
        Ok(())
    }
}
