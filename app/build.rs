fn main() {
    // Windows N has no Media Foundation. Loaded only for the camera, so that Skyfall starts there too.
    for dll in ["mf", "mfplat", "mfreadwrite"] { println!("cargo:rustc-link-arg-bins=/DELAYLOAD:{dll}.dll"); }
    println!("cargo:rustc-link-arg-bins=delayimp.lib");
    tauri_build::build()
}
