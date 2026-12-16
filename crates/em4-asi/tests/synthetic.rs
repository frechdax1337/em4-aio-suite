//! Recognition, planning and transactions against a *synthetic* engine image.
//!
//! The fixture is a hand-assembled PE32 that contains exactly the instruction
//! shapes the recogniser anchors on (laid out like the real engine, at made-up
//! addresses). It needs no game files, so these tests run everywhere (CI).

use em4_asi::error::Kind;
use em4_asi::image::Image;
use em4_asi::plan::{HookTargets, Plan, Settings, Stage};
use em4_asi::recognize::{Layout, SETTER_COUNT, recognize};
use em4_asi::txn::{BufferMemory, MemoryWriter, apply};

const BASE: u32 = 0x40_0000;
const SIZE: usize = 0x6000;
const TEXT: u32 = 0x1000;
const RDATA: u32 = 0x4000;
const DATA: u32 = 0x5000;

// Data addresses (RVAs).
const CANVAS_W: u32 = DATA + 0x200;
const CANVAS_H: u32 = DATA + 0x204;
const RECIP_W: u32 = DATA + 0x208;
const MOUSE_W: u32 = DATA + 0x20C;
const MOUSE_H: u32 = DATA + 0x210;
const RECIP_H: u32 = RDATA + 0x100;
const OBJ_X: u32 = DATA;
const OBJ_Y: u32 = DATA + 0x80;
const OBJ_FOV: u32 = DATA + 0x100;
const OBJ_FS: u32 = DATA + 0x180;
const IAT: u32 = RDATA + 0x300;

// Code addresses (RVAs).
const CAMERA: u32 = TEXT;
const THUNK: u32 = TEXT + 0x100;
const ROOT: u32 = TEXT + 0x200;
const ROOT_THUNK: u32 = TEXT + 0x300;
const FWD_X: u32 = TEXT + 0x500;
const FWD_Y: u32 = TEXT + 0x520;
const INV_X: u32 = TEXT + 0x540;
const INV_Y: u32 = TEXT + 0x560;
const EXTRA_V: u32 = TEXT + 0x580;
const MOUSE: u32 = TEXT + 0x600;
const POSITION_FN: u32 = TEXT + 0x800;
const SETTERS: [u32; 5] = [
    TEXT + 0x1000,
    TEXT + 0x1100,
    TEXT + 0x1200,
    TEXT + 0x1300,
    TEXT + 0x1400,
];

struct Fixture(Vec<u8>);

impl Fixture {
    fn put(&mut self, rva: u32, bytes: &[u8]) {
        self.0[rva as usize..rva as usize + bytes.len()].copy_from_slice(bytes);
    }
    fn u32(&mut self, rva: u32, v: u32) {
        self.put(rva, &v.to_le_bytes());
    }
    fn f32(&mut self, rva: u32, v: f32) {
        self.u32(rva, v.to_bits());
    }
    fn rel(&mut self, at: u32, target: u32) {
        // at = RVA of the E8/E9 opcode
        self.u32(at + 1, target.wrapping_sub(at + 5));
    }
    fn code(&mut self, rva: u32, hex: &str, patches: &[(u32, u32)]) {
        let bytes: Vec<u8> = hex
            .split_whitespace()
            .map(|b| u8::from_str_radix(b, 16).unwrap())
            .collect();
        self.put(rva, &bytes);
        for &(off, v) in patches {
            self.u32(rva + off, v);
        }
    }
}

fn va(rva: u32) -> u32 {
    BASE + rva
}

fn section(f: &mut Fixture, at: usize, name: &str, rva: u32, size: u32, flags: u32) {
    f.put(at as u32, name.as_bytes());
    f.u32(at as u32 + 8, size);
    f.u32(at as u32 + 12, rva);
    f.u32(at as u32 + 16, size);
    f.u32(at as u32 + 36, flags);
}

fn fixture() -> Vec<u8> {
    let mut f = Fixture(vec![0xCC; SIZE]);
    f.0[..0x1000].fill(0);
    f.0[0x1000..0x3000 + 0x800].fill(0xCC);
    f.0[RDATA as usize..SIZE].fill(0);
    // --- headers
    f.put(0, b"MZ");
    f.u32(0x3C, 0x80);
    let pe = 0x80u32;
    f.put(pe, b"PE\0\0");
    f.put(pe + 4, &0x14cu16.to_le_bytes());
    f.put(pe + 6, &3u16.to_le_bytes());
    f.put(pe + 20, &224u16.to_le_bytes());
    let opt = pe + 24;
    f.put(opt, &0x10bu16.to_le_bytes());
    f.u32(opt + 28, BASE);
    f.u32(opt + 56, SIZE as u32);
    f.u32(opt + 60, 0x1000);
    f.u32(opt + 104, RDATA + 0x400); // import directory
    let table = (opt + 224) as usize;
    section(&mut f, table, ".text", TEXT, 0x3000, 0x6000_0020);
    section(&mut f, table + 40, ".rdata", RDATA, 0x1000, 0x4000_0040);
    section(&mut f, table + 80, ".data", DATA, 0x1000, 0xC000_0040);

    // --- imports: vision71.dll!PerspectiveToAngles
    let desc = RDATA + 0x400;
    f.u32(desc, RDATA + 0x440); // INT
    f.u32(desc + 12, RDATA + 0x480); // dll name
    f.u32(desc + 16, IAT); // IAT
    f.u32(RDATA + 0x440, RDATA + 0x4A0); // INT[0] -> hint/name
    f.put(RDATA + 0x480, b"vision71.dll\0");
    f.put(
        RDATA + 0x4A2,
        b"?PerspectiveToAngles@VisRenderer_cl@@QAEXPAM0M@Z\0",
    );
    f.u32(IAT, 0x7777_0000);
    f.put(RDATA + 0x200, b"r_xres\0");
    f.put(RDATA + 0x210, b"r_yres\0");
    f.put(RDATA + 0x220, b"r_fov\0");
    f.put(RDATA + 0x230, b"r_fullscreen\0");
    f.f32(RECIP_H, 1.0 / 768.0);

    // --- constants in .data
    f.f32(CANVAS_W, 1024.0);
    f.f32(CANVAS_H, 768.0);
    f.f32(RECIP_W, 1.0 / 1024.0);
    f.f32(MOUSE_W, 1024.0);
    f.f32(MOUSE_H, 768.0);

    // --- camera call + import thunk
    f.code(
        CAMERA,
        "A1 00 00 00 00 68 AB AA AA 3F 8D 4C 24 1C 51 8B 0D 00 00 00 00 8D 54 24 24 52 50 E8 00 00 00 00 \
         8B 4C 24 18 8B 54 24 1C 51 52 E8 00 00 00 00",
        &[(1, va(OBJ_FOV + 0x14)), (17, 0x1234_0000)],
    );
    f.rel(CAMERA + 27, THUNK);
    f.rel(CAMERA + 42, THUNK);
    f.code(THUNK, "FF 25 00 00 00 00", &[(2, va(IAT))]);

    // --- root constructor, its position thunk and the position function
    f.code(
        ROOT,
        "68 00 00 40 44 68 00 00 80 44 53 53 8B CF E8 00 00 00 00 53 53 8B CD E8 00 00 00 00 \
         68 00 00 40 44 68 00 00 80 44 53 53 8B CD E8 00 00 00 00",
        &[],
    );
    f.rel(ROOT + 14, POSITION_FN);
    f.rel(ROOT + 23, ROOT_THUNK);
    f.rel(ROOT + 44, POSITION_FN);
    f.code(ROOT_THUNK, "83 C1 30 E9 00 00 00 00", &[]);
    f.rel(ROOT_THUNK + 3, POSITION_FN);
    f.code(POSITION_FN, "C3", &[]);

    // --- GUI converters (each 17 bytes + 15 bytes of 0xCC padding)
    let (gw, gh) = (va(OBJ_X + 0x14), va(OBJ_Y + 0x14));
    f.code(
        FWD_X,
        "D9 05 00 00 00 00 D8 4C 24 04 D8 0D 00 00 00 00 C3",
        &[(2, gw), (12, va(RECIP_W))],
    );
    f.code(
        FWD_Y,
        "D9 05 00 00 00 00 D8 4C 24 04 D8 0D 00 00 00 00 C3",
        &[(2, gh), (12, va(RECIP_H))],
    );
    f.code(
        INV_X,
        "D9 44 24 04 D8 35 00 00 00 00 D8 0D 00 00 00 00 C3",
        &[(6, gw), (12, va(CANVAS_W))],
    );
    f.code(
        INV_Y,
        "D9 44 24 04 D8 35 00 00 00 00 D8 0D 00 00 00 00 C3",
        &[(6, gh), (12, va(CANVAS_H))],
    );
    f.code(EXTRA_V, "D8 0D 00 00 00 00 C3", &[(2, va(RECIP_H))]);

    // --- mouse mapper
    f.code(
        MOUSE,
        "F3 0F 2A 04 24 F3 0F 59 05 00 00 00 00 F3 0F 5E 05 00 00 00 00 8B 4C 24 0C 8B 54 24 10 \
         F3 0F 11 01 F3 0F 2A 44 24 04 F3 0F 59 05 00 00 00 00 F3 0F 5E 05 00 00 00 00 \
         F3 0F 11 02 83 C4 08 C2 08 00",
        &[(9, va(MOUSE_W)), (17, gw), (43, va(MOUSE_H)), (51, gh)],
    );

    // --- CVar static initialisers + constructors
    let (int_ctor, bool_ctor) = (TEXT + 0x900, TEXT + 0xA00);
    for (at, obj, name, default) in [
        (TEXT + 0x700, OBJ_X, 0x200, 800u32),
        (TEXT + 0x720, OBJ_Y, 0x210, 600),
        (TEXT + 0x740, OBJ_FOV, 0x220, 160),
    ] {
        f.code(
            at,
            "68 00 00 00 00 6A 02 68 00 00 00 00 68 00 00 00 00 B9 00 00 00 00 E8 00 00 00 00",
            &[],
        );
        f.u32(at + 8, default);
        f.u32(at + 13, va(RDATA + name));
        f.u32(at + 18, va(obj));
        f.rel(at + 22, int_ctor);
    }
    let at = TEXT + 0x760;
    f.code(
        at,
        "68 00 00 00 00 6A 02 6A 00 68 00 00 00 00 B9 00 00 00 00 E8 00 00 00 00",
        &[],
    );
    f.u32(at + 10, va(RDATA + 0x230));
    f.u32(at + 15, va(OBJ_FS));
    f.rel(at + 19, bool_ctor);
    f.code(int_ctor + 0x20, "E8 00 00 00 00 C3", &[]);
    f.rel(int_ctor + 0x20, SETTERS[1]);
    f.code(bool_ctor + 0x20, "E8 00 00 00 00 C3", &[]);
    f.rel(bool_ctor + 0x20, SETTERS[2]);

    // --- the five setters (float, int, bool, two string flavours)
    let prologue = "64 A1 00 00 00 00 6A FF 68 11 22 33 44 50 64 89 25 00 00 00 00";
    let body = "56 8B F1 F6 46 06 01";
    f.code(
        SETTERS[0],
        &format!("{prologue} 81 EC A0 00 00 00 {body}"),
        &[],
    );
    f.code(SETTERS[1], &format!("{prologue} 83 EC 60 {body}"), &[]);
    f.code(SETTERS[2], &format!("{prologue} 83 EC 60 {body}"), &[]);
    f.code(SETTERS[2] + 53, "53 8A 5C 24 78", &[]);
    f.code(SETTERS[3], &format!("{prologue} 83 EC 20 {body}"), &[]);
    f.code(SETTERS[4], &format!("{prologue} 83 EC 20 {body}"), &[]);
    f.0
}

fn image() -> Image {
    Image::from_mapped(fixture(), BASE).expect("fixture image")
}

fn targets() -> HookTargets {
    HookTargets {
        entries: [
            0x5000_0000,
            0x5000_0100,
            0x5000_0200,
            0x5000_0300,
            0x5000_0400,
        ],
        gateway_va: 0x6000_0000,
    }
}

fn settings(w: u32, h: u32, keep: bool) -> Settings {
    Settings {
        width: w,
        height: h,
        windowed: true,
        keep_ui_aspect: keep,
        base_fov: 0,
    }
}

fn layout() -> (Image, Layout) {
    let image = image();
    let layout = recognize(&image).expect("synthetic engine must be recognised");
    (image, layout)
}

#[test]
fn recognises_the_synthetic_engine() {
    let (image, l) = layout();
    assert_eq!(l.camera_aspect, CAMERA + 6);
    assert_eq!(l.cvars.setters, SETTERS);
    assert_eq!(l.cvars.bool_setter, SETTERS[2]);
    assert_eq!(l.gui.vertical_refs.len(), 2, "fwd Y + extra reader");
    assert_eq!(l.cvars.width_obj, va(OBJ_X));
    assert_eq!(l.cvars.default_fov, 160);
    assert!(l.describe(&image).contains("setters"));
}

#[test]
fn centred_plan_rewrites_the_expected_places() {
    let (image, l) = layout();
    let plan = Plan::build(&image, &l, &settings(3440, 1440, true), &targets()).unwrap();
    plan.validate(&image).unwrap();
    let find = |what: &str| {
        plan.writes
            .iter()
            .find(|w| w.what == what)
            .unwrap_or_else(|| panic!("no {what}"))
    };
    let f32_at = |w: &em4_asi::plan::Write| {
        f32::from_bits(u32::from_le_bytes(w.replacement[..4].try_into().unwrap()))
    };
    assert!((f32_at(find("camera aspect ratio")) - 3440.0 / 1440.0).abs() < 1e-5);
    let canvas = f32_at(find("GUI canvas width"));
    assert!((canvas - 3440.0 / 1.875).abs() < 0.01, "{canvas}");
    assert_eq!(
        f32_at(find("GUI canvas width")),
        f32_at(find("mouse mapping width"))
    );
    assert_eq!(
        f32_at(find("GUI canvas width")),
        f32_at(find("root clip width"))
    );
    // The root call is redirected into the first stub, which chains to the second and then the thunk.
    let call = find("root position call -> stub");
    assert_eq!(call.rva, ROOT + 24);
    let stub_x = find("root offset stub (x)");
    assert_eq!(stub_x.rva, FWD_X + 17);
    assert_eq!(&stub_x.replacement[..4], &[0xC7, 0x44, 0x24, 0x04]);
    let stub_y = find("root offset stub (y)");
    assert_eq!(stub_y.rva, FWD_Y + 17);
    assert_eq!(&stub_y.replacement[..4], &[0xC7, 0x44, 0x24, 0x08]);
    // Vertical operands now point at the private 1/height constant.
    let private = va(INV_X + 17).to_le_bytes();
    let operands: Vec<_> = plan
        .writes
        .iter()
        .filter(|w| w.what == "GUI vertical scale operand")
        .collect();
    assert_eq!(operands.len(), 2);
    assert!(operands.iter().all(|w| w.replacement == private));
    // Five detours, five gateways.
    assert_eq!(
        plan.writes
            .iter()
            .filter(|w| w.what == "CVar setter hook")
            .count(),
        SETTER_COUNT
    );
    assert_eq!(plan.gateways.len(), 80);
    assert_eq!(&plan.gateways[..6], &[0x64, 0xA1, 0, 0, 0, 0]);
}

#[test]
fn writes_are_ordered_by_dependency_not_address() {
    let (image, l) = layout();
    let plan = Plan::build(&image, &l, &settings(3440, 1440, true), &targets()).unwrap();
    assert!(plan.writes.windows(2).all(|p| p[0].stage <= p[1].stage));
    let n = plan.writes.len();
    assert!(
        plan.writes[n - SETTER_COUNT..]
            .iter()
            .all(|w| w.stage == Stage::Detour)
    );
    // The root call redirect comes right before the detours, after both stubs and every constant.
    let call = plan
        .writes
        .iter()
        .position(|w| w.stage == Stage::Redirect)
        .unwrap();
    assert_eq!(call, n - SETTER_COUNT - 1);
    let stubs_at = |what: &str| plan.writes.iter().position(|w| w.what == what).unwrap();
    assert!(stubs_at("root offset stub (x)") < call && stubs_at("root offset stub (y)") < call);
    assert!(stubs_at("private GUI 1/canvas height") < stubs_at_first_operand(&plan));
    // The address order would have put the call redirect (RVA ~0x1218) before the stub bodies.
    assert!(plan.writes[call].rva < plan.writes[stubs_at("root offset stub (x)")].rva);
}

fn stubs_at_first_operand(plan: &Plan) -> usize {
    plan.writes
        .iter()
        .position(|w| w.stage == Stage::Operand)
        .unwrap()
}

#[test]
fn stretched_plan_only_touches_camera_and_hooks() {
    let (image, l) = layout();
    let plan = Plan::build(&image, &l, &settings(1920, 1080, false), &targets()).unwrap();
    assert_eq!(plan.writes.len(), 1 + SETTER_COUNT);
}

#[test]
fn plan_applies_through_the_memory_trait_and_patched_code_is_refused() {
    let (image, l) = layout();
    let plan = Plan::build(&image, &l, &settings(2560, 1080, true), &targets()).unwrap();
    let mut mem = BufferMemory::new(image.bytes().to_vec());
    let applied = apply(&plan, &mut mem).unwrap();
    assert_eq!(applied.writes, plan.writes.len());
    assert!(applied.warning.is_none());
    assert!(mem.protected, "protections restored");
    for w in &plan.writes {
        assert_eq!(mem.read(w.rva, w.len()).unwrap(), w.replacement);
    }
    let patched = Image::from_mapped(mem.data.clone(), BASE).unwrap();
    let err = recognize(&patched).unwrap_err();
    assert_eq!(err.kind, Kind::Inconsistent);
    assert!(err.message.contains("already modified"));
}

#[test]
fn failure_at_any_write_rolls_everything_back() {
    let (image, l) = layout();
    let plan = Plan::build(&image, &l, &settings(2560, 1080, true), &targets()).unwrap();
    for failing in 0..plan.writes.len() {
        let mut mem = BufferMemory::new(image.bytes().to_vec());
        mem.fail_write = Some(failing);
        let err = apply(&plan, &mut mem).unwrap_err();
        assert_eq!(err.kind, Kind::Memory);
        assert_eq!(
            mem.data,
            image.bytes(),
            "write #{failing} must be rolled back completely"
        );
        assert!(
            mem.protected,
            "protections restored after failure #{failing}"
        );
    }
}

#[test]
fn flush_unprotect_and_restore_failures_are_handled() {
    let (image, l) = layout();
    let plan = Plan::build(&image, &l, &settings(2560, 1080, true), &targets()).unwrap();

    let mut mem = BufferMemory::new(image.bytes().to_vec());
    mem.fail_flush = true;
    assert!(apply(&plan, &mut mem).is_err());
    assert_eq!(mem.data, image.bytes(), "flush failure rolls back");

    let mut mem = BufferMemory::new(image.bytes().to_vec());
    mem.fail_unprotect = true;
    assert!(apply(&plan, &mut mem).is_err());
    assert_eq!(
        mem.data,
        image.bytes(),
        "no byte written when protections cannot be lifted"
    );
    assert_eq!(mem.writes_seen, 0);

    // A restore failure is only a warning: the patch itself stays applied.
    let mut mem = BufferMemory::new(image.bytes().to_vec());
    mem.fail_restore = true;
    let applied = apply(&plan, &mut mem).unwrap();
    assert!(applied.warning.is_some());
    assert_ne!(mem.data, image.bytes());
}

#[test]
fn live_bytes_that_differ_from_the_plan_block_the_transaction() {
    let (image, l) = layout();
    let plan = Plan::build(&image, &l, &settings(2560, 1080, true), &targets()).unwrap();
    let mut changed = image.bytes().to_vec();
    let last = plan.writes.last().unwrap();
    changed[last.rva as usize] ^= 0xFF;
    let mut mem = BufferMemory::new(changed.clone());
    assert!(apply(&plan, &mut mem).is_err());
    assert_eq!(mem.data, changed);
    assert_eq!(
        mem.writes_seen, 0,
        "verification happens before the first write"
    );
}

#[test]
fn overlapping_writes_are_rejected_by_validation() {
    let (image, l) = layout();
    let mut plan = Plan::build(&image, &l, &settings(2560, 1080, true), &targets()).unwrap();
    let mut dup = plan.writes[0].clone();
    dup.rva += 1; // overlaps the first write
    dup.expected = image.slice(dup.rva, dup.len()).unwrap().to_vec();
    plan.writes.insert(1, dup);
    assert!(plan.validate(&image).is_err());
}

#[test]
fn every_single_anchor_byte_flip_is_refused_without_writes() {
    let (image, l) = layout();
    let probes: Vec<(&str, u32)> = vec![
        ("camera aspect", CAMERA + 6),
        ("camera import thunk", THUNK),
        ("root ctor", ROOT + 10),
        ("root thunk", ROOT_THUNK),
        ("fwd X", FWD_X),
        ("inv Y", INV_Y + 4),
        ("mouse", MOUSE + 22),
        ("setter prologue", SETTERS[3] + 8),
        ("setter body", SETTERS[0] + 28),
        ("setter frame", SETTERS[4] + 22),
        ("canvas const", CANVAS_H),
        ("recip const", RECIP_W),
        ("padding", INV_X + 20),
        ("unknown reader", EXTRA_V + 1),
    ];
    for (name, rva) in probes {
        let mut bytes = image.bytes().to_vec();
        bytes[rva as usize] ^= 0x40;
        let broken = Image::from_mapped(bytes, BASE).unwrap();
        // Either recognition refuses, or (if the flipped byte is in a wildcard)
        // the layout must be identical, never a half-valid one.
        match recognize(&broken) {
            Err(e) => assert!(
                matches!(e.kind, Kind::NotRecognised | Kind::Inconsistent),
                "{name}: {e}"
            ),
            Ok(other) => assert_eq!(other, l, "{name}: wildcard byte must not change the layout"),
        }
    }
}

#[test]
fn ambiguous_code_is_refused() {
    let image = image();
    // Duplicate the camera call somewhere else in .text: now two anchors match.
    let mut bytes = image.bytes().to_vec();
    let copy = bytes[CAMERA as usize..CAMERA as usize + 46].to_vec();
    let at = (TEXT + 0x1800) as usize;
    bytes[at..at + 46].copy_from_slice(&copy);
    // Re-point the copied call at the import thunk (rel32 is position dependent).
    let rel = THUNK.wrapping_sub(at as u32 + 27 + 5);
    bytes[at + 28..at + 32].copy_from_slice(&rel.to_le_bytes());
    let err = recognize(&Image::from_mapped(bytes, BASE).unwrap()).unwrap_err();
    assert_eq!(err.kind, Kind::NotRecognised);
    assert!(err.message.contains("ambiguous"), "{err}");
}

#[test]
fn relocated_images_are_planned_against_their_real_base() {
    let moved = Image::from_mapped(fixture(), 0x1000_0000).unwrap();
    // Absolute operands inside the fixture still say 0x40xxxx, as in an image
    // whose relocations were not applied: recognition must not silently accept it.
    assert!(recognize(&moved).is_err());
}

#[test]
fn only_an_engine_host_is_identified() {
    use em4_asi::recognize::is_emergency4_host;
    // The fixture imports vision71.dll!...VisRenderer_cl but not vBase71.dll: not enough.
    assert!(!is_emergency4_host(&image()));
    // Add a vBase71.dll import descriptor and it becomes a positive identification.
    let mut bytes = fixture();
    let desc = (RDATA + 0x400 + 20) as usize;
    let put = |b: &mut Vec<u8>, at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    put(&mut bytes, desc, RDATA + 0x4F0); // INT
    put(&mut bytes, desc + 12, RDATA + 0x500); // dll name
    put(&mut bytes, desc + 16, RDATA + 0x310); // IAT
    put(&mut bytes, (RDATA + 0x4F0) as usize, RDATA + 0x520);
    bytes[(RDATA + 0x500) as usize..][..10].copy_from_slice(b"vBase71.dl");
    bytes[(RDATA + 0x50A) as usize..][..2].copy_from_slice(b"l\0");
    bytes[(RDATA + 0x522) as usize..][..8].copy_from_slice(b"?Foo@@Y\0");
    assert!(is_emergency4_host(
        &Image::from_mapped(bytes, BASE).unwrap()
    ));
}

#[test]
fn encrypted_code_is_reported_as_such() {
    let mut bytes = fixture();
    let mut x: u32 = 0x1234_5678;
    for b in &mut bytes[TEXT as usize..TEXT as usize + 0x3000] {
        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *b = (x >> 24) as u8;
    }
    let image = Image::from_mapped(bytes, BASE).unwrap();
    assert!(image.code_looks_packed());
    let err = recognize(&image).unwrap_err();
    assert!(err.message.contains("encrypted or packed"), "{err}");
    assert!(!self::image().code_looks_packed());
}
