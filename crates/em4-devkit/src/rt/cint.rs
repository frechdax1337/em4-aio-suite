//! The script API as CINT itself knows it: a walk over CINT's reflection classes
//! (`G__ClassInfo`, `G__BaseClassInfo`, `G__MethodInfo`, all exported by `Em4.exe` with their
//! decorated C++ names). Every class the interpreter knows (compiled game classes, enums,
//! namespaces of loaded scripts) with its base classes and methods, and every global function,
//! each with CINT's own prototype string.
//!
//! The reflection objects are plain C++ objects (vtable plus a few ints). They are built in
//! generously sized, zeroed buffers and never need destruction (their destructors only reset
//! vtable pointers).

use crate::engine::{exports as x, property};
use serde_json::{Value, json};
use std::ffi::{CString, c_char, c_void};
use std::path::Path;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};

type CtorFn = unsafe extern "thiscall" fn(*mut c_void) -> *mut c_void;
type CtorWithFn = unsafe extern "thiscall" fn(*mut c_void, *mut c_void) -> *mut c_void;
type IntFn = unsafe extern "thiscall" fn(*mut c_void) -> i32;
type StrFn = unsafe extern "thiscall" fn(*mut c_void) -> *const c_char;

/// Storage for one reflection object (they are 12-40 bytes in CINT 5.15).
#[repr(C, align(8))]
struct Obj([u8; 256]);

impl Obj {
    fn new() -> Box<Obj> {
        Box::new(Obj([0; 256]))
    }
    fn ptr(&mut self) -> *mut c_void {
        self.0.as_mut_ptr().cast()
    }
}

struct Reflect {
    ci_ctor: CtorFn,
    ci_next: IntFn,
    ci_fullname: StrFn,
    ci_title: StrFn,
    ci_property: IntFn,
    ci_size: IntFn,
    ci_filename: StrFn,
    bi_ctor: CtorWithFn,
    bi_next: IntFn,
    mi_ctor_global: CtorFn,
    mi_ctor_class: CtorWithFn,
    mi_next: IntFn,
    mi_name: StrFn,
    mi_proto: StrFn,
    mi_narg: IntFn,
    mi_ndefault: IntFn,
    mi_property: IntFn,
    mi_filename: StrFn,
    mi_line: IntFn,
}

fn resolve() -> Result<Reflect, String> {
    // SAFETY: null asks for the main module (Em4.exe).
    let main = unsafe { GetModuleHandleW(std::ptr::null()) };
    let get = |name: &str| -> Result<usize, String> {
        let c = CString::new(name).map_err(|e| e.to_string())?;
        // SAFETY: valid module handle and NUL-terminated name.
        unsafe { GetProcAddress(main, c.as_ptr().cast()) }
            .map(|f| f as usize)
            .ok_or_else(|| format!("export {name} not found"))
    };
    // SAFETY (all transmutes below): exported member functions of CINT's reflection classes;
    // the decorated names fix calling convention (`QAE` = public __thiscall) and signature.
    unsafe {
        use std::mem::transmute as t;
        Ok(Reflect {
            ci_ctor: t::<usize, CtorFn>(get(x::CLASSINFO_CTOR)?),
            ci_next: t::<usize, IntFn>(get(x::CLASSINFO_NEXT)?),
            ci_fullname: t::<usize, StrFn>(get(x::CLASSINFO_FULLNAME)?),
            ci_title: t::<usize, StrFn>(get(x::CLASSINFO_TITLE)?),
            ci_property: t::<usize, IntFn>(get(x::CLASSINFO_PROPERTY)?),
            ci_size: t::<usize, IntFn>(get(x::CLASSINFO_SIZE)?),
            ci_filename: t::<usize, StrFn>(get(x::CLASSINFO_FILENAME)?),
            bi_ctor: t::<usize, CtorWithFn>(get("??0G__BaseClassInfo@@QAE@AAVG__ClassInfo@@@Z")?),
            bi_next: t::<usize, IntFn>(get("?Next@G__BaseClassInfo@@QAEHXZ")?),
            mi_ctor_global: t::<usize, CtorFn>(get(x::METHODINFO_CTOR_GLOBAL)?),
            mi_ctor_class: t::<usize, CtorWithFn>(get(x::METHODINFO_CTOR_CLASS)?),
            mi_next: t::<usize, IntFn>(get(x::METHODINFO_NEXT)?),
            mi_name: t::<usize, StrFn>(get(x::METHODINFO_NAME)?),
            mi_proto: t::<usize, StrFn>(get(x::METHODINFO_PROTOTYPE)?),
            mi_narg: t::<usize, IntFn>(get(x::METHODINFO_NARG)?),
            mi_ndefault: t::<usize, IntFn>(get(x::METHODINFO_NDEFAULTARG)?),
            mi_property: t::<usize, IntFn>(get(x::METHODINFO_PROPERTY)?),
            mi_filename: t::<usize, StrFn>(get(x::METHODINFO_FILENAME)?),
            mi_line: t::<usize, IntFn>(get(x::METHODINFO_LINENUMBER)?),
        })
    }
}

fn text(p: *const c_char) -> Option<String> {
    super::mem::read_cstr(p as usize, 8192).filter(|s| !s.is_empty())
}

fn props(p: i32) -> Value {
    json!({ "raw": p, "names": property::names(p) })
}

impl Reflect {
    /// # Safety
    /// Main thread only; `mi` must be a constructed `G__MethodInfo` positioned before its first
    /// entry.
    unsafe fn methods(&self, mi: &mut Obj) -> Vec<Value> {
        let mut out = Vec::new();
        // SAFETY (whole loop): member functions called on a constructed object, as CINT does.
        unsafe {
            while (self.mi_next)(mi.ptr()) != 0 {
                let p = (self.mi_property)(mi.ptr());
                out.push(json!({
                    "name": text((self.mi_name)(mi.ptr())),
                    "prototype": text((self.mi_proto)(mi.ptr())),
                    "nargs": (self.mi_narg)(mi.ptr()),
                    "ndefault": (self.mi_ndefault)(mi.ptr()),
                    "property": props(p),
                    "file": text((self.mi_filename)(mi.ptr())),
                    "line": (self.mi_line)(mi.ptr()),
                }));
            }
        }
        out
    }
}

/// Walks the reflection and writes JSON to `path`. Main thread only.
pub fn api_dump(path: &Path) -> Result<Value, String> {
    let r = resolve()?;
    let mut classes = Vec::new();
    let mut method_count = 0usize;
    let mut ci = Obj::new();
    // SAFETY (whole block): reflection objects are constructed in their buffers before use and
    // only used through CINT's own member functions, on the main thread.
    unsafe {
        (r.ci_ctor)(ci.ptr());
        while (r.ci_next)(ci.ptr()) != 0 {
            let p = (r.ci_property)(ci.ptr());
            let mut bases = Vec::new();
            let mut bi = Obj::new();
            (r.bi_ctor)(bi.ptr(), ci.ptr());
            while (r.bi_next)(bi.ptr()) != 0 {
                // G__BaseClassInfo derives from G__ClassInfo (single inheritance, offset 0).
                bases.push(text((r.ci_fullname)(bi.ptr())));
            }
            let mut mi = Obj::new();
            (r.mi_ctor_class)(mi.ptr(), ci.ptr());
            let methods = r.methods(&mut mi);
            method_count += methods.len();
            classes.push(json!({
                "name": text((r.ci_fullname)(ci.ptr())),
                "property": props(p),
                "size": (r.ci_size)(ci.ptr()),
                "file": text((r.ci_filename)(ci.ptr())),
                "title": text((r.ci_title)(ci.ptr())),
                "bases": bases,
                "methods": methods,
            }));
        }
    }
    let mut gi = Obj::new();
    // SAFETY: as above; the default constructor positions on the global scope.
    let globals = unsafe {
        (r.mi_ctor_global)(gi.ptr());
        r.methods(&mut gi)
    };
    let summary = json!({
        "classes": classes.len(),
        "methods": method_count,
        "global_functions": globals.len(),
        "path": path,
    });
    let doc = json!({
        "source": "em4-devkit api_dump (CINT reflection in the running game)",
        "summary": summary,
        "classes": classes,
        "global_functions": globals,
    });
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let bytes = serde_json::to_vec_pretty(&doc).map_err(|e| e.to_string())?;
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(summary)
}
