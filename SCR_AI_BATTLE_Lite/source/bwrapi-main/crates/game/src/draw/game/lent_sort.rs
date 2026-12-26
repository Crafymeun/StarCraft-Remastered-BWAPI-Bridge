use std::sync::Mutex;

use crate::slots::{read_word, write_word};

pub(super) static LENT_SORT: Mutex<LentSort> = Mutex::new(LentSort { buffer: Vec::new(), game: None });

/// A longer sort list that stands in for the game's while its render runs, when the game's has no room for the
/// lists' entries. The game grows its own only for its own entries, with an allocator of its own, so its list
/// is put back as it was once the render returns.
pub(super) struct LentSort {
    buffer: Vec<u8>,
    game: Option<GameSort>,
}

struct GameSort {
    at: usize,
    width: usize,
    data: usize,
    len: usize,
    capacity: usize,
}

impl LentSort {
    /// Makes room for `more` entries of `entry` bytes in the sort list at `sort`.
    pub(super) unsafe fn fit(&mut self, sort: usize, width: usize, entry: usize, more: usize) {
        let (data, len, capacity) = (read_word(sort, width), read_word(sort + width, width), read_word(sort + 2 * width, width));
        if data == 0 || len + more <= capacity {
            return;
        }
        let bytes = (len + more) * entry;
        if self.buffer.len() < bytes {
            let mut grown = vec![0u8; bytes.next_power_of_two()];
            std::ptr::copy_nonoverlapping(data as *const u8, grown.as_mut_ptr(), len * entry);
            self.buffer = grown;
        } else if data != self.buffer.as_ptr() as usize {
            std::ptr::copy_nonoverlapping(data as *const u8, self.buffer.as_mut_ptr(), len * entry);
        }
        self.game.get_or_insert(GameSort { at: sort, width, data, len, capacity });
        write_word(sort, self.buffer.as_ptr() as usize, width);
        write_word(sort + 2 * width, self.buffer.len() / entry, width);
    }

    /// Puts the game's list back, with the entries the game left of its own: none of the lists', and fewer than
    /// it had when its render dropped some.
    pub(super) unsafe fn give_back(&mut self) {
        if let Some(GameSort { at, width, data, len, capacity }) = self.game.take() {
            let left = read_word(at + width, width).min(len);
            write_word(at, data, width);
            write_word(at + width, left, width);
            write_word(at + 2 * width, capacity, width);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: usize = std::mem::size_of::<usize>();
    const ENTRY: usize = 8;

    /// A sort list header `{data, length, capacity}` over `capacity` entries, the first `length` numbered from 1.
    struct GameList {
        header: [usize; 3],
        entries: Vec<u64>,
    }

    impl GameList {
        fn new(length: usize, capacity: usize) -> Box<Self> {
            let mut list =
                Box::new(Self { header: [0; 3], entries: (1..=capacity as u64).map(|n| if n as usize <= length { n } else { 0 }).collect() });
            list.header = [list.entries.as_ptr() as usize, length, capacity];
            list
        }

        fn at(&self) -> usize {
            self.header.as_ptr() as usize
        }

        fn appended(&mut self, more: usize) {
            let (data, length) = (self.header[0] as *mut u64, self.header[1]);
            for index in length..length + more {
                unsafe { data.add(index).write(100 + index as u64) };
            }
            self.header[1] += more;
        }
    }

    #[test]
    fn a_list_with_room_is_not_lent() {
        let game = GameList::new(3, 8);
        let mut lent = LentSort { buffer: Vec::new(), game: None };
        let before = game.header;
        unsafe { lent.fit(game.at(), WIDTH, ENTRY, 5) };
        assert_eq!(game.header, before);
        unsafe { lent.give_back() };
        assert_eq!(game.header, before);
    }

    #[test]
    fn a_full_list_is_lent_with_the_game_entries_and_given_back_without_the_lists() {
        let mut game = GameList::new(4, 4);
        let mut lent = LentSort { buffer: Vec::new(), game: None };
        let before = game.header;
        unsafe { lent.fit(game.at(), WIDTH, ENTRY, 3) };
        assert_ne!(game.header[0], before[0]);
        assert!(game.header[2] >= 7 && game.header[1] == 4);
        let copied = unsafe { std::slice::from_raw_parts(game.header[0] as *const u64, 4) };
        assert_eq!(copied, [1, 2, 3, 4]);
        game.appended(3);
        unsafe { lent.fit(game.at(), WIDTH, ENTRY, 1) };
        unsafe { lent.give_back() };
        assert_eq!(game.header, before);
        assert_eq!(game.entries[..4], [1, 2, 3, 4]);
    }

    #[test]
    fn what_the_game_dropped_in_its_render_stays_dropped() {
        for left in [0, 2] {
            let mut game = GameList::new(4, 4);
            let mut lent = LentSort { buffer: Vec::new(), game: None };
            unsafe { lent.fit(game.at(), WIDTH, ENTRY, 2) };
            game.appended(2);
            game.header[1] = left;
            unsafe { lent.give_back() };
            assert_eq!(game.header[1], left);
            assert_eq!(game.header[2], 4);
        }
    }
}
