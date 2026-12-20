//! Memory access inside the game process: reads that cannot fault, and writes to protected
//! pages (code, vtables) that restore the protection afterwards. Nothing is ever written to
//! the executable on disk.

use std::ffi::c_void;
use windows_sys::Win32::System::Diagnostics::Debug::{FlushInstructionCache, ReadProcessMemory};
use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READWRITE, VirtualProtect};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

/// Copies `len` bytes from `addr`, or `None` if any of them is not readable.
pub fn read(addr: usize, len: usize) -> Option<Vec<u8>> {
    if addr == 0 {
        return None;
    }
    let mut buf = vec![0u8; len];
    let mut done = 0usize;
    // SAFETY: ReadProcessMemory on our own process validates the source range and reports
    // failure instead of faulting; `buf` has room for `len` bytes.
    let ok = unsafe {
        ReadProcessMemory(
            GetCurrentProcess(),
            addr as *const c_void,
            buf.as_mut_ptr().cast(),
            len,
            &mut done,
        )
    };
    (ok != 0 && done == len).then_some(buf)
}

pub fn read_u32(addr: usize) -> Option<u32> {
    let b = read(addr, 4)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// Do the bytes at `addr` equal `expected`?
pub fn matches(addr: usize, expected: &[u8]) -> bool {
    read(addr, expected.len()).is_some_and(|b| b == expected)
}

/// Reads a NUL-terminated string of at most `max` bytes (Windows-1252), tolerating bad pointers.
pub fn read_cstr(addr: usize, max: usize) -> Option<String> {
    if addr == 0 {
        return None;
    }
    let mut out = Vec::new();
    let mut at = addr;
    while out.len() < max {
        // Read up to the end of the current 256-byte block so we never cross into an
        // unreadable page earlier than necessary.
        let chunk = 256 - (at % 256);
        let bytes = match read(at, chunk) {
            Some(b) => b,
            None if out.is_empty() => return None,
            None => break,
        };
        if let Some(nul) = bytes.iter().position(|&b| b == 0) {
            out.extend_from_slice(&bytes[..nul]);
            return Some(crate::text::decode_cp1252(&out));
        }
        out.extend_from_slice(&bytes);
        at += chunk;
    }
    out.truncate(max);
    Some(crate::text::decode_cp1252(&out))
}

/// Replaces an aligned pointer-sized slot (e.g. a vtable entry) with one atomic store, after
/// checking that it holds `expected`. Other threads see either the old or the new value.
pub fn patch_u32(addr: usize, expected: u32, value: u32) -> Result<(), String> {
    if addr % 4 != 0 {
        return Err(format!("0x{addr:08X}: slot not aligned"));
    }
    match read_u32(addr) {
        Some(v) if v == expected => {}
        other => {
            return Err(format!(
                "0x{addr:08X}: holds {other:X?} instead of 0x{expected:08X}"
            ));
        }
    }
    let mut old = 0u32;
    // SAFETY: the slot was just read, so the page is committed memory of this process.
    if unsafe { VirtualProtect(addr as *const c_void, 4, PAGE_EXECUTE_READWRITE, &mut old) } == 0 {
        return Err(format!("0x{addr:08X}: VirtualProtect failed"));
    }
    // SAFETY: aligned, writable now; an aligned 32-bit store is atomic on x86.
    unsafe {
        (*(addr as *const std::sync::atomic::AtomicU32))
            .store(value, std::sync::atomic::Ordering::SeqCst)
    };
    let mut ignored = 0u32;
    // SAFETY: restores the protection obtained above on the same range.
    unsafe { VirtualProtect(addr as *const c_void, 4, old, &mut ignored) };
    Ok(())
}

/// Writes `bytes` at `addr` after checking that `expected` is there, lifting and restoring
/// the page protection and flushing the instruction cache.
pub fn patch(addr: usize, expected: &[u8], bytes: &[u8]) -> Result<(), String> {
    if expected.len() != bytes.len() {
        return Err("patch: length mismatch".into());
    }
    if !matches(addr, expected) {
        return Err(format!(
            "0x{addr:08X}: found {:02X?} instead of {expected:02X?}",
            read(addr, expected.len()).unwrap_or_default()
        ));
    }
    let mut old = 0u32;
    // SAFETY: the range was just read successfully, so it is committed memory of this process.
    if unsafe {
        VirtualProtect(
            addr as *const c_void,
            bytes.len(),
            PAGE_EXECUTE_READWRITE,
            &mut old,
        )
    } == 0
    {
        return Err(format!("0x{addr:08X}: VirtualProtect failed"));
    }
    // SAFETY: the page is writable now; source and destination do not overlap.
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), addr as *mut u8, bytes.len()) };
    let mut ignored = 0u32;
    // SAFETY: restores the protection obtained above on the same range.
    unsafe {
        VirtualProtect(addr as *const c_void, bytes.len(), old, &mut ignored);
        FlushInstructionCache(GetCurrentProcess(), addr as *const c_void, bytes.len());
    }
    Ok(())
}
