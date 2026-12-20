//! Where things are in `Em4.exe` 1.3f (11.10.2007, unencrypted, image base 0x400000), and the
//! bytes the plugin expects there before it uses an address. If any check fails the feature
//! that needs it stays off; nothing is guessed. All addresses were re-derived by disassembling
//! the installed executable (see the knowledge base article on the devkit).
//!
//! The CINT API (`G__calc`, `G__set_errmsgcallback`, reflection classes) and Vision's
//! screenshot function are found by their exported names instead.

/// Image base the addresses below refer to.
pub const IMAGE_BASE: u32 = 0x0040_0000;

/// An address plus the bytes that must be there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Anchor {
    pub name: &'static str,
    pub va: u32,
    pub expected: &'static [u8],
}

/// `Console* Console::Instance()` (cdecl): singleton getter, object pointer at `[0xA982F8]`.
pub const CONSOLE_INSTANCE: Anchor = Anchor {
    name: "Console::Instance",
    va: 0x004799F0,
    expected: &[
        0x6A, 0xFF, 0x68, 0x5B, 0x6D, 0x98, 0x00, 0x64, 0xA1, 0, 0, 0, 0,
    ],
};

/// `bool __thiscall Console::Execute(const char* line)`: runs one console line; refuses more
/// than 128 nested calls ("Recursive command sequence").
pub const CONSOLE_EXECUTE: Anchor = Anchor {
    name: "Console::Execute",
    va: 0x0073C2D0,
    expected: &[
        0x6A, 0xFF, 0x68, 0x42, 0xF3, 0x9A, 0x00, 0x64, 0xA1, 0, 0, 0, 0,
    ],
};

/// The game loop's call of its message pump `bool Pump()` (0x73B390): `call rel32`. The plugin
/// redirects this one call to run queued requests on the main thread once per frame.
pub const MAIN_LOOP_PUMP_CALL: Anchor = Anchor {
    name: "main loop pump call",
    va: 0x00477C10,
    expected: &[0xE8, 0x7B, 0x37, 0x2C, 0x00],
};

/// The pump itself (target of the call above): `sub esp,1Ch; push ebx; push esi; call ...`.
pub const PUMP: Anchor = Anchor {
    name: "message pump",
    va: 0x0073B390,
    expected: &[0x83, 0xEC, 0x1C, 0x53, 0x56, 0xE8],
};

/// Global logger pointer `[0x00A880F8]`; proven by the script error handler's
/// `mov eax, [0xA880F8]` right before it logs `?(%s): %s`.
pub const LOGGER_PTR_USE: Anchor = Anchor {
    name: "logger pointer use",
    va: 0x00748755,
    expected: &[0xA1, 0xF8, 0x80, 0xA8, 0x00],
};
pub const LOGGER_PTR: u32 = 0x00A8_80F8;

/// Every logger class whose output method sits at vtable offset 0x28,
/// `void __thiscall Write(String* line)`. Every formatted line passes there (both `printf` at
/// +0x40 and the script error variant at +0x44 end in it). These are all vtables in the image
/// whose slot +0x28 points at one of the two sink functions 0x74CD10 (plain file logger) and
/// 0x74D0C0 (console logger with a 500-line scroll-back). The game swaps the object behind
/// [`LOGGER_PTR`] during start-up (0x82D752, 0x82D88D); the live one in the main menu uses
/// vtable 0xA1E028, so all four are patched.
pub const LOGGER_VTABLES: [(u32, u32); 4] = [
    (0x00A0_4438, 0x0074_CD10),
    (0x00A0_43A8, 0x0074_D0C0),
    (0x00A0_44C8, 0x0074_D0C0),
    (0x00A1_E028, 0x0074_D0C0),
];
pub const LOGGER_WRITE_SLOT: u32 = 0x28;
/// Engine string class: `const char* c_str()` at vtable offset 0x94.
pub const STRING_CSTR_SLOT: u32 = 0x94;

/// "Script Error" box switch `[0x00BBFA2C]`: the engine's CINT error handler (0x748700) only
/// shows its Abort/Retry/Ignore box while this dword is 0; "Ignore" sets it to 1. The plugin
/// sets it in test mode. Proven by `cmp dword ptr [0xBBFA2C], 0` in the handler.
pub const NOBOX_FLAG_USE: Anchor = Anchor {
    name: "script error box flag use",
    va: 0x0074876A,
    expected: &[0x83, 0x3D, 0x2C, 0xFA, 0xBB, 0x00, 0x00],
};
pub const NOBOX_FLAG: u32 = 0x00BB_FA2C;

/// The engine's CINT error handler, for reference and validation (`mov eax, fs:[0]`).
pub const ERROR_HANDLER: Anchor = Anchor {
    name: "CINT error handler",
    va: 0x00748700,
    expected: &[0x64, 0xA1, 0, 0, 0, 0, 0x6A, 0xFF],
};

/// Free-play map selection byte `[0x00B89704]` (1 = `freeplay.e4m` + `fp_params_endless.xml`,
/// 0 = Deluxe map `dfreeplay.e4m` + `*_d.xml`). Proven by `cmp byte ptr [0xB89704], 0` in the
/// free-play start code, which loads `dfreeplay.e4m` when it is 0.
pub const MAP_BYTE_USE: Anchor = Anchor {
    name: "free-play map byte use",
    va: 0x006EE2B3,
    expected: &[0x80, 0x3D, 0x04, 0x97, 0xB8, 0x00, 0x00],
};
pub const MAP_BYTE: u32 = 0x00B8_9704;

/// Every anchor, for validation and the report.
pub const ANCHORS: [Anchor; 7] = [
    CONSOLE_INSTANCE,
    CONSOLE_EXECUTE,
    MAIN_LOOP_PUMP_CALL,
    PUMP,
    LOGGER_PTR_USE,
    NOBOX_FLAG_USE,
    MAP_BYTE_USE,
];

/// Code of `G__set_errmsgcallback` in this build: `push ebp; mov ebp,esp; mov eax,[ebp+8];
/// mov [var],eax; pop ebp; ret`. The variable (CINT's `G__ErrMsgCallback`) is read from it.
pub const SET_ERRMSGCALLBACK_CODE: [Option<u8>; 13] = [
    Some(0x55),
    Some(0x8B),
    Some(0xEC),
    Some(0x8B),
    Some(0x45),
    Some(0x08),
    Some(0xA3),
    None,
    None,
    None,
    None,
    Some(0x5D),
    Some(0xC3),
];

/// Extracts the callback variable's address from the bytes of `G__set_errmsgcallback`.
pub fn errmsgcallback_var(code: &[u8]) -> Option<u32> {
    if code.len() < SET_ERRMSGCALLBACK_CODE.len() {
        return None;
    }
    let matches = SET_ERRMSGCALLBACK_CODE
        .iter()
        .zip(code)
        .all(|(e, b)| e.is_none_or(|e| e == *b));
    matches.then(|| u32::from_le_bytes([code[7], code[8], code[9], code[10]]))
}

/// Target of a `call rel32` at `site`.
pub fn call_target(site: u32, bytes: &[u8]) -> Option<u32> {
    if bytes.len() < 5 || bytes[0] != 0xE8 {
        return None;
    }
    let rel = i32::from_le_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]);
    Some(site.wrapping_add(5).wrapping_add(rel as u32))
}

/// `call rel32` bytes from `site` to `target`.
pub fn call_bytes(site: u32, target: u32) -> [u8; 5] {
    let rel = target.wrapping_sub(site.wrapping_add(5));
    let r = rel.to_le_bytes();
    [0xE8, r[0], r[1], r[2], r[3]]
}

/// Exported names the plugin resolves in `Em4.exe`.
pub mod exports {
    pub const G_CALC: &str = "G__calc";
    pub const G_SET_ERRMSGCALLBACK: &str = "G__set_errmsgcallback";
    pub const G_LASTERROR_FILENAME: &str = "G__lasterror_filename";
    pub const G_LASTERROR_LINENUM: &str = "G__lasterror_linenum";
    pub const CLASSINFO_CTOR: &str = "??0G__ClassInfo@@QAE@XZ";
    pub const CLASSINFO_NEXT: &str = "?Next@G__ClassInfo@@QAEHXZ";
    pub const CLASSINFO_NAME: &str = "?Name@G__ClassInfo@@QAEPBDXZ";
    pub const CLASSINFO_FULLNAME: &str = "?Fullname@G__ClassInfo@@QAEPBDXZ";
    pub const CLASSINFO_TITLE: &str = "?Title@G__ClassInfo@@QAEPBDXZ";
    pub const CLASSINFO_PROPERTY: &str = "?Property@G__ClassInfo@@QAEJXZ";
    pub const CLASSINFO_SIZE: &str = "?Size@G__ClassInfo@@QAEHXZ";
    pub const CLASSINFO_FILENAME: &str = "?FileName@G__ClassInfo@@QAEPBDXZ";
    pub const CLASSINFO_ISBASE: &str = "?IsBase@G__ClassInfo@@QAEJPBD@Z";
    pub const METHODINFO_CTOR_GLOBAL: &str = "??0G__MethodInfo@@QAE@XZ";
    pub const METHODINFO_CTOR_CLASS: &str = "??0G__MethodInfo@@QAE@AAVG__ClassInfo@@@Z";
    pub const METHODINFO_NEXT: &str = "?Next@G__MethodInfo@@QAEHXZ";
    pub const METHODINFO_NAME: &str = "?Name@G__MethodInfo@@QAEPBDXZ";
    pub const METHODINFO_PROTOTYPE: &str = "?GetPrototype@G__MethodInfo@@QAEPADXZ";
    pub const METHODINFO_NARG: &str = "?NArg@G__MethodInfo@@QAEHXZ";
    pub const METHODINFO_NDEFAULTARG: &str = "?NDefaultArg@G__MethodInfo@@QAEHXZ";
    pub const METHODINFO_PROPERTY: &str = "?Property@G__MethodInfo@@QAEJXZ";
    pub const METHODINFO_FILENAME: &str = "?FileName@G__MethodInfo@@QAEPBDXZ";
    pub const METHODINFO_LINENUMBER: &str = "?LineNumber@G__MethodInfo@@QAEHXZ";
    /// In `vision71.dll`.
    pub const VIS_SAVE_SCREENSHOT: &str = "?SaveScreenShot@VisGame_cl@@QAEHPBDH@Z";
    pub const VIS_GAME: &str = "?Game@Vision@@2VVisGame_cl@@A";
}

/// CINT property bits (`G__BIT_IS*` of CINT 5.x `Property.h`, quoted from the public CINT
/// sources, not re-derived from the executable). The API dump also keeps the raw number.
pub mod property {
    pub const ISCLASS: i32 = 0x0000_0001;
    pub const ISSTRUCT: i32 = 0x0000_0002;
    pub const ISUNION: i32 = 0x0000_0004;
    pub const ISENUM: i32 = 0x0000_0008;
    pub const ISTYPEDEF: i32 = 0x0000_0010;
    pub const ISFUNDAMENTAL: i32 = 0x0000_0020;
    pub const ISABSTRACT: i32 = 0x0000_0040;
    pub const ISVIRTUAL: i32 = 0x0000_0080;
    pub const ISPUREVIRTUAL: i32 = 0x0000_0100;
    pub const ISPUBLIC: i32 = 0x0000_0200;
    pub const ISPROTECTED: i32 = 0x0000_0400;
    pub const ISPRIVATE: i32 = 0x0000_0800;
    pub const ISSTATIC: i32 = 0x0000_4000;
    pub const ISCONSTANT: i32 = 0x0010_0000;
    pub const ISNAMESPACE: i32 = 0x0800_0000;
    pub const ISCCOMPILED: i32 = 0x0004_0000;
    pub const ISCPPCOMPILED: i32 = 0x0008_0000;

    /// Names of the set bits, for readable JSON.
    pub fn names(p: i32) -> Vec<&'static str> {
        [
            (ISCLASS, "class"),
            (ISSTRUCT, "struct"),
            (ISUNION, "union"),
            (ISENUM, "enum"),
            (ISTYPEDEF, "typedef"),
            (ISFUNDAMENTAL, "fundamental"),
            (ISABSTRACT, "abstract"),
            (ISVIRTUAL, "virtual"),
            (ISPUREVIRTUAL, "pure_virtual"),
            (ISPUBLIC, "public"),
            (ISPROTECTED, "protected"),
            (ISPRIVATE, "private"),
            (ISSTATIC, "static"),
            (ISCONSTANT, "const"),
            (ISNAMESPACE, "namespace"),
            (ISCCOMPILED, "c_compiled"),
            (ISCPPCOMPILED, "cpp_compiled"),
        ]
        .iter()
        .filter(|(bit, _)| p & bit != 0)
        .map(|&(_, n)| n)
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn call_rel32_round_trip() {
        let b = call_bytes(0x477C10, 0x73B390);
        assert_eq!(b, [0xE8, 0x7B, 0x37, 0x2C, 0x00]);
        assert_eq!(call_target(0x477C10, &b), Some(0x73B390));
        assert_eq!(
            call_target(MAIN_LOOP_PUMP_CALL.va, MAIN_LOOP_PUMP_CALL.expected),
            Some(PUMP.va)
        );
        // backwards
        let b = call_bytes(0x1000_0000, 0x0040_1000);
        assert_eq!(call_target(0x1000_0000, &b), Some(0x0040_1000));
        assert_eq!(call_target(0, &[0xE9, 0, 0, 0, 0]), None);
    }

    #[test]
    fn errmsgcallback_variable_from_code() {
        let code = [
            0x55, 0x8B, 0xEC, 0x8B, 0x45, 0x08, 0xA3, 0x9C, 0x1E, 0xBD, 0x00, 0x5D, 0xC3,
        ];
        assert_eq!(errmsgcallback_var(&code), Some(0x00BD_1E9C));
        let mut bad = code;
        bad[0] = 0x90;
        assert_eq!(errmsgcallback_var(&bad), None);
        assert_eq!(errmsgcallback_var(&code[..5]), None);
    }

    #[test]
    fn property_names() {
        assert_eq!(
            property::names(property::ISCLASS | property::ISCPPCOMPILED),
            vec!["class", "cpp_compiled"]
        );
    }

    /// Checks every anchor against a real executable when `EM4_DEVKIT_TEST_EXE` names one
    /// (skipped otherwise, so the suite's tests never need the game).
    #[test]
    fn anchors_match_real_executable_if_given() {
        let Some(path) = std::env::var_os("EM4_DEVKIT_TEST_EXE") else {
            return;
        };
        let file = std::fs::read(path).expect("read EM4_DEVKIT_TEST_EXE");
        let read = |va: u32, len: usize| -> Option<Vec<u8>> {
            let pe = u32::from_le_bytes(file.get(0x3C..0x40)?.try_into().ok()?) as usize;
            let nsec = u16::from_le_bytes(file.get(pe + 6..pe + 8)?.try_into().ok()?) as usize;
            let opt = u16::from_le_bytes(file.get(pe + 20..pe + 22)?.try_into().ok()?) as usize;
            let sec0 = pe + 24 + opt;
            let rva = va - IMAGE_BASE;
            for i in 0..nsec {
                let s = sec0 + i * 40;
                let field = |o: usize| -> Option<u32> {
                    Some(u32::from_le_bytes(
                        file.get(s + o..s + o + 4)?.try_into().ok()?,
                    ))
                };
                let (vsize, vaddr, rsize, rptr) = (field(8)?, field(12)?, field(16)?, field(20)?);
                if rva >= vaddr && rva < vaddr + vsize.max(rsize) {
                    let off = (rva - vaddr + rptr) as usize;
                    return file.get(off..off + len).map(<[u8]>::to_vec);
                }
            }
            None
        };
        for a in ANCHORS.iter().chain([&ERROR_HANDLER]) {
            assert_eq!(
                read(a.va, a.expected.len()).as_deref(),
                Some(a.expected),
                "{}",
                a.name
            );
        }
        for (vt, write) in LOGGER_VTABLES {
            let slot = read(vt + LOGGER_WRITE_SLOT, 4).unwrap();
            assert_eq!(u32::from_le_bytes(slot.try_into().unwrap()), write);
        }
    }
}
