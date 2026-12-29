use super::*;

pub(super) fn asset(tag: &str, name: &str, bytes: &[u8]) -> Asset {
    Asset {
        name: name.to_owned(),
        id: 19,
        state: "uploaded".into(),
        size: bytes.len() as u64,
        digest: Some(format!("sha256:{}", rime_protocol::digest(bytes))),
        browser_download_url: format!("{RELEASES}/download/{tag}/{name}"),
    }
}

fn item(tag: &str) -> Release {
    Release {
        tag_name: tag.to_owned(),
        draft: false,
        prerelease: tag.contains("-preview."),
        assets: vec![
            asset(tag, Target::MacArm.asset(), b"12345"),
            asset(tag, "SHA256SUMS", b"list"),
        ],
    }
}

#[test]
fn choose_highest_compatible_semantic_version() -> Result<()> {
    let catalog = || {
        vec![
            item("v0.9.0-preview.10"),
            item("v0.9.0-preview.2"),
            item("v0.8.0"),
            item("v0.7.11"),
        ]
    };
    let target = Target::MacArm;
    assert_eq!(
        select(catalog(), "v0.9.0-preview.3", true, target)?
            .unwrap()
            .tag(),
        "v0.9.0-preview.10"
    );
    assert_eq!(
        select(catalog(), "v0.7.11", false, target)?.unwrap().tag(),
        "v0.8.0"
    );
    assert!(select(catalog(), "v0.9.0", true, target)?.is_none());
    assert!(select(catalog(), "v0.9.0-preview.10", true, target)?.is_none());
    assert!(select(catalog(), "v0.7.11", true, Target::MacIntel)?.is_none());
    assert!(select(vec![item("v0.9.0")], "v0.9.0-preview.13", true, target)?.is_some());
    for bad in [
        "v1.0.0-preview.0",
        "v1.0.0-beta.2",
        "v01.0.0",
        "v1.0.0-preview.1/../x",
        "v1.0.0-rc.1",
        "v1.0",
        "v1.0.0+build",
        "v1.2.3\n",
        "1.2.3",
    ] {
        assert!(Version::parse(bad).is_none(), "{bad}");
    }
    Ok(())
}

#[test]
fn never_mix_server_packages_drafts_or_channels() -> Result<()> {
    let tag = "v0.9.1";
    let mut draft = item(tag);
    draft.draft = true;
    let mut wrong = item(tag);
    wrong.prerelease = true;
    let mut server = item(tag);
    server.assets[0] = asset(tag, "rime-server-macos-aarch64.zip", b"ignore");
    assert!(select(vec![draft, wrong, server], "v0.7.0", true, Target::MacArm)?.is_none());
    for target in [
        Target::MacArm,
        Target::MacIntel,
        Target::LinuxArm,
        Target::LinuxIntel,
        Target::WindowsIntel,
        Target::Android,
        Target::Pico,
    ] {
        let mut r = item(tag);
        r.assets[0] = asset(tag, target.asset(), b"123");
        assert_eq!(
            select(vec![r], "v0.9.0", true, target)?.unwrap().filename(),
            target.asset()
        );
    }
    Ok(())
}

#[test]
fn reject_ambiguous_untrusted_or_incomplete_assets() {
    for i in 0..8 {
        let mut r = item("v1.0.0");
        match i {
            0 => r.assets[0].digest = None,
            1 => r.assets[0].size = 1 << 32,
            2 => r.assets[1].browser_download_url = "https://somewhere.invalid/checks".into(),
            3 => r.assets[0].state = "pending".into(),
            4 => r.assets[0].browser_download_url.push_str("?override"),
            5 => {
                r.assets.pop();
            }
            6 => r.assets.push(r.assets[0].clone()),
            _ => r.assets[1].digest = Some("sha256:abc".into()),
        }
        assert!(
            select(vec![r], "v0.7.0", true, Target::MacArm).is_err(),
            "{i}"
        );
    }
}

#[test]
fn cache_is_verified_and_cancel_is_respected() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let update = select(vec![item("v1.0.0")], "v0.9.0", false, Target::MacArm)?.unwrap();
    let p = update.path(tmp.path());
    std::fs::write(&p, b"12345")?;
    update.verified_file(tmp.path())?;
    std::fs::write(&p, b"23456")?;
    assert!(update.verified_file(tmp.path()).is_err());
    assert!(update.download(tmp.path(), |_| false).is_err());
    #[cfg(unix)]
    {
        std::fs::rename(&p, tmp.path().join("other"))?;
        std::os::unix::fs::symlink("other", &p)?;
        assert!(update.verified_file(tmp.path()).is_err());
    }
    Ok(())
}

/// Optional smoke test uses a real public asset, never the user's installation.
#[test]
#[ignore = "uses the public GitHub API"]
fn public_preview_download() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let update = check("v0.1.3-preview.1", true, Target::desktop().unwrap())?
        .context("No suitable public preview")?;
    println!(
        "Downloading {} ({}), {} bytes",
        update.filename(),
        update.tag(),
        update.size()
    );
    let mut last = 0;
    update.download(tmp.path(), |received| {
        assert!(received >= last && received <= update.size());
        last = received;
        true
    })?;
    assert_eq!(last, update.size());
    let archive = zip::ZipArchive::new(update.verified_file(tmp.path())?)?;
    let names = archive
        .file_names()
        .collect::<std::result::Result<Vec<_>, _>>()?;
    assert!(names.iter().any(|f| f == "LICENSE"));
    assert!(names.iter().all(|f| !f.contains("rime-server")));
    Ok(())
}
