// Shared by the build scripts of the crates that ship an .exe: `include!`d, not compiled alone.
//
// Writes a resource script with the application icon (id 1) and version information, and
// compiles it into the executables with `rc.exe` (via the embed-resource crate). The
// manifest is NOT part of it; each crate embeds its own through the linker.

use std::fmt::Write as _;

/// `description` is what Windows shows for the file (Task Manager, file properties).
fn write_resource_script(
    out_dir: &std::path::Path,
    description: &str,
    original_filename: &str,
) -> std::path::PathBuf {
    let assets = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let icon = assets.join("icon.ico").canonicalize().expect("assets/icon.ico");
    let icon = icon.to_string_lossy().trim_start_matches(r"\\?\").replace('\\', "/");
    println!("cargo:rerun-if-changed={}", assets.join("icon.ico").display());

    let part = |name: &str| {
        std::env::var(name)
            .ok()
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(0)
    };
    let (major, minor, patch) = (
        part("CARGO_PKG_VERSION_MAJOR"),
        part("CARGO_PKG_VERSION_MINOR"),
        part("CARGO_PKG_VERSION_PATCH"),
    );
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let version = version.as_str();
    let mut rc = String::new();
    writeln!(rc, "1 ICON \"{icon}\"").unwrap();
    writeln!(rc, "1 VERSIONINFO").unwrap();
    writeln!(rc, "FILEVERSION {major},{minor},{patch},0").unwrap();
    writeln!(rc, "PRODUCTVERSION {major},{minor},{patch},0").unwrap();
    writeln!(rc, "FILEOS 0x4\nFILETYPE 0x1").unwrap();
    writeln!(rc, "{{\n BLOCK \"StringFileInfo\" {{\n  BLOCK \"040904B0\" {{").unwrap();
    for (key, value) in [
        ("CompanyName", "frechdax1337"),
        ("FileDescription", description),
        ("FileVersion", version),
        ("InternalName", original_filename),
        ("OriginalFilename", original_filename),
        ("ProductName", "EM4 AIO Suite"),
        ("ProductVersion", version),
        ("LegalCopyright", "BSD-3-Clause"),
    ] {
        writeln!(rc, "   VALUE \"{key}\", \"{value}\"").unwrap();
    }
    writeln!(rc, "  }}\n }}\n BLOCK \"VarFileInfo\" {{\n  VALUE \"Translation\", 0x0409, 0x04B0\n }}\n}}").unwrap();

    let path = out_dir.join("app.rc");
    std::fs::write(&path, rc).expect("write app.rc");
    path
}
