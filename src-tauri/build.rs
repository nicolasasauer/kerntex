fn main() {
    // Google Play requires 16 KB page alignment for native libraries (Android 15+).
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        println!("cargo:rustc-link-arg=-Wl,-z,max-page-size=16384");
    }
    #[cfg(feature = "app")]
    tauri_build::build();
    // Without the Tauri app nothing sets (or declares) Tauri's platform cfgs.
    #[cfg(not(feature = "app"))]
    for name in ["desktop", "mobile"] {
        println!("cargo::rustc-check-cfg=cfg({name})");
    }
}
