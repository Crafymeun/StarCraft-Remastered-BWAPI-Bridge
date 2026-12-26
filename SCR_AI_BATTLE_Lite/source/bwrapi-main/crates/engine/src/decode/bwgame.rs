use bwrapi_layout::bwgame::{ALLIANCE_MODE_BITS, ALLIANCE_MODE_MASK, BWGAME_PLAYER_COUNT, BWGAME_PLAYER_SLOTS, PLAYER_IDENTITY_TABLE_BYTES};
use bwrapi_layout::BwgameLayout;

use crate::decode::scalars::PlayerSlotBinding;
use crate::le::{get_i32, get_u32};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BwgamePlayerResources {
    pub player_id: u8,
    pub minerals: i32,
    pub gas: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BwgamePlayerGatheredResources {
    pub player_id: u8,
    pub gathered_minerals: i32,
    pub gathered_gas: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BwgameCommandControlState {
    pub alliance_mask: u32,
    pub vision_mask: u16,
    /// Each player id's game slot (`scalars::id_slots`).
    pub target_slots: [Option<u8>; BWGAME_PLAYER_SLOTS],
}

/// Released bindings establish active mappings; other stored identities map only when unique.
pub fn read_bwgame_command_control_state(
    layout: &BwgameLayout,
    raw: &[u8],
    bindings: &[PlayerSlotBinding],
    identities: &[u8],
    local_player_id: u8,
) -> Option<BwgameCommandControlState> {
    if raw.len() < layout.metadata_read_bytes() || !valid_bindings(bindings) {
        return None;
    }
    let local = bindings.iter().find(|binding| binding.player_id == local_player_id)?;
    let local_slot = local.slot_index();
    let vision_offset = layout.player_vision_offset.checked_add(local_slot.checked_mul(4)?)?;
    // The SetVision packet carries the low 16 bits whether or not inactive slots map to an actual id.
    let vision_mask = get_u32(raw, vision_offset)? as u16;
    let mut alliance_mask = 0u32;
    let row_offset = layout.player_alliances_offset + local_slot * BWGAME_PLAYER_SLOTS;
    for slot in 0..BWGAME_PLAYER_SLOTS {
        // SetAllies is a native-slot mask of all 12 entries, using the low two bits of each value (mode 3 included).
        alliance_mask |= u32::from(*raw.get(row_offset + slot)? & ALLIANCE_MODE_MASK) << (slot as u32 * ALLIANCE_MODE_BITS);
    }
    if bindings.iter().any(|binding| crate::decode::scalars::read_stored_player_slot_id(identities, binding.slot_ordinal) != Some(binding.player_id))
    {
        return None;
    }
    let target_slots = crate::decode::scalars::id_slots(identities.get(..PLAYER_IDENTITY_TABLE_BYTES)?.try_into().ok()?);
    Some(BwgameCommandControlState { alliance_mask, vision_mask, target_slots })
}

/// A start position is the middle of a 4x3 start building in pixels; its tile is the top-left corner, rounded toward zero, and may lie outside the map.
pub(crate) fn canonical_start_tile(x: i16, y: i16) -> Option<(i16, i16)> {
    if x == 0 && y == 0 {
        return None;
    }
    Some((x.wrapping_sub(64) / 32, y.wrapping_sub(48) / 32))
}

fn valid_bindings(bindings: &[PlayerSlotBinding]) -> bool {
    let mut slots = [false; BWGAME_PLAYER_COUNT];
    let mut player_ids = [false; BWGAME_PLAYER_COUNT];
    bindings.iter().all(|binding| {
        let slot = binding.slot_index();
        let player_id = usize::from(binding.player_id);
        slot < BWGAME_PLAYER_COUNT
            && player_id < BWGAME_PLAYER_COUNT
            && !std::mem::replace(&mut slots[slot], true)
            && !std::mem::replace(&mut player_ids[player_id], true)
    })
}

pub(crate) fn read_current_resources(layout: &BwgameLayout, raw: &[u8], binding: PlayerSlotBinding) -> Option<BwgamePlayerResources> {
    let player_index = binding.slot_index();
    if player_index >= BWGAME_PLAYER_SLOTS {
        return None;
    }
    let minerals = get_i32(raw, layout.minerals_offset + player_index * 4)?;
    let gas = get_i32(raw, layout.gas_offset + player_index * 4)?;
    (minerals >= 0 && gas >= 0).then_some(BwgamePlayerResources { player_id: binding.player_id, minerals, gas })
}

pub(crate) fn read_gathered_resources(layout: &BwgameLayout, raw: &[u8], binding: PlayerSlotBinding) -> Option<BwgamePlayerGatheredResources> {
    let player_index = binding.slot_index();
    if player_index >= BWGAME_PLAYER_SLOTS {
        return None;
    }
    let gathered_gas = get_i32(raw, layout.cumulative_gas_offset + player_index * 4)?;
    let gathered_minerals = get_i32(raw, layout.cumulative_minerals_offset + player_index * 4)?;
    (gathered_minerals >= 0 && gathered_gas >= 0).then_some(BwgamePlayerGatheredResources {
        player_id: binding.player_id,
        gathered_minerals,
        gathered_gas,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const B: BwgameLayout = BwgameLayout::BUILD_13515;

    #[test]
    fn control_state_maps_all_actual_targets_and_preserves_all_native_packet_bits() {
        let mut raw = vec![0; B.metadata_read_bytes()];
        let mut identities = vec![0; bwrapi_layout::bwgame::PLAYER_IDENTITY_TABLE_BYTES];
        for (slot, id) in [1i32, 0, 2, 3, 4, 5, 6, 7].iter().enumerate() {
            let start = slot * bwrapi_layout::bwgame::PLAYER_IDENTITY_ENTRY_STRIDE;
            identities[start..start + 4].copy_from_slice(&id.to_le_bytes());
        }
        let bindings = [PlayerSlotBinding::new(0, 1).unwrap(), PlayerSlotBinding::new(1, 0).unwrap()];
        let modes = [2u8, 1, 3, 0, 2, 1, 0, 2, 1, 2, 3, 0];
        let offset = B.player_alliances_offset + BWGAME_PLAYER_SLOTS;
        raw[offset..offset + 12].copy_from_slice(&modes);
        raw[B.player_vision_offset + 4..B.player_vision_offset + 8].copy_from_slice(&0x8101u32.to_le_bytes());
        let state = read_bwgame_command_control_state(&B, &raw, &bindings, &identities, 0).unwrap();
        assert_eq!(state.target_slots[..8], [Some(1), Some(0), Some(2), Some(3), Some(4), Some(5), Some(6), Some(7)]);
        assert_eq!(state.target_slots[8..], [Some(8), Some(9), Some(10), Some(11)]);
        assert_eq!(state.alliance_mask, modes.iter().enumerate().fold(0, |mask, (slot, value)| mask | u32::from(*value) << (slot * 2)));
        assert_eq!(state.vision_mask, 0x8101);
    }

    #[test]
    fn inactive_identity_unknown_does_not_invent_settings_or_destroy_packet_source() {
        let mut raw = vec![0; B.metadata_read_bytes()];
        let mut identities = vec![0xff; bwrapi_layout::bwgame::PLAYER_IDENTITY_TABLE_BYTES];
        identities[..4].copy_from_slice(&0i32.to_le_bytes());
        let stride = bwrapi_layout::bwgame::PLAYER_IDENTITY_ENTRY_STRIDE;
        identities[stride..stride + 4].copy_from_slice(&1i32.to_le_bytes());
        identities[2 * stride..2 * stride + 4].copy_from_slice(&0i32.to_le_bytes());
        let bindings = [PlayerSlotBinding::new(0, 0).unwrap(), PlayerSlotBinding::new(1, 1).unwrap()];
        raw[B.player_alliances_offset + 1] = 1;
        raw[B.player_alliances_offset + 7] = 2;
        raw[B.player_alliances_offset + 11] = 3;
        let state = read_bwgame_command_control_state(&B, &raw, &bindings, &identities, 0).unwrap();
        assert_eq!(state.target_slots[..8], [Some(0), Some(1), None, None, None, None, None, None]);
        assert_eq!((state.alliance_mask >> 14) & 3, 2);
        assert_eq!((state.alliance_mask >> 22) & 3, 3);
        assert!(read_bwgame_command_control_state(&B, &raw, &bindings, &[], 0).is_none());
    }
}
