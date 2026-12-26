use bwrapi_layout::LEAVE_PLAYERS;

use crate::columns::Cell;
use crate::decode::scalars::{session_latency_raw, session_latency_turns};
use crate::engine::{depth_source, State, Target};
use crate::tables::{Net, NetRow};

/// How many turns ahead the game sends its own turns and where that comes from: the depth the in-game DLL says is in
/// force, else the game's own rule.
pub(super) fn depth(target: &Target, state: &State, latency_raw: Option<u8>) -> Option<(u32, u8)> {
    let directed = state.net.map(|net| (net.own.depth, net.own.depth_source)).filter(|&(depth, _)| depth != u32::UNKNOWN);
    directed.or_else(|| {
        let scalars = &target.layout.scalars;
        let turns = session_latency_turns(
            target.module_u32(scalars.session_builtin_turn_latency_offset)?,
            target.module_u32(scalars.session_sync_active_offset)?,
            latency_raw,
        )?;
        Some((turns, depth_source::GAME))
    })
}

pub(super) fn net(target: &Target, state: &State, table: &mut Net) {
    let scalars = &target.layout.scalars;
    let input = state.net;
    let mut own = input.map_or(NetRow::UNKNOWN, |input| input.own);
    own.local = 1;
    let latency_raw = target.module_u32(scalars.session_latency_raw_offset).and_then(session_latency_raw);
    if let Some(raw) = latency_raw {
        own.latency = raw;
    }
    if let Some(rate) = target.module_u32(scalars.turn_rate_offset) {
        own.turn_rate = rate;
    }
    if let Some((turns, source)) = depth(target, state, latency_raw) {
        (own.depth, own.depth_source) = (turns, source);
    }
    let peers = input.map(|input| (input.named, input.peers));
    let named =
        |slot: u8| peers.filter(|(named, _)| usize::from(slot) < LEAVE_PLAYERS && named >> slot & 1 != 0).map(|(_, peers)| peers[usize::from(slot)]);
    if let Some(peer) = named(own.slot) {
        (own.late_us, own.state) = (peer.late_us, peer.state);
    }
    table.push(own);
    for slot in (0..LEAVE_PLAYERS as u8).filter(|&slot| slot != own.slot) {
        if let Some(peer) = named(slot) {
            table.push(NetRow { slot, local: 0, rtt_us: peer.rtt_us, late_us: peer.late_us, state: peer.state, ..NetRow::UNKNOWN });
        }
    }
}
