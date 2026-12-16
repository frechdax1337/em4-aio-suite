//! The PE image checksum (the algorithm behind `CheckSumMappedFile`).

/// Computes the PE checksum of `data`.
///
/// The 4 bytes of the checksum field itself (at `checksum_offset`) are treated
/// as zero, as the algorithm requires. The result is the 16-bit one's-complement
/// sum of all words plus the file length.
pub fn pe_checksum(data: &[u8], checksum_offset: usize) -> u32 {
    let skipped = checksum_offset..checksum_offset + 4;
    let byte = |i: usize| -> u64 {
        if skipped.contains(&i) {
            0
        } else {
            data.get(i).copied().map_or(0, u64::from)
        }
    };

    let mut sum: u64 = 0;
    for i in (0..data.len()).step_by(2) {
        sum += byte(i) | (byte(i + 1) << 8);
    }
    while sum >> 16 != 0 {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    (sum as u32).wrapping_add(data.len() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_the_checksum_field_itself() {
        let mut data = vec![0u8; 16];
        data[0] = 1;
        let a = pe_checksum(&data, 4);
        data[4..8].copy_from_slice(&[0xFF, 0xEE, 0xDD, 0xCC]);
        assert_eq!(a, pe_checksum(&data, 4));
    }

    #[test]
    fn known_answer() {
        // words: 0x0201, 0x0403 -> sum 0x0604, + length 4 = 0x0608
        let data = [1u8, 2, 3, 4];
        assert_eq!(pe_checksum(&data, 100), 0x0608);
    }

    #[test]
    fn odd_length_pads_with_zero() {
        // word 0x0001 + trailing byte 0x02 as 0x0002 -> 3, + length 3 = 6
        let data = [1u8, 0, 2];
        assert_eq!(pe_checksum(&data, 100), 6);
    }

    #[test]
    fn carries_are_folded() {
        let data = [0xFFu8, 0xFF, 0xFF, 0xFF];
        // 0xFFFF + 0xFFFF = 0x1FFFE -> fold -> 0xFFFF, + length 4
        assert_eq!(pe_checksum(&data, 100), 0xFFFF + 4);
    }
}
