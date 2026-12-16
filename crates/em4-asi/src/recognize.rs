//! Recognition of the Vision 7.1 / MSVC x86 engine code in `Em4.exe`.
//!
//! Nothing here is keyed on file name, language or a whole-file hash. The
//! recogniser finds a handful of small, structurally unique code fragments,
//! follows their data operands, and insists that the independent fragments
//! agree with each other (the same screen-width global in the GUI converters,
//! the mouse mapper and the `r_xres` CVar, and so on). It also insists on the
//! *original* constants (1024, 768, 4:3, `0xCC` padding): a modified
//! executable is refused instead of patched twice.
//!
//! The result is a [`Layout`]: every address the patch plan needs.

use crate::error::{Error, Result};
use crate::image::Image;
use crate::pattern::{Pattern, exactly_one};
use std::fmt::Write as _;

/// Number of typed CVar setters that get hooked.
pub const SETTER_COUNT: usize = 5;

/// `0x3FAAAAAB`, the 4:3 aspect the camera call hard-codes.
const F1024: u32 = 0x4480_0000;
const F768: u32 = 0x4440_0000;
/// 1/1024 and 1/768 as the compiler stored them.
const RECIP_1024_BITS: u32 = 0x3A80_0000;
const RECIP_768_BITS: u32 = 0x3AAA_AAAB;

/// Camera projection call: `PerspectiveToAngles(fov, &out, renderer, aspect)`.
/// `A1` loads the `r_fov` value, the first `68` pushes the aspect as a float
/// immediate (the only place the engine's world aspect lives), the final call
/// is checked separately to really be the imported engine method.
const CAMERA: &str = "A1 ?? ?? ?? ?? 68 AB AA AA 3F 8D 4C 24 ?? 51 8B 0D ?? ?? ?? ?? 8D 54 24 ?? 52 50 \
                      E8 ?? ?? ?? ?? 8B 4C 24 ?? 8B 54 24 ?? 51 52 E8";
const CAMERA_ANY_ASPECT: &str = "A1 ?? ?? ?? ?? 68 ?? ?? ?? ?? 8D 4C 24 ?? 51 8B 0D ?? ?? ?? ?? 8D 54 24 ?? 52 50 \
                      E8 ?? ?? ?? ?? 8B 4C 24 ?? 8B 54 24 ?? 51 52 E8";
const CAMERA_IMPORT: &str = "PerspectiveToAngles@VisRenderer_cl";

/// Root GUI element constructor. It clips the root to 1024x768
/// (`push 768.0; push 1024.0; ... call SetRect`), positions the root at (0,0)
/// (`push ebx; push ebx; call SetPosition`, ebx == 0) and sets its extent.
/// The first pair of immediates is the outer clip we widen; the second pair
/// (root extent) deliberately stays 1024x768.
const ROOT_CTOR: &str = "68 00 00 40 44 68 00 00 80 44 53 53 8B CF E8 ?? ?? ?? ?? 53 53 8B CD E8 ?? ?? ?? ?? \
                         68 00 00 40 44 68 00 00 80 44 53 53 8B CD E8";

/// GUI -> screen conversion: `st0 = [screen_extent] * x * [1/canvas_extent]`.
const GUI_FORWARD: &str = "D9 05 ?? ?? ?? ?? D8 4C 24 04 D8 0D ?? ?? ?? ?? C3";
/// Screen -> GUI conversion: `st0 = x / [screen_extent] * [canvas_extent]`.
const GUI_INVERSE: &str = "D9 44 24 04 D8 35 ?? ?? ?? ?? D8 0D ?? ?? ?? ?? C3";

/// Mouse pixel -> GUI coordinate mapper (SSE): `x * canvas_w / screen_w`,
/// `y * canvas_h / screen_h`, written through two out-pointers.
const MOUSE_MAP: &str = "F3 0F 2A 04 24 F3 0F 59 05 ?? ?? ?? ?? F3 0F 5E 05 ?? ?? ?? ?? 8B 4C 24 0C 8B 54 24 10 \
                         F3 0F 11 01 F3 0F 2A 44 24 04 F3 0F 59 05 ?? ?? ?? ?? F3 0F 5E 05 ?? ?? ?? ?? \
                         F3 0F 11 02 83 C4 08 C2 08 00";

/// `push default; push 2; push <name>... ; mov ecx, <object>; call ctor`:
/// the compiler-generated static initialiser of an integer CVar.
const INT_CVAR_INIT: &str =
    "68 ?? ?? ?? ?? 6A 02 68 ?? ?? ?? ?? 68 ?? ?? ?? ?? B9 ?? ?? ?? ?? E8 ?? ?? ?? ??";
/// Same for a boolean CVar (`push 0/1` instead of a 32-bit default).
const BOOL_CVAR_INIT: &str =
    "68 ?? ?? ?? ?? 6A 02 6A ?? 68 ?? ?? ?? ?? B9 ?? ?? ?? ?? E8 ?? ?? ?? ??";

/// Typed CVar setters start with the SEH prologue
/// `mov eax, fs:[0]; push -1; push handler; push eax; mov fs:[0], esp`.
/// The first instruction is six bytes, position independent, and therefore
/// safe to copy into a gateway.
const SETTER_PROLOGUE: &str = "64 A1 00 00 00 00 6A FF 68 ?? ?? ?? ?? 50 64 89 25 00 00 00 00";
/// First six bytes of every setter (the instruction the hook replaces).
pub const SETTER_HEAD: [u8; 6] = [0x64, 0xA1, 0, 0, 0, 0];
/// After the frame allocation each setter begins `push esi; mov esi,ecx;
/// test byte [esi+6],1` (the read-only flag check).
const SETTER_BODY: [u8; 7] = [0x56, 0x8B, 0xF1, 0xF6, 0x46, 0x06, 0x01];

const PAD_LEN: u32 = 15;
const WINDOW_SLACK: u32 = 0x2000;

/// Everything the patch plan needs, as RVAs (code/data to rewrite) or absolute
/// addresses (objects the runtime hooks compare against).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    pub base: u32,
    /// Camera: RVA of the aspect float immediate, absolute address of the `r_fov` value.
    pub camera_aspect: u32,
    pub fov_value_va: u32,
    pub gui: GuiLayout,
    pub cvars: CvarLayout,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuiLayout {
    /// RVAs of the two float immediates (`push 768.0`/`push 1024.0`) of the outer clip.
    pub clip_height: u32,
    pub clip_width: u32,
    /// RVA of the `call` that positions the root element and its target (absolute).
    pub root_call: u32,
    pub root_call_target_va: u32,
    /// Forward / inverse converter functions (RVAs).
    pub forward_x: u32,
    pub forward_y: u32,
    pub inverse_x: u32,
    pub inverse_y: u32,
    /// Float constants (RVAs): canvas extents, 1/canvas width, shared 1/768 constant.
    pub canvas_width: u32,
    pub canvas_height: u32,
    pub recip_width: u32,
    pub recip_height_shared: u32,
    pub mouse_width: u32,
    pub mouse_height: u32,
    /// RVAs of every dword operand that reads the shared 1/768 constant inside the GUI code.
    pub vertical_refs: Vec<u32>,
    /// Absolute address of the position-setter function the root call ends up in.
    pub position_fn_va: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CvarLayout {
    /// Absolute addresses of the static CVar objects.
    pub width_obj: u32,
    pub height_obj: u32,
    pub fov_obj: u32,
    pub fullscreen_obj: u32,
    /// Engine default of `r_fov`.
    pub default_fov: u32,
    /// RVAs of the five typed setters, ascending.
    pub setters: [u32; SETTER_COUNT],
    /// RVA of the boolean setter (member of `setters`) reached from `r_fullscreen`.
    pub bool_setter: u32,
}

/// Positive identification of the host process: the main module imports the
/// Vision engine DLLs the game links against (`vision71.dll`, `vBase71.dll`)
/// and uses the renderer class the camera call belongs to. Import names are
/// plain data that the copy-protection wrapper leaves intact, so this holds
/// for the encrypted Steam executable and for an unpacked one alike, and it is
/// checked *before* the plugin creates a log, a mutex or any hook.
pub fn is_emergency4_host(image: &Image) -> bool {
    let imports_from = |dll: &str| {
        image
            .imports()
            .any(|(_, i)| i.dll.eq_ignore_ascii_case(dll))
    };
    imports_from("vBase71.dll")
        && image.imports().any(|(_, i)| {
            i.dll.eq_ignore_ascii_case("vision71.dll") && i.name.contains("@VisRenderer_cl")
        })
}

/// Runs the complete recognition. A failure never has side effects.
pub fn recognize(image: &Image) -> Result<Layout> {
    recognize_inner(image).map_err(|e| {
        if e.kind == crate::error::Kind::NotRecognised && image.code_looks_packed() {
            Error::not_recognised(format!(
                "{}; the code section looks encrypted or packed (copy-protection wrapper?) and can \
                 only be recognised after the wrapper has unpacked it",
                e.message
            ))
        } else {
            e
        }
    })
}

fn recognize_inner(image: &Image) -> Result<Layout> {
    let (camera_aspect, fov_value_va) = find_camera(image)?;
    let gui = find_gui(image)?;
    let cvars = find_cvars(image, &gui, fov_value_va)?;
    Ok(Layout {
        base: image.base(),
        camera_aspect,
        fov_value_va,
        gui,
        cvars,
    })
}

// ---------------------------------------------------------------- helpers

fn expect_u32(image: &Image, rva: u32, bits: u32, what: &str) -> Result<()> {
    let found = image.u32(rva)?;
    if found == bits {
        Ok(())
    } else {
        Err(Error::inconsistent(format!(
            "{what} at {:#010x} is {found:#010x} (float {}), expected {bits:#010x}: \
             the executable differs from the original",
            image.va(rva),
            f32::from_bits(found)
        )))
    }
}

fn expect_padding(image: &Image, rva: u32, what: &str) -> Result<()> {
    let bytes = image.slice(rva, PAD_LEN as usize)?;
    if bytes.iter().all(|&b| b == 0xCC) {
        Ok(())
    } else {
        Err(Error::inconsistent(format!(
            "alignment padding for {what} at {:#010x} is not free (0xCC)",
            image.va(rva)
        )))
    }
}

fn data_rva(image: &Image, operand_rva: u32) -> Result<u32> {
    image.rva_of(image.u32(operand_rva)?)
}

// ----------------------------------------------------------------- camera

fn find_camera(image: &Image) -> Result<(u32, u32)> {
    let imports_ok = |at: &u32| image.calls_import(*at + 27, CAMERA_IMPORT);
    let strict: Vec<u32> = Pattern::new(CAMERA)
        .find_all(image)
        .into_iter()
        .filter(imports_ok)
        .collect();
    match exactly_one("camera projection call", strict) {
        Ok(at) => Ok((at + 6, image.u32(at + 1)?)),
        Err(strict_err) => {
            // Distinguish "different build" from "someone changed the aspect".
            let loose: Vec<u32> = Pattern::new(CAMERA_ANY_ASPECT)
                .find_all(image)
                .into_iter()
                .filter(imports_ok)
                .collect();
            if let [at] = loose.as_slice() {
                let bits = image.u32(*at + 6)?;
                return Err(Error::inconsistent(format!(
                    "camera aspect at {:#010x} is {} instead of 4:3: the executable was already \
                     modified (by another tool or by an earlier patch in this process)",
                    image.va(*at + 6),
                    f32::from_bits(bits)
                )));
            }
            Err(strict_err)
        }
    }
}

// -------------------------------------------------------------------- GUI

/// Four GUI converter functions that belong together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Converters {
    forward_x: u32,
    forward_y: u32,
    inverse_x: u32,
    inverse_y: u32,
}

fn find_gui(image: &Image) -> Result<GuiLayout> {
    // Root constructor and the position setter its `call` ends in.
    let root = exactly_one(
        "root GUI constructor",
        Pattern::new(ROOT_CTOR).find_all(image),
    )?;
    let (clip_height, clip_width, root_call) = (root + 1, root + 6, root + 23);
    let thunk_va = image.branch_target(root_call)?;
    let thunk = image.rva_of(thunk_va)?;
    // `add ecx, 30h; jmp position_fn`: adjusts `this` to the embedded element.
    if image.slice(thunk, 3)? != [0x83, 0xC1, 0x30] {
        return Err(Error::inconsistent(
            "root position call does not enter the expected thunk",
        ));
    }
    let position_fn_va = image.branch_target(thunk + 3)?;
    let position_fn = image.rva_of(position_fn_va)?;

    let conv = find_converters(image, position_fn)?;
    let global_w = image.u32(conv.forward_x + 2)?;
    let global_h = image.u32(conv.forward_y + 2)?;
    let canvas_width = data_rva(image, conv.inverse_x + 12)?;
    let canvas_height = data_rva(image, conv.inverse_y + 12)?;
    let recip_width = data_rva(image, conv.forward_x + 12)?;
    let recip_height_shared = data_rva(image, conv.forward_y + 12)?;
    let recip_height_va = image.u32(conv.forward_y + 12)?;

    expect_u32(image, canvas_width, F1024, "GUI canvas width")?;
    expect_u32(image, canvas_height, F768, "GUI canvas height")?;
    expect_u32(image, recip_width, RECIP_1024_BITS, "GUI 1/width")?;
    expect_u32(image, recip_height_shared, RECIP_768_BITS, "GUI 1/height")?;
    expect_u32(image, clip_height, F768, "root clip height")?;
    expect_u32(image, clip_width, F1024, "root clip width")?;

    let (mouse_width, mouse_height, mouse_fn) = find_mouse(image, global_w, global_h)?;
    expect_u32(image, mouse_width, F1024, "mouse mapping width")?;
    expect_u32(image, mouse_height, F768, "mouse mapping height")?;

    // Free alignment gaps (0xCC) that will host the root-offset stubs and a
    // private 1/height constant; the shared one is used elsewhere in the game.
    for (rva, what) in [
        (conv.forward_x + 17, "root X offset stub"),
        (conv.forward_y + 17, "root Y offset stub"),
        (conv.inverse_x + 17, "private 1/height constant"),
    ] {
        expect_padding(image, rva, what)?;
    }

    let vertical_refs = find_vertical_refs(image, conv.forward_x, position_fn, recip_height_va)?;
    let lowest = mouse_fn.min(root).min(conv.forward_x);
    let window = (
        lowest.saturating_sub(WINDOW_SLACK),
        position_fn.max(root) + WINDOW_SLACK,
    );
    for (rva, what) in [
        (canvas_width, "canvas width"),
        (canvas_height, "canvas height"),
        (recip_width, "1/canvas width"),
        (mouse_width, "mouse width"),
        (mouse_height, "mouse height"),
    ] {
        confine_uses(image, rva, window, what)?;
    }

    Ok(GuiLayout {
        clip_height,
        clip_width,
        root_call,
        root_call_target_va: thunk_va,
        forward_x: conv.forward_x,
        forward_y: conv.forward_y,
        inverse_x: conv.inverse_x,
        inverse_y: conv.inverse_y,
        canvas_width,
        canvas_height,
        recip_width,
        recip_height_shared,
        mouse_width,
        mouse_height,
        vertical_refs,
        position_fn_va,
    })
}

/// Finds the forward-X, forward-Y, inverse-X, inverse-Y quadruple: they are
/// laid out back to back (each < 128 bytes after the previous), the inverses
/// divide by the same screen-extent globals the forwards multiply by, and the
/// root position function sits within 64 KiB after them.
fn find_converters(image: &Image, position_fn: u32) -> Result<Converters> {
    let forward = Pattern::new(GUI_FORWARD).find_all(image);
    let inverse = Pattern::new(GUI_INVERSE).find_all(image);
    let near = |from: u32, to: u32| to > from && to - from < 128;
    let mut found = Vec::new();
    for &fx in &forward {
        for &fy in forward.iter().filter(|&&fy| near(fx, fy)) {
            let (gx, gy) = (image.u32(fx + 2)?, image.u32(fy + 2)?);
            for &ix in inverse.iter().filter(|&&ix| near(fy, ix)) {
                if image.u32(ix + 6)? != gx {
                    continue;
                }
                for &iy in inverse.iter().filter(|&&iy| near(ix, iy)) {
                    let close = position_fn > iy && position_fn - iy < 0x1_0000;
                    if image.u32(iy + 6)? == gy && close {
                        found.push(Converters {
                            forward_x: fx,
                            forward_y: fy,
                            inverse_x: ix,
                            inverse_y: iy,
                        });
                    }
                }
            }
        }
    }
    found.sort();
    found.dedup();
    match found.as_slice() {
        [one] => Ok(*one),
        [] => Err(Error::not_recognised(
            "GUI coordinate converters: no consistent family",
        )),
        many => Err(Error::not_recognised(format!(
            "GUI coordinate converters: {} candidate families (ambiguous)",
            many.len()
        ))),
    }
}

fn find_mouse(image: &Image, global_w: u32, global_h: u32) -> Result<(u32, u32, u32)> {
    let hits = Pattern::new(MOUSE_MAP)
        .find_all(image)
        .into_iter()
        .filter(|&at| {
            image.u32(at + 17).is_ok_and(|v| v == global_w)
                && image.u32(at + 51).is_ok_and(|v| v == global_h)
        })
        .collect();
    let at = exactly_one("GUI mouse coordinate mapping", hits)?;
    Ok((data_rva(image, at + 9)?, data_rva(image, at + 43)?, at))
}

/// Every operand reading the shared 1/768 constant inside the GUI code must be
/// a plain float-memory operand (`fmul [m32]`, `movss/mulss xmm, [m32]`);
/// anything else means the code is not what we analysed.
fn find_vertical_refs(image: &Image, from: u32, to: u32, constant_va: u32) -> Result<Vec<u32>> {
    let code = image.slice(from, (to - from) as usize)?;
    let needle = constant_va.to_le_bytes();
    let mut refs = Vec::new();
    for (i, w) in code.windows(4).enumerate() {
        if w != needle {
            continue;
        }
        let at = from + i as u32;
        let before = image.slice(at - 4, 4)?;
        let fmul = before[2..] == [0xD8, 0x0D];
        let sse = before[0] == 0xF3
            && before[1] == 0x0F
            && matches!(before[2], 0x10 | 0x59)
            && before[3] & 0xC7 == 0x05;
        if !(fmul || sse) {
            return Err(Error::inconsistent(format!(
                "unknown instruction reads the GUI 1/height constant at {:#010x}",
                image.va(at)
            )));
        }
        refs.push(at);
    }
    if refs.len() < 2 {
        return Err(Error::not_recognised(
            "GUI vertical reciprocal references not found",
        ));
    }
    Ok(refs)
}

/// A constant that is rewritten in place must not be read by unrelated code:
/// every executable-section dword equal to its address has to lie in the GUI
/// code window.
fn confine_uses(image: &Image, constant_rva: u32, window: (u32, u32), what: &str) -> Result<()> {
    let needle = image.va(constant_rva).to_le_bytes();
    for section in image.sections().iter().filter(|s| s.executable()) {
        let data = image.slice(section.rva, section.size as usize)?;
        for (i, w) in data.windows(4).enumerate() {
            let at = section.rva + i as u32;
            if w == needle && !(window.0..=window.1).contains(&at) {
                return Err(Error::inconsistent(format!(
                    "the {what} constant is also referenced outside the GUI code ({:#010x})",
                    image.va(at)
                )));
            }
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ CVars

struct IntCvar {
    object: u32,
    ctor_va: u32,
    default: u32,
}

fn find_int_cvar(image: &Image, name: &str) -> Result<IntCvar> {
    let mut hits = Vec::new();
    for at in Pattern::new(INT_CVAR_INIT).find_all(image) {
        let named = image
            .rva_of(image.u32(at + 13)?)
            .and_then(|r| image.c_string(r))
            .is_ok_and(|s| s == name);
        if named {
            hits.push(at);
        }
    }
    let at = exactly_one(&format!("CVar {name}"), hits)?;
    Ok(IntCvar {
        object: image.u32(at + 18)?,
        ctor_va: image.branch_target(at + 22)?,
        default: image.u32(at + 8)?,
    })
}

fn find_fullscreen_cvar(image: &Image) -> Result<(u32, u32)> {
    let mut hits = Vec::new();
    for at in Pattern::new(BOOL_CVAR_INIT).find_all(image) {
        let named = image
            .rva_of(image.u32(at + 10)?)
            .and_then(|r| image.c_string(r))
            .is_ok_and(|s| s == "r_fullscreen");
        if named && image.u8(at + 8)? <= 1 {
            hits.push(at);
        }
    }
    let at = exactly_one("CVar r_fullscreen", hits)?;
    Ok((image.u32(at + 15)?, image.branch_target(at + 19)?))
}

fn find_cvars(image: &Image, gui: &GuiLayout, fov_value_va: u32) -> Result<CvarLayout> {
    let global_w = image.u32(gui.forward_x + 2)?;
    let global_h = image.u32(gui.forward_y + 2)?;
    let (xres, yres, fov) = (
        find_int_cvar(image, "r_xres")?,
        find_int_cvar(image, "r_yres")?,
        find_int_cvar(image, "r_fov")?,
    );
    let value_offset = crate::enforce::CVAR_FLOAT as u32;
    if xres.object + value_offset != global_w
        || yres.object + value_offset != global_h
        || fov.object + value_offset != fov_value_va
    {
        return Err(Error::inconsistent(
            "r_xres/r_yres/r_fov objects do not match the GUI and camera code operands",
        ));
    }
    if xres.ctor_va != yres.ctor_va || xres.ctor_va != fov.ctor_va {
        return Err(Error::inconsistent("integer CVar constructors disagree"));
    }
    if !(1..10_000).contains(&fov.default) {
        return Err(Error::inconsistent(format!(
            "implausible r_fov default {}",
            fov.default
        )));
    }
    let (fullscreen_obj, bool_ctor_va) = find_fullscreen_cvar(image)?;
    for object in [xres.object, yres.object, fov.object, fullscreen_obj] {
        let rva = image.rva_of(object)?;
        let writable = image
            .sections()
            .iter()
            .any(|s| s.writable() && rva >= s.rva && rva < s.rva + s.size);
        if !writable {
            return Err(Error::inconsistent(format!(
                "CVar object {object:#010x} is not in writable data"
            )));
        }
    }
    let int_setter = find_called_setter(
        image,
        image.rva_of(xres.ctor_va)?,
        &[0x83, 0xEC, 0x60],
        21,
        None,
    )?;
    let setters = find_setter_family(image, int_setter)?;
    let bool_setter = find_called_setter(
        image,
        image.rva_of(bool_ctor_va)?,
        &[0x83, 0xEC, 0x60],
        21,
        Some((53, &[0x53, 0x8A, 0x5C, 0x24, 0x78])),
    )?;
    if !setters.contains(&bool_setter) {
        return Err(Error::inconsistent(
            "boolean setter is not part of the setter family",
        ));
    }
    Ok(CvarLayout {
        width_obj: xres.object,
        height_obj: yres.object,
        fov_obj: fov.object,
        fullscreen_obj,
        default_fov: fov.default,
        setters,
        bool_setter,
    })
}

/// Among the `call rel32` instructions in the first 256 bytes of a constructor,
/// the single callee that starts with the setter prologue followed by
/// `frame` at +21 (and optionally a second marker) is the setter.
fn find_called_setter(
    image: &Image,
    ctor: u32,
    frame: &[u8],
    frame_at: u32,
    marker: Option<(u32, &[u8])>,
) -> Result<u32> {
    let prologue = Pattern::new(SETTER_PROLOGUE);
    let mut hits = Vec::new();
    for at in ctor..ctor + 256 {
        if image.u8(at)? != 0xE8 {
            continue;
        }
        let Ok(target) = image.branch_target(at).and_then(|va| image.rva_of(va)) else {
            continue;
        };
        let setter_like = image
            .slice(target, 64)
            .is_ok_and(|b| prologue.matches_at(b, 0) && b[frame_at as usize..].starts_with(frame));
        let marker_ok = marker.is_none_or(|(off, bytes)| {
            image
                .slice(target + off, bytes.len())
                .is_ok_and(|b| b == bytes)
        });
        if setter_like && marker_ok {
            hits.push(target);
        }
    }
    exactly_one("CVar setter called from constructor", hits)
}

/// The five typed setters sit next to each other: two with a 0x60-byte frame
/// (int, bool), two with 0x20 (string flavours) and one with 0xA0 (float).
fn find_setter_family(image: &Image, anchor: u32) -> Result<[u32; SETTER_COUNT]> {
    let (mut long, mut short, mut float) = (0, 0, 0);
    let mut found = Vec::new();
    for at in Pattern::new(SETTER_PROLOGUE).find_all(image) {
        if at + 0x1000 < anchor || at > anchor + 0x1000 {
            continue;
        }
        let frame = image.slice(at + 21, 6)?;
        let body_at = if frame[..3] == [0x83, 0xEC, 0x60] {
            long += 1;
            at + 24
        } else if frame[..3] == [0x83, 0xEC, 0x20] {
            short += 1;
            at + 24
        } else if frame[..2] == [0x81, 0xEC] && frame[2..] == [0xA0, 0, 0, 0] {
            float += 1;
            at + 27
        } else {
            continue; // an unrelated function with the same prologue
        };
        if image.slice(body_at, SETTER_BODY.len())? != SETTER_BODY {
            return Err(Error::inconsistent(format!(
                "unexpected CVar setter body at {:#010x}",
                image.va(at)
            )));
        }
        found.push(at);
    }
    if (long, short, float) != (2, 2, 1) {
        return Err(Error::not_recognised(format!(
            "CVar setter family incomplete (frames 0x60/0x20/0xA0: {long}/{short}/{float}, expected 2/2/1)"
        )));
    }
    found.sort_unstable();
    let mut out = [0u32; SETTER_COUNT];
    out.copy_from_slice(&found);
    Ok(out)
}

// ----------------------------------------------------------------- report

impl Layout {
    /// Human-readable summary (absolute addresses) for the log file.
    pub fn describe(&self, image: &Image) -> String {
        let va = |rva: u32| image.va(rva);
        let mut s = String::new();
        let _ = writeln!(
            s,
            "camera: aspect immediate at {:#010x}, r_fov value at {:#010x}",
            va(self.camera_aspect),
            self.fov_value_va
        );
        let g = &self.gui;
        let _ = writeln!(
            s,
            "gui: root clip imm {:#010x}/{:#010x}, root position call {:#010x} -> {:#010x} (position fn {:#010x})",
            va(g.clip_width),
            va(g.clip_height),
            va(g.root_call),
            g.root_call_target_va,
            g.position_fn_va
        );
        let _ = writeln!(
            s,
            "gui: converters fwd {:#010x}/{:#010x}, inv {:#010x}/{:#010x}",
            va(g.forward_x),
            va(g.forward_y),
            va(g.inverse_x),
            va(g.inverse_y)
        );
        let _ = writeln!(
            s,
            "gui: canvas {:#010x}/{:#010x}, 1/w {:#010x}, shared 1/h {:#010x} ({} readers), mouse {:#010x}/{:#010x}",
            va(g.canvas_width),
            va(g.canvas_height),
            va(g.recip_width),
            va(g.recip_height_shared),
            g.vertical_refs.len(),
            va(g.mouse_width),
            va(g.mouse_height)
        );
        let c = &self.cvars;
        let _ = writeln!(
            s,
            "cvars: r_xres {:#010x}, r_yres {:#010x}, r_fov {:#010x} (default {}), r_fullscreen {:#010x}",
            c.width_obj, c.height_obj, c.fov_obj, c.default_fov, c.fullscreen_obj
        );
        let setters: Vec<String> = c
            .setters
            .iter()
            .map(|&r| format!("{:#010x}", va(r)))
            .collect();
        let _ = write!(
            s,
            "cvars: setters [{}], boolean setter {:#010x}",
            setters.join(", "),
            va(c.bool_setter)
        );
        s
    }
}
