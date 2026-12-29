//! Small, in-process updater for portable GitHub builds. No scripts, admin
//! rights, custom update hosts or commands from the network.
use anyhow::{Context, Result, bail, ensure};
use rime_core::updates::{CURRENT, Target, Update};
use std::{
    env,
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const STAGE: &str = "RIME_UPDATE_STAGE";
const RESUME: &str = "RIME_UPDATE_BOOK";
const PREFIX: &str = ".rime-update-";
#[cfg(target_os = "macos")]
const MAC_EXE: &str = "Contents/MacOS/Rime";

pub(super) fn layout(target: Target) -> Result<(&'static str, &'static [&'static str])> {
    Ok(match target {
        Target::MacArm | Target::MacIntel => (
            "Rime.app/Contents/MacOS/Rime",
            &[
                "LICENSE",
                "Rime.app/Contents/Info.plist",
                "Rime.app/Contents/MacOS/Rime",
                "Rime.app/Contents/Resources/Rime.icns",
                "Rime.app/Contents/_CodeSignature/CodeResources",
            ],
        ),
        Target::LinuxArm | Target::LinuxIntel => (
            "rime",
            &[
                "LICENSE",
                "rime",
                "share/icons/hicolor/256x256/apps/io.github.ayasukaran.rread.png",
                "share/applications/io.github.ayasukaran.rread.desktop",
            ],
        ),
        Target::WindowsIntel => ("rime.exe", &["LICENSE", "rime.exe"]),
        _ => bail!("不支持的桌面平台"),
    })
}

fn validate_executable(path: &Path, target: Target) -> Result<()> {
    let mut file = File::open(path)?;
    let mut header = [0u8; 64];
    file.read_exact(&mut header)?;
    let valid = match target {
        Target::LinuxArm | Target::LinuxIntel => {
            let machine = if target == Target::LinuxArm { 183 } else { 62 };
            &header[..6] == b"\x7fELF\x02\x01" && header[18..20] == [machine, 0]
        }
        Target::WindowsIntel => {
            let mut pe = [0u8; 94];
            let offset = u32::from_le_bytes(header[60..].try_into()?);
            file.seek(SeekFrom::Start(offset.into()))?;
            file.read_exact(&mut pe)?;
            &header[..2] == b"MZ" && pe[..6] == *b"PE\x00\x00\x64\x86" && pe[92..94] == [2, 0]
        }
        Target::MacArm | Target::MacIntel => {
            let machine = if target == Target::MacArm { 12 } else { 7 };
            header[..4] == [0xcf, 0xfa, 0xed, 0xfe] && header[4..8] == [machine, 0, 0, 1]
        }
        _ => false,
    };
    ensure!(valid, "程序架构不匹配，已停止更新");
    Ok(())
}

pub(super) fn unpack(file: File, dir: &Path, target: Target, tag: &str) -> Result<PathBuf> {
    let (exe, expected) = layout(target)?;
    let mut archive = zip::ZipArchive::new(file)?;
    ensure!(
        archive.comment() == format!("Rime {tag} {}", target.asset()).as_bytes(),
        "压缩包版本与发布标签不符"
    );
    let mut remaining = expected.to_vec();
    ensure!(archive.len() == remaining.len(), "安装包内容不符合预期");
    let mut budget = 192u64 << 20;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        ensure!(
            entry.is_file() && !entry.encrypted() && entry.size() > 0 && entry.size() <= budget,
            "无效的安装包文件"
        );
        let ix = remaining
            .iter()
            .position(|name| name.as_bytes() == entry.name_raw())
            .context("安装包中含未知文件")?;
        // No path supplied by the ZIP is ever used to create files.
        let path = remaining.swap_remove(ix);
        budget -= entry.size();
        if path != exe && !path.starts_with("Rime.app/") {
            continue;
        }
        let dest = dir.join(path);
        fs::create_dir_all(dest.parent().unwrap())?;
        let mut out = File::create_new(&dest)?;
        let size = entry.size();
        ensure!(
            std::io::copy(&mut (&mut entry).take(size + 1), &mut out)? == size,
            "解压后的大小异常"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            out.set_permissions(fs::Permissions::from_mode(if path == exe {
                0o755
            } else {
                0o644
            }))?;
        }
        out.sync_all()?;
    }
    let binary = dir.join(exe);
    validate_executable(&binary, target)?;
    if matches!(target, Target::MacArm | Target::MacIntel) {
        Ok(dir.join("Rime.app"))
    } else {
        Ok(binary)
    }
}

#[cfg(target_os = "macos")]
fn mac_info(app: &Path, field: &str) -> Result<String> {
    let response = Command::new("/usr/bin/plutil")
        .args(["-extract", field, "raw"])
        .arg(app.join("Contents/Info.plist"))
        .output()?;
    ensure!(response.status.success(), "缺少应用版本信息");
    Ok(String::from_utf8(response.stdout)?.trim().into())
}

#[cfg(target_os = "macos")]
pub(super) fn check_bundle(app: &Path, tag: &str) -> Result<u64> {
    ensure!(
        mac_info(app, "CFBundleIdentifier")? == "io.github.ayasukaran.rread"
            && mac_info(app, "CFBundleExecutable")? == "Rime"
            && mac_info(app, "CFBundleShortVersionString")?
                == tag.trim_start_matches('v').split('-').next().unwrap()
            && mac_info(app, "RimeReleaseTag")? == tag,
        "应用标识或版本不匹配"
    );
    let checked = Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(app)
        .output()?;
    ensure!(checked.status.success(), "Mac 应用签名校验失败");
    // Never replace a Developer ID or Store build with an ad hoc Preview.
    let identity = Command::new("/usr/bin/codesign")
        .args(["-dv", "--verbose=2"])
        .arg(app)
        .output()?;
    ensure!(
        identity.status.success()
            && String::from_utf8_lossy(&identity.stderr)
                .lines()
                .any(|l| l == "Signature=adhoc"),
        "此签名类型请使用原有更新渠道"
    );
    Ok(mac_info(app, "CFBundleVersion")?.parse()?)
}

fn installed(exe: &Path) -> Result<&Path> {
    #[cfg(target_os = "macos")]
    {
        let app = exe.ancestors().nth(3).context("找不到应用目录")?;
        ensure!(
            app.extension().is_some_and(|e| e == "app") && exe == app.join(MAC_EXE),
            "此程序未打包为 Rime.app"
        );
        Ok(app)
    }
    #[cfg(not(target_os = "macos"))]
    {
        ensure!(
            exe.is_absolute()
                && exe
                    .file_name()
                    .is_some_and(|n| n.eq_ignore_ascii_case(std::ffi::OsStr::new(
                        if cfg!(windows) { "rime.exe" } else { "rime" }
                    ))),
            "请使用解压后的 Rime 程序"
        );
        Ok(exe)
    }
}

// Exchange whole bundles on macOS. Linux also supports atomic exchange, so a
// complete rollback copy remains in our staging directory until startup.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn swap(live: &Path, new: &Path) -> Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let a = CString::new(live.as_os_str().as_bytes())?;
    let b = CString::new(new.as_os_str().as_bytes())?;
    // SAFETY: the two NUL-terminated paths live through this call. They
    // refer to the running app and a private sibling on the same volume.
    let rc = unsafe {
        #[cfg(target_os = "macos")]
        {
            libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP)
        }
        #[cfg(target_os = "linux")]
        {
            libc::renameat2(
                libc::AT_FDCWD,
                a.as_ptr(),
                libc::AT_FDCWD,
                b.as_ptr(),
                libc::RENAME_EXCHANGE,
            )
        }
    };
    if rc != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

#[cfg(windows)]
fn swap(live: &Path, new: &Path) -> Result<()> {
    // Windows permits renaming an in-use image, but deleting it has to
    // wait until the old process exits. Undo every incomplete rename.
    let aside = new.with_file_name("previous.exe");
    fs::rename(live, &aside)?;
    if let Err(error) = fs::rename(new, live) {
        fs::rename(&aside, live)?;
        return Err(error.into());
    }
    if let Err(error) = fs::rename(&aside, new) {
        fs::rename(live, new)?;
        fs::rename(aside, live)?;
        return Err(error.into());
    }
    Ok(())
}

pub(super) fn stage_name(value: &str) -> bool {
    value
        .strip_prefix(PREFIX)
        .is_some_and(|s| s.len() == 16 && s.bytes().all(|b| b.is_ascii_alphanumeric()))
}

/// The restarted process signals the old window only once a new GPUI window
/// is ready. It never accepts an arbitrary target, path or executable.
pub(super) fn startup(exe: &Path) -> Option<String> {
    let stage = env::var(STAGE).ok()?;
    if !stage_name(&stage) {
        return None;
    }
    let dir = installed(exe).ok()?.parent()?.join(&stage);
    if !dir.symlink_metadata().ok()?.is_dir() {
        return None;
    }
    let mut receipt = File::create_new(dir.join("ready")).ok()?;
    receipt.write_all(CURRENT.as_bytes()).ok()?;
    drop(receipt);
    #[cfg(windows)]
    std::thread::spawn(move || {
        // On Windows the previous image may still be mapped on the first
        // attempts. Remove only the old executable in the private stage.
        for _ in 0..120 {
            std::thread::sleep(Duration::from_millis(250));
            let old = dir.join("rime.exe");
            if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) || !old.exists() {
                break;
            }
            if fs::remove_file(&old).is_ok() {
                let _ = fs::remove_dir(&dir);
                break;
            }
        }
    });
    Some(stage)
}

pub(super) fn restarting() -> bool {
    env::var(STAGE).is_ok_and(|v| stage_name(&v))
}

pub(super) fn resume_book() -> Option<String> {
    env::var(RESUME)
        .ok()
        .filter(|id| id.len() == 64 && id.bytes().all(|c| c.is_ascii_hexdigit()))
}

fn relaunch(exe: &Path, dir: &Path, tag: &str, book: Option<&str>) -> Result<()> {
    let mut command = Command::new(exe);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    command
        .env(STAGE, dir.file_name().unwrap())
        .env_remove(RESUME)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(id) = book {
        command.env(RESUME, id);
    }
    let mut child = command.spawn().context("新版未能启动")?;
    let start = Instant::now();
    loop {
        if child.try_wait()?.is_some() {
            bail!("新版启动后提前退出")
        }
        if fs::read_to_string(dir.join("ready")).is_ok_and(|stamp| stamp == tag) {
            return Ok(());
        }
        if start.elapsed() > Duration::from_secs(30) {
            let _ = child.kill();
            let _ = child.wait();
            bail!("新版启动超时")
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The user has explicitly chosen restart. If startup fails, the original
/// image is put back while the old process is still alive.
pub(super) fn activate(
    live: &Path,
    new: &Path,
    stage: tempfile::TempDir,
    launch: impl FnOnce() -> Result<()>,
) -> Result<()> {
    if let Err(err) = swap(live, new) {
        if !live.exists() || stage.path().join("previous.exe").exists() {
            let path = stage.keep();
            bail!("无法还原原程序，已保留备份 {}", path.display());
        }
        return Err(err.context("程序目录不可替换，请手动安装"));
    }
    if let Err(err) = launch() {
        if swap(live, new).is_err() {
            let path = stage.keep();
            bail!("还原失败，已保留原程序 {}", path.display());
        }
        return Err(err.context("新版启动失败，已还原原程序"));
    }
    Ok(())
}

pub(super) fn install(update: &Update, cache: &Path, book: Option<&str>) -> Result<()> {
    ensure!(
        !cfg!(debug_assertions) && !cfg!(rime_sparkle),
        "开发构建或签名版请使用原更新渠道"
    );
    let target = Target::desktop().context("此平台尚无直装包")?;
    ensure!(update.filename() == target.asset(), "不匹配的更新包");
    let exe = env::current_exe()?;
    let live = installed(&exe)?;
    let dir = live.parent().context("无法定位程序")?;
    let guard = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(cache.join("install.lock"))?;
    guard.try_lock().context("另一个窗口正在更新")?;
    let file = update.verified_file(cache)?;
    let stage = tempfile::Builder::new()
        .prefix(PREFIX)
        .rand_bytes(16)
        .tempdir_in(dir)
        .context("程序目录不可写，请将应用移到可写目录或手动安装")?;
    let new = unpack(file, stage.path(), target, update.tag())?;
    #[cfg(target_os = "macos")]
    {
        let existing = check_bundle(live, CURRENT)?;
        ensure!(
            check_bundle(&new, update.tag())? >= existing,
            "更新包构建号过低"
        );
    }
    let location = stage.path().to_owned();
    activate(live, &new, stage, || {
        relaunch(&exe, &location, update.tag(), book)
    })?;
    let _ = fs::remove_file(update.path(cache));
    Ok(())
}
