//! Builds tiny synthetic PE files for tests.

use crate::checksum::pe_checksum;

const PE_OFFSET: usize = 0x80;
const COFF: usize = PE_OFFSET + 4;
const OPTIONAL: usize = COFF + 20;
const OPTIONAL_SIZE: u16 = 0xE0;

pub struct PeBuilder {
    x64: bool,
    valid_checksum: bool,
    laa: bool,
    steam_stub: bool,
}

impl PeBuilder {
    pub fn new() -> Self {
        Self {
            x64: false,
            valid_checksum: false,
            laa: false,
            steam_stub: false,
        }
    }

    pub fn x64(mut self) -> Self {
        self.x64 = true;
        self
    }

    pub fn with_valid_checksum(mut self) -> Self {
        self.valid_checksum = true;
        self
    }

    /// Adds a `.bind` section like the Steam wrapper does.
    pub fn steam_stub(mut self) -> Self {
        self.steam_stub = true;
        self
    }

    pub fn already_patched(mut self) -> Self {
        self.laa = true;
        self
    }

    pub fn build(self) -> Vec<u8> {
        let mut data = vec![0u8; 0x400];
        // Deterministic non-zero filler so the checksum is meaningful.
        for (i, b) in data
            .iter_mut()
            .enumerate()
            .skip(OPTIONAL + OPTIONAL_SIZE as usize)
        {
            *b = (i * 31 % 251) as u8;
        }
        data[..2].copy_from_slice(b"MZ");
        data[0x3C..0x40].copy_from_slice(&(PE_OFFSET as u32).to_le_bytes());
        data[PE_OFFSET..PE_OFFSET + 4].copy_from_slice(b"PE\0\0");

        let (machine, magic, mut characteristics): (u16, u16, u16) = if self.x64 {
            (0x8664, 0x20B, 0x0022)
        } else {
            (0x014C, 0x10B, 0x0102)
        };
        if self.laa {
            characteristics |= 0x0020;
        }
        data[COFF..COFF + 2].copy_from_slice(&machine.to_le_bytes());
        data[COFF + 16..COFF + 18].copy_from_slice(&OPTIONAL_SIZE.to_le_bytes());
        data[COFF + 18..COFF + 20].copy_from_slice(&characteristics.to_le_bytes());
        data[OPTIONAL..OPTIONAL + 2].copy_from_slice(&magic.to_le_bytes());

        if self.steam_stub {
            data[COFF + 2..COFF + 4].copy_from_slice(&1u16.to_le_bytes());
            let section = OPTIONAL + OPTIONAL_SIZE as usize;
            data[section..section + 8].copy_from_slice(b".bind\0\0\0");
        }

        if self.valid_checksum {
            let sum = pe_checksum(&data, OPTIONAL + 64);
            data[OPTIONAL + 64..OPTIONAL + 68].copy_from_slice(&sum.to_le_bytes());
        }
        data
    }
}
