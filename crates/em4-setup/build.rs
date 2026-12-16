//! Packs the program files into `payload.zip` (embedded into the setup), embeds the manifest
//! and the icon.
//!
//! The files come from `EM4_PAYLOAD_DIR`, else from the cargo output folder of the current
//! profile (`target/release`), so build the suite first: `scripts/build-installer.ps1` does
//! both steps. Without the program files the setup still builds, but says so when started.

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

include!("../../assets/build_rc.rs");

/// Program files the setup carries, from the payload folder.
const PROGRAM_FILES: [&str; 2] = ["em4-suite.exe", "em4-suite-cli.exe"];
/// Documents, from the repository root.
const DOCUMENTS: [&str; 3] = ["LICENSE", "README.md", "README.de.md"];

fn payload_dir(out_dir: &Path) -> PathBuf {
    println!("cargo:rerun-if-env-changed=EM4_PAYLOAD_DIR");
    match std::env::var_os("EM4_PAYLOAD_DIR") {
        Some(dir) => PathBuf::from(dir),
        // OUT_DIR is target/<profile>/build/<crate>-<hash>/out, or with newer cargo layouts
        // target/<profile>/build/<crate>/<hash>/out: the profile folder is above `build`.
        None => out_dir
            .ancestors()
            .find(|dir| dir.file_name().is_some_and(|name| name == "build"))
            .and_then(Path::parent)
            .expect("cargo output folder")
            .to_owned(),
    }
}

fn write_payload(out_dir: &Path) {
    let source = payload_dir(out_dir);
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut zip = zip::ZipWriter::new(File::create(out_dir.join("payload.zip")).unwrap());
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .compression_level(Some(9));

    let mut missing = Vec::new();
    for (folder, names) in [(&source, &PROGRAM_FILES[..]), (&root, &DOCUMENTS[..])] {
        for name in names {
            let path = folder.join(name);
            println!("cargo:rerun-if-changed={}", path.display());
            match std::fs::read(&path) {
                Ok(data) => {
                    zip.start_file(*name, options).unwrap();
                    zip.write_all(&data).unwrap();
                }
                Err(_) => missing.push(path.display().to_string()),
            }
        }
    }
    zip.finish().unwrap();
    if missing.is_empty() {
        return;
    }
    println!(
        "cargo:warning=em4-setup: payload incomplete, not found: {}. Build the suite first \
         (cargo build --release -p em4-suite), then this crate again; see scripts/build-installer.ps1.",
        missing.join(", ")
    );
}

fn main() {
    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    write_payload(&out_dir);

    println!("cargo:rerun-if-changed=em4-setup.manifest");
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env == "msvc");
    if std::env::var("CARGO_CFG_WINDOWS").is_ok() && msvc {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("em4-setup.manifest");
        println!("cargo:rustc-link-arg-bin=em4-setup=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bin=em4-setup=/MANIFESTINPUT:{}",
            manifest.display()
        );
        let rc = write_resource_script(&out_dir, "EM4 AIO Suite setup", "em4-setup.exe");
        embed_resource::compile_for(rc, ["em4-setup"], embed_resource::NONE)
            .manifest_optional()
            .unwrap();
    }
}
