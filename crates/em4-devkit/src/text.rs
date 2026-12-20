//! Engine strings are 8-bit ANSI (Windows-1252 on German and English systems, the game's
//! scripts are partly ISO-8859-1). Decoding as Windows-1252 keeps umlauts and the euro sign.

/// Unicode code points of Windows-1252 bytes 0x80..=0x9F (0 = undefined in 1252, kept as C1).
const CP1252_HIGH: [u16; 32] = [
    0x20AC, 0, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039,
    0x0152, 0, 0x017D, 0, 0, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x02DC,
    0x2122, 0x0161, 0x203A, 0x0153, 0, 0x017E, 0x0178,
];

/// Decodes Windows-1252 bytes; never fails.
pub fn decode_cp1252(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| match b {
            0x80..=0x9F => {
                let cp = CP1252_HIGH[usize::from(b - 0x80)];
                char::from_u32(if cp == 0 { u32::from(b) } else { u32::from(cp) })
                    .unwrap_or('\u{FFFD}')
            }
            _ => char::from(b),
        })
        .collect()
}

/// Encodes text for the engine (Windows-1252). Characters outside the code page become `?`.
/// Interior NUL bytes are dropped so the result can always be passed as a C string.
pub fn encode_cp1252(text: &str) -> Vec<u8> {
    text.chars()
        .filter(|&c| c != '\0')
        .map(|c| {
            let cp = u32::from(c);
            if cp < 0x80 || (0xA0..=0xFF).contains(&cp) {
                cp as u8
            } else {
                CP1252_HIGH
                    .iter()
                    .position(|&h| h != 0 && u32::from(h) == cp)
                    .map_or(b'?', |i| 0x80 + i as u8)
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn umlauts_and_euro_round_trip() {
        let s = "Ölspur über Brücke – 5 €";
        let bytes = encode_cp1252(s);
        assert_eq!(bytes[0], 0xD6);
        assert_eq!(decode_cp1252(&bytes), s);
    }

    #[test]
    fn unknown_characters_become_question_marks_and_nul_is_dropped() {
        assert_eq!(encode_cp1252("a\0b\u{4E2D}"), b"ab?".to_vec());
    }

    #[test]
    fn undefined_c1_bytes_survive() {
        assert_eq!(decode_cp1252(&[0x81]), "\u{81}");
    }
}
