use bwrapi_layout::bwgame::BWGAME_PLAYER_COUNT;
use bwrapi_layout::trigger::*;

use crate::le::{u16_at, u32_at};
use crate::tables::{TriggerActionRow, TriggerActions, TriggerConditionRow, TriggerConditions, TriggerRow, Triggers};

pub fn read_triggers(records: &[Vec<u8>; BWGAME_PLAYER_COUNT]) -> (Triggers, TriggerConditions, TriggerActions) {
    let (mut triggers, mut conditions, mut actions) = (Triggers::default(), TriggerConditions::default(), TriggerActions::default());
    for (player, list) in records.iter().enumerate() {
        for (index, record) in list.chunks_exact(TRIGGER_BYTES).enumerate() {
            let (player, index) = (player as u8, index as u16);
            let condition_rows = record[..CONDITIONS_BYTES].chunks_exact(CONDITION_BYTES).take_while(|raw| raw[CONDITION_TYPE] != 0);
            let action_rows = record[CONDITIONS_BYTES..EXECUTION_FLAGS].chunks_exact(ACTION_BYTES).take_while(|raw| raw[ACTION_TYPE] != 0);
            let mut condition_count = 0;
            for (slot, raw) in condition_rows.enumerate() {
                condition_count += 1;
                conditions.push(TriggerConditionRow {
                    player,
                    trigger: index,
                    slot: slot as u8,
                    location: u32_at(raw, 0),
                    group: u32_at(raw, 4),
                    count: u32_at(raw, 8),
                    unit_type: u16_at(raw, 12),
                    comparison: raw[14],
                    condition: raw[CONDITION_TYPE],
                    extra: raw[16],
                    flags: raw[CONDITION_FLAGS],
                });
            }
            let mut action_count = 0;
            for (slot, raw) in action_rows.enumerate() {
                action_count += 1;
                actions.push(TriggerActionRow {
                    player,
                    trigger: index,
                    slot: slot as u8,
                    source_location: u32_at(raw, 0),
                    text_string: u32_at(raw, 4),
                    wav_string: u32_at(raw, 8),
                    time: u32_at(raw, 12),
                    source_group: u32_at(raw, ACTION_SOURCE_GROUP),
                    extra: u32_at(raw, ACTION_EXTRA),
                    unit_type: u16_at(raw, 24),
                    action: raw[ACTION_TYPE],
                    modifier: raw[27],
                    flags: raw[ACTION_FLAGS],
                });
            }
            let execute_for =
                record[EXECUTE_FOR..][..EXECUTE_FOR_BYTES].iter().enumerate().fold(0, |mask, (bit, byte)| mask | u32::from(*byte != 0) << bit);
            triggers.push(TriggerRow {
                player,
                index,
                execution_flags: u32_at(record, EXECUTION_FLAGS),
                execute_for,
                current_action: record[CURRENT_ACTION],
                conditions: condition_count,
                actions: action_count,
            });
        }
    }
    (triggers, conditions, actions)
}
