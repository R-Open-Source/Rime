//! Validate a release attachment with Reign's actual package verifier. The
//! public key is pinned in source and never read from the downloaded bundle.
use anyhow::{Context, Result, ensure};
use std::{env, fs};

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Registrations {
    clients: Vec<reign_package::Client>,
}

fn main() -> Result<()> {
    let mut args = env::args().skip(1);
    let platform = args.next().context("expected platform")?;
    let path = args.next().context("expected signed package")?;
    let data = fs::read(&path)?;
    let key = include_str!("../publisher.pub").trim().to_owned();
    let package = reign_package::unpack(&data, &[key])?;
    let info = &package.info;
    let clients: Registrations = toml::from_str(include_str!("../clients.toml"))?;
    ensure!(
        info.id() == "rime" && info.platform == platform,
        "Wrong service or architecture"
    );
    ensure!(
        !platform.starts_with("linux-") || !info.requires_loader,
        "Static Linux binary required"
    );
    ensure!(
        info.manifest_sha256 == reign_package::hash(include_bytes!("../service.toml"))
            && info.clients == clients.clients,
        "Service or native client manifest mismatch"
    );
    if let Some(binary) = args.next() {
        ensure!(
            fs::read(binary)? == package.executable,
            "Signed binary differs from build"
        );
    }
    println!(
        "Verified {} {} {} {}",
        info.id(),
        info.manifest.release,
        info.platform,
        info.executable_sha256
    );
    Ok(())
}
