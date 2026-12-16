//! Tiny x86 machine-code builders for the patch.
//!
//! The plugin only ever needs five instruction shapes (`jmp rel32`,
//! `call rel32`-operand, a copied instruction plus a jump back, and
//! `mov dword [esp+n], imm32`), so they are emitted as plain byte vectors
//! instead of pulling in an assembler. Being pure functions of addresses they
//! are unit-tested by decoding the bytes again.

/// Displacement for a rel32 branch whose *next instruction* is at `next_va`.
pub fn rel32(next_va: u32, target_va: u32) -> i32 {
    target_va.wrapping_sub(next_va) as i32
}

/// `jmp rel32` placed at `from_va` (5 bytes).
pub fn jmp(from_va: u32, to_va: u32) -> [u8; 5] {
    let d = rel32(from_va.wrapping_add(5), to_va).to_le_bytes();
    [0xE9, d[0], d[1], d[2], d[3]]
}

/// Six-byte detour: `jmp rel32` plus a `nop`, replacing exactly one
/// six-byte instruction so no instruction is ever cut in half.
pub fn detour6(from_va: u32, to_va: u32) -> [u8; 6] {
    let j = jmp(from_va, to_va);
    [j[0], j[1], j[2], j[3], j[4], 0x90]
}

/// New rel32 operand for a `call`/`jmp` located at `instr_va` (opcode byte).
pub fn rel32_operand(instr_va: u32, to_va: u32) -> [u8; 4] {
    rel32(instr_va.wrapping_add(5), to_va).to_le_bytes()
}

/// Gateway: the original (relocation-free) head instruction copied verbatim,
/// then a jump to the rest of the original function. Calling the gateway is
/// equivalent to calling the unhooked function.
pub fn gateway(copied: &[u8], at_va: u32, resume_va: u32, slot_len: usize) -> Vec<u8> {
    let mut out = copied.to_vec();
    let jump_at = at_va.wrapping_add(copied.len() as u32);
    out.extend_from_slice(&jmp(jump_at, resume_va));
    assert!(out.len() <= slot_len, "gateway does not fit its slot");
    out.resize(slot_len, 0xCC);
    out
}

/// `mov dword ptr [esp+offset], imm32` followed by `jmp next` (13 bytes).
/// Used to overwrite one stacked argument of a call and fall through into
/// the real callee (or the next stub), so the callee still returns to the
/// original call site.
pub fn set_stack_arg_then_jump(offset: u8, value: f32, at_va: u32, next_va: u32) -> Vec<u8> {
    let mut out = vec![0xC7, 0x44, 0x24, offset];
    out.extend_from_slice(&value.to_bits().to_le_bytes());
    out.extend_from_slice(&jmp(at_va.wrapping_add(8), next_va));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode_jmp(at: u32, bytes: &[u8]) -> u32 {
        assert_eq!(bytes[0], 0xE9);
        let d = i32::from_le_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]);
        at.wrapping_add(5).wrapping_add(d as u32)
    }

    #[test]
    fn jumps_resolve_to_their_target_in_both_directions() {
        for (from, to) in [
            (0x40_1000u32, 0x40_2000u32),
            (0x40_2000, 0x40_1000),
            (0x7FF0_0000, 0x40_0000),
        ] {
            assert_eq!(decode_jmp(from, &jmp(from, to)), to);
        }
    }

    #[test]
    fn detour_replaces_six_bytes() {
        let d = detour6(0x73_2C20, 0x1000_0000);
        assert_eq!(d.len(), 6);
        assert_eq!(d[5], 0x90);
        assert_eq!(decode_jmp(0x73_2C20, &d[..5]), 0x1000_0000);
    }

    #[test]
    fn gateway_copies_then_returns_into_the_original() {
        let head = [0x64, 0xA1, 0, 0, 0, 0];
        let g = gateway(&head, 0x2000_0000, 0x73_2C26, 16);
        assert_eq!(g.len(), 16);
        assert_eq!(&g[..6], &head);
        assert_eq!(decode_jmp(0x2000_0006, &g[6..11]), 0x73_2C26);
        assert!(g[11..].iter().all(|&b| b == 0xCC));
    }

    #[test]
    fn stack_arg_stub_encodes_mov_and_chains() {
        let s = set_stack_arg_then_jump(4, 3.5, 0x93_7CF1, 0x93_7D11);
        assert_eq!(s.len(), 13);
        assert_eq!(&s[..4], &[0xC7, 0x44, 0x24, 0x04]);
        assert_eq!(
            f32::from_bits(u32::from_le_bytes([s[4], s[5], s[6], s[7]])),
            3.5
        );
        assert_eq!(decode_jmp(0x93_7CF1 + 8, &s[8..]), 0x93_7D11);
    }

    #[test]
    fn operand_rewrite_matches_call_semantics() {
        // call at 0x1000 with operand targeting 0x2000: next ip is 0x1005.
        let op = rel32_operand(0x1000, 0x2000);
        assert_eq!(i32::from_le_bytes(op), 0x2000 - 0x1005);
    }
}
