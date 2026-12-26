//! Trigger lists must already be assigned to their native execution players; CHK owner flags alone are not an executor-list binding.

use bwrapi_layout::bwgame::{BWGAME_PLAYER_COUNT, BWGAME_UNIT_COUNT_TYPE_COUNT};

use bwrapi_layout::trigger::{
    ACTION_BYTES, ACTION_CREATE_UNIT, ACTION_CREATE_UNIT_WITH_PROPERTIES, ACTION_EXTRA, ACTION_FLAGS, ACTION_GIVE_UNITS, ACTION_SOURCE_GROUP,
    ACTION_TYPE, CONDITIONS_BYTES, CONDITION_BYTES, CONDITION_FLAGS, CONDITION_NEVER, CONDITION_TYPE, EXECUTION_FLAGS, FLAG_DISABLED,
};

/// Bit `p` set: player `p` owns units at the match start or a trigger that can run gives it units or creates them for it.
pub fn read_participation(
    initial_counts: &[[u32; BWGAME_UNIT_COUNT_TYPE_COUNT]; BWGAME_PLAYER_COUNT],
    triggers_by_executor: &[Vec<&[u8]>; BWGAME_PLAYER_COUNT],
    teams: &[u8; BWGAME_PLAYER_COUNT],
) -> u8 {
    let mut participating = 0;
    for (player, row) in initial_counts.iter().enumerate() {
        if row.iter().any(|count| *count != 0) {
            participating |= 1 << player;
        }
    }
    for (executor, records) in triggers_by_executor.iter().enumerate() {
        for record in records {
            if !conditions_can_be_met(record) {
                continue;
            }
            for player in 0..BWGAME_PLAYER_COUNT {
                if actions_allow_gameplay(record, executor, player, teams) {
                    participating |= 1 << player;
                }
            }
        }
    }
    participating
}

fn conditions_can_be_met(record: &[u8]) -> bool {
    for condition in record[..CONDITIONS_BYTES].chunks_exact(CONDITION_BYTES) {
        if condition[CONDITION_TYPE] == CONDITION_NEVER || condition[CONDITION_FLAGS] & FLAG_DISABLED != 0 {
            return false;
        }
        if condition[CONDITION_TYPE] == 0 {
            break;
        }
    }
    true
}

fn actions_allow_gameplay(record: &[u8], executor: usize, player: usize, teams: &[u8; BWGAME_PLAYER_COUNT]) -> bool {
    for action in record[CONDITIONS_BYTES..EXECUTION_FLAGS].chunks_exact(ACTION_BYTES) {
        let kind = action[ACTION_TYPE];
        if action[ACTION_FLAGS] & FLAG_DISABLED == 0 {
            let offset = match kind {
                ACTION_CREATE_UNIT | ACTION_CREATE_UNIT_WITH_PROPERTIES => Some(ACTION_SOURCE_GROUP),
                ACTION_GIVE_UNITS => Some(ACTION_EXTRA),
                _ => None,
            };
            if let Some(offset) = offset {
                let group = u32::from_le_bytes(action[offset..offset + 4].try_into().unwrap());
                if player_can_match(group, executor, player, teams) {
                    return true;
                }
            }
        }
        if kind == 0 {
            break;
        }
    }
    false
}

fn player_can_match(group: u32, executor: usize, player: usize, teams: &[u8; BWGAME_PLAYER_COUNT]) -> bool {
    use bwrapi_layout::trigger::group::*;
    match group {
        0..=7 => group as usize == player,
        ALL_PLAYERS | NON_ALLIED_VICTORY_PLAYERS => true,
        FOES | ALLIES => executor != player,
        CURRENT_PLAYER => executor == player,
        FORCE_1..=FORCE_4 => u32::from(teams[player]) == group - FORCE_1 + 1,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bwrapi_layout::trigger::TRIGGER_BYTES;
    #[test]
    fn players_with_units_participate_and_empty_lists_add_none() {
        let mut counts = [[0; BWGAME_UNIT_COUNT_TYPE_COUNT]; BWGAME_PLAYER_COUNT];
        let lists: [Vec<&[u8]>; BWGAME_PLAYER_COUNT] = std::array::from_fn(|_| Vec::new());
        let teams = [0; BWGAME_PLAYER_COUNT];
        assert_eq!(read_participation(&counts, &lists, &teams), 0);
        counts[3][7] = 4;
        assert_eq!(read_participation(&counts, &lists, &teams), 1 << 3);
    }
    #[test]
    fn zero_units_can_participate_via_give_units_force_and_disabled_never_blocks() {
        let counts = [[0; BWGAME_UNIT_COUNT_TYPE_COUNT]; BWGAME_PLAYER_COUNT];
        let teams = [0, 0, 2, 0, 0, 0, 0, 0];
        let mut record = [0; TRIGGER_BYTES];
        record[CONDITIONS_BYTES + ACTION_TYPE] = ACTION_GIVE_UNITS;
        record[CONDITIONS_BYTES + ACTION_EXTRA..][..4].copy_from_slice(&19u32.to_le_bytes());
        let mut lists: [Vec<&[u8]>; BWGAME_PLAYER_COUNT] = std::array::from_fn(|_| Vec::new());
        lists[0].push(&record);
        assert_eq!(read_participation(&counts, &lists, &teams), 4);
        drop(lists);
        record[CONDITION_TYPE] = CONDITION_NEVER;
        let mut lists: [Vec<&[u8]>; BWGAME_PLAYER_COUNT] = std::array::from_fn(|_| Vec::new());
        lists[0].push(&record);
        assert_eq!(read_participation(&counts, &lists, &teams), 0);
    }
}
