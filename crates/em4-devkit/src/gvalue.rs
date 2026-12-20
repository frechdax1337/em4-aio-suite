//! CINT's `G__value` as returned by `G__calc`.
//!
//! In `Em4.exe` 1.3f the struct is 32 bytes: the value union at offset 0 (8 bytes, doubles
//! and floats stored as `double`), the type code at offset 8. Facts from the executable:
//! `G__calc` returns it through a hidden pointer, callers copy 8 dwords, and `G__int`
//! (0x7634F0) tests `[value+8]` against `'d'` and `'f'` and then loads the double at offset 0.

use serde_json::{Value, json};

/// Size of `G__value` in this build.
pub const SIZE: usize = 32;
/// Offset of the type code.
pub const TYPE_OFFSET: usize = 8;

/// Raw storage with the alignment CINT expects.
#[repr(C, align(8))]
#[derive(Debug, Clone, Copy)]
pub struct Raw(pub [u8; SIZE]);

impl Default for Raw {
    fn default() -> Self {
        Raw([0; SIZE])
    }
}

impl Raw {
    fn u32_at(&self, o: usize) -> u32 {
        let mut b = [0u8; 4];
        b.copy_from_slice(&self.0[o..o + 4]);
        u32::from_le_bytes(b)
    }
    fn u64_at(&self, o: usize) -> u64 {
        let mut b = [0u8; 8];
        b.copy_from_slice(&self.0[o..o + 8]);
        u64::from_le_bytes(b)
    }
    /// The type code (`'i'`, `'d'`, `'C'`, ...); 0 for "no value".
    pub fn type_code(&self) -> u32 {
        self.u32_at(TYPE_OFFSET)
    }
}

/// Decodes a value to JSON `{"type": "<code>", "value": ...}`. `read_cstr` reads a C string
/// at an address of the game process (for `char*` results); it must handle invalid pointers.
pub fn decode(raw: &Raw, read_cstr: impl Fn(u32) -> Option<String>) -> Value {
    let code = raw.type_code();
    let ch = char::from_u32(code).filter(char::is_ascii_graphic);
    let lo = raw.u32_at(0);
    let value = match ch {
        None if code == 0 => Value::Null,
        Some('d' | 'f') => {
            let d = f64::from_bits(raw.u64_at(0));
            if d.is_finite() {
                json!(d)
            } else {
                json!(d.to_string())
            }
        }
        Some('i' | 'l') => json!(lo as i32),
        Some('s') => json!(lo as u16 as i16),
        Some('c') => json!(lo as u8 as i8),
        Some('h' | 'k') => json!(lo),
        Some('r') => json!(lo as u16),
        Some('b') => json!(lo as u8),
        Some('g') => json!(lo as u8 != 0),
        Some('n') => json!(raw.u64_at(0) as i64),
        Some('m') => json!(raw.u64_at(0)),
        Some('y') => Value::Null,
        Some('C') => match read_cstr(lo) {
            Some(s) => json!(s),
            None if lo == 0 => Value::Null,
            None => json!(format!("0x{lo:08X}")),
        },
        // Other upper-case codes are pointers, 'u' is a struct/class by value.
        Some(c) if c.is_ascii_uppercase() => json!(format!("0x{lo:08X}")),
        Some('u') => json!({ "address": format!("0x{lo:08X}") }),
        _ => json!(format!("0x{:016X}", raw.u64_at(0))),
    };
    json!({
        "type": ch.map(String::from).unwrap_or_else(|| code.to_string()),
        "value": value,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(code: u8, value: &[u8]) -> Raw {
        let mut r = Raw::default();
        r.0[..value.len()].copy_from_slice(value);
        r.0[TYPE_OFFSET] = code;
        r
    }

    #[test]
    fn numbers() {
        let none = |_| None;
        assert_eq!(
            decode(&raw(b'i', &(-5i32).to_le_bytes()), none)["value"],
            -5
        );
        assert_eq!(
            decode(&raw(b'd', &2.5f64.to_le_bytes()), none)["value"],
            2.5
        );
        assert_eq!(
            decode(&raw(b'f', &0.25f64.to_le_bytes()), none)["value"],
            0.25
        );
        assert_eq!(decode(&raw(b'g', &[1]), none)["value"], true);
        assert_eq!(decode(&raw(b'c', &[0xFF]), none)["value"], -1);
        assert_eq!(
            decode(&raw(b'h', &[0xFF; 4]), none)["value"],
            4_294_967_295u32
        );
        assert_eq!(decode(&raw(0, &[]), none)["value"], Value::Null);
    }

    #[test]
    fn strings_and_pointers() {
        let r = raw(b'C', &0x1234u32.to_le_bytes());
        let v = decode(&r, |a| (a == 0x1234).then(|| "Fuchsburg".to_string()));
        assert_eq!(v, json!({"type": "C", "value": "Fuchsburg"}));
        let v = decode(&raw(b'C', &[0; 4]), |_| None);
        assert_eq!(v["value"], Value::Null);
        let v = decode(&raw(b'U', &0xABCDu32.to_le_bytes()), |_| None);
        assert_eq!(v["value"], "0x0000ABCD");
    }

    #[test]
    fn non_finite_doubles_are_strings() {
        let v = decode(&raw(b'd', &f64::NAN.to_le_bytes()), |_| None);
        assert_eq!(v["value"], "NaN");
    }
}
