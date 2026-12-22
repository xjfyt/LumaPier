fn main() -> Result<(), embed_resource::CompilationResult> {
    println!("cargo:rerun-if-changed=windows.rc");
    println!("cargo:rerun-if-changed=../res/icon.ico");
    println!("cargo:rerun-if-changed=Cargo.toml");
    #[cfg(target_os = "macos")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=src/live/capture.m");
        cc::Build::new()
            .file("src/live/capture.m")
            .flag("-fobjc-arc")
            .flag("-fblocks")
            .compile("lumapier_capture");
        for framework in [
            "Accelerate",
            "AppKit",
            "CoreGraphics",
            "CoreMedia",
            "CoreVideo",
            "Foundation",
            "Security",
        ] {
            println!("cargo:rustc-link-lib=framework={framework}");
        }
        // Keep the controller usable on systems before ScreenCaptureKit.
        println!("cargo:rustc-link-arg=-Wl,-weak_framework,ScreenCaptureKit");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return Ok(());
    }

    let version = [
        concat!("LP_MAJOR=", env!("CARGO_PKG_VERSION_MAJOR")),
        concat!("LP_MINOR=", env!("CARGO_PKG_VERSION_MINOR")),
        concat!("LP_PATCH=", env!("CARGO_PKG_VERSION_PATCH")),
        concat!("LP_VERSION=\"", env!("CARGO_PKG_VERSION"), "\""),
    ];
    embed_resource::compile("windows.rc", version).manifest_required()
}
