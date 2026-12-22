fn main() {
    println!("cargo::rustc-check-cfg=cfg(rread_sparkle)");
    println!("cargo::rerun-if-env-changed=RREAD_SPARKLE_DIR");
    println!("cargo::rerun-if-changed=macos/updates.m");
    let Some(path) = std::env::var_os("RREAD_SPARKLE_DIR") else {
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
        .compile("rread_update");
    println!("cargo::rustc-cfg=rread_sparkle");
    println!("cargo::rustc-link-search=framework={}", path.display());
    println!("cargo::rustc-link-lib=framework=Sparkle");
    println!("cargo::rustc-link-arg=-Wl,-rpath,@executable_path/../Frameworks");
}
