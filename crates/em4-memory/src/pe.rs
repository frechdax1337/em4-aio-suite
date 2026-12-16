//! Just enough of the Portable Executable format to toggle the
//! Large Address Aware flag and keep the image checksum consistent.
//!
//! Layout reference (all little endian):
//!
//! ```text
//! 0x00  "MZ"                         DOS header
//! 0x3C  e_lfanew (u32)               offset of the PE signature
//! pe    "PE\0\0"                     signature
//! +4    COFF file header (20 bytes)  machine @0, optional-header size @16, characteristics @18
//! +24   optional header              magic @0, CheckSum @64 (PE32 and PE32+)
//! ```

use std::fmt;

use crate::checksum::pe_checksum;

const E_LFANEW_OFFSET: usize = 0x3C;
const PE_SIGNATURE: &[u8; 4] = b"PE\0\0";
const COFF_HEADER_SIZE: usize = 20;
const COFF_SIZE_OF_OPTIONAL_HEADER: usize = 16;
const COFF_CHARACTERISTICS: usize = 18;
const COFF_MACHINE: usize = 0;
const COFF_NUMBER_OF_SECTIONS: usize = 2;
const SECTION_HEADER_SIZE: usize = 40;
const SECTION_NAME_LEN: usize = 8;
/// Section added by the Steam copy-protection wrapper (SteamStub).
const STEAM_STUB_SECTION: &[u8] = b".bind";
/// Offset of the `CheckSum` field inside the optional header (PE32 and PE32+).
const OPTIONAL_CHECKSUM: usize = 64;

pub const MACHINE_I386: u16 = 0x014C;
const MAGIC_PE32: u16 = 0x010B;
const MAGIC_PE32_PLUS: u16 = 0x020B;
/// `IMAGE_FILE_LARGE_ADDRESS_AWARE`
pub const CHARACTERISTIC_LARGE_ADDRESS_AWARE: u16 = 0x0020;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeFormat {
    Pe32,
    Pe32Plus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeError {
    /// The file ends before a required header field.
    Truncated,
    /// No `MZ` DOS header.
    NotAnExecutable,
    /// `e_lfanew` does not point at a `PE\0\0` signature.
    BadSignature,
    /// The optional-header magic is neither PE32 nor PE32+.
    UnsupportedOptionalHeader(u16),
    /// The optional header is too short to contain the checksum field.
    OptionalHeaderTooSmall,
}

impl fmt::Display for PeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => f.write_str("file is truncated"),
            Self::NotAnExecutable => f.write_str("missing MZ header, not an executable"),
            Self::BadSignature => f.write_str("invalid PE signature"),
            Self::UnsupportedOptionalHeader(m) => {
                write!(f, "unsupported optional header magic 0x{m:X}")
            }
            Self::OptionalHeaderTooSmall => f.write_str("optional header is too small"),
        }
    }
}

impl std::error::Error for PeError {}

/// A parsed PE file held in memory. Only header fields are ever modified.
#[derive(Debug, Clone)]
pub struct PeImage {
    data: Vec<u8>,
    machine: u16,
    format: PeFormat,
    characteristics_offset: usize,
    checksum_offset: usize,
    steam_stub: bool,
}

impl PeImage {
    pub fn parse(data: Vec<u8>) -> Result<Self, PeError> {
        if data.len() < E_LFANEW_OFFSET + 4 {
            return Err(PeError::Truncated);
        }
        if &data[..2] != b"MZ" {
            return Err(PeError::NotAnExecutable);
        }

        let pe_offset = read_u32(&data, E_LFANEW_OFFSET).ok_or(PeError::Truncated)? as usize;
        if slice(&data, pe_offset, 4) != Some(PE_SIGNATURE.as_slice()) {
            return Err(PeError::BadSignature);
        }

        let coff = pe_offset + 4;
        let machine = read_u16(&data, coff + COFF_MACHINE).ok_or(PeError::Truncated)?;
        let optional_size =
            read_u16(&data, coff + COFF_SIZE_OF_OPTIONAL_HEADER).ok_or(PeError::Truncated)?;
        let characteristics_offset = coff + COFF_CHARACTERISTICS;
        read_u16(&data, characteristics_offset).ok_or(PeError::Truncated)?;

        let optional = coff + COFF_HEADER_SIZE;
        let format = match read_u16(&data, optional).ok_or(PeError::Truncated)? {
            MAGIC_PE32 => PeFormat::Pe32,
            MAGIC_PE32_PLUS => PeFormat::Pe32Plus,
            other => return Err(PeError::UnsupportedOptionalHeader(other)),
        };

        if usize::from(optional_size) < OPTIONAL_CHECKSUM + 4 {
            return Err(PeError::OptionalHeaderTooSmall);
        }
        let checksum_offset = optional + OPTIONAL_CHECKSUM;
        read_u32(&data, checksum_offset).ok_or(PeError::Truncated)?;

        let section_count =
            read_u16(&data, coff + COFF_NUMBER_OF_SECTIONS).ok_or(PeError::Truncated)? as usize;
        let sections = optional + usize::from(optional_size);
        let steam_stub = (0..section_count).any(|i| {
            slice(&data, sections + i * SECTION_HEADER_SIZE, SECTION_NAME_LEN)
                .is_some_and(|name| section_name_is(name, STEAM_STUB_SECTION))
        });

        Ok(Self {
            data,
            machine,
            format,
            characteristics_offset,
            checksum_offset,
            steam_stub,
        })
    }

    /// `true` if the image carries the Steam copy-protection wrapper.
    ///
    /// The wrapper validates the executable's headers when the game starts, so
    /// *any* header edit (including the Large Address Aware flag) makes the game
    /// exit immediately. Such files must not be patched.
    pub fn has_steam_stub(&self) -> bool {
        self.steam_stub
    }

    pub fn machine(&self) -> u16 {
        self.machine
    }

    pub fn format(&self) -> PeFormat {
        self.format
    }

    /// `true` for a classic 32-bit x86 image, the only kind this tool patches.
    pub fn is_x86_32bit(&self) -> bool {
        self.machine == MACHINE_I386 && self.format == PeFormat::Pe32
    }

    pub fn characteristics(&self) -> u16 {
        read_u16(&self.data, self.characteristics_offset).expect("validated in parse")
    }

    pub fn is_large_address_aware(&self) -> bool {
        self.characteristics() & CHARACTERISTIC_LARGE_ADDRESS_AWARE != 0
    }

    pub fn set_large_address_aware(&mut self, enabled: bool) {
        let mut flags = self.characteristics();
        if enabled {
            flags |= CHARACTERISTIC_LARGE_ADDRESS_AWARE;
        } else {
            flags &= !CHARACTERISTIC_LARGE_ADDRESS_AWARE;
        }
        self.data[self.characteristics_offset..][..2].copy_from_slice(&flags.to_le_bytes());
    }

    pub fn stored_checksum(&self) -> u32 {
        read_u32(&self.data, self.checksum_offset).expect("validated in parse")
    }

    pub fn computed_checksum(&self) -> u32 {
        pe_checksum(&self.data, self.checksum_offset)
    }

    /// Recomputes the checksum if the image carries one.
    ///
    /// A stored value of `0` means "not set" (typical for user-mode programs)
    /// and is left alone. Returns `true` if the field was rewritten.
    pub fn refresh_checksum(&mut self) -> bool {
        if self.stored_checksum() == 0 {
            return false;
        }
        let value = self.computed_checksum();
        self.data[self.checksum_offset..][..4].copy_from_slice(&value.to_le_bytes());
        true
    }

    pub fn len(&self) -> usize {
        self.data.len()
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    pub fn bytes(&self) -> &[u8] {
        &self.data
    }
}

/// Compares a NUL-padded section name with `expected`.
fn section_name_is(name: &[u8], expected: &[u8]) -> bool {
    name.starts_with(expected) && name[expected.len()..].iter().all(|&b| b == 0)
}

fn slice(data: &[u8], offset: usize, len: usize) -> Option<&[u8]> {
    data.get(offset..offset.checked_add(len)?)
}

fn read_u16(data: &[u8], offset: usize) -> Option<u16> {
    slice(data, offset, 2).map(|b| u16::from_le_bytes([b[0], b[1]]))
}

fn read_u32(data: &[u8], offset: usize) -> Option<u32> {
    slice(data, offset, 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::PeBuilder;

    #[test]
    fn parses_a_32bit_image() {
        let img = PeImage::parse(PeBuilder::new().build()).unwrap();
        assert!(img.is_x86_32bit());
        assert!(!img.is_large_address_aware());
    }

    #[test]
    fn toggles_the_flag_without_touching_other_bits() {
        let mut img = PeImage::parse(PeBuilder::new().build()).unwrap();
        let before = img.characteristics();
        img.set_large_address_aware(true);
        assert!(img.is_large_address_aware());
        assert_eq!(
            img.characteristics(),
            before | CHARACTERISTIC_LARGE_ADDRESS_AWARE
        );
        img.set_large_address_aware(false);
        assert_eq!(img.characteristics(), before);
    }

    #[test]
    fn only_the_characteristics_word_changes() {
        let original = PeBuilder::new().build();
        let mut img = PeImage::parse(original.clone()).unwrap();
        img.set_large_address_aware(true);
        let changed: Vec<usize> = original
            .iter()
            .zip(img.bytes())
            .enumerate()
            .filter_map(|(i, (a, b))| (a != b).then_some(i))
            .collect();
        assert_eq!(changed.len(), 1, "unexpected byte changes: {changed:?}");
    }

    #[test]
    fn zero_checksum_stays_zero() {
        let mut img = PeImage::parse(PeBuilder::new().build()).unwrap();
        img.set_large_address_aware(true);
        assert!(!img.refresh_checksum());
        assert_eq!(img.stored_checksum(), 0);
    }

    #[test]
    fn existing_checksum_is_kept_valid() {
        let mut img = PeImage::parse(PeBuilder::new().with_valid_checksum().build()).unwrap();
        assert_eq!(img.stored_checksum(), img.computed_checksum());
        img.set_large_address_aware(true);
        assert_ne!(img.stored_checksum(), img.computed_checksum());
        assert!(img.refresh_checksum());
        assert_eq!(img.stored_checksum(), img.computed_checksum());
    }

    #[test]
    fn rejects_garbage() {
        assert_eq!(PeImage::parse(vec![0; 8]).unwrap_err(), PeError::Truncated);
        assert_eq!(
            PeImage::parse(vec![0; 256]).unwrap_err(),
            PeError::NotAnExecutable
        );

        let mut bad_sig = PeBuilder::new().build();
        bad_sig[0x80] = b'X';
        assert_eq!(PeImage::parse(bad_sig).unwrap_err(), PeError::BadSignature);

        let mut bad_magic = PeBuilder::new().build();
        bad_magic[0x80 + 24] = 0x07;
        bad_magic[0x80 + 25] = 0x01; // ROM image magic
        assert_eq!(
            PeImage::parse(bad_magic).unwrap_err(),
            PeError::UnsupportedOptionalHeader(0x107)
        );
    }

    #[test]
    fn rejects_out_of_range_pe_offset() {
        let mut data = PeBuilder::new().build();
        data[0x3C..0x40].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(PeImage::parse(data).unwrap_err(), PeError::BadSignature);
    }

    #[test]
    fn rejects_truncated_optional_header() {
        let data = PeBuilder::new().build();
        let cut = data[..0x80 + 24 + 10].to_vec();
        assert_eq!(PeImage::parse(cut).unwrap_err(), PeError::Truncated);
    }

    #[test]
    fn detects_the_steam_wrapper_section() {
        let plain = PeImage::parse(PeBuilder::new().build()).unwrap();
        assert!(!plain.has_steam_stub());
        let wrapped = PeImage::parse(PeBuilder::new().steam_stub().build()).unwrap();
        assert!(wrapped.has_steam_stub());
    }

    #[test]
    fn detects_64bit_images() {
        let img = PeImage::parse(PeBuilder::new().x64().build()).unwrap();
        assert!(!img.is_x86_32bit());
        assert_eq!(img.format(), PeFormat::Pe32Plus);
    }
}
