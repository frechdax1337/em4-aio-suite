//! Checks the export table of a built DLL (set `EM4_ASI_DLL` to its path).
//! Skipped otherwise, because building the x86 DLL needs the i686 target.

use em4_asi::image::Image;

const REQUIRED: [&str; 7] = [
    "DirectInput8Create",
    "DllCanUnloadNow",
    "DllGetClassObject",
    "DllRegisterServer",
    "DllUnregisterServer",
    "GetdfDIJoystick",
    "InitializeASI",
];

#[test]
fn dll_exports_are_undecorated() {
    let Some(path) = std::env::var_os("EM4_ASI_DLL") else {
        eprintln!("SKIP: EM4_ASI_DLL not set");
        return;
    };
    let bytes = std::fs::read(path).expect("read dll");
    let image = Image::from_file(&bytes, None).expect("PE");
    let names = image.export_names().expect("exports");
    eprintln!("exports: {names:?}");
    for required in REQUIRED {
        assert!(
            names.iter().any(|n| n == required),
            "missing export {required}"
        );
    }
    assert!(
        names
            .iter()
            .all(|n| !n.starts_with('_') && !n.contains('@')),
        "decorated stdcall names must not be exported: {names:?}"
    );
}
