//! Resolves every engine address and export once, checks the expected bytes and keeps what
//! passed. A failed check switches off only the feature that needs it, and says why.

use super::mem;
use crate::engine::{self, Anchor, exports};
use std::ffi::{CString, c_char, c_void};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};

pub type ConsoleInstanceFn = unsafe extern "C" fn() -> *mut c_void;
pub type ConsoleExecuteFn = unsafe extern "thiscall" fn(*mut c_void, *const c_char) -> u8;
pub type PumpFn = unsafe extern "C" fn() -> u8;
pub type CalcFn =
    unsafe extern "C" fn(*mut crate::gvalue::Raw, *const c_char) -> *mut crate::gvalue::Raw;
pub type SetCallbackFn = unsafe extern "C" fn(usize);
pub type CStrFn = unsafe extern "C" fn() -> *const c_char;
pub type IntFn = unsafe extern "C" fn() -> i32;
pub type ScreenshotFn = unsafe extern "thiscall" fn(*mut c_void, *const c_char, i32) -> i32;

/// What the plugin may use. Addresses are absolute (already relocated).
#[derive(Debug, Default)]
pub struct Game {
    /// Load address minus the image base the table was written for (0 for this exe).
    pub delta: usize,
    pub console_instance: Option<ConsoleInstanceFn>,
    pub console_execute: Option<ConsoleExecuteFn>,
    /// Address of the main loop's pump call and the original pump, if both checked out.
    pub pump_call: Option<(usize, usize)>,
    pub logger_ptr: Option<usize>,
    /// `(vtable, original write method)` of the logger classes, absolute.
    pub logger_vtables: Vec<(usize, usize)>,
    pub nobox_flag: Option<usize>,
    pub map_byte: Option<usize>,
    pub calc: Option<CalcFn>,
    pub set_errmsgcallback: Option<SetCallbackFn>,
    pub errmsgcallback_var: Option<usize>,
    pub lasterror_file: Option<CStrFn>,
    pub lasterror_line: Option<IntFn>,
    pub screenshot: Option<(ScreenshotFn, usize)>,
    /// Human-readable result of every check, for `ping` and the diagnostics log.
    pub checks: Vec<(String, bool, String)>,
}

// SAFETY: `Game` only holds addresses and function pointers into the game image, which are
// valid for the whole process lifetime and carry no thread affinity of their own.
unsafe impl Send for Game {}
unsafe impl Sync for Game {}

fn proc_address(module: usize, name: &str) -> Option<usize> {
    let c = CString::new(name).ok()?;
    // SAFETY: `module` is a loaded module handle and `c` is NUL-terminated.
    unsafe { GetProcAddress(module as _, c.as_ptr().cast()) }.map(|f| f as usize)
}

fn module_handle(name: Option<&str>) -> Option<usize> {
    let wide: Option<Vec<u16>> = name.map(|n| n.encode_utf16().chain(Some(0)).collect());
    let ptr = wide.as_ref().map_or(std::ptr::null(), |w| w.as_ptr());
    // SAFETY: `ptr` is null (main module) or a NUL-terminated UTF-16 string.
    let h = unsafe { GetModuleHandleW(ptr) };
    (!h.is_null()).then_some(h as usize)
}

impl Game {
    fn check(&mut self, name: impl Into<String>, ok: bool, detail: impl Into<String>) -> bool {
        self.checks.push((name.into(), ok, detail.into()));
        ok
    }

    fn anchor(&mut self, a: &Anchor) -> Option<usize> {
        let addr = (a.va as usize).wrapping_add(self.delta);
        let ok = mem::matches(addr, a.expected);
        let detail = if ok {
            format!("0x{addr:08X}")
        } else {
            format!(
                "0x{addr:08X}: expected {:02X?}, found {:02X?}",
                a.expected,
                mem::read(addr, a.expected.len()).unwrap_or_default()
            )
        };
        self.check(a.name, ok, detail).then_some(addr)
    }

    /// Resolves everything. Never fails; check the `Option`s.
    pub fn resolve() -> Game {
        let mut g = Game::default();
        let Some(main) = module_handle(None) else {
            g.check("main module", false, "GetModuleHandle(NULL) failed");
            return g;
        };
        g.delta = main.wrapping_sub(engine::IMAGE_BASE as usize);
        g.check("image base", true, format!("0x{main:08X}"));

        if let (Some(inst), Some(exec)) = (
            g.anchor(&engine::CONSOLE_INSTANCE),
            g.anchor(&engine::CONSOLE_EXECUTE),
        ) {
            // SAFETY: the bytes at both addresses are the verified prologues of these functions
            // with the stated signatures (see `engine`).
            unsafe {
                g.console_instance = Some(std::mem::transmute::<usize, ConsoleInstanceFn>(inst));
                g.console_execute = Some(std::mem::transmute::<usize, ConsoleExecuteFn>(exec));
            }
        }
        if let (Some(site), Some(pump)) = (
            g.anchor(&engine::MAIN_LOOP_PUMP_CALL),
            g.anchor(&engine::PUMP),
        ) {
            let target = mem::read(site, 5)
                .and_then(|b| engine::call_target(site as u32, &b))
                .map(|t| t as usize);
            if g.check(
                "pump call target",
                target == Some(pump),
                format!("{target:X?}"),
            ) {
                g.pump_call = Some((site, pump));
            }
        }
        if g.anchor(&engine::LOGGER_PTR_USE).is_some() {
            g.logger_ptr = Some((engine::LOGGER_PTR as usize).wrapping_add(g.delta));
            for (vt, write) in engine::LOGGER_VTABLES {
                let vt = (vt as usize).wrapping_add(g.delta);
                let write = (write as usize).wrapping_add(g.delta);
                let slot = vt + engine::LOGGER_WRITE_SLOT as usize;
                let found = mem::read_u32(slot).map(|v| v as usize);
                if g.check(
                    format!("logger vtable 0x{vt:08X}"),
                    found == Some(write),
                    format!("slot holds {found:X?}, expected 0x{write:08X}"),
                ) {
                    g.logger_vtables.push((vt, write));
                }
            }
        }
        if g.anchor(&engine::NOBOX_FLAG_USE).is_some() {
            g.nobox_flag = Some((engine::NOBOX_FLAG as usize).wrapping_add(g.delta));
        }
        g.anchor(&engine::ERROR_HANDLER);
        if g.anchor(&engine::MAP_BYTE_USE).is_some() {
            g.map_byte = Some((engine::MAP_BYTE as usize).wrapping_add(g.delta));
        }

        let calc = proc_address(main, exports::G_CALC);
        let set_cb = proc_address(main, exports::G_SET_ERRMSGCALLBACK);
        let le_file = proc_address(main, exports::G_LASTERROR_FILENAME);
        let le_line = proc_address(main, exports::G_LASTERROR_LINENUM);
        g.check("export G__calc", calc.is_some(), format!("{calc:X?}"));
        // SAFETY: exported CINT C functions with the documented CINT 5.15 signatures; the
        // G__value layout behind `CalcFn` is verified in `gvalue`.
        unsafe {
            g.calc = calc.map(|a| std::mem::transmute::<usize, CalcFn>(a));
            g.lasterror_file = le_file.map(|a| std::mem::transmute::<usize, CStrFn>(a));
            g.lasterror_line = le_line.map(|a| std::mem::transmute::<usize, IntFn>(a));
        }
        if let Some(set_cb) = set_cb {
            let var = mem::read(set_cb, engine::SET_ERRMSGCALLBACK_CODE.len())
                .and_then(|code| engine::errmsgcallback_var(&code))
                .map(|v| v as usize);
            if g.check(
                "G__set_errmsgcallback shape",
                var.is_some(),
                format!("variable {var:X?}"),
            ) {
                g.errmsgcallback_var = var;
                // SAFETY: verified code of `void G__set_errmsgcallback(void*)` (cdecl).
                g.set_errmsgcallback =
                    Some(unsafe { std::mem::transmute::<usize, SetCallbackFn>(set_cb) });
            }
        } else {
            g.check("export G__set_errmsgcallback", false, "missing");
        }

        let shot = module_handle(Some("vision71.dll")).and_then(|vis| {
            Some((
                proc_address(vis, exports::VIS_SAVE_SCREENSHOT)?,
                proc_address(vis, exports::VIS_GAME)?,
            ))
        });
        if g.check(
            "vision71 SaveScreenShot",
            shot.is_some(),
            format!("{shot:X?}"),
        ) {
            if let Some((f, game)) = shot {
                // SAFETY: exported `int VisGame_cl::SaveScreenShot(const char*, int)` (thiscall,
                // decorated name `QAEHPBDH`), `game` is the exported `Vision::Game` object.
                g.screenshot = Some((
                    unsafe { std::mem::transmute::<usize, ScreenshotFn>(f) },
                    game,
                ));
            }
        }
        g
    }

    /// One line per check, for the diagnostics log.
    pub fn report(&self) -> String {
        self.checks
            .iter()
            .map(|(n, ok, d)| format!("  [{}] {n}: {d}", if *ok { "ok" } else { "FAIL" }))
            .collect::<Vec<_>>()
            .join("\n")
    }
}
