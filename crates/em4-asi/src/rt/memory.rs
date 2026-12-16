//! [`MemoryWriter`] over the live main module.

use crate::error::{Error, Result};
use crate::txn::MemoryWriter;
use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READWRITE, VirtualProtect};
use windows_sys::Win32::System::SystemInformation::{GetSystemInfo, SYSTEM_INFO};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

/// Patches the module mapped at `base`. Page protections are lifted for all
/// ranges up front and restored afterwards, in reverse order.
pub struct LiveModule {
    base: usize,
    pages: Vec<(usize, u32)>,
}

impl LiveModule {
    pub fn new(base: usize) -> Self {
        Self {
            base,
            pages: Vec::new(),
        }
    }

    fn page_size() -> usize {
        // SAFETY: `info` is a valid out-structure.
        let mut info: SYSTEM_INFO = unsafe { std::mem::zeroed() };
        unsafe { GetSystemInfo(&mut info) };
        (info.dwPageSize as usize).max(4096)
    }
}

impl MemoryWriter for LiveModule {
    fn read(&self, rva: u32, len: usize) -> Result<Vec<u8>> {
        let mut out = vec![0u8; len];
        // SAFETY: the plan's ranges were validated against the snapshot of this
        // very module, so [base+rva, base+rva+len) is mapped and readable.
        unsafe {
            std::ptr::copy_nonoverlapping(
                (self.base + rva as usize) as *const u8,
                out.as_mut_ptr(),
                len,
            )
        };
        Ok(out)
    }

    fn unprotect(&mut self, ranges: &[(u32, usize)]) -> Result<()> {
        let page = Self::page_size();
        for &(rva, len) in ranges {
            let first = (self.base + rva as usize) & !(page - 1);
            let last = (self.base + rva as usize + len - 1) & !(page - 1);
            for address in (first..=last).step_by(page) {
                if self.pages.iter().any(|&(p, _)| p == address) {
                    continue;
                }
                let mut old = 0u32;
                // SAFETY: the page belongs to the loaded main module; the old protection is recorded for restore.
                let ok = unsafe {
                    VirtualProtect(address as *const _, page, PAGE_EXECUTE_READWRITE, &mut old)
                };
                if ok == 0 {
                    let _ = self.restore();
                    return Err(Error::memory(format!(
                        "VirtualProtect failed for page {address:#010x}"
                    )));
                }
                self.pages.push((address, old));
            }
        }
        Ok(())
    }

    fn write(&mut self, rva: u32, data: &[u8]) -> Result<()> {
        // SAFETY: the target pages were made writable by `unprotect` and lie inside the module.
        unsafe {
            std::ptr::copy_nonoverlapping(
                data.as_ptr(),
                (self.base + rva as usize) as *mut u8,
                data.len(),
            )
        };
        Ok(())
    }

    fn flush(&mut self) -> Result<()> {
        // SAFETY: flushing the whole process (null base, zero size) is always valid.
        let ok = unsafe { FlushInstructionCache(GetCurrentProcess(), std::ptr::null(), 0) };
        if ok == 0 {
            Err(Error::memory("FlushInstructionCache failed"))
        } else {
            Ok(())
        }
    }

    fn restore(&mut self) -> Result<()> {
        let page = Self::page_size();
        let mut failed = 0;
        while let Some((address, old)) = self.pages.pop() {
            let mut ignored = 0u32;
            // SAFETY: restores a protection previously read from the same page.
            if unsafe { VirtualProtect(address as *const _, page, old, &mut ignored) } == 0 {
                failed += 1;
            }
        }
        if failed == 0 {
            Ok(())
        } else {
            Err(Error::memory(format!(
                "{failed} page(s) kept their writable protection"
            )))
        }
    }
}
