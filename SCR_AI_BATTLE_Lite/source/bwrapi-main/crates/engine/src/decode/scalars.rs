use bwrapi_layout::bwgame::{
    BWGAME_PLAYER_COUNT, BWGAME_PLAYER_SLOTS, CURRENT_PLAYER_ID_CLUSTER_BYTES, CURRENT_PLAYER_ID_CLUSTER_VALUE_OFFSETS, PLAYER_IDENTITY_ENTRY_STRIDE,
    PLAYER_IDENTITY_ID_OFFSET, PLAYER_IDENTITY_TABLE_BYTES, PLAYER_IDENTITY_TYPE_OFFSET, PROTOSS_SUPPLY_AVAILABLE_TABLE, PROTOSS_SUPPLY_MAX_TABLE,
    PROTOSS_SUPPLY_USED_TABLE, SUPPLY_ENTRY_STRIDE, SUPPLY_TABLE_BYTES, TERRAN_SUPPLY_AVAILABLE_TABLE, TERRAN_SUPPLY_MAX_TABLE,
    TERRAN_SUPPLY_USED_TABLE, ZERG_SUPPLY_AVAILABLE_TABLE, ZERG_SUPPLY_MAX_TABLE, ZERG_SUPPLY_USED_TABLE,
};

use bwrapi_layout::bwgame::NET_PLAYER_TURN_ARRIVED;
use bwrapi_layout::slot_type;

use crate::le::get_i32;

struct SupplyTables {
    available: usize,
    used: usize,
    max: usize,
}

const ZERG_SUPPLY: SupplyTables = SupplyTables { available: ZERG_SUPPLY_AVAILABLE_TABLE, used: ZERG_SUPPLY_USED_TABLE, max: ZERG_SUPPLY_MAX_TABLE };
const TERRAN_SUPPLY: SupplyTables =
    SupplyTables { available: TERRAN_SUPPLY_AVAILABLE_TABLE, used: TERRAN_SUPPLY_USED_TABLE, max: TERRAN_SUPPLY_MAX_TABLE };
const PROTOSS_SUPPLY: SupplyTables =
    SupplyTables { available: PROTOSS_SUPPLY_AVAILABLE_TABLE, used: PROTOSS_SUPPLY_USED_TABLE, max: PROTOSS_SUPPLY_MAX_TABLE };
const SUPPLY_BY_RACE: [SupplyTables; 3] = [ZERG_SUPPLY, TERRAN_SUPPLY, PROTOSS_SUPPLY];

/// BWGame per-player arrays are addressed by the ordinal; CUnit and local module tables by `player_id`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PlayerSlotBinding {
    pub slot_ordinal: u8,
    pub player_id: u8,
}

impl PlayerSlotBinding {
    pub fn new(slot_ordinal: u8, player_id: u8) -> Option<Self> {
        (usize::from(slot_ordinal) < BWGAME_PLAYER_COUNT && usize::from(player_id) < BWGAME_PLAYER_COUNT).then_some(Self { slot_ordinal, player_id })
    }

    pub fn slot_index(self) -> usize {
        usize::from(self.slot_ordinal)
    }
}

/// Width of the game screen in game screen pixels: the map width it shows times the zoom.
pub fn game_screen_width(map_width: u32, zoom: f32) -> f64 {
    (f64::from(map_width) * f64::from(zoom)).round()
}

pub(crate) fn session_flag(raw: u8) -> Option<bool> {
    match raw {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

pub(crate) fn session_latency_raw(raw: u32) -> Option<u8> {
    u8::try_from(raw).ok().filter(|value| *value <= 2)
}

/// How many turns ahead the game sends its own turns: the built-in turn latency, plus the latency setting while the turn
/// sync is active.
pub(crate) fn session_latency_turns(builtin_turn_latency: u32, sync_active: u32, latency_raw: Option<u8>) -> Option<u32> {
    match sync_active {
        0 => Some(builtin_turn_latency),
        _ => builtin_turn_latency.checked_add(u32::from(latency_raw?)),
    }
}

/// Rows of type none and closed are not active (every other type holds a player, campaign-only types and the players that left included), nor is a row whose id is out of range or repeats an earlier row's
/// (the first slot keeps the id). A player that left stays active, as BWAPI keeps it.
pub(crate) fn slot_ids(identities: &[u8; PLAYER_IDENTITY_TABLE_BYTES]) -> [Option<u8>; BWGAME_PLAYER_COUNT] {
    let mut ids = [None; BWGAME_PLAYER_COUNT];
    let mut seen = [false; BWGAME_PLAYER_COUNT];
    for (slot, id) in ids.iter_mut().enumerate() {
        let player_type = identities[slot * PLAYER_IDENTITY_ENTRY_STRIDE + PLAYER_IDENTITY_TYPE_OFFSET];
        let Some(stored) = read_stored_player_slot_id(identities, slot as u8) else { continue };
        if matches!(player_type, slot_type::NONE | slot_type::CLOSED) || std::mem::replace(&mut seen[usize::from(stored)], true) {
            continue;
        }
        *id = Some(stored);
    }
    ids
}

/// The game slot of each player id 0..12: a player's own; for an id no player has, the one slot that no player holds and
/// whose stored id names it; ids 8 to 11 their own slots. An id two such slots name has none.
pub fn id_slots(identities: &[u8; PLAYER_IDENTITY_TABLE_BYTES]) -> [Option<u8>; BWGAME_PLAYER_SLOTS] {
    let ids = slot_ids(identities);
    let mut slots: [Option<u8>; BWGAME_PLAYER_SLOTS] = std::array::from_fn(|id| (id >= BWGAME_PLAYER_COUNT).then_some(id as u8));
    for (slot, id) in ids.iter().enumerate() {
        if let Some(id) = id {
            slots[usize::from(*id)] = Some(slot as u8);
        }
    }
    for id in 0..BWGAME_PLAYER_COUNT as u8 {
        if slots[usize::from(id)].is_some() {
            continue;
        }
        let mut free = (0..BWGAME_PLAYER_COUNT as u8)
            .filter(|slot| ids[usize::from(*slot)].is_none() && read_stored_player_slot_id(identities, *slot) == Some(id));
        let first = free.next();
        if free.next().is_none() {
            slots[usize::from(id)] = first;
        }
    }
    slots
}

pub fn read_player_slot_bindings(raw: &[u8]) -> Option<Vec<PlayerSlotBinding>> {
    let identities: &[u8; PLAYER_IDENTITY_TABLE_BYTES] = raw.get(..PLAYER_IDENTITY_TABLE_BYTES)?.try_into().ok()?;
    Some(slot_ids(identities).iter().enumerate().filter_map(|(slot, id)| PlayerSlotBinding::new(slot as u8, (*id)?)).collect())
}

/// Does not establish participation or uniqueness; callers must reject ambiguous slot mappings.
pub(crate) fn read_stored_player_slot_id(raw: &[u8], slot: u8) -> Option<u8> {
    if raw.len() < PLAYER_IDENTITY_TABLE_BYTES || usize::from(slot) >= BWGAME_PLAYER_COUNT {
        return None;
    }
    let offset = usize::from(slot) * PLAYER_IDENTITY_ENTRY_STRIDE + PLAYER_IDENTITY_ID_OFFSET;
    let id = u8::try_from(get_i32(raw, offset)?).ok()?;
    (usize::from(id) < BWGAME_PLAYER_COUNT).then_some(id)
}

pub fn read_current_player_id_cluster(raw: &[u8]) -> Option<u8> {
    if raw.len() < CURRENT_PLAYER_ID_CLUSTER_BYTES {
        return None;
    }

    let values = CURRENT_PLAYER_ID_CLUSTER_VALUE_OFFSETS.map(|offset| get_i32(raw, offset));
    let first = values[values.len() - 1]?;
    if !(0..BWGAME_PLAYER_COUNT as i32).contains(&first) {
        return None;
    }
    if values.iter().all(|value| *value == Some(first)) {
        u8::try_from(first).ok()
    } else {
        None
    }
}

/// In the menus the cluster's other fields may not be set yet: the low byte of its last field is the game's number of
/// the local player's lobby slot, `crate::lobby::slot_id`.
pub(crate) fn read_lobby_player_id(raw: &[u8]) -> Option<u8> {
    let id = *raw.get(*CURRENT_PLAYER_ID_CLUSTER_VALUE_OFFSETS.last()?)?;
    crate::lobby::slot_of(id).map(|_| id)
}

fn supply_by_race(raw: &[u8], player_id: u8, table: impl Fn(&SupplyTables) -> usize) -> Option<[u32; 3]> {
    if raw.len() < SUPPLY_TABLE_BYTES || usize::from(player_id) >= BWGAME_PLAYER_COUNT {
        return None;
    }
    let mut values = [0; 3];
    for (slot, tables) in values.iter_mut().zip(&SUPPLY_BY_RACE) {
        *slot = read_supply_entry(raw, table(tables), player_id)?;
    }
    Some(values)
}

pub(crate) fn read_supply_used_by_race_from_tables(raw: &[u8], player_id: u8) -> Option<[u32; 3]> {
    supply_by_race(raw, player_id, |tables| tables.used)
}

pub(crate) fn read_supply_provided_by_race_from_tables(raw: &[u8], player_id: u8) -> Option<[u32; 3]> {
    supply_by_race(raw, player_id, |tables| tables.available)
}

pub(crate) fn read_supply_max_by_race_from_tables(raw: &[u8], player_id: u8) -> Option<[u32; 3]> {
    supply_by_race(raw, player_id, |tables| tables.max)
}

fn read_supply_entry(raw: &[u8], table_base: usize, player_id: u8) -> Option<u32> {
    let offset = table_base + usize::from(player_id) * SUPPLY_ENTRY_STRIDE;
    let bytes = raw.get(offset..offset + SUPPLY_ENTRY_STRIDE)?;
    u32::try_from(i32::from_le_bytes(bytes.try_into().ok()?)).ok()
}

pub fn waits_for(flags: u32) -> bool {
    flags != 0 && flags & NET_PLAYER_TURN_ARRIVED == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_ids_follow_the_identity_rows_and_the_first_slot_keeps_a_repeated_id() {
        let mut raw = vec![0; PLAYER_IDENTITY_TABLE_BYTES];
        write_player_identity(&mut raw, 0, 1, 2);
        write_player_identity(&mut raw, 1, 0, 1);
        let table = |raw: &Vec<u8>| -> [u8; PLAYER_IDENTITY_TABLE_BYTES] { raw[..].try_into().unwrap() };
        assert_eq!(read_player_slot_bindings(&raw), Some(vec![PlayerSlotBinding::new(0, 1).unwrap(), PlayerSlotBinding::new(1, 0).unwrap()]));

        write_player_identity(&mut raw, 2, 0, 1);
        assert_eq!(slot_ids(&table(&raw))[..3], [Some(1), Some(0), None]);
        assert_eq!(read_player_slot_bindings(&raw).unwrap().len(), 2);
    }

    #[test]
    fn closed_and_empty_rows_hold_no_player_and_other_types_do() {
        let mut raw = vec![0; PLAYER_IDENTITY_TABLE_BYTES];
        for (slot, player_type) in [(0, 2), (1, 3), (2, 4), (3, 7), (4, slot_type::PLAYER_LEFT), (5, slot_type::COMPUTER_LEFT), (6, 12)] {
            write_player_identity(&mut raw, slot, slot, player_type);
        }
        assert_eq!(read_player_slot_bindings(&raw).unwrap().len(), 7);
        for (slot, player_type) in [(1, slot_type::NONE), (2, slot_type::CLOSED)] {
            write_player_identity(&mut raw, slot, slot, player_type);
        }
        assert_eq!(read_player_slot_bindings(&raw).unwrap().len(), 5);
        assert_eq!(read_player_slot_bindings(&raw[..PLAYER_IDENTITY_TABLE_BYTES - 1]), None);
    }

    #[test]
    fn current_player_id_cluster_requires_matching_valid_values() {
        let mut raw = vec![0; CURRENT_PLAYER_ID_CLUSTER_BYTES];
        for offset in CURRENT_PLAYER_ID_CLUSTER_VALUE_OFFSETS {
            raw[offset..offset + 4].copy_from_slice(&4_i32.to_le_bytes());
        }

        assert_eq!(read_current_player_id_cluster(&raw), Some(4));

        raw[0x0c..0x10].copy_from_slice(&3_i32.to_le_bytes());
        assert_eq!(read_current_player_id_cluster(&raw), None);

        raw[0x0c..0x10].copy_from_slice(&4_i32.to_le_bytes());
        raw[0x10..0x14].copy_from_slice(&8_i32.to_le_bytes());
        assert_eq!(read_current_player_id_cluster(&raw), None);
        assert_eq!(read_current_player_id_cluster(&raw[..CURRENT_PLAYER_ID_CLUSTER_BYTES - 1]), None);
    }

    #[test]
    fn the_lobby_player_id_is_the_last_field_while_the_others_are_unset() {
        let mut raw = vec![0; CURRENT_PLAYER_ID_CLUSTER_BYTES];
        for offset in [0x00, 0x04] {
            raw[offset..offset + 4].copy_from_slice(&8_i32.to_le_bytes());
        }
        raw[0x0c..0x10].copy_from_slice(&1_i32.to_le_bytes());
        raw[0x10..0x14].copy_from_slice(&1_i32.to_le_bytes());
        assert_eq!(read_current_player_id_cluster(&raw), None);
        assert_eq!(read_lobby_player_id(&raw), Some(1));
        raw[0x10..0x14].copy_from_slice(&8_i32.to_le_bytes());
        assert_eq!(read_lobby_player_id(&raw), None);
        raw[0x10] = 0x82;
        assert_eq!(read_lobby_player_id(&raw), Some(0x82));
        raw[0x10..0x14].copy_from_slice(&(-1_i32).to_le_bytes());
        assert_eq!(read_lobby_player_id(&raw), None);
    }

    #[test]
    fn the_turns_ahead_add_the_latency_setting_only_while_the_turn_sync_is_active() {
        assert_eq!([None, Some(1), Some(2)].map(|raw| session_latency_turns(1, 0, raw)), [Some(1); 3]);
        assert_eq!([0, 1, 2].map(|raw| session_latency_turns(2, 1, Some(raw))), [Some(2), Some(3), Some(4)]);
        assert_eq!(session_latency_turns(2, 1, None), None);
        assert_eq!(session_latency_turns(u32::MAX, 1, Some(1)), None);
    }

    fn write_player_identity(raw: &mut [u8], slot: u8, player_id: u8, player_type: u8) {
        let offset = usize::from(slot) * PLAYER_IDENTITY_ENTRY_STRIDE;
        raw[offset + PLAYER_IDENTITY_ID_OFFSET..offset + PLAYER_IDENTITY_ID_OFFSET + 4].copy_from_slice(&i32::from(player_id).to_le_bytes());
        raw[offset + PLAYER_IDENTITY_TYPE_OFFSET] = player_type;
    }
}
