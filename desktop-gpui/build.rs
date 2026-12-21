fn main() -> Result<(), embed_resource::CompilationResult> {
    println!("cargo:rerun-if-changed=windows.rc");
    println!("cargo:rerun-if-changed=../res/icon.ico");
    println!("cargo:rerun-if-changed=Cargo.toml");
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
