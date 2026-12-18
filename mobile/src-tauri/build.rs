fn main() {
    // Android 15+ phones can use 16 KB memory pages, and Google Play requires apps to support them: align
    // the native library to 16 KB (harmless on 4 KB phones). Set here because the Android build sets
    // RUSTFLAGS itself, which would hide a `.cargo/config.toml` setting.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        println!("cargo:rustc-link-arg=-Wl,-z,max-page-size=16384");
    }
    tauri_build::build()
}
