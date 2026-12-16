//! Embeds a manifest into the GUI so it loads comctl32 v6 (required by native-windows-gui
//! and what gives the controls the standard visual style).

fn main() {
    println!("cargo:rerun-if-changed=em4-suite.manifest");
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env == "msvc");
    if std::env::var("CARGO_CFG_WINDOWS").is_ok() && msvc {
        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("em4-suite.manifest");
        println!("cargo:rustc-link-arg-bin=em4-suite=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bin=em4-suite=/MANIFESTINPUT:{}",
            manifest.display()
        );
    }
}
