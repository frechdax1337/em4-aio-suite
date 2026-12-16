//! Read-only view of a *mapped* PE32 image (headers + sections at their RVAs).
//!
//! The same type serves two sources: a snapshot of the running game module
//! (what the plugin sees at runtime) and a file mapped section-by-section the
//! way the Windows loader would (what the tests use). Everything above this
//! layer only talks in RVAs and absolute addresses relative to
//! [`Image::base`], never in pointers, so it runs on any host.

use crate::error::{Error, Result};
use std::collections::HashMap;

const IMAGE_SCN_CNT_CODE: u32 = 0x0000_0020;
const IMAGE_SCN_MEM_EXECUTE: u32 = 0x2000_0000;
const IMAGE_SCN_MEM_WRITE: u32 = 0x8000_0000;
/// Machine value for x86 in the COFF header.
const MACHINE_I386: u16 = 0x014c;
/// Largest image we are willing to look at (the real game is ~10 MB).
const MAX_IMAGE_SIZE: u32 = 256 * 1024 * 1024;

/// One section header, reduced to what the scanner needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub name: String,
    pub rva: u32,
    /// Bytes covered in the mapped image: `max(VirtualSize, SizeOfRawData)`
    /// clamped to the image. Including the page tail keeps `0xCC` alignment
    /// padding visible, which the patch uses as free space.
    pub size: u32,
    pub flags: u32,
}

impl Section {
    pub fn executable(&self) -> bool {
        self.flags & IMAGE_SCN_MEM_EXECUTE != 0
    }
    pub fn writable(&self) -> bool {
        self.flags & IMAGE_SCN_MEM_WRITE != 0
    }
    fn contains(&self, rva: u32, len: u32) -> bool {
        rva >= self.rva
            && u64::from(rva) + u64::from(len) <= u64::from(self.rva) + u64::from(self.size)
    }
}

/// A by-name import (bound/ordinal imports are ignored).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import {
    pub dll: String,
    pub name: String,
}

/// A mapped PE32 image.
#[derive(Debug, Clone)]
pub struct Image {
    bytes: Vec<u8>,
    base: u32,
    preferred_base: u32,
    sections: Vec<Section>,
    /// IAT slot RVA -> import. Names come from the import *name* table, which
    /// the loader leaves intact, so this also works on a live snapshot whose
    /// IAT already holds resolved addresses.
    imports: HashMap<u32, Import>,
}

fn le16(b: &[u8], at: usize) -> Result<u16> {
    b.get(at..at + 2)
        .map(|s| u16::from_le_bytes([s[0], s[1]]))
        .ok_or_else(|| Error::image(format!("header read out of range at {at:#x}")))
}

fn le32(b: &[u8], at: usize) -> Result<u32> {
    b.get(at..at + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
        .ok_or_else(|| Error::image(format!("header read out of range at {at:#x}")))
}

impl Image {
    /// Interprets `mapped` as an image already laid out by RVA (a memory
    /// snapshot). `base` is the address the image really lives at (after any
    /// relocation); the header's preferred base is kept for diagnostics.
    pub fn from_mapped(mapped: Vec<u8>, base: u32) -> Result<Self> {
        let mut image = Self {
            bytes: mapped,
            base,
            preferred_base: 0,
            sections: Vec::new(),
            imports: HashMap::new(),
        };
        image.parse_headers()?;
        image.parse_imports()?;
        Ok(image)
    }

    /// Maps a PE file the way the loader does: headers first, then every
    /// section's raw data at its RVA. `base` defaults to the preferred base.
    pub fn from_file(file: &[u8], base: Option<u32>) -> Result<Self> {
        let pe = pe_offset(file)?;
        let opt = pe + 24;
        let size_of_image = le32(file, opt + 56)?;
        let size_of_headers = le32(file, opt + 60)? as usize;
        if !(4096..=MAX_IMAGE_SIZE).contains(&size_of_image) {
            return Err(Error::image("unsupported SizeOfImage"));
        }
        let mut mapped = vec![0u8; size_of_image as usize];
        let head = size_of_headers.min(file.len()).min(mapped.len());
        mapped[..head].copy_from_slice(&file[..head]);
        let count = le16(file, pe + 6)? as usize;
        let opt_size = le16(file, pe + 20)? as usize;
        for n in 0..count {
            let at = opt + opt_size + 40 * n;
            let virtual_address = le32(file, at + 12)? as usize;
            let raw_size = le32(file, at + 16)? as usize;
            let raw_ptr = le32(file, at + 20)? as usize;
            let copy = raw_size
                .min(file.len().saturating_sub(raw_ptr))
                .min(mapped.len().saturating_sub(virtual_address));
            if copy > 0 {
                mapped[virtual_address..virtual_address + copy]
                    .copy_from_slice(&file[raw_ptr..raw_ptr + copy]);
            }
        }
        let preferred = le32(file, opt + 28)?;
        Self::from_mapped(mapped, base.unwrap_or(preferred))
    }

    fn parse_headers(&mut self) -> Result<()> {
        let pe = pe_offset(&self.bytes)?;
        let opt = pe + 24;
        let b = &self.bytes;
        if le16(b, pe + 4)? != MACHINE_I386 {
            return Err(Error::image("not an x86 (32-bit) PE image"));
        }
        let count = le16(b, pe + 6)? as usize;
        let opt_size = le16(b, pe + 20)? as usize;
        if count == 0 || count > 96 || opt_size < 112 || le16(b, opt)? != 0x10b {
            return Err(Error::image("unsupported PE optional header"));
        }
        let size_of_image = le32(b, opt + 56)?;
        if size_of_image as usize != b.len() {
            return Err(Error::image(format!(
                "SizeOfImage {size_of_image:#x} does not match the mapped size {:#x}",
                b.len()
            )));
        }
        let preferred_base = le32(b, opt + 28)?;
        let mut sections = Vec::with_capacity(count);
        for n in 0..count {
            let at = opt + opt_size + 40 * n;
            let raw_name = b
                .get(at..at + 8)
                .ok_or_else(|| Error::image("section table out of range"))?;
            let name_len = raw_name.iter().position(|&c| c == 0).unwrap_or(8);
            let rva = le32(b, at + 12)?;
            let virtual_size = le32(b, at + 8)?;
            let raw_size = le32(b, at + 16)?;
            let flags = le32(b, at + 36)?;
            if rva as usize > b.len() {
                return Err(Error::image("section starts past the image"));
            }
            let size = virtual_size.max(raw_size).min(b.len() as u32 - rva);
            sections.push(Section {
                name: String::from_utf8_lossy(&raw_name[..name_len]).into_owned(),
                rva,
                size,
                flags,
            });
        }
        self.preferred_base = preferred_base;
        self.sections = sections;
        Ok(())
    }

    fn parse_imports(&mut self) -> Result<()> {
        let pe = pe_offset(&self.bytes)?;
        let table = le32(&self.bytes, pe + 24 + 104)?;
        if table == 0 {
            return Ok(());
        }
        let mut desc = table;
        for _ in 0..512 {
            let names = self.u32(desc)?;
            let dll = self.u32(desc + 12)?;
            let first = self.u32(desc + 16)?;
            if names == 0 && dll == 0 && first == 0 {
                break;
            }
            desc += 20;
            if names == 0 {
                continue; // bound-only import: no names to recover
            }
            let library = self.c_string(dll)?;
            for j in 0..8192u32 {
                let entry = self.u32(names + j * 4)?;
                if entry == 0 {
                    break;
                }
                if entry & 0x8000_0000 == 0 {
                    let name = self.c_string(entry + 2)?;
                    self.imports.insert(
                        first + j * 4,
                        Import {
                            dll: library.clone(),
                            name,
                        },
                    );
                }
            }
        }
        Ok(())
    }

    /// Address the image occupies (after relocation).
    pub fn base(&self) -> u32 {
        self.base
    }
    /// Base address written in the PE header.
    pub fn preferred_base(&self) -> u32 {
        self.preferred_base
    }
    pub fn sections(&self) -> &[Section] {
        &self.sections
    }
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub fn len(&self) -> u32 {
        self.bytes.len() as u32
    }
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// Absolute address of `rva`.
    pub fn va(&self, rva: u32) -> u32 {
        self.base.wrapping_add(rva)
    }

    /// RVA of an absolute address that must lie inside the image.
    pub fn rva_of(&self, va: u32) -> Result<u32> {
        match va.checked_sub(self.base) {
            Some(rva) if (rva as usize) < self.bytes.len() => Ok(rva),
            _ => Err(Error::inconsistent(format!(
                "address {va:#010x} is outside the main module"
            ))),
        }
    }

    pub fn slice(&self, rva: u32, len: usize) -> Result<&[u8]> {
        (rva as usize)
            .checked_add(len)
            .and_then(|end| self.bytes.get(rva as usize..end))
            .ok_or_else(|| {
                Error::image(format!(
                    "read of {len} bytes at RVA {rva:#x} is out of range"
                ))
            })
    }

    pub fn u8(&self, rva: u32) -> Result<u8> {
        Ok(self.slice(rva, 1)?[0])
    }
    pub fn u32(&self, rva: u32) -> Result<u32> {
        let s = self.slice(rva, 4)?;
        Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }
    pub fn f32(&self, rva: u32) -> Result<f32> {
        Ok(f32::from_bits(self.u32(rva)?))
    }

    /// True if `[rva, rva+len)` lies inside one executable section.
    pub fn is_executable(&self, rva: u32, len: u32) -> bool {
        self.sections
            .iter()
            .any(|s| s.executable() && s.contains(rva, len))
    }

    /// NUL-terminated string (at most 511 bytes).
    pub fn c_string(&self, rva: u32) -> Result<String> {
        let tail = self
            .bytes
            .get(rva as usize..)
            .ok_or_else(|| Error::image("string start out of range"))?;
        let len = tail
            .iter()
            .take(512)
            .position(|&c| c == 0)
            .ok_or_else(|| Error::image("unterminated string in image"))?;
        Ok(String::from_utf8_lossy(&tail[..len]).into_owned())
    }

    /// Target address of an `E8`/`E9` rel32 branch located at `rva`.
    pub fn branch_target(&self, rva: u32) -> Result<u32> {
        let op = self.u8(rva)?;
        if op != 0xE8 && op != 0xE9 {
            return Err(Error::inconsistent(format!(
                "expected call/jmp at {:#010x}, found opcode {op:#04x}",
                self.va(rva)
            )));
        }
        let rel = self.u32(rva + 1)? as i32;
        Ok(self.va(rva).wrapping_add(5).wrapping_add(rel as u32))
    }

    /// The by-name import whose IAT slot is at absolute address `slot_va`.
    pub fn import_at(&self, slot_va: u32) -> Option<&Import> {
        self.imports.get(&slot_va.wrapping_sub(self.base))
    }

    /// Names in the export directory (empty if the image exports nothing).
    pub fn export_names(&self) -> Result<Vec<String>> {
        let pe = pe_offset(&self.bytes)?;
        let dir = le32(&self.bytes, pe + 24 + 96)?;
        if dir == 0 {
            return Ok(Vec::new());
        }
        let count = self.u32(dir + 24)?;
        let names = self.u32(dir + 32)?;
        (0..count.min(4096))
            .map(|i| self.c_string(self.u32(names + 4 * i)?))
            .collect()
    }

    /// All by-name imports as `(absolute IAT slot address, import)`.
    pub fn imports(&self) -> impl Iterator<Item = (u32, &Import)> {
        self.imports.iter().map(|(rva, i)| (self.va(*rva), i))
    }

    /// Absolute IAT slot address for `dll!name` (DLL compared case-insensitively).
    pub fn import_slot(&self, dll: &str, name: &str) -> Option<u32> {
        self.imports
            .iter()
            .find(|(_, i)| i.name == name && i.dll.eq_ignore_ascii_case(dll))
            .map(|(rva, _)| self.va(*rva))
    }

    /// True when the call/jmp at `rva` goes through a one-instruction thunk
    /// `jmp dword ptr [iat]` into the import whose name contains `needle`.
    /// The game calls engine methods exactly that way, which is how the
    /// camera call is told apart from unrelated code with the same shape.
    pub fn calls_import(&self, rva: u32, needle: &str) -> bool {
        let thunk = match self.branch_target(rva).and_then(|va| self.rva_of(va)) {
            Ok(t) => t,
            Err(_) => return false,
        };
        match (self.slice(thunk, 2), self.u32(thunk + 2)) {
            (Ok([0xFF, 0x25]), Ok(slot)) => self
                .import_at(slot)
                .is_some_and(|i| i.name.contains(needle)),
            _ => false,
        }
    }

    /// Shannon entropy (bits per byte, 0..=8) of the biggest code section.
    /// Real x86 code sits around 5.5-6.5; an encrypted or compressed section
    /// (the Steam wrapper stores `.text` encrypted until it starts) is ~8.
    pub fn code_entropy(&self) -> Option<f64> {
        let section = self
            .sections
            .iter()
            .filter(|s| s.flags & IMAGE_SCN_CNT_CODE != 0 || s.executable())
            .max_by_key(|s| s.size)?;
        let data = self.slice(section.rva, section.size as usize).ok()?;
        let mut counts = [0u64; 256];
        data.iter().for_each(|&b| counts[b as usize] += 1);
        let total = data.len() as f64;
        Some(
            counts
                .iter()
                .filter(|&&c| c > 0)
                .map(|&c| {
                    let p = c as f64 / total;
                    -p * p.log2()
                })
                .sum(),
        )
    }

    /// Heuristic: the executable code is still encrypted/packed.
    pub fn code_looks_packed(&self) -> bool {
        self.code_entropy().is_some_and(|e| e > 7.5)
    }
}

fn pe_offset(b: &[u8]) -> Result<usize> {
    if le16(b, 0)? != 0x5a4d {
        return Err(Error::image("missing MZ signature"));
    }
    let pe = le32(b, 0x3c)? as usize;
    if pe == 0 || pe > 0x10_0000 || le32(b, pe)? != 0x0000_4550 {
        return Err(Error::image("missing PE signature"));
    }
    Ok(pe)
}
