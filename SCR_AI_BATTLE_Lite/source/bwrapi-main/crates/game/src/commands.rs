//! The game's side of the command lanes: the block it creates, the lanes it takes, and the commands it runs at the frame
//! boundary.

use std::mem::size_of;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering::{Acquire, Release};
use std::sync::Mutex;

use bwrapi_engine::command::{self, Refusal, TargetFacts, UnitCommand, UnitFacts};
use bwrapi_engine::decode::{bwgame, scalars};
use bwrapi_engine::{unit_id, unit_slot, MatchBasis};
use bwrapi_layout::bwgame::{
    quit_code, victory_status, GameString, BWGAME_PLAYER_COUNT, BWGAME_PLAYER_UNIT_COLOR_BYTES, GAME_STRING_CALLER_OWNED,
    GAME_STRING_INLINE_CAPACITY, SELECTION_SLOTS,
};
use bwrapi_layout::map::{ACTIVE_TILE_CELL_BYTES, ACTIVE_TILE_EXPLORED_BYTE};
use bwrapi_layout::Layout;
use bwrapi_layout::{chat_channel, cheat, game_speed, packet, ACTION_KINDS, ACTION_KIND_ALL, ACTION_KIND_EFFECTIVE, PRINT_FROM_NO_ONE};
use bwrapi_memory::{InProcessMemory, ProcessMemory, ProcessMemoryExt};
pub(crate) use bwrapi_protocol::commands::*;

/// The selection after `SELECT`, `SELECT_ADD` or `SELECT_REMOVE` names `named`. An addition past a full selection does
/// nothing, as the game's shift click does.
fn changed_selection(kind: u32, current: &[usize], named: &[usize]) -> Option<Vec<usize>> {
    use bwrapi_engine::command::command_kind::{SELECT_ADD, SELECT_REMOVE};
    let mut next: Vec<usize> = match kind {
        SELECT_ADD => current.to_vec(),
        SELECT_REMOVE => current.iter().copied().filter(|unit| !named.contains(unit)).collect(),
        _ => Vec::new(),
    };
    if kind != SELECT_REMOVE {
        for unit in named {
            if !next.contains(unit) {
                next.push(*unit);
            }
        }
    }
    (next.len() <= bwrapi_layout::bwgame::SELECTION_SLOTS).then_some(next)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SelectionPlace {
    hidden: bool,
    shares: bool,
}

/// The selection packet's handler drops a hidden unit anywhere and, past the first place, a unit that does not share;
/// the game's clicks and boxes make only selections it keeps whole.
fn input_makes(selection: &[SelectionPlace]) -> bool {
    selection.iter().all(|place| !place.hidden && (selection.len() == 1 || place.shares))
}

fn module(memory: &InProcessMemory) -> usize {
    memory.main_module().base_address
}

fn at(memory: &InProcessMemory, rva: usize) -> usize {
    module(memory) + rva
}

/// The block, and the lanes producers named to the game through its mailslot. The watcher takes and lets go of lanes;
/// the game thread drains them.
pub(crate) struct Lanes {
    pub(crate) block: &'static CommandsBlock,
    inbox: bwrapi_protocol::mailslot::Inbox,
    pid: u32,
    held: Mutex<Vec<Held>>,
    ending: AtomicBool,
    /// One thread at a time takes the named lanes, so a lane is held before the message that ends it is read.
    taking: Mutex<()>,
}

struct Held {
    _view: bwrapi_protocol::mapping::View,
    lane: Lane,
    owner: u64,
    number: u64,
    /// Its producer is done with it or gone: it goes once drained.
    ending: bool,
}

pub(crate) fn create_commands() -> Option<&'static Lanes> {
    use bwrapi_protocol::names::{commands_mailslot_name, commands_name};
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;

    let pid = unsafe { GetCurrentProcessId() };
    let view = bwrapi_protocol::mapping::create_view(&commands_name(pid), size_of::<CommandsBlock>())?;
    let block = unsafe { &*view.view.Value.cast::<CommandsBlock>() };
    let inbox = bwrapi_protocol::mailslot::Inbox::create(&commands_mailslot_name(pid))?;
    std::mem::forget(view);
    init(block);
    Some(Box::leak(Box::new(Lanes { block, inbox, pid, held: Mutex::new(Vec::new()), ending: AtomicBool::new(false), taking: Mutex::new(()) })))
}

impl Lanes {
    /// The watcher: takes the lanes producers named since and lets go of the drained ones they are done with; `prune`
    /// also ends the lanes of producers that are gone. Records a producer showed before it went still run.
    pub(crate) fn watch(&self, prune: bool) {
        use windows_sys::Win32::System::Memory::FILE_MAP_ALL_ACCESS;

        let _taking = crate::lock(&self.taking);
        let mut taken = Vec::new();
        let mut done = Vec::new();
        while let Some(message) = self.inbox.take() {
            let Some(announced) = Announced::of(&message) else { continue };
            if announced.size == 0 {
                done.push((announced.owner, announced.number));
                continue;
            }
            let Ok(capacity) = usize::try_from(announced.size) else { continue };
            let name = bwrapi_protocol::names::commands_lane_name(self.pid, announced.owner as u32, announced.number);
            let Some(view) = bwrapi_protocol::mapping::open_view(&name, FILE_MAP_ALL_ACCESS, lane_bytes(capacity)) else { continue };
            let Some(lane) = (unsafe { Lane::at(view.view.Value.cast(), view.len) }) else { continue };
            lane.take();
            taken.push(Held { _view: view, lane, owner: announced.owner, number: announced.number, ending: false });
        }
        let gone: Vec<u64> = if prune {
            let mut owners: Vec<u64> = crate::lock(&self.held).iter().filter(|held| !held.ending).map(|held| held.owner).collect();
            owners.dedup();
            owners.retain(|owner| bwrapi_protocol::owner::gone(*owner));
            owners
        } else {
            Vec::new()
        };
        if taken.is_empty() && done.is_empty() && gone.is_empty() && !self.ending.load(Acquire) {
            return;
        }
        let moved = !taken.is_empty() || !done.is_empty() || !gone.is_empty();
        let dropped: Vec<Held> = {
            let mut held = crate::lock(&self.held);
            held.extend(taken);
            for lane in held.iter_mut() {
                lane.ending |= done.contains(&(lane.owner, lane.number)) || gone.contains(&lane.owner);
            }
            let (dropped, kept) = std::mem::take(&mut *held).into_iter().partition(|lane| lane.ending && lane.lane.is_drained());
            *held = kept;
            self.ending.store(held.iter().any(|lane| lane.ending), Release);
            dropped
        };
        drop(dropped);
        if moved {
            mark_pending(self.block);
        }
    }

    /// Game thread only: takes every record the lanes show, lane by lane in the order the game took them.
    pub(crate) fn drain(&self, into: &mut Vec<DrainedCommand>) {
        if take_pending(self.block) {
            for held in crate::lock(&self.held).iter() {
                held.lane.drain(into);
            }
        }
    }
}

pub(crate) fn lobby_command(memory: &InProcessMemory, layout: &Layout, packet: &[u8]) {
    unsafe { enqueue(memory, layout, packet) };
}

pub(crate) fn lobby_drop(memory: &InProcessMemory, layout: &Layout, storm: u32) {
    unsafe { layout.commands.lobby_drop.at(module(memory))(storm, 0) };
}

pub(crate) fn lobby_team_game(memory: &InProcessMemory, layout: &Layout) -> bool {
    unsafe { layout.commands.lobby_team_game.at(module(memory))() != 0 }
}

pub(crate) fn lobby_race_allowed(memory: &InProcessMemory, layout: &Layout, slot: u8, race: u8) -> bool {
    let allowed = unsafe { layout.commands.lobby_race_allowed.at(module(memory)) };
    unsafe { allowed(u32::from(slot), u32::from(race), u32::from(slot)) != 0 }
}

/// What the commands of one frame boundary share: the match they run in, and the cheats held after the cheat
/// packets they sent, which the game takes only at its next step.
pub(crate) struct Boundary {
    basis: MatchBasis,
    held_cheats: Option<u32>,
}

impl Boundary {
    pub(crate) fn new(basis: MatchBasis) -> Self {
        Self { basis, held_cheats: None }
    }
}

pub(crate) unsafe fn execute(memory: &InProcessMemory, layout: &Layout, boundary: &mut Boundary, record: &DrainedCommand) -> Result<(), Refusal> {
    let mut command = record.command();
    if command::is_game_command(command.kind) {
        command::check(&command)?;
        return execute_game(memory, layout, boundary, &command);
    }
    let basis = &boundary.basis;
    // A replay's viewer and an observer select any player's units on the screen, as the game's clicks do.
    let viewer_selects = basis.watching && command::is_screen_selection_kind(command.kind);
    if in_replay(memory, layout) && !viewer_selects {
        return Err(Refusal::InReplay);
    }
    if basis.pool_base == 0 {
        return Err(Refusal::NoUnitTable);
    }
    let from_selection = command::acts_on_selection(&command);
    if (from_selection || command::is_selection_kind(command.kind)) && usize::from(basis.local_player) >= BWGAME_PLAYER_COUNT && !viewer_selects {
        return Err(Refusal::NoLocalPlayer);
    }
    let cunit = &layout.cunit;
    let capacity = memory.module_u32(cunit.capacity_pointer_rva).unwrap_or(0) as usize;
    let slots = capacity.min(cunit.record_count);

    let resolve = |id: u64| -> Option<(usize, UnitFacts)> {
        let address = unit_record(memory, layout, basis.pool_base, slots, id)?;
        let unit_type = memory.u16_at(address.checked_add(cunit.type_offset)?).ok()?;
        let x = memory.u16_at(address.checked_add(cunit.position_x_offset)?).ok()? as i16;
        let y = memory.u16_at(address.checked_add(cunit.position_y_offset)?).ok()? as i16;
        let status = memory.u32_at(address.checked_add(cunit.status_flags_offset)?).ok()?;
        Some((address.checked_add(cunit.selection_ptr_adjustment)?, UnitFacts { unit_type, x: i32::from(x), y: i32::from(y), status }))
    };

    let sent;
    if from_selection {
        sent = sent_selection(memory, layout, basis.pool_base, slots);
        command.units = &sent;
    }
    command::check(&command)?;
    if command::is_selection_kind(command.kind) {
        let named =
            command.units.iter().map(|id| resolve(*id).map(|(pointer, _)| pointer).ok_or(Refusal::UnitGone)).collect::<Result<Vec<_>, _>>()?;
        return select_or_group(memory, layout, basis, &command, &named);
    }

    let target = match command::named_target(&command) {
        None => None,
        Some(id) => {
            let (pointer, facts) = resolve(id).ok_or(Refusal::TargetGone)?;
            Some(TargetFacts { unit_type: facts.unit_type, x: facts.x, y: facts.y, selection_pointer: pointer as u64 })
        }
    };

    let mut actors: Vec<(usize, UnitFacts)> = Vec::with_capacity(command.units.len());
    for id in command.units {
        let actor = resolve(*id).ok_or(Refusal::UnitGone)?;
        // A unit named twice would take a queued order twice and use two selection places.
        if actors.iter().all(|(pointer, _)| *pointer != actor.0) {
            actors.push(actor);
        }
    }

    // One order for the whole selection, picked from the first actor's record unless the order is an optimizer group's.
    let facts = command::order_facts(&command, &actors[0].1);
    let operation = command::build(&command, &facts, target.as_ref())?;
    let commands = &layout.commands;
    let select = commands.select_units.at(module(memory));
    let target_order = commands.target_order_builder.at(module(memory));
    // A merge selects its partner too, which takes one selection place.
    let merge = matches!(operation, command::Operation::Merge { .. });
    let per_selection = if merge { SELECTION_SLOTS - 1 } else { SELECTION_SLOTS };
    let selects = merge || !from_selection && !command::keeps_selection(&command);
    let wire = match operation {
        command::Operation::SmartTarget { target_selection_pointer, .. } | command::Operation::UnloadUnit { target_selection_pointer } => {
            encode_target(memory, layout, target_selection_pointer).ok_or(Refusal::NoTargetId)?
        }
        _ => 0,
    };
    for group in actors.chunks(per_selection) {
        let mut pointers: Vec<usize> = group.iter().map(|&(pointer, _)| pointer).collect();
        if let command::Operation::Merge { partner_selection_pointer, .. } = operation {
            pointers.push(partner_selection_pointer as usize);
        }
        if selects {
            select(pointers.len() as u32, pointers.as_ptr());
        }
        match operation {
            command::Operation::Merge { opcode, .. } => enqueue(memory, layout, &[opcode]),
            command::Operation::Packet { bytes, len } => enqueue(memory, layout, &bytes[..len]),
            command::Operation::TargetOrder { x, y, target_selection_pointer, order, queued } => {
                target_order(x, y, target_selection_pointer as usize, command::MARKER_NONE, order, u8::from(queued));
            }
            command::Operation::SmartTarget { x, y, queued, .. } => {
                enqueue(memory, layout, &packet::right_click(x, y, wire, command::MARKER_NONE, queued));
            }
            command::Operation::UnloadUnit { .. } => enqueue(memory, layout, &packet::unload(wire)),
        }
    }
    Ok(())
}

pub(crate) unsafe fn enqueue(memory: &InProcessMemory, layout: &Layout, bytes: &[u8]) {
    layout.commands.enqueue.at(module(memory))(bytes.as_ptr(), bytes.len() as u32);
}

/// The record of the live unit `id` names among the first `slots` of the pool at `pool_base`.
fn unit_record(memory: &InProcessMemory, layout: &Layout, pool_base: usize, slots: usize, id: u64) -> Option<usize> {
    let cunit = &layout.cunit;
    let slot = usize::from(unit_slot(id));
    if slot >= slots {
        return None;
    }
    let address = pool_base + slot * cunit.record_stride;
    let uniqueness = memory.u8_at(address.checked_add(cunit.uniqueness_identifier_offset)?).ok()?;
    if uniqueness != (id >> 16) as u8 {
        return None;
    }
    // A dead unit keeps its uniqueness until the slot is used again, and the game's selection reads its sprite.
    let sprite = memory.word_at(address.checked_add(cunit.sprite_ptr_offset)?, layout.pointer_bytes).ok()?;
    let order = memory.u8_at(address.checked_add(cunit.order_offset)?).ok()?;
    (sprite != 0 && order != 0).then_some(address)
}

fn unit_pointers(memory: &InProcessMemory, layout: &Layout, rva: usize) -> Vec<usize> {
    let base = at(memory, rva);
    (0..SELECTION_SLOTS)
        .filter_map(|place| memory.word_at(base + place * layout.pointer_bytes, layout.pointer_bytes).ok())
        .filter(|pointer| *pointer != 0)
        .collect()
}

fn sent_selection(memory: &InProcessMemory, layout: &Layout, pool_base: usize, slots: usize) -> Vec<u64> {
    let cunit = &layout.cunit;
    unit_pointers(memory, layout, layout.selection.sent)
        .into_iter()
        .filter_map(|pointer| {
            let offset = pointer.checked_sub(cunit.selection_ptr_adjustment)?.checked_sub(pool_base)?;
            let slot = offset / cunit.record_stride;
            if offset % cunit.record_stride != 0 || slot >= slots {
                return None;
            }
            let uniqueness = memory.u8_at(pool_base + offset + cunit.uniqueness_identifier_offset).ok()?;
            Some(unit_id(slot as u16, uniqueness))
        })
        .collect()
}

/// The interface's own calls for a click or a group key, so the screen selection, the sent selection and the packets agree.
unsafe fn select_or_group(
    memory: &InProcessMemory,
    layout: &Layout,
    basis: &MatchBasis,
    command: &UnitCommand,
    named: &[usize],
) -> Result<(), Refusal> {
    use bwrapi_engine::command::command_kind::*;
    let commands = &layout.commands;
    let group = command.slot as u8;
    match command.kind {
        GROUP_SET | GROUP_ADD => {
            let kind = if command.kind == GROUP_SET { packet::HOTKEY_ASSIGN } else { packet::HOTKEY_APPEND };
            commands.group_packet.at(module(memory))(kind, group, std::ptr::null(), 0);
        }
        GROUP_SELECT => {
            commands.recall_group.at(module(memory))(group);
        }
        _ => {
            let current = if command.kind == SELECT { Vec::new() } else { unit_pointers(memory, layout, layout.selection.sent) };
            let mut next = changed_selection(command.kind, &current, named).ok_or(Refusal::SelectionFull)?;
            if command.kind != SELECT && next == current {
                return Ok(());
            }
            let places: Vec<_> = next.iter().map(|unit| selection_place(memory, layout, basis, *unit)).collect();
            if !input_makes(&places) {
                return Err(Refusal::SelectionNotMade);
            }
            commands.show_selection.at(module(memory))(next.len() as u32, next.as_mut_ptr(), 0, 1);
        }
    }
    Ok(())
}

/// The interface's boxes and clicks keep a unit with others when it shares a selection and is the local player's;
/// a replay's viewer and an observer may keep any player's.
unsafe fn selection_place(memory: &InProcessMemory, layout: &Layout, basis: &MatchBasis, unit: usize) -> SelectionPlace {
    let commands = &layout.commands;
    let hidden = commands.unit_hidden.at(module(memory));
    let shares = commands.unit_shares_selection.at(module(memory));
    let owner = unit.checked_sub(layout.cunit.selection_ptr_adjustment).and_then(|record| memory.u8_at(record + layout.cunit.owner_offset).ok());
    let anyone = basis.watching;
    SelectionPlace { hidden: hidden(unit) != 0, shares: (anyone || owner == Some(basis.local_player)) && shares(unit) != 0 }
}

unsafe fn encode_target(memory: &InProcessMemory, layout: &Layout, selection_pointer: u64) -> Option<u16> {
    u16::try_from(layout.commands.target_encoder.at(module(memory))(selection_pointer as usize)).ok()
}

const NO_DRAW_INTERVAL: u32 = u32::MAX;
/// The game's screen update cap while SET_GUI 0 holds it: interval, enable byte at bit 32, bit 40 set while one is kept.
static KEPT_DRAW_LIMIT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
const KEPT: u64 = 1 << 40;

unsafe fn set_gui(enabled: usize, interval: usize, on: bool) {
    let enabled = enabled as *mut u8;
    let interval = interval as *mut u32;
    let held = std::ptr::read_volatile(enabled) == 1 && std::ptr::read_volatile(interval) == NO_DRAW_INTERVAL;
    if !on && !held {
        let kept = KEPT | u64::from(std::ptr::read_volatile(enabled)) << 32 | u64::from(std::ptr::read_volatile(interval));
        KEPT_DRAW_LIMIT.store(kept, std::sync::atomic::Ordering::Relaxed);
        std::ptr::write_volatile(interval, NO_DRAW_INTERVAL);
        std::ptr::write_volatile(enabled, 1);
    } else if on && held {
        // The game reinstalls its own cap when a game loop starts; without a kept cap, it goes off.
        let kept = KEPT_DRAW_LIMIT.swap(0, std::sync::atomic::Ordering::Relaxed);
        let (cap, every) = if kept & KEPT != 0 { ((kept >> 32) as u8, kept as u32) } else { (0, NO_DRAW_INTERVAL) };
        std::ptr::write_volatile(enabled, cap);
        std::ptr::write_volatile(interval, every);
    }
}

/// What a command to the game itself runs against.
struct GameSide<'a> {
    memory: &'a InProcessMemory,
    layout: &'a Layout,
    local_player: u8,
    replay: bool,
}

unsafe fn execute_game(memory: &InProcessMemory, layout: &Layout, boundary: &mut Boundary, command: &UnitCommand) -> Result<(), Refusal> {
    use bwrapi_engine::command::game_command_kind::*;
    let game = GameSide { memory, layout, local_player: boundary.basis.local_player, replay: in_replay(memory, layout) };
    let commands = &layout.commands;
    match command.kind {
        RESTART if in_network_match(memory, layout) => Err(Refusal::NetworkRestart),
        // The game's restart reloads a scenario, which a replay has none of; a seek behind the current frame builds
        // the replay's match anew.
        RESTART if game.replay => game.seek_replay(0),
        // A pause asked of a replay that plays ahead to a seek's frame would wait and stop it once it got there.
        PAUSE if game.replay && game.seeking() => Err(Refusal::ReplaySeeking),
        PAUSE | RESUME | RESTART => {
            game.enqueue(&[command::game_packet(command.kind).ok_or(Refusal::UnknownKind)?])?;
            if command.kind != RESTART {
                game.stop_replay(command.kind == PAUSE);
            }
            Ok(())
        }
        PING_MINIMAP => game.enqueue(&command::minimap_ping_packet(command.x, command.y)),
        // The game takes cheats outside network matches only.
        USE_CHEAT if game.replay || in_network_match(memory, layout) => Err(Refusal::NetworkCheat),
        USE_CHEAT => {
            let held = match boundary.held_cheats {
                Some(held) => held,
                None => memory.module_u32(layout.scalars.cheat_flags_offset).map_err(|_| Refusal::NoMatchData)?,
            };
            let (sent, held) = cheat::toggled(held, command.x as u32);
            boundary.held_cheats = Some(held);
            game.enqueue(&command::cheat_packet(sent))
        }
        SET_LATENCY | SET_TURN_RATE if !in_network_match(memory, layout) => Err(Refusal::NotNetworkMatch),
        SET_LATENCY => game.enqueue(&command::latency_packet(command.x as u8, command.y != 0)),
        SET_TURN_RATE => game.enqueue(&command::turn_rate_packet(command.x as u8)),
        SET_NET_DEPTH if !crate::transport::bridging() => Err(Refusal::NotRelayMatch),
        SET_NET_DEPTH => {
            crate::transport::set_depth(command.x as u8);
            Ok(())
        }
        SET_ALLIES if game.replay => Err(Refusal::ReplayAlliance),
        SET_VISION if game.replay || boundary.basis.watching => game.show_vision(command),
        SET_ALLIES | SET_VISION => game.share(command),
        SET_EXPLORED => game.set_explored(command),
        ADD_FOG_SPRITES => game.add_fog_sprites(boundary.basis.pool_base, command),
        SET_PLAYER_COLOR => game.set_player_color(command),
        SET_DAT => game.set_dat(command),
        SET_REVEAL_ALL if !(game.replay || boundary.basis.watching) => Err(Refusal::RevealOutsideReplay),
        SET_REVEAL_ALL => {
            std::ptr::write_volatile(at(memory, commands.replay_reveal_all) as *mut u32, command.x as u32);
            Ok(())
        }
        SET_MAP => game.set_map(command.text),
        LEAVE => {
            game.leave();
            Ok(())
        }
        SET_SPEED => {
            game.set_speed(command.x);
            Ok(())
        }
        SET_HUD_APM => game.set_hud_apm(command.x),
        SET_GUI => {
            set_gui(at(memory, commands.draw_limit_enabled), at(memory, commands.draw_limit_interval), command.x != 0);
            Ok(())
        }
        SET_LOCAL_ORDERS => {
            crate::local_orders::engage(memory, layout, command.x == 0);
            crate::local_orders::check_timer(memory, layout);
            Ok(())
        }
        PLAY_SOUND => game.play_sound(command.type_id, command.x),
        SEEK_REPLAY => game.seek_replay(command.x),
        SET_FRAME_SKIP => {
            std::ptr::write_volatile(at(memory, commands.step_game_frames) as *mut i32, command.x);
            Ok(())
        }
        SET_SCREEN_POSITION => game.move_screen(command.x, command.y),
        PRINT_TEXT => {
            game.print(command.text, PRINT_FROM_NO_ONE);
            Ok(())
        }
        // A line starting with '/' is a chat command the game's chat runs itself, in any match.
        SEND_TEXT if command.text.first() != Some(&b'/') && !in_network_match(memory, layout) => {
            // Outside a network match there is no chat: the line shows as the local player's, bare in a replay.
            let local = usize::from(game.local_player) < BWGAME_PLAYER_COUNT;
            game.print(command.text, if !game.replay && local { u32::from(game.local_player) } else { PRINT_FROM_NO_ONE });
            Ok(())
        }
        SEND_TEXT => game.send_chat(command.text, command.type_id == 1),
        _ => Err(Refusal::UnknownKind),
    }
}

impl GameSide<'_> {
    unsafe fn enqueue(&self, bytes: &[u8]) -> Result<(), Refusal> {
        enqueue(self.memory, self.layout, bytes);
        Ok(())
    }

    fn binding(&self, player: i32) -> Result<scalars::PlayerSlotBinding, Refusal> {
        slot_binding(self.memory, self.layout, player as u8)
    }

    /// Player ids are the engine's; the game's alliance and vision masks are indexed by identity slot.
    unsafe fn share(&self, command: &UnitCommand) -> Result<(), Refusal> {
        if usize::from(self.local_player) >= BWGAME_PLAYER_COUNT {
            return Err(Refusal::NoLocalPlayer);
        }
        let player = command.x as u8;
        if player == self.local_player {
            return Err(Refusal::SelfAlliance);
        }
        let state = control_state(self.memory, self.layout, self.local_player).ok_or(Refusal::NoAllianceState)?;
        let slot = state.target_slots.get(usize::from(player)).copied().flatten().ok_or(Refusal::NoSuchPlayer)?;
        let slot = usize::from(slot);
        if command.kind == bwrapi_engine::command::game_command_kind::SET_ALLIES {
            self.enqueue(&command::alliance_packet(state.alliance_mask, slot, command.y as u8))
        } else {
            self.enqueue(&command::vision_packet(state.vision_mask, slot, command.y != 0))
        }
    }

    /// A replay's viewer and an observer have the player's vision shown or hidden instead of shared, as the game's own
    /// toggle of one player does: a revealed map is covered again first, and the three masks are written whole.
    unsafe fn show_vision(&self, command: &UnitCommand) -> Result<(), Refusal> {
        let binding = self.binding(command.x)?;
        let commands = &self.layout.commands;
        let at = |rva| at(self.memory, rva) as *mut u32;
        let bit = 1u32.checked_shl(u32::from(binding.slot_ordinal)).filter(|bit| *bit <= 0x80).ok_or(Refusal::NoVisionBit)?;
        std::ptr::write_volatile(at(commands.replay_reveal_all), 0);
        let current = std::ptr::read_volatile(at(commands.replay_vision));
        let next = if command.y != 0 { current | bit } else { current & !bit };
        std::ptr::write_volatile(at(commands.replay_vision), next);
        std::ptr::write_volatile(at(commands.local_vision), next & 0xff);
        std::ptr::write_volatile(at(commands.local_vision_shifted), (next & 0xff) << 8);
        Ok(())
    }

    unsafe fn set_explored(&self, command: &UnitCommand) -> Result<(), Refusal> {
        let (memory, layout) = (self.memory, self.layout);
        let binding = self.binding(command.slot as i32)?;
        // The tile flags hold one bit per slot in a byte.
        if binding.slot_ordinal >= 8 {
            return Err(Refusal::NoExploredBit);
        }
        let size_address = bwgame_root(memory, layout).map(|root| root + layout.bwgame.map_width_offset);
        let (Some(width), Some(height), Some(tiles)) = (
            size_address.and_then(|address| memory.u16_at(address).ok()),
            size_address.and_then(|address| memory.u16_at(address + 2).ok()),
            memory.pointer_at(at(memory, layout.map.active_tile_pointer_module_offset), layout.pointer_bytes),
        ) else {
            return Err(Refusal::NoMapTiles);
        };
        let (width, height) = (usize::from(width), usize::from(height));
        let bit = 1u8 << binding.slot_ordinal;
        let (columns, rows) = command::explored_region(width, height, command);
        for row in rows {
            for column in columns.clone() {
                let flags = (tiles + (row * width + column) * ACTIVE_TILE_CELL_BYTES + ACTIVE_TILE_EXPLORED_BYTE) as *mut u8;
                let current = std::ptr::read_volatile(flags);
                std::ptr::write_volatile(flags, if command.type_id != 0 { current & !bit } else { current | bit });
            }
        }
        Ok(())
    }

    unsafe fn add_fog_sprites(&self, pool_base: usize, command: &UnitCommand) -> Result<(), Refusal> {
        let (memory, layout) = (self.memory, self.layout);
        if pool_base == 0 {
            return Err(Refusal::NoUnitTable);
        }
        let capacity = memory.module_u32(layout.cunit.capacity_pointer_rva).unwrap_or(0) as usize;
        let slots = capacity.min(layout.cunit.record_count);
        let units: Vec<usize> =
            command.units.iter().map(|id| unit_record(memory, layout, pool_base, slots, *id).ok_or(Refusal::UnitGone)).collect::<Result<_, _>>()?;
        let seen = std::ptr::read_volatile(at(memory, layout.commands.local_vision) as *const u32) as u8;
        for unit in units {
            crate::fog_sprites::leave(module(memory), layout, unit, seen).ok_or(Refusal::NoFogSpriteRecord)?;
        }
        Ok(())
    }

    unsafe fn set_player_color(&self, command: &UnitCommand) -> Result<(), Refusal> {
        let binding = self.binding(command.x)?;
        let root = bwgame_root(self.memory, self.layout).ok_or(Refusal::NoMatchData)?;
        let bwgame = &self.layout.bwgame;
        let slot = usize::from(binding.slot_ordinal);
        let shades = command.shades.to_le_bytes();
        std::ptr::copy_nonoverlapping(
            shades.as_ptr(),
            (root + bwgame.player_unit_colors_offset + slot * BWGAME_PLAYER_UNIT_COLOR_BYTES) as *mut u8,
            BWGAME_PLAYER_UNIT_COLOR_BYTES,
        );
        std::ptr::write_volatile((root + bwgame.player_color_index_offset + slot) as *mut u8, command.y as u8);
        Ok(())
    }

    unsafe fn set_dat(&self, command: &UnitCommand) -> Result<(), Refusal> {
        bwrapi_engine::check_dat_write(command)?;
        let cell = bwrapi_engine::dat_cell(self.memory, self.layout, 1u64 << command.type_id, command.slot as usize, command.x as usize).map_err(
            |error| match error {
                bwrapi_engine::DatCellError::Rejected => Refusal::DatCell,
                bwrapi_engine::DatCellError::Unavailable => Refusal::NoDatData,
            },
        )?;
        let value = (command.y as u32).to_le_bytes();
        std::ptr::copy_nonoverlapping(value.as_ptr(), cell.address as *mut u8, cell.bytes);
        Ok(())
    }

    unsafe fn set_map(&self, path: &[u8]) -> Result<(), Refusal> {
        use bwrapi_layout::bwgame::BWGAME_MAP_FILE_NAME_BYTES;
        let name = std::str::from_utf8(path).map_err(|_| Refusal::MapPath)?;
        std::fs::File::open(name).map_err(|_| Refusal::MapPath)?;
        let field = bwgame_root(self.memory, self.layout)
            .and_then(|root| root.checked_add(self.layout.bwgame.map_file_name_offset))
            .ok_or(Refusal::NoMatchData)?;
        std::ptr::write_bytes(field as *mut u8, 0, BWGAME_MAP_FILE_NAME_BYTES);
        std::ptr::copy_nonoverlapping(path.as_ptr(), field as *mut u8, path.len());
        crate::lobby::map_set();
        Ok(())
    }

    unsafe fn leave(&self) {
        let (commands, module) = (&self.layout.commands, module(self.memory));
        let code = quit_code(self.memory, self.layout, self.local_player);
        crate::transport::leaving();
        commands.end_game.at(module)(code);
        if code == quit_code::MISSION {
            commands.leave_screen.at(module)();
        }
    }

    unsafe fn set_speed(&self, delay: i32) {
        let commands = &self.layout.commands;
        let delays = if delay < 0 { game_speed::DELAYS_MS } else { [delay as u32; 7] };
        // Official BWAPI 4.4's setLocalSpeedDirect changes only the two delay tables. The game's separately
        // cached turn lengths in frames (turn_frames_milli) stay untouched. Calling recompute_turn_durations
        // here instead would recalculate those per-game turn lengths from the new delay, so a network match
        // where one side runs /speed would send and expect turns on a different frame cadence from the other
        // side and drop it. Keep the game's turn-length table as it is and change only the local frame delays.
        let primary = at(self.memory, self.layout.scalars.game_speed_primary_delays_offset) as *mut u32;
        let alt = at(self.memory, commands.alt_speed_modifiers) as *mut u32;
        for (index, delay) in delays.iter().enumerate() {
            std::ptr::write_volatile(primary.add(index), *delay);
            std::ptr::write_volatile(alt.add(index), delay.wrapping_mul(game_speed::ALT_MULTIPLIER));
        }
    }

    /// Rewrites the local player's decaying action counters so the game's HUD shows `apm`, the value the BWAPI
    /// server computed with its 42 ms-per-frame formula. The game's totals and network state stay untouched.
    unsafe fn set_hud_apm(&self, apm: i32) -> Result<(), Refusal> {
        let actions = &self.layout.actions;
        let slot = slot_binding(self.memory, self.layout, self.local_player)?.slot_index();
        let counter = module(self.memory).checked_add(actions.counter).ok_or(Refusal::NoMatchData)?;
        let width = self.layout.pointer_bytes;
        let node_count = self.memory.word_at(counter + actions.node_count, width).map_err(|_| Refusal::NoMatchData)?;
        if node_count == 0 {
            return Err(Refusal::NoMatchData);
        }
        let node = self.memory.word_at(counter + actions.first_node, width).map_err(|_| Refusal::NoMatchData)?;
        if node == 0 {
            return Err(Refusal::NoMatchData);
        }
        let time = self.memory.u32_at(node + actions.node_time).map_err(|_| Refusal::NoMatchData)?;
        let frame_ms = if self.replay {
            let speed = usize::from(self.memory.module_u8(actions.replay_speed).map_err(|_| Refusal::NoMatchData)?);
            self.memory
                .module_u32(actions.replay_frame_ms.checked_add(speed.checked_mul(4).ok_or(Refusal::NoMatchData)?).ok_or(Refusal::NoMatchData)?)
                .map_err(|_| Refusal::NoMatchData)?
        } else {
            let mode = self.memory.module_u32(actions.frame_ms_mode).map_err(|_| Refusal::NoMatchData)?;
            if mode == 0 {
                frame_delay(self.memory, self.layout).ok_or(Refusal::NoMatchData)?
            } else {
                let offset =
                    actions.mode_frame_ms.checked_add((mode as usize).checked_mul(4).ok_or(Refusal::NoMatchData)?).ok_or(Refusal::NoMatchData)?;
                self.memory.module_u32(offset).map_err(|_| Refusal::NoMatchData)?
            }
        };
        let elapsed = time.wrapping_add(frame_ms);
        let fresh = (-(elapsed as f32 / actions.time_constant_ms)).exp();
        let coverage = (1.0 - fresh).max(actions.least_coverage);
        let denominator = coverage * actions.minutes_per_time_constant;
        // The extra fraction keeps truncation in the game's `weighted / denominator` at the requested integer.
        let weighted = (apm as f32 + 0.25) * denominator;
        let base = counter + actions.weighted + slot * ACTION_KINDS * size_of::<f32>();
        for kind in [ACTION_KIND_ALL, ACTION_KIND_EFFECTIVE] {
            std::ptr::write_volatile((base + kind * size_of::<f32>()) as *mut f32, weighted);
        }
        Ok(())
    }

    unsafe fn play_sound(&self, sound_id: u32, volume: i32) -> Result<(), Refusal> {
        let sound = &self.layout.sound;
        let count = self.memory.word_at(at(self.memory, sound.count), self.layout.pointer_bytes).map_err(|_| Refusal::NoSoundTable)?;
        // The game does not check the id it plays.
        if sound_id as usize >= count {
            return Err(Refusal::NoSuchSound);
        }
        match sound.play.at(module(self.memory))(sound_id, volume as f32 / 100.0, 0, std::ptr::null_mut(), std::ptr::null_mut()) {
            0 => Err(Refusal::SoundNotStarted),
            _ => Ok(()),
        }
    }

    unsafe fn seek_replay(&self, frame: i32) -> Result<(), Refusal> {
        if !self.replay {
            return Err(Refusal::SeekOutsideReplay);
        }
        // The game's timeline does nothing while a pause command holds the game; the replay's pause button leaves it working.
        if self.memory.module_u32(self.layout.scalars.session_paused_offset).is_ok_and(|value| value != 0) {
            return Err(Refusal::SeekPaused);
        }
        let ended = self.at_replay_end();
        self.layout.commands.seek_replay.at(module(self.memory))(frame as u32);
        // At the end the pause button would start the replay over from its first frame; the stop packet lets it run on
        // from where the seek put it.
        if ended {
            self.send_replay_stop(false);
        }
        Ok(())
    }

    /// A replay has its own stop value, which its pause button, a PAUSE command and the end of the replay set.
    unsafe fn stop_replay(&self, stopped: bool) {
        let held = self.memory.module_u32(self.layout.scenario.replay_paused).is_ok_and(|raw| raw != 0);
        if self.replay && held != stopped {
            self.layout.commands.toggle_replay_stop.at(module(self.memory))();
        }
    }

    fn seeking(&self) -> bool {
        let target = self.memory.module_u32(self.layout.scenario.replay_seek_target).ok();
        self.frame().zip(target).is_some_and(|(frame, target)| frame < target)
    }

    fn frame(&self) -> Option<u32> {
        bwgame_root(self.memory, self.layout).and_then(|root| self.memory.u32_at(self.layout.frame_address(root)?).ok())
    }

    unsafe fn send_replay_stop(&self, stopped: bool) {
        let commands = &self.layout.commands;
        let controls = commands.replay_controls.at(module(self.memory))();
        let (Ok(mode), Ok(speed)) = (self.memory.u32_at(controls + self.layout.pointer_bytes), self.memory.module_u32(commands.replay_speed)) else {
            return;
        };
        let mut bytes = [packet::REPLAY_CONTROL, u8::from(stopped), 0, 0, 0, 0, 0, 0, 0, 0];
        bytes[2..6].copy_from_slice(&mode.to_le_bytes());
        bytes[6..10].copy_from_slice(&speed.to_le_bytes());
        enqueue(self.memory, self.layout, &bytes);
    }

    fn at_replay_end(&self) -> bool {
        let replay = &self.layout.replay;
        let last = self.memory.module_u32(replay.header + replay.frames).ok();
        self.frame().zip(last).is_some_and(|(frame, last)| frame >= last)
    }

    unsafe fn move_screen(&self, x: i32, y: i32) -> Result<(), Refusal> {
        let (memory, commands) = (self.memory, &self.layout.commands);
        let (Some(max_x), Some(max_y)) =
            (memory.u32_at(at(memory, commands.screen_max_x)).ok(), memory.u32_at(at(memory, commands.screen_max_y)).ok())
        else {
            return Err(Refusal::NoScreenBounds);
        };
        // The game moves the screen in steps of 8 pixels, within the map.
        let x = (x.max(0) as u32).min(max_x) & !7;
        let y = (y.max(0) as u32).min(max_y) & !7;
        commands.move_screen.at(module(memory))(x, y);
        Ok(())
    }

    unsafe fn print(&self, text: &[u8], from: u32) {
        let terminated = [text, &[0]].concat();
        self.layout.commands.print_text.at(module(self.memory))(terminated.as_ptr(), from, 0);
    }

    unsafe fn send_chat(&self, text: &[u8], allies: bool) -> Result<(), Refusal> {
        let (memory, layout) = (self.memory, self.layout);
        let chat = layout.commands.chat_context;
        let context = memory
            .word_at(at(memory, chat.pointer), layout.pointer_bytes)
            .ok()
            .and_then(|root| ((root as u64 ^ chat.xor_key) as usize).checked_add(chat.offset))
            .and_then(|address| memory.word_at(address, layout.pointer_bytes).ok())
            .filter(|context| *context != 0)
            .ok_or(Refusal::NoChat)?;
        let channel = if allies { chat_channel::ALLIES } else { chat_channel::ALL };
        let mut recipient = GameString {
            data: std::ptr::null(),
            length: channel.len(),
            capacity: GAME_STRING_CALLER_OWNED | GAME_STRING_INLINE_CAPACITY,
            inline_buffer: [0; 16],
        };
        recipient.inline_buffer[..channel.len()].copy_from_slice(channel);
        recipient.data = recipient.inline_buffer.as_ptr();
        let terminated = [text, &[0]].concat();
        let line = GameString {
            data: terminated.as_ptr(),
            length: text.len(),
            capacity: GAME_STRING_CALLER_OWNED | text.len().max(GAME_STRING_INLINE_CAPACITY + 1),
            inline_buffer: [0; 16],
        };
        layout.commands.send_text.at(module(memory))(context, &recipient, &line);
        Ok(())
    }
}

fn quit_code(memory: &InProcessMemory, layout: &Layout, local_player: u8) -> u32 {
    if !in_network_match(memory, layout) {
        return quit_code::MISSION;
    }
    // The victory table, like the other BWGame tables, is indexed by the player's row in the identity table.
    let won = slot_binding(memory, layout, local_player)
        .ok()
        .and_then(|binding| bwgame_root(memory, layout)?.checked_add(layout.bwgame.player_victory_status_offset + binding.slot_index()))
        .and_then(|address| memory.u8_at(address).ok())
        == Some(victory_status::WON);
    if won {
        quit_code::NETWORK_WON
    } else {
        quit_code::NETWORK
    }
}

fn bwgame_root(memory: &InProcessMemory, layout: &Layout) -> Option<usize> {
    let root = (memory.module_word(layout.menu_root.pointer, layout.pointer_bytes).ok()? as u64 ^ layout.menu_root.xor_key) as usize;
    (root != 0).then_some(root)
}

fn read_identities(memory: &InProcessMemory, layout: &Layout) -> Option<Vec<u8>> {
    let mut raw = vec![0; bwrapi_layout::bwgame::PLAYER_IDENTITY_TABLE_BYTES];
    memory.read_module(layout.scalars.player_identity_table_offset, &mut raw).ok()?;
    Some(raw)
}

/// The game slot of a player id, the neutral player and the slots no player holds included.
fn slot_binding(memory: &InProcessMemory, layout: &Layout, player: u8) -> Result<scalars::PlayerSlotBinding, Refusal> {
    let identities = read_identities(memory, layout).and_then(|raw| raw.try_into().ok()).ok_or(Refusal::NoPlayerTable)?;
    let slot = scalars::id_slots(&identities).get(usize::from(player)).copied().flatten().ok_or(Refusal::NoSuchPlayer)?;
    Ok(scalars::PlayerSlotBinding { slot_ordinal: slot, player_id: player })
}

fn control_state(memory: &InProcessMemory, layout: &Layout, local_player: u8) -> Option<bwgame::BwgameCommandControlState> {
    let identities = read_identities(memory, layout)?;
    let bindings = scalars::read_player_slot_bindings(&identities)?;
    let mut raw = vec![0; layout.bwgame.metadata_read_bytes()];
    memory.read_into(bwgame_root(memory, layout)?, &mut raw).ok()?;
    bwgame::read_bwgame_command_control_state(&layout.bwgame, &raw, &bindings, &identities, local_player)
}

pub(crate) fn in_replay(memory: &InProcessMemory, layout: &Layout) -> bool {
    memory.module_u32(layout.scenario.is_replay).ok() == Some(1)
}

pub(crate) fn in_network_match(memory: &InProcessMemory, layout: &Layout) -> bool {
    memory.module_u8(layout.scalars.session_network_in_match_offset).is_ok_and(|value| value != 0)
}

/// The time the game waits per frame at its speed now, as `SET_SPEED` may have changed it.
pub(crate) fn frame_delay(memory: &InProcessMemory, layout: &Layout) -> Option<u32> {
    let speeds = memory.module_word(layout.scalars.game_speed_pointer_offset, layout.pointer_bytes).ok()?;
    let speed = memory.u32_at(speeds + layout.pointer_bytes).ok()? as usize;
    (speed < game_speed::DELAYS_MS.len()).then(|| memory.module_u32(layout.scalars.game_speed_primary_delays_offset + 4 * speed).ok()).flatten()
}

/// The frame time an unchanged game hands its trigger run, whatever `SET_SPEED` made of the speeds: the game speed's
/// own delay, or `ms` while a frame-time mode holds, for no speed change reaches the mode's times.
pub(crate) fn trigger_delay(memory: &InProcessMemory, layout: &Layout, ms: u32) -> u32 {
    let _reads = unsafe { bwrapi_memory::GameThreadReads::enter() };
    if memory.module_u32(layout.actions.frame_ms_mode).ok() != Some(0) {
        return ms;
    }
    memory
        .module_word(layout.scalars.game_speed_pointer_offset, layout.pointer_bytes)
        .ok()
        .and_then(|speeds| memory.u32_at(speeds + layout.pointer_bytes).ok())
        .and_then(|speed| game_speed::DELAYS_MS.get(speed as usize).copied())
        .unwrap_or(ms)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bwrapi_engine::command;

    #[test]
    fn the_game_drains_the_lanes_producers_name_in_order_and_lets_go_of_those_they_are_done_with() {
        let lanes = create_commands().unwrap();
        let pid = std::process::id();
        let (mut first, mut second) = (bwrapi_client::GameCommands::open(pid).unwrap(), bwrapi_client::GameCommands::open(pid).unwrap());
        let stop = |units| UnitCommand { kind: command::command_kind::STOP, units, ..UnitCommand::default() };
        let refuse = || bwrapi_client::WhenFull::Refuse;
        let many: Vec<u64> = (1..=100_000).collect();
        let ids = [
            first.submit(None, &stop(&[1]), refuse).unwrap(),
            first.submit(None, &stop(&many), refuse).unwrap(),
            second.submit(None, &stop(&[2]), refuse).unwrap(),
        ];
        assert!(first.made_lane() && !first.made_lane());
        let mut records = Vec::new();
        lanes.drain(&mut records);
        assert!(records.is_empty(), "a lane runs once the game took it");
        lanes.watch(false);
        assert_eq!(crate::lock(&lanes.held).len(), 3, "the first producer's lane goes once drained");
        lanes.drain(&mut records);
        assert_eq!(records.iter().map(|record| record.id).collect::<Vec<_>>(), ids);
        assert_eq!(records[1].units, many);
        lanes.watch(false);
        assert_eq!(crate::lock(&lanes.held).len(), 2);
        drop(second);
        lanes.watch(false);
        assert_eq!(crate::lock(&lanes.held).len(), 1);
    }

    #[test]
    fn a_shift_click_adds_or_removes_and_an_addition_past_a_full_selection_does_nothing() {
        use command::command_kind::{SELECT, SELECT_ADD, SELECT_REMOVE};
        assert_eq!(changed_selection(SELECT, &[1, 2], &[5, 5, 6]), Some(vec![5, 6]));
        assert_eq!(changed_selection(SELECT_ADD, &[1, 2], &[2, 3]), Some(vec![1, 2, 3]));
        assert_eq!(changed_selection(SELECT_REMOVE, &[1, 2, 3], &[2, 9]), Some(vec![1, 3]));
        assert_eq!(changed_selection(SELECT_REMOVE, &[1], &[1]), Some(vec![]));
        let full: Vec<usize> = (1..=12).collect();
        assert_eq!(changed_selection(SELECT_ADD, &full, &[3]), Some(full.clone()));
        assert_eq!(changed_selection(SELECT_ADD, &full, &[13]), None);
        assert_eq!(changed_selection(SELECT_ADD, &full[..11], &[13, 14]), None);
    }

    #[test]
    fn only_a_selection_of_one_may_hold_a_unit_that_does_not_share() {
        let own = SelectionPlace { hidden: false, shares: true };
        let other = SelectionPlace { hidden: false, shares: false };
        let hidden = SelectionPlace { hidden: true, shares: true };
        assert!(input_makes(&[]));
        assert!(input_makes(&[other]));
        assert!(input_makes(&[own, own]));
        assert!(!input_makes(&[other, own]));
        assert!(!input_makes(&[own, other]));
        assert!(!input_makes(&[hidden]));
        assert!(!input_makes(&[own, hidden]));
    }
}
