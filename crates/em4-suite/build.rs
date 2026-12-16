//! Embeds a manifest into the GUI so it loads comctl32 v6 (required by native-windows-gui
//! and what gives the controls the standard visual style), and the icon and version
//! information into both programs.

include!("../../assets/build_rc.rs");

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
        let out_dir = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
        let rc = write_resource_script(&out_dir, "EM4 AIO Suite", "em4-suite.exe");
        embed_resource::compile_for(rc, ["em4-suite", "em4-suite-cli"], embed_resource::NONE)
            .manifest_optional()
            .unwrap();
    }
}
