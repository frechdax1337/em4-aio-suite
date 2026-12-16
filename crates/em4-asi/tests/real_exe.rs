//! Recognition and planning against a real `Em4.exe` (skipped when absent).
//!
//! The Steam release wraps its code section in an encrypted copy-protection
//! stub: on disk `.text` is not x86 code at all, so recognition can only work
//! on an unpacked image (the plugin therefore patches after the wrapper has
//! run, see the README). Provide such an image with `EM4_TEST_EXE_UNPACKED`.
//! `EM4_TEST_EXE` overrides the path of the game executable itself.
//!
//! Run with `--nocapture` to see the recognised layout and each plan.

use em4_asi::error::Kind;
use em4_asi::image::Image;
use em4_asi::plan::{GATEWAY_SLOT, HookTargets, Plan, Settings};
use em4_asi::recognize::{Layout, SETTER_COUNT, recognize};
use em4_asi::txn::{BufferMemory, apply};
use std::path::PathBuf;

const DEFAULT_EXE: &str = r"E:\SteamLibrary\steamapps\common\EMERGENCY 4 Deluxe\Em4.exe";
const FAKE_GATEWAY: u32 = 0x7000_0000;

fn exe_path() -> PathBuf {
    std::env::var_os("EM4_TEST_EXE").map_or_else(|| PathBuf::from(DEFAULT_EXE), PathBuf::from)
}

fn load(path: &PathBuf) -> Option<Image> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("SKIP: cannot read {}: {e}", path.display());
            return None;
        }
    };
    Some(Image::from_file(&bytes, None).expect("valid PE"))
}

/// An image whose code can actually be recognised, or `None` (skip).
fn unpacked() -> Option<Image> {
    if let Some(path) = std::env::var_os("EM4_TEST_EXE_UNPACKED") {
        return load(&PathBuf::from(path));
    }
    let image = load(&exe_path())?;
    if image.code_looks_packed() {
        eprintln!(
            "SKIP: {} has an encrypted code section; set EM4_TEST_EXE_UNPACKED",
            exe_path().display()
        );
        return None;
    }
    Some(image)
}

fn targets() -> HookTargets {
    HookTargets {
        entries: [
            0x1000_0000,
            0x1000_0100,
            0x1000_0200,
            0x1000_0300,
            0x1000_0400,
        ],
        gateway_va: FAKE_GATEWAY,
    }
}

fn settings(w: u32, h: u32, windowed: bool, keep: bool, fov: u32) -> Settings {
    Settings {
        width: w,
        height: h,
        windowed,
        keep_ui_aspect: keep,
        base_fov: fov,
    }
}

#[test]
fn packed_executable_is_refused_cleanly() {
    let Some(image) = load(&exe_path()) else {
        return;
    };
    if !image.code_looks_packed() {
        eprintln!("SKIP: executable is not packed");
        return;
    }
    let err = recognize(&image).expect_err("encrypted code must not be recognised");
    assert_eq!(err.kind, Kind::NotRecognised);
    assert!(
        err.message.contains("encrypted or packed"),
        "{}",
        err.message
    );
    eprintln!("packed image refused: {err}");
}

#[test]
fn recognises_every_anchor_once() {
    let Some(image) = unpacked() else { return };
    let layout = recognize(&image).expect("recognition");
    eprintln!("{}", layout.describe(&image));
    assert_eq!(image.base(), 0x40_0000);
    assert_eq!(layout.cvars.setters.len(), SETTER_COUNT);
    assert!(layout.cvars.setters.contains(&layout.cvars.bool_setter));
    assert!(layout.gui.vertical_refs.len() >= 2);
    // Deterministic: recognising twice gives the same layout.
    assert_eq!(layout, recognize(&image).unwrap());
}

fn layout_and_image() -> Option<(Image, Layout)> {
    let image = unpacked()?;
    let layout = recognize(&image).expect("recognition");
    Some((image, layout))
}

#[test]
fn plans_are_valid_for_many_configurations() {
    let Some((image, layout)) = layout_and_image() else {
        return;
    };
    let configs = [
        settings(2560, 1080, true, true, 0),
        settings(3440, 1440, false, true, 0),
        settings(1920, 1080, false, false, 0),
        settings(5120, 1440, true, true, 120),
        settings(1280, 1024, false, true, 0),
        settings(1024, 768, false, true, 0),
        settings(16384, 16384, false, false, 9999),
        settings(320, 200, true, true, 1),
    ];
    for s in configs {
        let plan = Plan::build(&image, &layout, &s, &targets()).expect("plan");
        plan.validate(&image).expect("valid");
        assert_eq!(plan.gateways.len(), SETTER_COUNT * GATEWAY_SLOT);
        // Hooks are always present; UI writes only for the centred mode.
        let hooks = plan
            .writes
            .iter()
            .filter(|w| w.what == "CVar setter hook")
            .count();
        assert_eq!(hooks, SETTER_COUNT);
        let ui = plan
            .writes
            .iter()
            .filter(|w| w.what.contains("GUI") || w.what.contains("root"))
            .count();
        assert_eq!(ui > 0, s.keep_ui_aspect, "{s:?}");
        if !s.keep_ui_aspect {
            assert!(
                plan.writes
                    .iter()
                    .all(|w| w.what == "CVar setter hook" || w.what == "camera aspect ratio")
            );
        }
        // Sorted and non-overlapping.
        for pair in plan.writes.windows(2) {
            assert!(pair[0].rva + pair[0].len() as u32 <= pair[1].rva);
        }
        eprintln!("{}", plan.summary());
    }
}

#[test]
fn plan_applies_and_second_recognition_refuses_modified_code() {
    let Some((image, layout)) = layout_and_image() else {
        return;
    };
    let plan = Plan::build(
        &image,
        &layout,
        &settings(2560, 1080, true, true, 0),
        &targets(),
    )
    .unwrap();
    let mut memory = BufferMemory::new(image.bytes().to_vec());
    let applied = apply(&plan, &mut memory).expect("apply");
    assert_eq!(applied.writes, plan.writes.len());
    assert_ne!(memory.data, image.bytes());

    // The patched code must not be re-recognised (documented behaviour:
    // a clean refusal that says the executable was already modified).
    let patched = Image::from_mapped(memory.data.clone(), image.base()).unwrap();
    let err = recognize(&patched).expect_err("patched image must be refused");
    assert!(err.message.contains("already modified"), "{}", err.message);
    eprintln!("second pass refused: {err}");

    // Applying the same plan again is refused by the byte check, writing nothing.
    let before = memory.data.clone();
    assert!(apply(&plan, &mut memory).is_err());
    assert_eq!(memory.data, before);
}

#[test]
fn a_flipped_signature_byte_means_clean_refusal_with_zero_writes() {
    let Some((image, layout)) = layout_and_image() else {
        return;
    };
    // One byte inside each independent anchor family.
    let probes = [
        ("camera call", layout.camera_aspect - 5),
        ("root constructor", layout.gui.root_call - 2),
        ("forward converter", layout.gui.forward_x + 1),
        ("inverse converter", layout.gui.inverse_y),
        ("setter prologue", layout.cvars.setters[2] + 6),
        ("canvas constant", layout.gui.canvas_width),
        ("padding", layout.gui.forward_y + 20),
    ];
    for (name, rva) in probes {
        let mut bytes = image.bytes().to_vec();
        bytes[rva as usize] ^= 0x5A;
        let broken = Image::from_mapped(bytes, image.base()).unwrap();
        let result = recognize(&broken);
        assert!(result.is_err(), "{name}: modified code must be refused");
        eprintln!("{name}: refused with: {}", result.unwrap_err());
    }
}
