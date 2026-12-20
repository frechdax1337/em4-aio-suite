//! End-to-end tests of the public API using synthetic archives and a fake game folder.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use em4_core::GameInstall;
use em4_mods::{
    Error, InstallOptions, Layout, STAGING_PREFIX, install, launch, launch_command, list,
    uninstall, validate_name,
};
use tempfile::TempDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

/// A fake game folder plus a scratch folder for source archives.
struct Fixture {
    _game_dir: TempDir,
    src_dir: TempDir,
    game: GameInstall,
}

impl Fixture {
    fn new() -> Self {
        let game_dir = tempfile::tempdir().unwrap();
        let game = GameInstall::from_root(game_dir.path());
        Self {
            _game_dir: game_dir,
            src_dir: tempfile::tempdir().unwrap(),
            game,
        }
    }

    fn mods(&self) -> PathBuf {
        self.game.mods_dir()
    }

    /// Writes a zip with the given `(entry name, content)` pairs; names ending in `/` are folders.
    fn zip(&self, file_name: &str, entries: &[(&str, &str)]) -> PathBuf {
        let path = self.src_dir.path().join(file_name);
        fs::write(&path, zip_bytes(entries)).unwrap();
        path
    }

    fn install(&self, source: &Path) -> Result<em4_mods::InstallReport, Error> {
        install(&self.game, source, InstallOptions::default())
    }

    fn install_over(&self, source: &Path) -> Result<em4_mods::InstallReport, Error> {
        install(&self.game, source, InstallOptions { overwrite: true })
    }

    fn read(&self, rel: &str) -> String {
        fs::read_to_string(self.mods().join(rel)).unwrap()
    }

    /// Names of everything directly in `Mods`, hidden entries included.
    fn raw_mods_entries(&self) -> Vec<String> {
        let Ok(rd) = fs::read_dir(self.mods()) else {
            return Vec::new();
        };
        let mut names: Vec<String> = rd
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    fn assert_no_staging(&self) {
        let leftover: Vec<_> = self
            .raw_mods_entries()
            .into_iter()
            .filter(|n| n.starts_with(STAGING_PREFIX))
            .collect();
        assert!(leftover.is_empty(), "staging left behind: {leftover:?}");
    }
}

fn zip_bytes(entries: &[(&str, &str)]) -> Vec<u8> {
    let mut writer = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    for (name, content) in entries {
        if name.ends_with('/') {
            writer.add_directory(*name, stored).unwrap();
        } else {
            writer.start_file(*name, stored).unwrap();
            writer.write_all(content.as_bytes()).unwrap();
        }
    }
    writer.finish().unwrap().into_inner()
}

fn is_bad_archive<T>(result: &Result<T, Error>) -> bool {
    matches!(result, Err(Error::BadArchive(_)))
}

// ---- list ---------------------------------------------------------------

#[test]
fn list_is_empty_without_mods_folder() {
    let fx = Fixture::new();
    assert_eq!(list(&fx.game).unwrap(), vec![]);
}

#[test]
fn list_sorts_case_insensitively_and_ignores_files_and_hidden() {
    let fx = Fixture::new();
    for dir in [
        "beta",
        "Alpha",
        "gamma",
        "Delta",
        ".git",
        ".em4suite-staging-x",
    ] {
        fs::create_dir_all(fx.mods().join(dir)).unwrap();
    }
    fs::write(fx.mods().join("readme.txt"), "x").unwrap();
    let names: Vec<_> = list(&fx.game)
        .unwrap()
        .into_iter()
        .map(|m| m.name)
        .collect();
    assert_eq!(names, ["Alpha", "beta", "Delta", "gamma"]);
    let first = &list(&fx.game).unwrap()[0];
    assert_eq!(first.path, fx.mods().join("Alpha"));
}

// ---- layouts ------------------------------------------------------------

#[test]
fn mods_folder_layout_installs_every_child() {
    let fx = Fixture::new();
    let zip = fx.zip(
        "pack.zip",
        &[
            ("Mods/Foo/a.txt", "foo"),
            ("Mods/Foo/sub/b.txt", "foo-b"),
            ("Mods/Bar/c.txt", "bar"),
        ],
    );
    let report = fx.install(&zip).unwrap();
    assert_eq!(report.layout, Layout::ModsFolder);
    assert_eq!(report.installed, ["Bar", "Foo"]);
    assert_eq!(report.files, 3);
    assert!(report.warnings.is_empty());
    assert_eq!(fx.read("Foo/sub/b.txt"), "foo-b");
    assert_eq!(fx.read("Bar/c.txt"), "bar");
    fx.assert_no_staging();
}

#[test]
fn nested_wrapper_and_files_outside_mods_warn() {
    let fx = Fixture::new();
    let zip = fx.zip(
        "SomeMod_v1.zip",
        &[
            ("SomeMod_v1/readme.txt", "hi"),
            ("SomeMod_v1/Mods/Foo/a.txt", "foo"),
            ("SomeMod_v1/extras/tool.exe", "x"),
            ("license.txt", "l"),
        ],
    );
    let report = fx.install(&zip).unwrap();
    assert_eq!(report.layout, Layout::ModsFolder);
    assert_eq!(report.installed, ["Foo"]);
    assert_eq!(report.files, 1);
    let warnings = report.warnings.join("\n");
    assert!(warnings.contains("SomeMod_v1/readme.txt"), "{warnings}");
    assert!(warnings.contains("SomeMod_v1/extras/"), "{warnings}");
    assert!(warnings.contains("license.txt"), "{warnings}");
    assert_eq!(report.warnings.len(), 3);
    assert_eq!(list(&fx.game).unwrap().len(), 1);
    assert!(!fx.mods().join("readme.txt").exists());
    assert!(!fx.game.root().join("license.txt").exists());
}

#[test]
fn top_level_mods_with_sibling_files_warns() {
    let fx = Fixture::new();
    let zip = fx.zip(
        "x.zip",
        &[
            ("mods/Foo/a.txt", "1"),
            ("readme.md", "r"),
            ("mods/notes.txt", "n"),
        ],
    );
    let report = fx.install(&zip).unwrap();
    assert_eq!(report.installed, ["Foo"]);
    assert_eq!(report.warnings.len(), 2, "{:?}", report.warnings);
}

#[test]
fn mods_folder_without_mods_is_rejected() {
    let fx = Fixture::new();
    let zip = fx.zip("x.zip", &[("Mods/readme.txt", "r")]);
    assert!(is_bad_archive(&fx.install(&zip)));
    fx.assert_no_staging();
}

#[test]
fn single_folder_layout_uses_folder_name() {
    let fx = Fixture::new();
    let zip = fx.zip(
        "download (1).zip",
        &[("Cool Mod/data/x.dat", "d"), ("Cool Mod/info.txt", "i")],
    );
    let report = fx.install(&zip).unwrap();
    assert_eq!(report.layout, Layout::SingleFolder);
    assert_eq!(report.installed, ["Cool Mod"]);
    assert_eq!(report.files, 2);
    assert_eq!(fx.read("Cool Mod/data/x.dat"), "d");
}

#[test]
fn macos_junk_does_not_break_single_folder() {
    let fx = Fixture::new();
    let zip = fx.zip(
        "m.zip",
        &[
            ("Mod/a.txt", "a"),
            ("__MACOSX/Mod/._a.txt", "junk"),
            (".DS_Store", "junk"),
        ],
    );
    let report = fx.install(&zip).unwrap();
    assert_eq!(report.layout, Layout::SingleFolder);
    assert_eq!(report.installed, ["Mod"]);
    assert_eq!(fx.raw_mods_entries(), ["Mod"]);
}

#[test]
fn loose_files_use_archive_stem() {
    let fx = Fixture::new();
    let zip = fx.zip("My Mod 2.zip", &[("a.txt", "a"), ("dir/b.txt", "b")]);
    let report = fx.install(&zip).unwrap();
    assert_eq!(report.layout, Layout::LooseFiles);
    assert_eq!(report.installed, ["My Mod 2"]);
    assert_eq!(report.files, 2);
    assert_eq!(fx.read("My Mod 2/dir/b.txt"), "b");
}

#[test]
fn several_top_level_folders_are_loose_files() {
    let fx = Fixture::new();
    let zip = fx.zip("combo.zip", &[("one/a.txt", "1"), ("two/b.txt", "2")]);
    let report = fx.install(&zip).unwrap();
    assert_eq!(report.layout, Layout::LooseFiles);
    assert_eq!(report.installed, ["combo"]);
    assert_eq!(fx.read("combo/two/b.txt"), "2");
}

#[test]
fn backslash_entries_without_directory_entries_work() {
    let fx = Fixture::new();
    let zip = fx.zip(
        "win.zip",
        &[("WinMod\\data\\a.txt", "a"), ("WinMod\\b.txt", "b")],
    );
    let report = fx.install(&zip).unwrap();
    assert_eq!(report.layout, Layout::SingleFolder);
    assert_eq!(fx.read("WinMod/data/a.txt"), "a");
    assert_eq!(report.files, 2);
}

#[test]
fn explicit_directory_entries_and_deflate_work() {
    let fx = Fixture::new();
    let path = fx.src_dir.path().join("d.zip");
    let mut writer = ZipWriter::new(fs::File::create(&path).unwrap());
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    writer.add_directory("M/", deflated).unwrap();
    writer.add_directory("M/empty/", deflated).unwrap();
    writer.start_file("M/f.txt", deflated).unwrap();
    writer.write_all(&b"hello ".repeat(1000)).unwrap();
    writer.finish().unwrap();
    let report = fx.install(&path).unwrap();
    assert_eq!(report.files, 1);
    assert!(fx.mods().join("M/empty").is_dir());
    assert_eq!(fx.read("M/f.txt").len(), 6000);
}

// ---- zip-slip and hostile archives -----------------------------------------

#[test]
fn zip_slip_variants_are_rejected_and_write_nothing() {
    let hostile = [
        "../evil.txt",
        "Mod/../../evil.txt",
        "/abs/evil.txt",
        "\\abs\\evil.txt",
        "C:/evil.txt",
        "C:\\evil.txt",
        "Mod\\..\\..\\evil.txt",
        "..\\evil.txt",
        "\\\\server\\share\\evil.txt",
    ];
    for name in hostile {
        let fx = Fixture::new();
        let zip = fx.zip("bad.zip", &[("Mod/ok.txt", "ok"), (name, "evil")]);
        let result = fx.install(&zip);
        assert!(is_bad_archive(&result), "{name}: {result:?}");
        assert!(list(&fx.game).unwrap().is_empty(), "{name}");
        fx.assert_no_staging();
        let parent = fx.game.root().parent().unwrap();
        assert!(!parent.join("evil.txt").exists(), "{name}");
        assert!(!fx.game.root().join("evil.txt").exists(), "{name}");
    }
}

#[test]
fn symlink_entry_is_rejected() {
    let fx = Fixture::new();
    let path = fx.src_dir.path().join("link.zip");
    let mut writer = ZipWriter::new(fs::File::create(&path).unwrap());
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    writer.start_file("Mod/a.txt", opts).unwrap();
    writer.write_all(b"a").unwrap();
    writer.add_symlink("Mod/link", "C:/Windows", opts).unwrap();
    writer.finish().unwrap();
    let result = fx.install(&path);
    assert!(is_bad_archive(&result), "{result:?}");
    assert!(list(&fx.game).unwrap().is_empty());
    fx.assert_no_staging();
}

#[test]
fn invalid_characters_in_entries_are_sanitised() {
    let fx = Fixture::new();
    let zip = fx.zip("s.zip", &[("Mod/what?.txt", "w"), ("Mod/NUL", "n")]);
    fx.install(&zip).unwrap();
    assert_eq!(fx.read("Mod/what_.txt"), "w");
    assert_eq!(fx.read("Mod/_NUL"), "n");
}

#[test]
fn corrupt_and_missing_sources_fail_cleanly() {
    let fx = Fixture::new();
    let corrupt = fx.src_dir.path().join("broken.zip");
    fs::write(&corrupt, b"this is not a zip").unwrap();
    assert!(is_bad_archive(&fx.install(&corrupt)));
    fx.assert_no_staging();

    let missing = fx.src_dir.path().join("nope.zip");
    assert!(matches!(fx.install(&missing), Err(Error::Io { .. })));
    fx.assert_no_staging();
}

#[test]
fn empty_archive_is_rejected() {
    let fx = Fixture::new();
    let zip = fx.zip("empty.zip", &[]);
    assert!(is_bad_archive(&fx.install(&zip)));
    fx.assert_no_staging();
}

#[test]
fn unsupported_extension_is_rejected_without_side_effects() {
    let fx = Fixture::new();
    for name in ["mod.exe", "mod.tar.gz", "mod"] {
        let file = fx.src_dir.path().join(name);
        fs::write(&file, b"x").unwrap();
        match fx.install(&file) {
            Err(Error::BadArchive(msg)) => assert!(msg.contains("unsupported"), "{msg}"),
            other => panic!("{name}: {other:?}"),
        }
    }
    assert!(list(&fx.game).unwrap().is_empty());
    fx.assert_no_staging();
}

// ---- tar.exe path (.7z / .rar) ---------------------------------------------

fn tar_available() -> bool {
    let root = std::env::var_os("SystemRoot").map(PathBuf::from);
    root.is_some_and(|r| r.join("System32").join("tar.exe").is_file())
}

#[test]
fn corrupt_rar_and_7z_are_bad_archives_and_leave_no_staging() {
    let fx = Fixture::new();
    for name in ["x.rar", "x.7z"] {
        let file = fx.src_dir.path().join(name);
        fs::write(&file, b"definitely not an archive").unwrap();
        let result = fx.install(&file);
        assert!(is_bad_archive(&result), "{name}: {result:?}");
        fx.assert_no_staging();
    }
}

#[test]
fn tar_exe_extracts_and_revalidates() {
    if !tar_available() {
        return;
    }
    // libarchive detects the format by content, so a zip named .rar exercises the tar path.
    let fx = Fixture::new();
    let bytes = zip_bytes(&[("Mods/TarMod/a.txt", "from tar"), ("readme.txt", "r")]);
    let rar = fx.src_dir.path().join("pack.rar");
    fs::write(&rar, bytes).unwrap();
    let report = fx.install(&rar).unwrap();
    assert_eq!(report.layout, Layout::ModsFolder);
    assert_eq!(report.installed, ["TarMod"]);
    assert_eq!(report.warnings.len(), 1);
    assert_eq!(fx.read("TarMod/a.txt"), "from tar");
    fx.assert_no_staging();
}

// ---- directory sources -----------------------------------------------------

fn write_tree(root: &Path, files: &[(&str, &str)]) {
    for (rel, content) in files {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
}

#[test]
fn directory_source_loose_files_use_folder_name() {
    let fx = Fixture::new();
    let src = fx.src_dir.path().join("MyFolderMod");
    write_tree(&src, &[("a.txt", "a"), ("d/b.txt", "b")]);
    let report = fx.install(&src).unwrap();
    assert_eq!(report.layout, Layout::LooseFiles);
    assert_eq!(report.installed, ["MyFolderMod"]);
    assert_eq!(report.files, 2);
    assert_eq!(fx.read("MyFolderMod/d/b.txt"), "b");
    assert!(src.join("a.txt").exists(), "source must stay untouched");
}

#[test]
fn directory_source_with_mods_folder() {
    let fx = Fixture::new();
    let src = fx.src_dir.path().join("Release");
    write_tree(
        &src,
        &[
            ("Mods/One/a.txt", "1"),
            ("Mods/Two/b.txt", "2"),
            ("x.txt", "x"),
        ],
    );
    let report = fx.install(&src).unwrap();
    assert_eq!(report.layout, Layout::ModsFolder);
    assert_eq!(report.installed, ["One", "Two"]);
    assert_eq!(report.warnings.len(), 1);
}

#[test]
fn directory_source_single_folder() {
    let fx = Fixture::new();
    let src = fx.src_dir.path().join("Outer");
    write_tree(&src, &[("Inner/a.txt", "1")]);
    let report = fx.install(&src).unwrap();
    assert_eq!(report.layout, Layout::SingleFolder);
    assert_eq!(report.installed, ["Inner"]);
}

#[test]
fn directory_source_containing_the_game_is_rejected() {
    let fx = Fixture::new();
    let parent = fx.game.root().parent().unwrap();
    let result = fx.install(parent);
    assert!(is_bad_archive(&result), "{result:?}");
    fx.assert_no_staging();
}

#[cfg(windows)]
#[test]
fn directory_source_with_junction_is_rejected() {
    let fx = Fixture::new();
    let outside = fx.src_dir.path().join("outside");
    write_tree(&outside, &[("secret.txt", "s")]);
    let src = fx.src_dir.path().join("WithLink");
    write_tree(&src, &[("a.txt", "a")]);
    let status = std::process::Command::new("cmd")
        .arg("/C")
        .arg("mklink")
        .arg("/J")
        .arg(src.join("link"))
        .arg(&outside)
        .output();
    if !status.is_ok_and(|o| o.status.success()) {
        return; // cannot create junctions here
    }
    let result = fx.install(&src);
    assert!(is_bad_archive(&result), "{result:?}");
    assert!(
        outside.join("secret.txt").exists(),
        "junction target untouched"
    );
    fx.assert_no_staging();
}

// ---- overwrite semantics ---------------------------------------------------

#[test]
fn existing_mod_is_refused_without_overwrite() {
    let fx = Fixture::new();
    let v1 = fx.zip("v1.zip", &[("Mod/a.txt", "one")]);
    fx.install(&v1).unwrap();
    let v2 = fx.zip("v2.zip", &[("Mod/a.txt", "two")]);
    match fx.install(&v2) {
        Err(Error::AlreadyInstalled(name)) => assert_eq!(name, "Mod"),
        other => panic!("{other:?}"),
    }
    assert_eq!(fx.read("Mod/a.txt"), "one");
    fx.assert_no_staging();
}

#[test]
fn all_targets_are_checked_before_anything_changes() {
    let fx = Fixture::new();
    fs::create_dir_all(fx.mods().join("B")).unwrap();
    fs::write(fx.mods().join("B/old.txt"), "old").unwrap();
    let zip = fx.zip("p.zip", &[("Mods/A/a.txt", "a"), ("Mods/B/b.txt", "b")]);
    assert!(matches!(
        fx.install(&zip),
        Err(Error::AlreadyInstalled(n)) if n == "B"
    ));
    assert!(!fx.mods().join("A").exists(), "A must not be installed");
    assert_eq!(fx.read("B/old.txt"), "old");
    assert!(!fx.mods().join("B/b.txt").exists());
    fx.assert_no_staging();
}

#[test]
fn overwrite_replaces_whole_folder() {
    let fx = Fixture::new();
    let v1 = fx.zip(
        "v1.zip",
        &[("Mod/a.txt", "one"), ("Mod/stale.txt", "stale")],
    );
    fx.install(&v1).unwrap();
    let v2 = fx.zip("v2.zip", &[("Mod/a.txt", "two")]);
    let report = fx.install_over(&v2).unwrap();
    assert_eq!(report.installed, ["Mod"]);
    assert_eq!(fx.read("Mod/a.txt"), "two");
    assert!(
        !fx.mods().join("Mod/stale.txt").exists(),
        "old files are gone"
    );
    assert_eq!(fx.raw_mods_entries(), ["Mod"]);
}

#[test]
fn overwrite_on_fresh_install_just_installs() {
    let fx = Fixture::new();
    let zip = fx.zip("v.zip", &[("Mod/a.txt", "x")]);
    fx.install_over(&zip).unwrap();
    assert_eq!(fx.read("Mod/a.txt"), "x");
}

/// An exclusively opened file inside a folder blocks renaming that folder on Windows.
#[cfg(windows)]
#[test]
fn failed_overwrite_restores_everything() {
    use std::os::windows::fs::OpenOptionsExt;

    let fx = Fixture::new();
    for (name, content) in [("A", "old-a"), ("B", "old-b")] {
        write_tree(&fx.mods().join(name), &[("f.txt", content)]);
    }
    let zip = fx.zip(
        "new.zip",
        &[("Mods/A/f.txt", "new-a"), ("Mods/B/f.txt", "new-b")],
    );
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(fx.mods().join("B/f.txt"))
        .unwrap();

    let result = fx.install_over(&zip);
    assert!(matches!(result, Err(Error::Io { .. })), "{result:?}");
    drop(lock);

    assert_eq!(fx.read("A/f.txt"), "old-a", "A must be restored");
    assert_eq!(fx.read("B/f.txt"), "old-b");
    assert_eq!(fx.raw_mods_entries(), ["A", "B"]);
    fx.assert_no_staging();
}

// ---- names -------------------------------------------------------------------

#[test]
fn reserved_archive_stem_is_an_invalid_name() {
    let fx = Fixture::new();
    let zip = fx.zip("CON.zip", &[("a.txt", "a")]);
    assert!(matches!(fx.install(&zip), Err(Error::InvalidName(_))));
    fx.assert_no_staging();
    assert!(list(&fx.game).unwrap().is_empty());
}

#[test]
fn hidden_single_folder_is_an_invalid_name() {
    let fx = Fixture::new();
    let zip = fx.zip("h.zip", &[(".hidden/a.txt", "a")]);
    assert!(matches!(fx.install(&zip), Err(Error::InvalidName(_))));
    fx.assert_no_staging();
}

#[test]
fn hidden_children_of_mods_folder_are_skipped_with_warning() {
    let fx = Fixture::new();
    let zip = fx.zip(
        "h.zip",
        &[("Mods/Ok/a.txt", "a"), ("Mods/.git/config", "c")],
    );
    let report = fx.install(&zip).unwrap();
    assert_eq!(report.installed, ["Ok"]);
    assert_eq!(report.warnings.len(), 1);
    assert_eq!(fx.raw_mods_entries(), ["Ok"]);
}

#[test]
fn validate_name_is_public_and_strict() {
    assert!(validate_name("Good Name").is_ok());
    for bad in ["", ".", "..", "a/b", "a\\b", "CON", "x.", "a:b"] {
        assert!(validate_name(bad).is_err(), "{bad}");
    }
}

// ---- uninstall ---------------------------------------------------------------

#[test]
fn uninstall_removes_only_the_named_mod() {
    let fx = Fixture::new();
    write_tree(&fx.mods().join("Keep"), &[("k.txt", "k")]);
    write_tree(&fx.mods().join("Drop"), &[("d/d.txt", "d")]);
    uninstall(&fx.game, "Drop").unwrap();
    assert!(!fx.mods().join("Drop").exists());
    assert_eq!(fx.read("Keep/k.txt"), "k");
}

#[test]
fn uninstall_missing_or_file_is_not_installed() {
    let fx = Fixture::new();
    assert!(matches!(
        uninstall(&fx.game, "Ghost"),
        Err(Error::NotInstalled(n)) if n == "Ghost"
    ));
    fs::create_dir_all(fx.mods()).unwrap();
    fs::write(fx.mods().join("file.txt"), "x").unwrap();
    assert!(matches!(
        uninstall(&fx.game, "file.txt"),
        Err(Error::NotInstalled(_))
    ));
    assert!(fx.mods().join("file.txt").exists());
}

#[test]
fn uninstall_rejects_traversal_and_bad_names() {
    let fx = Fixture::new();
    write_tree(&fx.mods().join("Mod"), &[("a.txt", "a")]);
    write_tree(&fx.game.root().join("saves"), &[("s.sav", "s")]);
    for name in [
        "..",
        ".",
        "",
        "../saves",
        "..\\saves",
        "Mod/..",
        "a/b",
        "C:\\Windows",
    ] {
        assert!(
            matches!(uninstall(&fx.game, name), Err(Error::InvalidName(_))),
            "{name:?}"
        );
    }
    assert!(fx.game.root().join("saves/s.sav").exists());
    assert!(fx.mods().join("Mod/a.txt").exists());
}

#[cfg(windows)]
#[test]
fn uninstall_refuses_junction_leaving_mods() {
    let fx = Fixture::new();
    let outside = fx.src_dir.path().join("precious");
    write_tree(&outside, &[("keep.txt", "k")]);
    fs::create_dir_all(fx.mods()).unwrap();
    let made = std::process::Command::new("cmd")
        .arg("/C")
        .arg("mklink")
        .arg("/J")
        .arg(fx.mods().join("Linked"))
        .arg(&outside)
        .output();
    if !made.is_ok_and(|o| o.status.success()) {
        return;
    }
    assert!(uninstall(&fx.game, "Linked").is_err());
    assert!(outside.join("keep.txt").exists());
}

// ---- launch ------------------------------------------------------------------

fn game_with_exe(dir: &TempDir) -> GameInstall {
    fs::write(dir.path().join("Em4Deluxe.exe"), b"MZ").unwrap();
    GameInstall::from_root(dir.path())
}

#[test]
fn launch_command_with_mod_has_one_name_argument() {
    let dir = tempfile::tempdir().unwrap();
    let game = game_with_exe(&dir);
    fs::create_dir_all(game.mods_dir().join("My Cool Mod")).unwrap();
    let cmd = launch_command(&game, Some("My Cool Mod")).unwrap();
    assert_eq!(
        cmd.get_program(),
        dir.path().join("Em4Deluxe.exe").as_os_str()
    );
    assert_eq!(cmd.get_current_dir(), Some(dir.path()));
    let args: Vec<_> = cmd
        .get_args()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert_eq!(args, ["-game", "-mod", "My Cool Mod"]);
}

#[test]
fn launch_command_without_mod_is_just_game() {
    let dir = tempfile::tempdir().unwrap();
    let game = game_with_exe(&dir);
    let cmd = launch_command(&game, None).unwrap();
    let args: Vec<_> = cmd
        .get_args()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert_eq!(args, ["-game"]);
}

#[test]
fn launch_errors() {
    let dir = tempfile::tempdir().unwrap();
    let bare = GameInstall::from_root(dir.path());
    assert!(matches!(launch(&bare, None), Err(Error::NoExecutable)));

    let game = game_with_exe(&dir);
    assert!(matches!(
        launch_command(&game, Some("Missing")),
        Err(Error::NotInstalled(_))
    ));
    assert!(matches!(
        launch_command(&game, Some("..")),
        Err(Error::InvalidName(_))
    ));
    assert!(matches!(
        launch_command(&game, Some("a/b")),
        Err(Error::InvalidName(_))
    ));
}

#[test]
fn launch_surfaces_spawn_failure_as_io_error() {
    // "MZ" is not a runnable executable, so spawning fails without starting anything.
    let dir = tempfile::tempdir().unwrap();
    let game = game_with_exe(&dir);
    assert!(matches!(launch(&game, None), Err(Error::Io { .. })));
}

// ---- errors ------------------------------------------------------------------

#[test]
fn error_display_is_english_and_informative() {
    assert_eq!(
        Error::AlreadyInstalled("X".into()).to_string(),
        "mod `X` is already installed"
    );
    assert!(
        Error::BadArchive("boom".into())
            .to_string()
            .contains("boom")
    );
    assert!(Error::NoExecutable.to_string().contains("executable"));
}

// ---- launch method, Steam URL, shortcuts ---------------------------------------

use em4_mods::{
    LaunchMethod, Launched, STEAM_APP_ID, ShortcutKind, create_shortcut, launch_method,
    steam_run_url,
};

/// A minimal 32-bit PE; with `steam_stub` it has a `.bind` section like the Steam wrapper.
fn pe_fixture(steam_stub: bool) -> Vec<u8> {
    const PE_OFFSET: usize = 0x80;
    const COFF: usize = PE_OFFSET + 4;
    const OPTIONAL: usize = COFF + 20;
    const OPTIONAL_SIZE: u16 = 0xE0;
    let mut data = vec![0u8; 0x400];
    data[..2].copy_from_slice(b"MZ");
    data[0x3C..0x40].copy_from_slice(&(PE_OFFSET as u32).to_le_bytes());
    data[PE_OFFSET..PE_OFFSET + 4].copy_from_slice(b"PE\0\0");
    data[COFF..COFF + 2].copy_from_slice(&0x014Cu16.to_le_bytes());
    data[COFF + 16..COFF + 18].copy_from_slice(&OPTIONAL_SIZE.to_le_bytes());
    data[COFF + 18..COFF + 20].copy_from_slice(&0x0102u16.to_le_bytes());
    data[OPTIONAL..OPTIONAL + 2].copy_from_slice(&0x010Bu16.to_le_bytes());
    if steam_stub {
        data[COFF + 2..COFF + 4].copy_from_slice(&1u16.to_le_bytes());
        let section = OPTIONAL + OPTIONAL_SIZE as usize;
        data[section..section + 8].copy_from_slice(b".bind\0\0\0");
    }
    data
}

fn game_with_pe(dir: &TempDir, steam_stub: bool) -> GameInstall {
    fs::write(dir.path().join("Em4Deluxe.exe"), pe_fixture(steam_stub)).unwrap();
    GameInstall::from_root(dir.path())
}

#[test]
fn steam_run_url_encoding_table() {
    let cases: [(Option<&str>, &str); 5] = [
        (None, "steam://run/757210//-game/"),
        (Some("Mod"), "steam://run/757210//-game%20-mod%20%22Mod%22/"),
        (
            Some("Fuchsburg Modifikation"),
            "steam://run/757210//-game%20-mod%20%22Fuchsburg%20Modifikation%22/",
        ),
        (
            Some("Größe & Co"),
            "steam://run/757210//-game%20-mod%20%22Gr%C3%B6%C3%9Fe%20%26%20Co%22/",
        ),
        (
            Some("a-b_c.d~e"),
            "steam://run/757210//-game%20-mod%20%22a-b_c.d~e%22/",
        ),
    ];
    for (name, expected) in cases {
        assert_eq!(steam_run_url(name), expected);
    }
    assert_eq!(STEAM_APP_ID, 757_210);
}

#[test]
fn launch_method_follows_steam_wrapper() {
    let plain = tempfile::tempdir().unwrap();
    assert_eq!(
        launch_method(&game_with_pe(&plain, false)),
        LaunchMethod::Direct
    );
    let wrapped = tempfile::tempdir().unwrap();
    assert_eq!(
        launch_method(&game_with_pe(&wrapped, true)),
        LaunchMethod::Steam
    );
}

#[test]
fn launch_method_is_direct_for_missing_or_unreadable_exe() {
    let empty = tempfile::tempdir().unwrap();
    assert_eq!(
        launch_method(&GameInstall::from_root(empty.path())),
        LaunchMethod::Direct
    );
    let junk = tempfile::tempdir().unwrap();
    assert_eq!(launch_method(&game_with_exe(&junk)), LaunchMethod::Direct);
}

#[test]
fn steam_launch_validates_before_starting_anything() {
    let dir = tempfile::tempdir().unwrap();
    let game = game_with_pe(&dir, true);
    assert!(matches!(
        launch(&game, Some("Missing")),
        Err(Error::NotInstalled(_))
    ));
    assert!(matches!(
        launch(&game, Some("..")),
        Err(Error::InvalidName(_))
    ));
    // The helper type is public and usable by callers.
    let _ = |l: Launched| matches!(l, Launched::Steam);
}

#[test]
fn steam_exe_gets_a_url_shortcut() {
    let dir = tempfile::tempdir().unwrap();
    let game = game_with_pe(&dir, true);
    fs::create_dir_all(game.mods_dir().join("Fuchsburg Modifikation")).unwrap();
    let out = dir.path().join("desk/top");
    let sc = create_shortcut(&game, Some("Fuchsburg Modifikation"), &out).unwrap();
    assert_eq!(sc.kind, ShortcutKind::Url);
    assert_eq!(sc.path, out.join("Fuchsburg Modifikation.url"));
    let exe = dir.path().join("Em4Deluxe.exe");
    assert_eq!(
        fs::read_to_string(&sc.path).unwrap(),
        format!(
            "[InternetShortcut]\r\nURL={}\r\nIconFile={}\r\nIconIndex=0\r\n",
            steam_run_url(Some("Fuchsburg Modifikation")),
            exe.display()
        )
    );
    // Replacing an existing shortcut works and leaves no temp file behind.
    create_shortcut(&game, Some("Fuchsburg Modifikation"), &out).unwrap();
    assert_eq!(fs::read_dir(&out).unwrap().count(), 1);

    let plain = create_shortcut(&game, None, &out).unwrap();
    assert_eq!(plain.path, out.join("Emergency 4.url"));
    assert!(
        fs::read_to_string(&plain.path)
            .unwrap()
            .contains("URL=steam://run/757210//-game/\r\n")
    );
}

#[test]
fn shortcut_refuses_bad_or_missing_mods() {
    let dir = tempfile::tempdir().unwrap();
    let game = game_with_pe(&dir, true);
    let out = dir.path().join("out");
    assert!(matches!(
        create_shortcut(&game, Some("Nope"), &out),
        Err(Error::NotInstalled(_))
    ));
    for bad in ["..", "a/b", "CON", "a\"b"] {
        assert!(
            matches!(
                create_shortcut(&game, Some(bad), &out),
                Err(Error::InvalidName(_))
            ),
            "{bad}"
        );
    }
    let bare = GameInstall::from_root(tempfile::tempdir().unwrap().path());
    assert!(matches!(
        create_shortcut(&bare, None, &out),
        Err(Error::NoExecutable)
    ));
    assert!(!out.exists(), "nothing is created for rejected requests");
}

/// Reads `(TargetPath, Arguments, WorkingDirectory, IconLocation)` of a `.lnk` back
/// through the same COM object; `None` if PowerShell is unavailable.
fn read_lnk(path: &Path) -> Option<Vec<String>> {
    const SCRIPT: &str = "[Console]::OutputEncoding = [Text.Encoding]::UTF8; \
        $s = (New-Object -ComObject WScript.Shell).CreateShortcut($env:EM4_READ); \
        $s.TargetPath; $s.Arguments; $s.WorkingDirectory; $s.IconLocation";
    let out = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .env("EM4_READ", path)
        .output()
        .ok()?;
    out.status.success().then(|| {
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(|l| l.trim_start_matches('\u{feff}').to_owned())
            .collect()
    })
}

#[cfg(windows)]
#[test]
fn plain_exe_gets_a_lnk_shortcut() {
    let dir = tempfile::tempdir().unwrap();
    let game = game_with_pe(&dir, false);
    let name = "Größe Mod Ü";
    fs::create_dir_all(game.mods_dir().join(name)).unwrap();
    let out = dir.path().join("Desk Top");
    let sc = match create_shortcut(&game, Some(name), &out) {
        Ok(sc) => sc,
        Err(Error::Shortcut(msg)) if msg.contains("could not run") => return, // no PowerShell
        Err(e) => panic!("{e}"),
    };
    assert_eq!(sc.kind, ShortcutKind::Lnk);
    assert_eq!(sc.path, out.join(format!("{name}.lnk")));
    assert!(sc.path.is_file());

    let Some(fields) = read_lnk(&sc.path) else {
        return;
    };
    let exe = dir.path().join("Em4Deluxe.exe");
    // Windows may report 8.3 short names for parent folders (e.g. `RUNNER~1`),
    // so compare only the final path component, case-insensitively.
    let same = |a: &str, b: &Path| {
        let last = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_lowercase());
        last(Path::new(a.trim_end_matches('\\'))) == last(b)
    };
    assert!(same(&fields[0], &exe), "{fields:?}");
    assert_eq!(fields[1], format!("-game -mod \"{name}\""));
    assert!(same(&fields[2], dir.path()), "{fields:?}");
    assert!(
        fields[3].to_lowercase().ends_with("em4deluxe.exe,0"),
        "{fields:?}"
    );

    // A second call replaces the shortcut; no mod gives plain `-game`.
    create_shortcut(&game, Some(name), &out).unwrap();
    let plain = create_shortcut(&game, None, &out).unwrap();
    assert_eq!(plain.path, out.join("Emergency 4.lnk"));
    if let Some(fields) = read_lnk(&plain.path) {
        assert_eq!(fields[1], "-game");
    }
}

#[test]
fn folder_stats_counts_files_and_bytes_below_a_folder() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("a/b")).unwrap();
    std::fs::write(dir.path().join("top.txt"), [0u8; 10]).unwrap();
    std::fs::write(dir.path().join("a/one.bin"), [0u8; 100]).unwrap();
    std::fs::write(dir.path().join("a/b/two.bin"), [0u8; 1000]).unwrap();

    let stats = em4_mods::folder_stats(dir.path());
    assert_eq!(stats.files, 3);
    assert_eq!(stats.bytes, 1110);
    assert_eq!(
        em4_mods::folder_stats(&dir.path().join("missing")),
        em4_mods::FolderStats::default()
    );
}
