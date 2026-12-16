//! Copy of the running main module, laid out by RVA like the loader mapped it.

use crate::error::{Error, Result};
use crate::image::Image;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_GUARD, PAGE_NOACCESS, VirtualQuery,
};

/// Base address of the process's main module (`Em4.exe`).
pub fn main_module_base() -> usize {
    // SAFETY: a null name asks for the calling process's executable; no pointer is retained.
    unsafe { GetModuleHandleW(std::ptr::null()) as usize }
}

/// Reads the main module into an [`Image`]. Uncommitted or guarded pages
/// become zeros (they cannot contain anything the recogniser needs), so the
/// copy never faults.
pub fn main_module() -> Result<Image> {
    let base = main_module_base();
    if base == 0 {
        return Err(Error::image("cannot locate the main module"));
    }
    // SAFETY: the main module's headers are always mapped and readable.
    let size_of_image = unsafe {
        let dos = base as *const u8;
        if *(dos as *const u16) != 0x5A4D {
            return Err(Error::image("main module has no MZ header"));
        }
        let nt = *(dos.add(0x3C) as *const u32) as usize;
        if nt == 0 || nt > 0x10_0000 {
            return Err(Error::image("main module has an invalid PE header offset"));
        }
        *((base + nt + 24 + 56) as *const u32) as usize
    };
    if !(4096..256 * 1024 * 1024).contains(&size_of_image) {
        return Err(Error::image("unsupported main module size"));
    }
    let mut bytes = vec![0u8; size_of_image];
    let mut offset = 0usize;
    while offset < size_of_image {
        let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: `info` is a valid out-structure; the address is inside our own process.
        let got = unsafe {
            VirtualQuery(
                (base + offset) as *const _,
                &mut info,
                std::mem::size_of_val(&info),
            )
        };
        if got == 0 {
            return Err(Error::image("cannot query the main module's memory"));
        }
        let region_end = info.BaseAddress as usize + info.RegionSize;
        let count = (region_end.saturating_sub(base + offset)).min(size_of_image - offset);
        if count == 0 {
            return Err(Error::image(
                "invalid memory region while reading the main module",
            ));
        }
        let readable = info.State == MEM_COMMIT && info.Protect & (PAGE_NOACCESS | PAGE_GUARD) == 0;
        if readable {
            // SAFETY: the region is committed and readable for `count` bytes from this address;
            // `bytes` has room for them (offset + count <= size_of_image).
            unsafe {
                std::ptr::copy_nonoverlapping(
                    (base + offset) as *const u8,
                    bytes.as_mut_ptr().add(offset),
                    count,
                );
            }
        }
        offset += count;
    }
    Image::from_mapped(bytes, base as u32)
}
