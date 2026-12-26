//! Keeps the x64 game's integrity checkpoints passing while its code carries the hooks. Every checkpoint compares one
//! dword of a state object of the game with a value it derives from a key and a count the game raises on every step;
//! the code patch behind each instruction that writes the count sets that dword right after it, on the thread that
//! wrote it, so no checkpoint ever finds it stale and the game never goes on to look its patched code over. The x86
//! game's checks read its code, and every one the layout names is shut before a patch goes in (`codehook`), so its
//! layout names no cells and nothing is mended there.

use bwrapi_layout::IntegrityLayout;

/// What every checkpoint compares the state dword against; the key is as wide as a pointer of the build.
pub(crate) fn mix(integrity: &IntegrityLayout, key: usize) -> u32 {
    key.rotate_left(integrity.mix_shift).wrapping_mul(integrity.mix_multiplier as usize).wrapping_add(integrity.mix_constant as usize) as u32
}

pub(crate) fn traced(integrity: &IntegrityLayout) -> bool {
    integrity.key_cell != 0 && integrity.state_cell != 0 && integrity.expected_cell != 0 && integrity.state_field != 0
}

/// The game keeps the key at an odd address.
unsafe fn read_word(at: usize) -> usize {
    usize::from_le_bytes((at as *const [u8; std::mem::size_of::<usize>()]).read_volatile())
}

/// The cells sit at module-relative addresses the layout names. The state object stays at one address for the life of
/// the process, across the menu and the matches; it is read afresh each time and never held.
pub(crate) fn mend(module: usize, integrity: &IntegrityLayout) {
    if !traced(integrity) {
        return;
    }
    let read = |rva: usize| unsafe { read_word(module + rva) };
    let object = read(integrity.state_cell);
    if object == 0 {
        return;
    }
    let wanted = read(integrity.expected_cell) as u32 ^ mix(integrity, read(integrity.key_cell));
    let cell = (object + integrity.state_field) as *mut u32;
    if unsafe { cell.read_volatile() } != wanted {
        unsafe { cell.write_volatile(wanted) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bwrapi_layout::Layout;

    const WORD: usize = std::mem::size_of::<usize>();

    fn mended_build() -> &'static Layout {
        Layout::SUPPORTED.into_iter().find(|layout| layout.pointer_bytes == 8).unwrap()
    }

    #[test]
    fn the_mix_carries_the_top_key_bit_around() {
        // rol 0x8000000000000001, 10 = 0x600, times 2, plus 0x4dc159aa63455b8b; the dword is the same on either host.
        let key = 1usize.rotate_right(1) | 1;
        assert_eq!(mix(&mended_build().integrity, key), 0x6345_678b);
    }

    #[test]
    fn an_untraced_layout_mends_nothing() {
        let mut layout = mended_build().integrity;
        layout.state_cell = 0;
        assert!(!traced(&layout));
        assert!(traced(&mended_build().integrity));
    }

    #[test]
    fn only_the_wide_game_is_mended() {
        for layout in Layout::SUPPORTED {
            assert_eq!(traced(&layout.integrity), layout.pointer_bytes == 8);
            // Nothing else mends the state: a traced build names where its count is written.
            assert_eq!(traced(&layout.integrity), !layout.integrity.expected_writes.is_empty());
        }
    }

    #[test]
    fn the_mend_sets_the_state_dword_to_what_the_checkpoint_expects() {
        let mut layout = mended_build().integrity;
        (layout.key_cell, layout.state_cell, layout.expected_cell, layout.state_field) = (0x03, 0x10, 0x20, 0x18);
        let mut module = [0u8; 0x30];
        let mut object = vec![0u8; 0x20];
        let key = 0x0506_0708usize;
        let expected = 0x1234_5678u32;
        module[0x03..0x03 + WORD].copy_from_slice(&key.to_le_bytes());
        module[0x10..0x10 + WORD].copy_from_slice(&(object.as_mut_ptr() as usize).to_le_bytes());
        module[0x20..0x24].copy_from_slice(&expected.to_le_bytes());
        mend(module.as_ptr() as usize, &layout);
        let wanted = expected ^ mix(&layout, key);
        assert_eq!(u32::from_le_bytes(object[0x18..0x1c].try_into().unwrap()), wanted);
        object[0x18..0x1c].copy_from_slice(&0u32.to_le_bytes());
        mend(module.as_ptr() as usize, &layout);
        assert_eq!(u32::from_le_bytes(object[0x18..0x1c].try_into().unwrap()), wanted);
    }
}
