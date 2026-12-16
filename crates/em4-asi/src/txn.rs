//! Transactional application of a [`Plan`].
//!
//! The runtime talks to the game through [`MemoryWriter`]; tests use
//! [`BufferMemory`] (an in-memory image with failure injection). The sequence
//! is the same in both:
//!
//! 1. every expected byte sequence is compared with the live memory;
//! 2. page protections for *all* ranges are lifted before the first write;
//! 3. the writes are performed; any failure rolls back what was written;
//! 4. the instruction cache is flushed (a failure also rolls back);
//! 5. protections are restored (best effort, reported as a warning).

use crate::error::{Error, Result};
use crate::plan::Plan;

/// Access to the memory of the module being patched, addressed by RVA.
pub trait MemoryWriter {
    /// Reads `len` bytes at `rva`.
    fn read(&self, rva: u32, len: usize) -> Result<Vec<u8>>;
    /// Makes every `(rva, len)` range writable. Must be all-or-nothing: on
    /// error nothing stays unprotected.
    fn unprotect(&mut self, ranges: &[(u32, usize)]) -> Result<()>;
    /// Writes `data` at `rva` (ranges were unprotected beforehand).
    fn write(&mut self, rva: u32, data: &[u8]) -> Result<()>;
    /// Makes the CPU see the new code.
    fn flush(&mut self) -> Result<()>;
    /// Restores the protections lifted by [`MemoryWriter::unprotect`].
    fn restore(&mut self) -> Result<()>;
}

/// What a successful application did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Applied {
    pub writes: usize,
    pub bytes: usize,
    /// Set when the original page protections could not be restored.
    pub warning: Option<String>,
}

/// Applies `plan` to `memory`, all or nothing.
pub fn apply<M: MemoryWriter>(plan: &Plan, memory: &mut M) -> Result<Applied> {
    for w in &plan.writes {
        let live = memory.read(w.rva, w.expected.len())?;
        if live != w.expected {
            return Err(Error::memory(format!(
                "game code changed before patching (\"{}\" at RVA {:#x}); nothing was written",
                w.what, w.rva
            )));
        }
    }
    let ranges: Vec<(u32, usize)> = plan.writes.iter().map(|w| (w.rva, w.len())).collect();
    memory.unprotect(&ranges)?;

    let mut written = 0;
    let mut failure = None;
    for w in &plan.writes {
        written += 1; // count first: a partially failed write is rolled back too
        if let Err(e) = memory.write(w.rva, &w.replacement) {
            failure = Some(e);
            break;
        }
    }
    if failure.is_none() {
        if let Err(e) = memory.flush() {
            failure = Some(e);
        }
    }
    if let Some(error) = failure {
        for w in plan.writes[..written].iter().rev() {
            let _ = memory.write(w.rva, &w.expected);
        }
        let _ = memory.flush();
        let _ = memory.restore();
        return Err(Error::memory(format!(
            "patching failed and was rolled back: {error}"
        )));
    }
    let warning = memory
        .restore()
        .err()
        .map(|e| format!("could not restore original page protections: {e}"));
    Ok(Applied {
        writes: plan.writes.len(),
        bytes: plan.bytes_written(),
        warning,
    })
}

/// In-memory image implementing [`MemoryWriter`], for tests and dry runs.
/// Failure injection counters let tests prove the rollback.
#[derive(Debug, Clone, Default)]
pub struct BufferMemory {
    pub data: Vec<u8>,
    /// Fail the n-th (0-based) `write` call.
    pub fail_write: Option<usize>,
    pub fail_unprotect: bool,
    pub fail_flush: bool,
    pub fail_restore: bool,
    /// Number of `write` calls seen so far.
    pub writes_seen: usize,
    pub protected: bool,
}

impl BufferMemory {
    pub fn new(data: Vec<u8>) -> Self {
        Self {
            data,
            protected: true,
            ..Self::default()
        }
    }
}

impl MemoryWriter for BufferMemory {
    fn read(&self, rva: u32, len: usize) -> Result<Vec<u8>> {
        self.data
            .get(rva as usize..rva as usize + len)
            .map(<[u8]>::to_vec)
            .ok_or_else(|| Error::memory("read out of range"))
    }
    fn unprotect(&mut self, ranges: &[(u32, usize)]) -> Result<()> {
        if self.fail_unprotect {
            return Err(Error::memory("injected unprotect failure"));
        }
        if ranges
            .iter()
            .any(|&(r, l)| r as usize + l > self.data.len())
        {
            return Err(Error::memory("range outside the image"));
        }
        self.protected = false;
        Ok(())
    }
    fn write(&mut self, rva: u32, data: &[u8]) -> Result<()> {
        let n = self.writes_seen;
        self.writes_seen += 1;
        if self.protected {
            return Err(Error::memory("write to protected memory"));
        }
        let target = self
            .data
            .get_mut(rva as usize..rva as usize + data.len())
            .ok_or_else(|| Error::memory("write out of range"))?;
        if self.fail_write == Some(n) {
            // Model a torn write: half the bytes land before the failure.
            let half = data.len() / 2;
            target[..half].copy_from_slice(&data[..half]);
            return Err(Error::memory("injected write failure"));
        }
        target.copy_from_slice(data);
        Ok(())
    }
    fn flush(&mut self) -> Result<()> {
        if self.fail_flush {
            Err(Error::memory("injected flush failure"))
        } else {
            Ok(())
        }
    }
    fn restore(&mut self) -> Result<()> {
        self.protected = true;
        if self.fail_restore {
            Err(Error::memory("injected restore failure"))
        } else {
            Ok(())
        }
    }
}
