fn main() {
    if std::env::var("CARGO_CFG_WINDOWS").is_ok() {
        // Windows N has no Media Foundation. Loaded only for the camera, so that Skyjet starts there too.
        for dll in ["mf", "mfplat", "mfreadwrite"] { println!("cargo:rustc-link-arg-bins=/DELAYLOAD:{dll}.dll"); }
        println!("cargo:rustc-link-arg-bins=delayimp.lib");
    }
    tauri_build::build()
}
