fn main() {
    #[cfg(target_os = "macos")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        reader_services();
    }
    #[cfg(windows)]
    {
        println!("cargo::rerun-if-changed=icons/rime.ico");
        println!("cargo::rerun-if-changed=icons/rime.rc");
        embed_resource::compile("icons/rime.rc", embed_resource::NONE)
            .manifest_required()
            .expect("failed to embed the Rime launcher icon");
    }
    println!("cargo::rustc-check-cfg=cfg(rime_sparkle)");
    println!("cargo::rerun-if-env-changed=RIME_SPARKLE_DIR");
    println!("cargo::rerun-if-changed=macos/updates.m");
    let Some(path) = std::env::var_os("RIME_SPARKLE_DIR") else {
        return;
    };
    assert_eq!(std::env::var("CARGO_CFG_TARGET_OS").unwrap(), "macos");
    let path = std::path::Path::new(&path)
        .canonicalize()
        .expect("Sparkle directory");
    assert!(path.join("Sparkle.framework/Sparkle").is_file());
    cc::Build::new()
        .file("macos/updates.m")
        .flag("-fobjc-arc")
        .flag(format!("-F{}", path.display()))
        .compile("rime_update");
    println!("cargo::rustc-cfg=rime_sparkle");
    println!("cargo::rustc-link-search=framework={}", path.display());
    println!("cargo::rustc-link-lib=framework=Sparkle");
    println!("cargo::rustc-link-arg=-Wl,-rpath,@executable_path/../Frameworks");
}

// Use SwiftUI's public translation presentation, AppKit Look Up and the
// native share picker. Other targets keep their own platform-neutral choices.
#[cfg(target_os = "macos")]
fn reader_services() {
    use std::{env, path::PathBuf, process::Command};
    println!("cargo:rerun-if-changed=macos/Selection.swift");
    println!("cargo:rerun-if-env-changed=MACOSX_DEPLOYMENT_TARGET");
    println!("cargo:rerun-if-env-changed=DEVELOPER_DIR");
    println!("cargo:rerun-if-env-changed=SDKROOT");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
        "aarch64" => "arm64",
        "x86_64" => "x86_64",
        _ => return,
    };
    let target = format!(
        "{arch}-apple-macosx{}",
        env::var("MACOSX_DEPLOYMENT_TARGET").unwrap_or_else(|_| "11.0".into())
    );
    let object = out.join("reader_services.o");
    let sdk = Command::new("xcrun")
        .args(["--sdk", "macosx", "--show-sdk-path"])
        .output()
        .expect("macOS SDK");
    assert!(sdk.status.success(), "macOS SDK unavailable");
    let sdk = String::from_utf8(sdk.stdout).unwrap();
    let status = Command::new("xcrun")
        .args([
            "--sdk",
            "macosx",
            "swiftc",
            "-parse-as-library",
            "-O",
            "-target",
            &target,
            "-emit-object",
            "macos/Selection.swift",
            "-o",
        ])
        .arg(&object)
        .status()
        .expect("swiftc");
    assert!(status.success(), "could not compile reader services");
    cc::Build::new().object(object).compile("reader_services");
    println!(
        "cargo:rustc-link-search=native={}/usr/lib/swift",
        sdk.trim()
    );
    println!("cargo:rustc-link-search=native=/usr/lib/swift");
    // Xcode 16's Intel SDK can link the Swift overlays as @rpath/libswift*.
    // A link-time search path alone leaves dyld unable to start the reader.
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    let swiftc = Command::new("xcrun")
        .args(["--find", "swiftc"])
        .output()
        .expect("Swift toolchain");
    let swiftc = PathBuf::from(String::from_utf8(swiftc.stdout).unwrap().trim());
    if let Some(usr) = swiftc.parent().and_then(|p| p.parent()) {
        println!(
            "cargo:rustc-link-search=native={}/lib/swift/macosx",
            usr.display()
        );
    }
}
