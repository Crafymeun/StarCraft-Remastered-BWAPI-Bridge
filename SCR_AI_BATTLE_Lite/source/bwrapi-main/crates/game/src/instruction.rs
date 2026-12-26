//! Moves x86 and x64 instructions elsewhere: a game write that runs out of line and calls back into this DLL, and the entry instructions a detour carries in its trampoline.

/// Whether this build, and so the game it loads into, is x64.
pub(crate) const WIDE: bool = cfg!(target_pointer_width = "64");
pub(crate) const JUMP_BYTES: usize = 5;

/// The rel32 jump at `from` to `to`; `None` beyond its reach.
pub(crate) fn jump_bytes(from: usize, to: usize) -> Option<[u8; JUMP_BYTES]> {
    let offset = to.wrapping_sub(from + JUMP_BYTES);
    let rel = i32::try_from(offset as isize).ok()?;
    let mut jump = [0xe9; JUMP_BYTES];
    jump[1..].copy_from_slice(&rel.to_le_bytes());
    Some(jump)
}

/// Length of the instruction when it runs unchanged elsewhere; `None` for RIP-relative operands, branches and unknown opcodes.
pub(crate) fn relocatable_length(code: &[u8], wide: bool) -> Option<usize> {
    let decoded = decoded(code, wide)?;
    (decoded.relative.is_none() && decoded.branch.is_none()).then_some(decoded.length)
}

/// An instruction's length, and where a RIP-relative displacement or a rel32 branch sits inside it.
pub(crate) struct Decoded {
    pub(crate) length: usize,
    pub(crate) relative: Option<usize>,
    pub(crate) branch: Option<usize>,
    /// A return or jump: what follows is reached only from elsewhere.
    pub(crate) ends: bool,
}

fn plain(length: usize, relative: Option<usize>) -> Decoded {
    Decoded { length, relative, branch: None, ends: false }
}

fn branched(at: usize, length: usize, ends: bool) -> Decoded {
    Decoded { length, relative: None, branch: Some(at), ends }
}

fn ending(length: usize) -> Decoded {
    Decoded { length, relative: None, branch: None, ends: true }
}

fn decoded(code: &[u8], wide: bool) -> Option<Decoded> {
    let byte = |at: usize| code.get(at).copied();
    let mut at = 0;
    let mut operand16 = false;
    loop {
        match byte(at)? {
            0x66 => operand16 = true,
            0xf0 | 0xf2 | 0xf3 | 0x26 | 0x2e | 0x36 | 0x3e | 0x64 | 0x65 => {}
            0x67 => return None,
            _ => break,
        }
        at += 1;
    }
    let mut operand64 = false;
    if wide && byte(at)? & 0xf0 == 0x40 {
        if byte(at)? & 0x08 != 0 {
            operand16 = false;
            operand64 = true;
        }
        at += 1;
    }
    let opcode = byte(at)?;
    at += 1;
    let full = if operand16 { 2 } else { 4 };
    let immediate = match opcode {
        // xchg with the accumulator and nop: single bytes.
        0x90..=0x9f => return Some(plain(at, None)),
        // pushes and pops of one register: single bytes.
        0x50..=0x5f => return Some(plain(at, None)),
        0x68 | 0x6a => {
            let end = at + if opcode == 0x6a { 1 } else { full };
            return (end <= code.len()).then_some(plain(end, None));
        }
        // Short and far branches keep aiming nearby or elsewhere: no copy of them runs in place.
        0x70..=0x7f | 0xe0..=0xe3 | 0xea | 0xeb => return None,
        // A call or jump through a full displacement moves the same way a RIP-relative operand does.
        0xe8 | 0xe9 => {
            let end = at + 4;
            return (end <= code.len()).then(|| branched(at, end, opcode == 0xe9));
        }
        0x0f => {
            let second = byte(at)?;
            at += 1;
            match second {
                0x38 => {
                    at += 1;
                    0
                }
                0x3a => {
                    at += 1;
                    1
                }
                0x70..=0x73 | 0xa4 | 0xac | 0xba | 0xc2 | 0xc4..=0xc6 => 1,
                0x05..=0x09 | 0x0b | 0x0e | 0x30..=0x37 | 0x77 | 0x80..=0x8f | 0xa0..=0xa2 | 0xa8..=0xaa | 0xc8..=0xcf => return None,
                _ => 0,
            }
        }
        // add, or, adc, sbb, and, sub, xor, cmp of the accumulator with an immediate: no ModRM.
        0x04 | 0x05 | 0x0c | 0x0d | 0x14 | 0x15 | 0x1c | 0x1d | 0x24 | 0x25 | 0x2c | 0x2d | 0x34 | 0x35 | 0x3c | 0x3d => {
            let end = at + if opcode & 1 == 0 { 1 } else { full };
            return (end <= code.len()).then_some(plain(end, None));
        }
        // add, or, adc, sbb, and, sub, xor, cmp with a ModRM operand.
        0x00..=0x3f if opcode & 7 < 4 => 0,
        0x63 | 0x84..=0x8f | 0xd0..=0xd3 | 0xd8..=0xdf | 0xfe | 0xff => 0,
        0x6b | 0x80 | 0x82 | 0x83 | 0xc0 | 0xc1 | 0xc6 => 1,
        0x69 | 0x81 | 0xc7 => full,
        // mov r, imm: the only instruction whose immediate REX.W widens to eight bytes.
        0xb8..=0xbf => {
            let end = at
                + if operand64 {
                    8
                } else if operand16 {
                    2
                } else {
                    4
                };
            return (end <= code.len()).then_some(plain(end, None));
        }
        // returns: a copy still returns to the caller of the site.
        0xc3 => return Some(ending(at)),
        0xc2 => {
            let end = at + 2;
            return (end <= code.len()).then_some(ending(end));
        }
        // test r/m, imm has the immediate; not, neg, mul, div do not.
        0xf6 | 0xf7 => match byte(at)? >> 3 & 7 {
            0 | 1 if opcode == 0xf6 => 1,
            0 | 1 => full,
            _ => 0,
        },
        // mov between the accumulator and an absolute address.
        0xa0..=0xa3 => {
            let end = at + if wide { 8 } else { 4 };
            return (end <= code.len()).then_some(plain(end, None));
        }
        // movs and stos, with or without rep.
        0xa4 | 0xa5 | 0xaa | 0xab => return Some(plain(at, None)),
        _ => return None,
    };
    let modrm = byte(at)?;
    at += 1;
    let (mode, rm) = (modrm >> 6, modrm & 7);
    let ends = opcode == 0xff && matches!(modrm >> 3 & 7, 4 | 5);
    let mut relative = None;
    if mode != 3 {
        if rm == 4 {
            let sib = byte(at)?;
            at += 1;
            if mode == 0 && sib & 7 == 5 {
                at += 4;
            }
        } else if mode == 0 && rm == 5 {
            if wide {
                relative = Some(at);
            }
            at += 4;
        }
    }
    at += match mode {
        1 => 1,
        2 => 4,
        _ => 0,
    };
    at += immediate;
    (at <= code.len()).then_some(Decoded { length: at, relative, branch: None, ends })
}

/// Length of the shortest run of whole instructions that reaches `min` bytes within twice `LONGEST`; `None` when one cannot
/// run elsewhere or the run would go on past a return or jump, over code that other paths enter.
pub(crate) fn relocatable_prefix(code: &[u8], wide: bool, min: usize) -> Option<usize> {
    let mut length = 0;
    while length < min {
        let decoded = decoded(&code[length..], wide)?;
        length += decoded.length;
        if decoded.ends && length < min {
            return None;
        }
    }
    (length <= 2 * LONGEST).then_some(length)
}

/// The run [`relocatable_prefix`] measures, placed at `to` instead of `from`: every RIP-relative operand and rel32 branch shifts by `from - to`.
pub(crate) fn relocated_prefix(code: &[u8], wide: bool, min: usize, from: usize, to: usize, out: &mut [u8]) -> Option<usize> {
    let shift = (from as i64).wrapping_sub(to as i64);
    let mut written = 0;
    while written < min {
        let decoded = decoded(&code[written..], wide)?;
        let end = written + decoded.length;
        if end > out.len() {
            return None;
        }
        out[written..end].copy_from_slice(&code[written..end]);
        for at in decoded.relative.into_iter().chain(decoded.branch) {
            let place = written + at;
            let value = i32::from_le_bytes(out[place..place + 4].try_into().ok()?);
            let moved = value as i64 + shift;
            let moved = i32::try_from(moved).ok()?;
            out[place..place + 4].copy_from_slice(&moved.to_le_bytes());
        }
        written = end;
    }
    Some(written)
}

/// Where a run of whole instructions closes with a rel32 `call`, that call's offset.
pub(crate) fn trailing_call(code: &[u8], wide: bool) -> Option<usize> {
    let mut at = 0;
    loop {
        let length = decoded(&code[at..], wide)?.length;
        if at + length == code.len() {
            return (code[at] == 0xe8 && length == JUMP_BYTES).then_some(at);
        }
        at += length;
    }
}

pub(crate) const LONGEST: usize = 15;
pub(crate) const RELOCATED_MAX: usize = 5 + LONGEST + 5 + 14;

/// Saves flags, caller-saved registers and x87/SSE state; [`restore_state`] undoes it.
pub(crate) fn save_state(wide: bool) -> Vec<u8> {
    let mut code = Vec::with_capacity(33);
    if wide {
        // pushfq; push rax, rcx, rdx, r8-r11; push rbp; cld;
        // mov rbp, rsp; and rsp, -16; sub rsp, 0x220; fxsave [rsp+0x20]
        code.extend_from_slice(&[0x9c, 0x50, 0x51, 0x52, 0x41, 0x50, 0x41, 0x51, 0x41, 0x52, 0x41, 0x53, 0x55, 0xfc]);
        code.extend_from_slice(&[0x48, 0x8b, 0xec, 0x48, 0x83, 0xe4, 0xf0, 0x48, 0x81, 0xec, 0x20, 0x02, 0x00, 0x00]);
        code.extend_from_slice(&[0x0f, 0xae, 0x44, 0x24, 0x20]);
    } else {
        // pushfd; pushad; cld; mov ebp, esp; and esp, -16; sub esp, 0x200; fxsave [esp]
        code.extend_from_slice(&[0x9c, 0x60, 0xfc, 0x8b, 0xec, 0x83, 0xe4, 0xf0, 0x81, 0xec, 0x00, 0x02, 0x00, 0x00]);
        code.extend_from_slice(&[0x0f, 0xae, 0x04, 0x24]);
    }
    code
}

pub(crate) fn argument_register(value: u32) -> [u8; 5] {
    let mut code = [0xb9, 0, 0, 0, 0];
    code[1..].copy_from_slice(&value.to_le_bytes());
    code
}

/// Calls `target` on the 16-byte aligned stack the save built, with the direction flag clear.
pub(crate) fn call_register(target: usize, wide: bool) -> Vec<u8> {
    let mut code = Vec::with_capacity(12);
    if wide {
        // mov rax, target; call rax
        code.extend_from_slice(&[0x48, 0xb8]);
        code.extend_from_slice(&(target as u64).to_le_bytes());
    } else {
        // mov eax, target; call eax
        code.extend_from_slice(&[0xb8]);
        code.extend_from_slice(&(target as u32).to_le_bytes());
    }
    code.extend_from_slice(&[0xff, 0xd0]);
    code
}

pub(crate) fn restore_state(wide: bool) -> Vec<u8> {
    let mut code = Vec::with_capacity(21);
    if wide {
        // fxrstor [rsp+0x20]; mov rsp, rbp; pop rbp;
        // pop r11-r8, rdx, rcx, rax; popfq
        code.extend_from_slice(&[0x0f, 0xae, 0x4c, 0x24, 0x20, 0x48, 0x8b, 0xe5, 0x5d]);
        code.extend_from_slice(&[0x41, 0x5b, 0x41, 0x5a, 0x41, 0x59, 0x41, 0x58, 0x5a, 0x59, 0x58, 0x9d]);
    } else {
        // fxrstor [esp]; mov esp, ebp; popad; popfd
        code.extend_from_slice(&[0x0f, 0xae, 0x0c, 0x24, 0x8b, 0xe5, 0x61, 0x9d]);
    }
    code
}

/// The exits lie within ±2 GiB of `at`. The buffer is on the stack: this runs in the exception handler, which must not allocate.
pub(crate) fn relocated_code(
    before: Option<usize>,
    instruction: &[u8],
    at: usize,
    exit: usize,
    resume: usize,
    wide: bool,
    out: &mut [u8; RELOCATED_MAX],
) -> usize {
    let mut length = 0;
    let mut put = |bytes: &[u8]| {
        out[length..length + bytes.len()].copy_from_slice(bytes);
        length += bytes.len();
    };
    if let Some(before) = before {
        put(&[0xe8]);
        put(&(before.wrapping_sub(at + 5) as u32).to_le_bytes());
    }
    let prefix = if before.is_some() { 5 } else { 0 };
    put(instruction);
    let call_end = at + prefix + instruction.len() + 5;
    put(&[0xe8]);
    put(&(exit.wrapping_sub(call_end) as u32).to_le_bytes());
    if wide {
        // jmp [rip]; the 8-byte target follows.
        put(&[0xff, 0x25, 0, 0, 0, 0]);
        put(&(resume as u64).to_le_bytes());
    } else {
        let jump_end = call_end + 5;
        put(&[0xe9]);
        put(&(resume.wrapping_sub(jump_end) as u32).to_le_bytes());
    }
    length
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_of_the_game_writes_to_the_resource_page() {
        for (code, length) in [
            (&[0x89, 0x0a][..], 2),
            (&[0x88, 0x81, 0xf1, 0, 0, 0], 6),
            (&[0x66, 0x89, 0x88, 0xea, 0, 0, 0], 7),
            (&[0x29, 0x14, 0x81], 3),
            (&[0x29, 0x74, 0x88, 0x30], 4),
            (&[0x01, 0x0c, 0x90], 3),
            (&[0x01, 0x44, 0xb1, 0x30], 4),
            (&[0xc7, 0x05, 1, 2, 3, 4, 5, 6, 7, 8], 10),
            (&[0x66, 0xc7, 0x40, 0x10, 1, 2], 6),
            (&[0x83, 0x40, 0x30, 0x05], 4),
            (&[0xf7, 0x58, 0x30], 3),
            (&[0xf6, 0x40, 0x30, 0x01], 4),
            (&[0xa3, 1, 2, 3, 4], 5),
            (&[0xf3, 0xab], 2),
            (&[0xf0, 0x0f, 0xc1, 0x08], 4),
            (&[0x0f, 0x11, 0x84, 0x24, 1, 2, 3, 4], 8),
        ] {
            assert_eq!(relocatable_length(code, false), Some(length), "{code:02x?}");
        }
        for (code, length) in [
            (&[0x29, 0x3c, 0x88][..], 3),
            (&[0x29, 0x5c, 0x88, 0x30], 4),
            (&[0x01, 0x01], 2),
            (&[0x01, 0x41, 0x30], 3),
            (&[0x44, 0x01, 0x0c, 0x98], 4),
            (&[0x48, 0xc7, 0x41, 0x08, 1, 2, 3, 4], 8),
            (&[0x48, 0xa3, 1, 2, 3, 4, 5, 6, 7, 8], 10),
        ] {
            assert_eq!(relocatable_length(code, true), Some(length), "{code:02x?}");
        }
    }

    #[test]
    fn refuses_what_cannot_run_elsewhere() {
        assert_eq!(relocatable_length(&[0x89, 0x05, 1, 2, 3, 4], true), None);
        assert_eq!(relocatable_length(&[0x0f, 0x84, 1, 2, 3, 4], false), None);
        assert_eq!(relocatable_length(&[0x88, 0x81, 0xf1], false), None);
        assert_eq!(relocatable_length(&[0xe8, 1, 2, 3, 4], false), None);
        for opcode in [0x70, 0x7b, 0x7f, 0xe0, 0xe2, 0xe3, 0xe9, 0xea, 0xeb] {
            assert_eq!(relocatable_length(&[opcode, 0, 0, 0, 0], false), None, "{opcode:02x}");
        }
    }

    #[test]
    fn register_only_instructions_move_freely() {
        assert_eq!(relocatable_length(&[0x89, 0xc8], false), Some(2));
        assert_eq!(relocatable_length(&[0x4c, 0x8b, 0xd1], true), Some(3));
        assert_eq!(relocatable_length(&[0xb8, 0x52, 0, 0, 0], false), Some(5));
        assert_eq!(relocatable_length(&[0x48, 0xb8, 1, 2, 3, 4, 5, 6, 7, 8], true), Some(10));
        assert_eq!(relocatable_length(&[0x49, 0xbb, 1, 2, 3, 4, 5, 6, 7], true), None);
        assert_eq!(relocatable_length(&[0x41, 0xbb, 1, 2, 3, 4], true), Some(6));
    }

    #[test]
    fn pushes_of_an_immediate_carry_it() {
        for wide in [false, true] {
            assert_eq!(relocatable_length(&[0x68, 0x01, 0, 0, 0x40], wide), Some(5));
            assert_eq!(relocatable_length(&[0x6a, 0x04], wide), Some(2));
            assert_eq!(relocatable_length(&[0x66, 0x68, 0x01, 0x00], wide), Some(4));
            assert_eq!(relocatable_length(&[0x68, 0x01, 0, 0], wide), None);
        }
    }

    #[test]
    fn the_code_sites_move_whole() {
        for (code, wide, length) in [
            (&[0x83, 0x3d, 0x93, 0xbb, 0xd7, 0x00, 0x00][..], true, 7),
            (&[0x8b, 0xc8, 0xe8, 0xf8, 0x1e, 0x10, 0x00], true, 7),
            (&[0xb9, 0x01, 0x00, 0x00, 0x40], true, 5),
            (&[0x83, 0x3d, 0x80, 0x45, 0xd4, 0x01, 0x00], false, 7),
            (&[0x50, 0xe8, 0xf2, 0xef, 0x0c, 0x00], false, 6),
            (&[0x68, 0x01, 0x00, 0x00, 0x40], false, 5),
        ] {
            assert_eq!(relocatable_prefix(code, wide, JUMP_BYTES), Some(length), "{code:02x?}");
        }
    }

    #[test]
    fn an_accumulator_immediate_moves_with_its_bytes() {
        for (code, wide, length) in [
            (&[0x3c, 0x01][..], false, Some(2)),
            (&[0x3c], false, None),
            (&[0x05, 1, 2, 3, 4], false, Some(5)),
            (&[0x05, 1, 2, 3], false, None),
            (&[0x66, 0x05, 1, 2], false, Some(4)),
            (&[0x04, 0x01], true, Some(2)),
            (&[0x35, 1, 2, 3, 4], true, Some(5)),
            // A wide operation takes its four bytes whatever an operand-size prefix says.
            (&[0x66, 0x48, 0x05, 1, 2, 3, 4], true, Some(7)),
        ] {
            assert_eq!(relocatable_length(code, wide), length, "{code:02x?}");
        }
        // A site planned from its lead: xor eax, imm32; sub [eax+ecx*4+0x30], esi.
        let site = &[0x35, 0x60, 0xe5, 0xfa, 0x10, 0x29, 0x74, 0x88, 0x30, 0x8b, 0xcf][..];
        assert_eq!(relocatable_prefix(site, false, 9), Some(9));
        let mut moved = [0u8; 16];
        assert_eq!(relocated_prefix(site, false, 9, 0x0400_0000, 0x1000_0000, &mut moved), Some(9));
        assert_eq!(&moved[..9], &site[..9]);
    }

    #[test]
    fn a_closing_call_is_found_only_at_an_instruction_boundary() {
        for (code, wide, call) in [
            (&[0x88, 0x44, 0x0a, 0x01, 0xe8, 0x2e, 0x29, 0xf3, 0xff][..], true, Some(4)),
            (&[0x8b, 0xc8, 0xe8, 0xf8, 0x1e, 0x10, 0x00], true, Some(2)),
            (&[0x50, 0xe8, 0xf2, 0xef, 0x0c, 0x00], false, Some(1)),
            (&[0xb9, 0x01, 0x00, 0x00, 0x40], true, None),
            (&[0x88, 0x88, 0x09, 0xb5, 0xa7, 0x01], false, None),
            (&[0xc7, 0x05, 0xe8, 0, 0, 0, 0, 0, 0, 0], false, None),
        ] {
            assert_eq!(trailing_call(code, wide), call, "{code:02x?}");
        }
    }

    #[test]
    fn a_jump_encodes_the_distance_from_its_end() {
        assert_eq!(jump_bytes(0x1000, 0x2005).unwrap()[1..], 0x1000i32.to_le_bytes());
        assert_eq!(jump_bytes(0x2000, 0x1005).unwrap()[1..], (-0x1000i32).to_le_bytes());
    }

    #[cfg(target_pointer_width = "64")]
    #[test]
    fn jumps_reach_across_two_gigabytes_and_no_further() {
        assert_eq!(jump_bytes(0x1000, 0x8000_1004).unwrap()[1..], i32::MAX.to_le_bytes());
        assert!(jump_bytes(0x1000, 0x8000_1005).is_none());
        assert_eq!(jump_bytes(0x8000_1000, 0x1005).unwrap()[1..], i32::MIN.to_le_bytes());
        assert!(jump_bytes(0x8000_1000, 0x1004).is_none());
    }

    #[test]
    fn a_prefix_takes_relative_instructions_and_moves_their_displacement() {
        let code = [0x29, 0x3c, 0x88, 0x48, 0x8b, 0x05, 0xa1, 0x93, 0xc0, 0x00];
        assert_eq!(relocatable_prefix(&code, true, 5), Some(10));
        let mut out = [0u8; 2 * LONGEST];
        let written = relocated_prefix(&code, true, 5, 0x6200_0000, 0x5a00_0000, &mut out).unwrap();
        assert_eq!(written, 10);
        assert_eq!(&out[..3], &code[..3]);
        let shift = 0x6200_0000i64 - 0x5a00_0000i64;
        let original = i32::from_le_bytes(code[6..10].try_into().unwrap());
        let moved = i32::from_le_bytes(out[6..10].try_into().unwrap());
        assert_eq!(moved as i64, original as i64 + shift);
        let far = relocated_prefix(&code, true, 5, 0xf000_0000, 0x1000, &mut out);
        assert!(far.is_none());
    }

    #[test]
    fn prefixes_stop_at_instruction_boundaries() {
        assert_eq!(relocatable_prefix(&[0x89, 0x0a, 0x89, 0x0a, 0x89, 0x0a], false, 5), Some(6));
        assert_eq!(relocatable_prefix(&[0x89, 0x0a, 0x29, 0x14, 0x81, 0xcc], false, 5), Some(5));
        assert_eq!(relocatable_prefix(&[0x66, 0xc7, 0x40, 0x10, 1, 2, 0x89, 0x0a], false, 7), Some(8));
        assert_eq!(relocatable_prefix(&[0x89, 0x0a], false, 5), None);
        assert_eq!(relocatable_prefix(&[0xa4; 30], false, 30), Some(30));
        assert_eq!(relocatable_prefix(&[0xa4; 31], false, 31), None);
    }

    #[test]
    fn prefixes_stop_short_of_what_follows_a_return_or_jump() {
        // add [rcx+0x30], eax; ret; and the next function's first instruction, mov rax, [rip+disp].
        let past_return = [0x01, 0x41, 0x30, 0xc3, 0x48, 0x8b, 0x05, 0xa1, 0x86, 0xb0, 0x00];
        assert_eq!(relocatable_prefix(&past_return, true, JUMP_BYTES), None);
        assert_eq!(relocatable_prefix(&past_return, true, 4), Some(4));
        assert_eq!(relocatable_prefix(&[0xc1, 0xf8, 0x02, 0x01, 0x41, 0x30, 0xc3], true, JUMP_BYTES), Some(6));
        for end in [&[0xe9, 1, 0, 0, 0][..], &[0xff, 0xe0], &[0xff, 0x25, 0, 0, 0, 0], &[0xc2, 8, 0]] {
            let code = [&[0x01, 0x01][..], end, &[0x90; 8]].concat();
            assert_eq!(relocatable_prefix(&code, true, 2 + end.len() + 1), None, "{code:02x?}");
            assert_eq!(relocatable_prefix(&code, true, 2 + end.len()), Some(2 + end.len()), "{code:02x?}");
        }
        // An entry another program made into a jump through the address behind it moves with that address left where it is.
        let thunk = [&[0xff, 0x25, 0, 0, 0, 0][..], &[0xaa; 8]].concat();
        assert_eq!(relocatable_prefix(&thunk, true, JUMP_BYTES), Some(6));
        let mut out = [0u8; 2 * LONGEST];
        relocated_prefix(&thunk, true, JUMP_BYTES, 0x1000, 0x900, &mut out).unwrap();
        assert_eq!(i32::from_le_bytes(out[2..6].try_into().unwrap()), 0x700);
    }

    #[test]
    fn prefixes_refuse_relative_branches_inside_the_run() {
        for tail in [&[0xeb, 0x00][..], &[0x74, 0x05], &[0xe3, 0x02], &[0xea, 1, 2, 3, 4, 5, 6]] {
            let code = [&[0x89, 0x0a], tail].concat();
            assert_eq!(relocatable_prefix(&code, false, 5), None, "{code:02x?}");
        }
    }

    #[test]
    fn a_prefix_moves_calls_and_jumps_like_rip_operands() {
        let code = [0x44, 0x01, 0x0c, 0x98, 0xe8, 0x79, 0xcd, 0x1e, 0x00];
        assert_eq!(relocatable_prefix(&code, true, 5), Some(9));
        let mut out = [0u8; 2 * LONGEST];
        let written = relocated_prefix(&code, true, 5, 0x6200_0000, 0x5a00_0000, &mut out).unwrap();
        assert_eq!(written, 9);
        assert_eq!(&out[..4], &code[..4]);
        assert_eq!(out[4], 0xe8);
        let original = i32::from_le_bytes(code[5..9].try_into().unwrap());
        let moved = i32::from_le_bytes(out[5..9].try_into().unwrap());
        assert_eq!(moved as i64, original as i64 + (0x6200_0000i64 - 0x5a00_0000i64));
        let mut single = [0u8; 2 * LONGEST];
        assert_eq!(relocated_prefix(&[0x92], true, 1, 0x1000, 0x900, &mut single).unwrap(), 1);
        assert_eq!(single[0], 0x92);
    }

    #[test]
    fn prefixes_agree_with_the_game_writes_table() {
        let writes: &[(&[u8], bool, usize)] = &[
            (&[0x89, 0x0a], false, 2),
            (&[0x88, 0x81, 0xf1, 0, 0, 0], false, 6),
            (&[0x66, 0x89, 0x88, 0xea, 0, 0, 0], false, 7),
            (&[0x29, 0x14, 0x81], false, 3),
            (&[0x01, 0x0c, 0x90], false, 3),
            (&[0xc7, 0x05, 1, 2, 3, 4, 5, 6, 7, 8], false, 10),
            (&[0x83, 0x40, 0x30, 0x05], false, 4),
            (&[0xf6, 0x40, 0x30, 0x01], false, 4),
            (&[0xa3, 1, 2, 3, 4], false, 5),
            (&[0xf3, 0xab], false, 2),
            (&[0x0f, 0x11, 0x84, 0x24, 1, 2, 3, 4], false, 8),
            (&[0x29, 0x3c, 0x88], true, 3),
            (&[0x44, 0x01, 0x0c, 0x98], true, 4),
            (&[0x48, 0xc7, 0x41, 0x08, 1, 2, 3, 4], true, 8),
            (&[0x48, 0xa3, 1, 2, 3, 4, 5, 6, 7, 8], true, 10),
        ];
        for (code, wide, length) in writes {
            let padded = [*code, &[0xcc; 16][..]].concat();
            assert_eq!(relocatable_prefix(&padded, *wide, *length), Some(*length), "{code:02x?}");
            assert_eq!(relocatable_prefix(&padded, *wide, length + 1), None, "{code:02x?}");
        }
    }

    #[test]
    fn relocated_code_calls_the_exit_and_jumps_back() {
        let mut code = [0; RELOCATED_MAX];
        assert_eq!(relocated_code(None, &[0x89, 0x0a], 0x1000, 0x900, 0x40_1234, false, &mut code), 12);
        assert_eq!(code[2], 0xe8);
        assert_eq!(0x1000 + 7 + i32::from_le_bytes(code[3..7].try_into().unwrap()) as isize, 0x900);
        assert_eq!(code[7], 0xe9);
        assert_eq!(0x1000 + 12 + i32::from_le_bytes(code[8..12].try_into().unwrap()) as isize, 0x40_1234);
        assert_eq!(relocated_code(None, &[0x01, 0x01], 0x7ff0_1000, 0x7ff0_0000, 0x7ff6_1234, true, &mut code), 21);
        assert_eq!(0x7ff0_1000 + 7 + i32::from_le_bytes(code[3..7].try_into().unwrap()) as i64, 0x7ff0_0000);
        assert_eq!(&code[7..13], &[0xff, 0x25, 0, 0, 0, 0]);
        assert_eq!(u64::from_le_bytes(code[13..21].try_into().unwrap()), 0x7ff6_1234);
    }

    #[test]
    fn relocated_code_calls_the_exit_before_the_instruction_when_asked() {
        let mut code = [0; RELOCATED_MAX];
        assert_eq!(relocated_code(Some(0x880), &[0x89, 0x0a], 0x1000, 0x900, 0x40_1234, false, &mut code), 17);
        assert_eq!(code[0], 0xe8);
        assert_eq!(0x1000 + 5 + i32::from_le_bytes(code[1..5].try_into().unwrap()) as isize, 0x880);
        assert_eq!(&code[5..7], &[0x89, 0x0a]);
        assert_eq!(code[7], 0xe8);
        assert_eq!(0x1000 + 12 + i32::from_le_bytes(code[8..12].try_into().unwrap()) as isize, 0x900);
        assert_eq!(code[12], 0xe9);
        assert_eq!(0x1000 + 17 + i32::from_le_bytes(code[13..17].try_into().unwrap()) as isize, 0x40_1234);
    }
}
