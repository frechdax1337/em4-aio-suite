//! Minimal PE inspection, used to make sure the embedded plugin really is a
//! 32-bit DLL with the expected exports. Shared by `build.rs` (via `#[path]`) and
//! the tests, so it must stay dependency-free.

const MACHINE_I386: u16 = 0x014C;
const FLAG_DLL: u16 = 0x2000;
const MAGIC_PE32: u16 = 0x010B;
/// Exports the plugin needs: the dinput8 proxy entry and the ASI loader entry.
const REQUIRED_EXPORTS: [&str; 2] = ["DirectInput8Create", "InitializeASI"];

fn u16_at(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        b.get(o..o.checked_add(2)?)?.try_into().ok()?,
    ))
}

fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        b.get(o..o.checked_add(4)?)?.try_into().ok()?,
    ))
}

/// Offset of the `PE\0\0` signature.
fn pe_offset(b: &[u8]) -> Option<usize> {
    if b.get(..2)? != b"MZ" {
        return None;
    }
    let pe = u32_at(b, 0x3C)? as usize;
    (b.get(pe..pe.checked_add(4)?)? == b"PE\0\0").then_some(pe)
}

/// Translates a relative virtual address to a file offset.
fn rva_to_offset(b: &[u8], pe: usize, rva: u32) -> Option<usize> {
    let sections = usize::from(u16_at(b, pe + 6)?);
    let table = pe + 24 + usize::from(u16_at(b, pe + 20)?);
    (0..sections).find_map(|i| {
        let s = table + i * 40;
        let size = u32_at(b, s + 8)?.max(u32_at(b, s + 16)?);
        let start = u32_at(b, s + 12)?;
        let raw = u32_at(b, s + 20)?;
        (rva >= start && rva - start < size).then(|| raw as usize + (rva - start) as usize)
    })
}

/// Names of the exported functions.
pub fn exports(b: &[u8]) -> Option<Vec<String>> {
    let pe = pe_offset(b)?;
    let export_rva = u32_at(b, pe + 24 + 96)?;
    if export_rva == 0 {
        return Some(Vec::new());
    }
    let dir = rva_to_offset(b, pe, export_rva)?;
    let count = u32_at(b, dir + 24)?.min(65_536) as usize;
    let names = rva_to_offset(b, pe, u32_at(b, dir + 32)?)?;
    (0..count)
        .map(|i| {
            let name = rva_to_offset(b, pe, u32_at(b, names + i * 4)?)?;
            let tail = b.get(name..)?;
            let len = tail.iter().position(|&c| c == 0)?;
            Some(String::from_utf8_lossy(&tail[..len]).into_owned())
        })
        .collect()
}

/// Checks that `b` is a PE32 i386 DLL exporting everything the plugin needs.
pub fn check_plugin_dll(b: &[u8]) -> Result<(), String> {
    let pe = pe_offset(b).ok_or("not a PE file")?;
    let machine = u16_at(b, pe + 4).ok_or("truncated PE header")?;
    if machine != MACHINE_I386 {
        return Err(format!(
            "machine type is {machine:#06x}, expected 0x014c (32-bit x86)"
        ));
    }
    let characteristics = u16_at(b, pe + 22).ok_or("truncated PE header")?;
    if characteristics & FLAG_DLL == 0 {
        return Err("not a DLL (IMAGE_FILE_DLL is not set)".into());
    }
    if u16_at(b, pe + 24) != Some(MAGIC_PE32) {
        return Err("not a PE32 image".into());
    }
    let exported = exports(b).ok_or("unreadable export table")?;
    for required in REQUIRED_EXPORTS {
        if !exported.iter().any(|e| e == required) {
            return Err(format!("missing export {required}"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_garbage_and_truncation() {
        assert!(check_plugin_dll(b"").is_err());
        assert!(check_plugin_dll(b"MZ").is_err());
        assert!(check_plugin_dll(&[b'M', b'Z', 0, 0].repeat(40)).is_err());
        let real = crate::install::PAYLOAD;
        for cut in [0x40, 0x100, 0x200] {
            assert!(check_plugin_dll(&real[..cut]).is_err(), "cut {cut}");
        }
    }

    #[test]
    fn real_payload_has_the_required_exports() {
        let names = exports(crate::install::PAYLOAD).unwrap();
        assert!(names.iter().any(|n| n == "DirectInput8Create"), "{names:?}");
        assert!(names.iter().any(|n| n == "InitializeASI"), "{names:?}");
    }
}
