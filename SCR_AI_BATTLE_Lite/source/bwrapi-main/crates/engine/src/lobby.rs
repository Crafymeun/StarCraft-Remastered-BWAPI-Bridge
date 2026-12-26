use bwrapi_layout::bwgame::{
    BWGAME_PLAYER_COUNT, CURRENT_PLAYER_ID_CLUSTER_BYTES, LOBBY_OBSERVER_FIRST_ID, LOBBY_OBSERVER_FIRST_ROW, LOBBY_OBSERVER_SLOTS, LOBBY_TABLE_BYTES,
    PLAYER_IDENTITY_ENTRY_STRIDE, PLAYER_IDENTITY_RACE_OFFSET, PLAYER_IDENTITY_STORM_OFFSET, PLAYER_IDENTITY_TEAM_OFFSET,
    PLAYER_IDENTITY_TYPE_OFFSET,
};
use bwrapi_layout::slot_type;
use bwrapi_layout::{Layout, LobbyRacesLayout};
use bwrapi_memory::{ProcessMemory, ProcessMemoryExt};

/// The lobby's slots: the player slots, then the observer slots.
pub const PLAYER_SLOTS: usize = BWGAME_PLAYER_COUNT;
pub const SLOTS: usize = PLAYER_SLOTS + LOBBY_OBSERVER_SLOTS;

/// The live table keeps the rows of the last lobby after its screen closes, so it holds the slots of a lobby only while
/// the network lobby's screen stands.
pub fn screen_open(memory: &dyn ProcessMemory, layout: &Layout) -> bool {
    crate::menu::Menu::new(memory, layout).find(bwrapi_layout::dialogs::chat::NAME).is_some()
}

/// `rows` of the network lobby whose screen stands.
pub fn open_rows(memory: &dyn ProcessMemory, layout: &Layout) -> Option<Vec<(u8, u8)>> {
    screen_open(memory, layout).then(|| rows(memory, layout)).flatten()
}

/// `local_slot` of the network lobby whose screen stands.
pub fn open_local_slot(memory: &dyn ProcessMemory, layout: &Layout) -> Option<usize> {
    screen_open(memory, layout).then(|| local_slot(memory, layout)).flatten()
}

/// The game's number of a slot, which its lobby commands and its local slot byte use.
pub fn slot_id(slot: usize) -> u8 {
    match slot.checked_sub(PLAYER_SLOTS) {
        None => slot as u8,
        Some(observer) => LOBBY_OBSERVER_FIRST_ID + observer as u8,
    }
}

pub fn slot_of(id: u8) -> Option<usize> {
    (0..SLOTS).find(|slot| slot_id(*slot) == id)
}

/// The slot type an open slot reads.
pub fn open_type(slot: usize) -> u8 {
    if slot < PLAYER_SLOTS {
        slot_type::OPEN
    } else {
        slot_type::OBSERVER_OPEN
    }
}

fn row_of(slot: usize) -> usize {
    match slot.checked_sub(PLAYER_SLOTS) {
        None => slot,
        Some(observer) => LOBBY_OBSERVER_FIRST_ROW + observer,
    }
}

pub fn live_table(memory: &dyn ProcessMemory, layout: &Layout, lobby: &LobbyRacesLayout) -> Option<usize> {
    let width = layout.pointer_bytes;
    let word = |rva: usize| memory.module_word(rva, width).ok();
    // The game computes in its own pointer width.
    let width_mask = u64::MAX >> (64 - width * 8);
    let table = lobby.live_key.wrapping_sub(word(lobby.live_subtrahend)? as u64) & width_mask ^ word(lobby.live_pointer)? as u64;
    usize::try_from(table).ok().filter(|&table| table != 0)
}

/// The rows of the slots, in slot order.
fn live_rows(memory: &dyn ProcessMemory, layout: &Layout) -> Option<Vec<[u8; PLAYER_IDENTITY_ENTRY_STRIDE]>> {
    let table = live_table(memory, layout, &layout.lobby_races)?;
    let mut raw = [0; LOBBY_TABLE_BYTES];
    memory.read_into(table, &mut raw).ok()?;
    Some(
        (0..SLOTS)
            .map(|slot| raw[row_of(slot) * PLAYER_IDENTITY_ENTRY_STRIDE..][..PLAYER_IDENTITY_ENTRY_STRIDE].try_into().expect("a row"))
            .collect(),
    )
}

/// A row of the live player table as the lobby's slot menus read it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seat {
    pub kind: u8,
    pub team: u8,
    pub storm: u32,
}

/// One per slot, in slot order.
pub fn seats(memory: &dyn ProcessMemory, layout: &Layout) -> Option<Vec<Seat>> {
    Some(live_rows(memory, layout)?.iter().map(|row| seat(row)).collect())
}

fn seat(row: &[u8]) -> Seat {
    let storm = row[PLAYER_IDENTITY_STORM_OFFSET..PLAYER_IDENTITY_STORM_OFFSET + 4].try_into().expect("4 bytes");
    Seat { kind: row[PLAYER_IDENTITY_TYPE_OFFSET], team: row[PLAYER_IDENTITY_TEAM_OFFSET], storm: u32::from_le_bytes(storm) }
}

/// `(slot type, race)` per slot, in slot order.
pub fn rows(memory: &dyn ProcessMemory, layout: &Layout) -> Option<Vec<(u8, u8)>> {
    Some(live_rows(memory, layout)?.iter().map(|row| (row[PLAYER_IDENTITY_TYPE_OFFSET], row[PLAYER_IDENTITY_RACE_OFFSET])).collect())
}

/// The slot the local player sits in, a player or an observer slot.
pub fn local_slot(memory: &dyn ProcessMemory, layout: &Layout) -> Option<usize> {
    let mut raw = [0; CURRENT_PLAYER_ID_CLUSTER_BYTES];
    memory.read_module(layout.scalars.current_player_id_cluster_offset, &mut raw).ok()?;
    let slot = slot_of(crate::decode::scalars::read_lobby_player_id(&raw)?)?;
    let kind = seats(memory, layout)?.get(slot)?.kind;
    matches!(kind, slot_type::HUMAN | slot_type::OBSERVER).then_some(slot)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_seat_reads_the_type_team_and_storm_id_of_its_row() {
        let mut row = [0u8; PLAYER_IDENTITY_ENTRY_STRIDE];
        row[PLAYER_IDENTITY_STORM_OFFSET..PLAYER_IDENTITY_STORM_OFFSET + 4].copy_from_slice(&3u32.to_le_bytes());
        row[PLAYER_IDENTITY_TYPE_OFFSET] = 2;
        row[PLAYER_IDENTITY_TEAM_OFFSET] = 1;
        assert_eq!(seat(&row), Seat { kind: 2, team: 1, storm: 3 });
    }

    #[test]
    fn the_observer_slots_follow_the_player_slots_and_are_numbered_from_0x80() {
        assert_eq!((0..SLOTS).map(slot_id).collect::<Vec<_>>(), [0, 1, 2, 3, 4, 5, 6, 7, 0x80, 0x81, 0x82, 0x83]);
        assert_eq!((0..SLOTS).map(row_of).collect::<Vec<_>>(), [0, 1, 2, 3, 4, 5, 6, 7, 12, 13, 14, 15]);
        for slot in 0..SLOTS {
            assert_eq!(slot_of(slot_id(slot)), Some(slot));
        }
        for id in [8, 11, 12, 0x7f, 0x84, 0xff] {
            assert_eq!(slot_of(id), None);
        }
        assert_eq!((open_type(7), open_type(8)), (slot_type::OPEN, slot_type::OBSERVER_OPEN));
    }

    #[test]
    fn the_lobby_reads_the_player_rows_and_the_four_rows_after_the_player_table() {
        crate::fake::each_layout(|layout| {
            // The key puts the table of an x64 game above 4 GiB, which a 32-bit process cannot address.
            if layout.pointer_bytes > std::mem::size_of::<usize>() {
                return;
            }
            let memory = crate::fake::FakeMemory::new(layout);
            let table = 0x5000_0000usize;
            let width = layout.pointer_bytes;
            let mask = u64::MAX >> (64 - width * 8);
            let lobby = layout.lobby_races;
            memory.put_module(lobby.live_subtrahend, &0u64.to_le_bytes()[..width]);
            memory.put_module(lobby.live_pointer, &((table as u64 ^ lobby.live_key) & mask).to_le_bytes()[..width]);
            let mut raw = vec![0u8; LOBBY_TABLE_BYTES];
            for row in 0..LOBBY_OBSERVER_FIRST_ROW + LOBBY_OBSERVER_SLOTS {
                let at = row * PLAYER_IDENTITY_ENTRY_STRIDE;
                raw[at + PLAYER_IDENTITY_TYPE_OFFSET] = row as u8 + 0x20;
                raw[at + PLAYER_IDENTITY_RACE_OFFSET] = row as u8;
                raw[at + PLAYER_IDENTITY_STORM_OFFSET..at + PLAYER_IDENTITY_STORM_OFFSET + 4].copy_from_slice(&(row as u32 + 100).to_le_bytes());
            }
            let observer = LOBBY_OBSERVER_FIRST_ROW + 1;
            raw[observer * PLAYER_IDENTITY_ENTRY_STRIDE + PLAYER_IDENTITY_TYPE_OFFSET] = slot_type::OBSERVER;
            memory.put(table, &raw);
            let kinds: Vec<u8> = rows(&memory, layout).unwrap().iter().map(|(kind, _)| *kind).collect();
            assert_eq!(kinds, [0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x2c, slot_type::OBSERVER, 0x2e, 0x2f]);
            assert_eq!(seats(&memory, layout).unwrap()[9].storm, 113);
            let mut cluster = [0xffu8; CURRENT_PLAYER_ID_CLUSTER_BYTES];
            cluster[0x10] = 0x81;
            memory.put_module(layout.scalars.current_player_id_cluster_offset, &cluster);
            assert_eq!(local_slot(&memory, layout), Some(9));
            memory.patch(crate::fake::MODULE_BASE + layout.scalars.current_player_id_cluster_offset + 0x10, &[0x80]);
            assert_eq!(local_slot(&memory, layout), None);
        });
    }
}
