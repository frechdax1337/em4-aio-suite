//! Builds the in-process plugin (`em4-asi`, 32-bit) and makes it available to
//! `include_bytes!` as `$OUT_DIR/em4_asi.dll`.
//!
//! The game is a 32-bit process, so the DLL must be built for
//! `i686-pc-windows-msvc` regardless of the host target. It is built by a nested
//! `cargo` with its own target directory (the outer build holds the lock on the
//! workspace target directory).
//!
//! Set `EM4_ASI_DLL=<path>` to embed a prebuilt DLL instead.

use sha2::{Digest, Sha256};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "src/pe.rs"]
#[allow(dead_code)]
mod pe;

const ASI_CRATE: &str = "em4-asi";
const TARGET: &str = "i686-pc-windows-msvc";
const DLL_NAME: &str = "em4_asi.dll";

/// Variables of the outer build that must not leak into the nested one.
const CLEARED_ENV: &[&str] = &[
    "CARGO_TARGET_DIR",
    "CARGO_BUILD_TARGET",
    "CARGO_BUILD_TARGET_DIR",
    "RUSTFLAGS",
    "CARGO_ENCODED_RUSTFLAGS",
    "CARGO_BUILD_RUSTFLAGS",
    "RUSTDOCFLAGS",
    "CARGO_ENCODED_RUSTDOCFLAGS",
    "RUSTC_WRAPPER",
    "RUSTC_WORKSPACE_WRAPPER",
    "CARGO_MAKEFLAGS",
    "MAKEFLAGS",
    "MFLAGS",
    "CARGO_PRIMARY_PACKAGE",
];

fn main() {
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    let manifest_dir =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"));
    let dest = out_dir.join(DLL_NAME);

    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/pe.rs");
    println!("cargo:rerun-if-env-changed=EM4_ASI_DLL");
    watch_build_config(&manifest_dir);

    let built = match env::var_os("EM4_ASI_DLL") {
        Some(prebuilt) => {
            let prebuilt = PathBuf::from(prebuilt);
            println!("cargo:rerun-if-changed={}", prebuilt.display());
            prebuilt
        }
        None => {
            watch_sources(&manifest_dir);
            build_asi(&manifest_dir, &out_dir)
        }
    };
    let bytes = match fs::read(&built) {
        Ok(bytes) => bytes,
        Err(e) => fail(&format!("cannot read {}: {e}", built.display())),
    };
    if let Err(why) = pe::check_plugin_dll(&bytes) {
        fail(&format!(
            "{} is not a usable plugin DLL: {why}",
            built.display()
        ));
    }
    let hash: String = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    println!(
        "cargo:warning=embedding {DLL_NAME}: {} bytes, sha256 {hash}",
        bytes.len()
    );
    if let Err(e) = fs::write(&dest, &bytes) {
        fail(&format!("cannot write {}: {e}", dest.display()));
    }
}

fn fail(message: &str) -> ! {
    eprintln!("\nerror: em4-widescreen cannot embed the {ASI_CRATE} DLL: {message}\n");
    std::process::exit(1);
}

/// Re-run when the workspace's dependency or cargo configuration changes: they
/// influence what the nested build produces.
fn watch_build_config(manifest_dir: &Path) {
    let root = manifest_dir.join("..").join("..");
    for file in [
        "Cargo.lock",
        "Cargo.toml",
        ".cargo/config.toml",
        ".cargo/config",
    ] {
        println!("cargo:rerun-if-changed={}", root.join(file).display());
    }
}

/// Re-run when `em4-asi` or a workspace crate it depends on changes.
fn watch_sources(manifest_dir: &Path) {
    let crates_dir = manifest_dir.join("..");
    let asi_manifest =
        fs::read_to_string(crates_dir.join(ASI_CRATE).join("Cargo.toml")).unwrap_or_default();
    let Ok(entries) = fs::read_dir(&crates_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let relevant =
            name == ASI_CRATE || (name != "em4-widescreen" && asi_manifest.contains(&name));
        if !relevant {
            continue;
        }
        for item in ["src", "Cargo.toml", "build.rs"] {
            let path = entry.path().join(item);
            if path.exists() {
                println!("cargo:rerun-if-changed={}", path.display());
            }
        }
    }
}

/// Runs the nested cargo build and returns the path of the produced DLL.
fn build_asi(manifest_dir: &Path, out_dir: &Path) -> PathBuf {
    let workspace_manifest = manifest_dir.join("..").join("..").join("Cargo.toml");
    let target_dir = out_dir.join("asi-target");
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());

    let mut command = Command::new(cargo);
    command
        .args(["build", "-p", ASI_CRATE, "--release", "--target", TARGET])
        .arg("--manifest-path")
        .arg(&workspace_manifest)
        .arg("--target-dir")
        .arg(&target_dir)
        // A panic must never unwind across the DLL's FFI boundary into the game.
        .env("CARGO_PROFILE_RELEASE_PANIC", "abort");
    for var in CLEARED_ENV {
        command.env_remove(var);
    }

    let output = match command.output() {
        Ok(output) => output,
        Err(e) => fail(&format!("cannot run cargo: {e}")),
    };
    if !output.status.success() {
        fail(&format!(
            "building {ASI_CRATE} for {TARGET} failed.\n\
             If the target is missing, run: rustup target add {TARGET}\n\
             (or set EM4_ASI_DLL to a prebuilt DLL)\n\n{}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let dll = target_dir.join(TARGET).join("release").join(DLL_NAME);
    if !dll.is_file() {
        fail(&format!(
            "cargo succeeded but {} does not exist",
            dll.display()
        ));
    }
    dll
}
