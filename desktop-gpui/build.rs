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
        if cfg!(feature = "macos-avc") {
            println!("cargo:rerun-if-changed=src/live/avc/video.m");
            cc::Build::new()
                .file("src/live/avc/video.m")
                .flag("-fobjc-arc")
                .flag("-fblocks")
                .compile("lumapier_avc");
            for fw in ["VideoToolbox", "CoreVideo"] {
                println!("cargo:rustc-link-lib=framework={fw}");
            }
        }
        // Keep the controller usable on systems before ScreenCaptureKit.
        println!("cargo:rustc-link-arg=-Wl,-weak_framework,ScreenCaptureKit");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return Ok(());
    }

    #[cfg(windows)]
    {
        let files = ["src/live/avc/encode.cpp", "src/live/avc/decode.cpp"];
        for f in files {
            println!("cargo:rerun-if-changed={f}");
        }
        cc::Build::new()
            .cpp(true)
            .std("c++17")
            .define("NOMINMAX", None)
            .flag_if_supported("/EHsc")
            .flag_if_supported("/utf-8")
            .files(files)
            .compile("lumapier_avc");
        for lib in [
            "d3d11", "dxgi", "mfplat", "mfuuid", "ole32", "oleaut32", "strmiids",
        ] {
            println!("cargo:rustc-link-lib={lib}");
        }
        // Media Foundation can be absent on Windows N. Check availability
        // before calling the shim and keep the JPEG desktop usable.
        if cfg!(target_env = "msvc") {
            println!("cargo:rustc-link-lib=delayimp");
            println!("cargo:rustc-link-arg=/DELAYLOAD:mfplat.dll");
        }
    }
    let version = [
        concat!("LP_MAJOR=", env!("CARGO_PKG_VERSION_MAJOR")),
        concat!("LP_MINOR=", env!("CARGO_PKG_VERSION_MINOR")),
        concat!("LP_PATCH=", env!("CARGO_PKG_VERSION_PATCH")),
        concat!("LP_VERSION=\"", env!("CARGO_PKG_VERSION"), "\""),
    ];
    embed_resource::compile("windows.rc", version).manifest_required()
}
