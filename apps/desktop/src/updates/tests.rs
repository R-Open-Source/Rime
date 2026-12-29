use super::{CURRENT, HOUR, Preferences, Target, Updater, cache, install, tidy};
use anyhow::{Context, Result, bail};
use std::path::Path;
use std::{fs, io::Write};

#[test]
fn daily_check_can_be_disabled_and_offline_retries_back_off() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let mut prefs = Preferences::load(root);
    assert!(prefs.due(12));
    assert!(!prefs.background);
    prefs.checked = 12;
    prefs.pending = Some("v1.0.0-preview.2".into());
    prefs.save(root)?;
    assert!(!Updater::load(root).prefs.due(13));
    assert!(!prefs.due(24 * HOUR));
    assert!(prefs.due(24 * HOUR + 12));
    assert!(prefs.due(7));
    prefs.failed = true;
    assert!(!prefs.due(12 + HOUR - 1));
    assert!(prefs.due(12 + HOUR));
    prefs.automatic = false;
    prefs.save(root)?;
    assert!(!Updater::load(root).prefs.due(100 * HOUR));
    assert!(!Updater::load(root).has_update());
    fs::write(root.join("updates.json"), b"oops")?;
    assert!(Preferences::load(root).automatic);
    Ok(())
}

#[test]
fn cleanup_is_limited_to_own_expired_packages() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let dir = cache(tmp.path());
    fs::create_dir(&dir)?;
    let arch = Target::desktop().unwrap().asset();
    let old = dir.join(format!("v0.1.5-preview.1-{arch}"));
    let keep = dir.join(format!("v0.2.0-{arch}"));
    let other = dir.join(format!("my-book-{arch}"));
    for p in [&old, &keep, &other] {
        fs::write(p, b"original")?;
    }
    tidy(tmp.path(), Some(&keep));
    assert!(!old.exists() && keep.exists() && other.exists());
    Ok(())
}

#[test]
fn simulated_startup_failure_restores_previous_version() -> Result<()> {
    for ok in [false, true] {
        let parent = tempfile::tempdir()?;
        let live = parent.path().join("rime");
        let temp = tempfile::tempdir_in(parent.path())?;
        let new = temp.path().join("rime");
        fs::write(&live, b"old")?;
        fs::write(&new, b"new")?;
        let res = install::activate(&live, &new, temp, || {
            assert_eq!(fs::read(&live)?, b"new");
            assert_eq!(fs::read(&new)?, b"old");
            if !ok {
                bail!("test child did not signal readiness")
            }
            Ok(())
        });
        assert_eq!(res.is_ok(), ok);
        assert_eq!(fs::read(&live)?, if ok { b"new" } else { b"old" });
        assert!(!new.parent().unwrap().exists());
    }
    Ok(())
}

#[test]
fn only_accept_private_sibling_name() {
    assert!(install::stage_name(".rime-update-aA0123456789BCde"));
    for value in [
        "../.rime-update-0123456789abcdef",
        ".rime-update-./0123456789abcd",
        ".rime-update-0123456789abcdef/extra",
        "Rime.app",
        ".rime-update-",
    ] {
        assert!(!install::stage_name(value));
    }
}

fn linux_archive(tag: &str, replacement: &str, symlink: bool, machine: u8) -> Result<fs::File> {
    let mut zip = zip::ZipWriter::new(tempfile::tempfile()?);
    let target = Target::LinuxArm;
    zip.set_comment(format!("Rime {tag} {}", target.asset()))?;
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut data = [0u8; 64];
    data[..6].copy_from_slice(b"\x7fELF\x02\x01");
    data[18] = machine;
    for &name in install::layout(target)?.1 {
        if symlink && name == "rime" {
            zip.add_symlink(name, "../../elsewhere", options)?;
        } else {
            zip.start_file(if name == "rime" { replacement } else { name }, options)?;
            zip.write_all(&data)?;
        }
    }
    Ok(zip.finish()?)
}

#[test]
fn refuse_wrong_arch_version_paths_and_links() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let tag = "v1.0.0";
    for file in [
        linux_archive("v0.9.0", "rime", false, 183)?,
        linux_archive(tag, "rime", false, 62)?,
        linux_archive(tag, "../untrusted", false, 183)?,
        linux_archive(tag, "rime", true, 183)?,
    ] {
        let tmp = tempfile::tempdir_in(dir.path())?;
        assert!(install::unpack(file, tmp.path(), Target::LinuxArm, tag).is_err());
        assert!(!dir.path().join("untrusted").exists());
    }
    let file = linux_archive(tag, "rime", false, 183)?;
    let bin = install::unpack(file, dir.path(), Target::LinuxArm, tag)?;
    assert_eq!(bin, dir.path().join("rime"));
    assert_eq!(fs::read_dir(dir.path())?.count(), 1);
    Ok(())
}

#[test]
#[ignore = "requires a locally built Preview ZIP"]
fn packaged_reader_passes_installer_checks() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let target = Target::desktop().unwrap();
    let dir = std::env::var_os("RIME_TEST_PACKAGES").context("set RIME_TEST_PACKAGES")?;
    let file = fs::File::open(Path::new(&dir).join(target.asset()))?;
    let app = install::unpack(file, tmp.path(), target, CURRENT)?;
    #[cfg(target_os = "macos")]
    assert!(install::check_bundle(&app, CURRENT)? > 0);
    #[cfg(not(target_os = "macos"))]
    assert!(app.is_file());
    #[cfg(target_os = "macos")]
    let app = app.join("Contents/MacOS/Rime");
    let result = std::process::Command::new(app).arg("--edition").output()?;
    assert!(result.status.success());
    assert_eq!(
        String::from_utf8(result.stdout)?.trim(),
        if cfg!(feature = "online") {
            "online"
        } else {
            "offline"
        }
    );
    Ok(())
}
