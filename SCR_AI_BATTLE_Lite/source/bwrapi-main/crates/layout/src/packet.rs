/// A replay stream record starts with a u32 frame and a u8 body size.
pub const RECORD_HEADER_BYTES: usize = 5;

pub const SAVE: u8 = 0x06;
/// The save command's bytes: its id, a u32 stamp and the name, NUL-padded.
pub const SAVE_BYTES: u8 = 33;
pub const LOAD: u8 = 0x07;
pub const RESTART: u8 = 0x08;
pub const SELECT: u8 = 0x09;
pub const SELECT_ADD: u8 = 0x0a;
pub const DESELECT: u8 = 0x0b;
pub const PLACE: u8 = 0x0c;
pub const VISION: u8 = 0x0d;
pub const ALLIANCE: u8 = 0x0e;
pub const PAUSE: u8 = 0x10;
pub const RESUME: u8 = 0x11;
pub const CHEAT: u8 = 0x12;
/// The replay pause button's packet: the stop byte, then two u32 of the replay controls.
pub const REPLAY_CONTROL: u8 = 0x56;
/// `[LATENCY, setting | LATENCY_SILENT]`: the latency setting every game takes, 0 low to `LATENCY_MAX`; the game says it in chat unless the silent bit is set.
pub const LATENCY: u8 = 0x55;
pub const LATENCY_SILENT: u8 = 0x80;
pub const LATENCY_MAX: u8 = 2;
/// `[TURN_RATE, turns per second]`: 1 to `TURN_RATE_MAX`; the game takes 0 and anything above as its provider's own rate.
pub const TURN_RATE: u8 = 0x5f;
pub const TURN_RATE_MAX: u8 = 24;
/// `[SYNC, record, ...]`: a turn's check of the game state, naming one of the state records the game keeps of its last
/// `SYNC_RECORDS` steps. A turn that runs `SYNC_RECORDS` or more steps after it was sent names a record already
/// overwritten, and its check fails.
pub const SYNC: u8 = 0x37;
pub const SYNC_RECORDS: u8 = 16;
pub const HOTKEY: u8 = 0x13;
/// The hotkey packet's first byte for assigning a group, for recalling it and for adding the selection to it.
pub const HOTKEY_ASSIGN: u8 = 0;
pub const HOTKEY_RECALL: u8 = 1;
pub const HOTKEY_APPEND: u8 = 2;
pub const RIGHT_CLICK: u8 = 0x14;
pub const TARGET_ORDER: u8 = 0x15;
pub const CANCEL_CONSTRUCTION: u8 = 0x18;
pub const CANCEL_MORPH: u8 = 0x19;
pub const STOP: u8 = 0x1a;
pub const CARRIER_STOP: u8 = 0x1b;
pub const REAVER_STOP: u8 = 0x1c;
pub const RETURN_CARGO: u8 = 0x1e;
pub const TRAIN: u8 = 0x1f;
pub const CANCEL_TRAIN: u8 = 0x20;
pub const CLOAK: u8 = 0x21;
pub const DECLOAK: u8 = 0x22;
pub const MORPH: u8 = 0x23;
pub const UNSIEGE: u8 = 0x25;
pub const SIEGE: u8 = 0x26;
pub const TRAIN_FIGHTER: u8 = 0x27;
pub const UNLOAD_ALL: u8 = 0x28;
pub const UNLOAD: u8 = 0x29;
pub const MERGE_ARCHON: u8 = 0x2a;
pub const HOLD_POSITION: u8 = 0x2b;
pub const BURROW: u8 = 0x2c;
pub const UNBURROW: u8 = 0x2d;
pub const LIFT: u8 = 0x2f;
pub const RESEARCH: u8 = 0x30;
pub const CANCEL_RESEARCH: u8 = 0x31;
pub const UPGRADE: u8 = 0x32;
pub const CANCEL_UPGRADE: u8 = 0x33;
pub const CANCEL_ADDON: u8 = 0x34;
pub const MORPH_BUILDING: u8 = 0x35;
pub const STIM_PACK: u8 = 0x36;
/// Lobby commands; not part of the game's command stream, so they have no length. `[id, slot, value]`: the race's
/// value is the race; the slot's is one of `SLOT_TO_*`, and the game takes it only from the host. `[SWAP_SLOTS, from,
/// to]` swaps two slots, from the host only. `[WATCH, team, observer, from]` asks the host to move the sender from its
/// slot `from` to an open observer slot (`observer` 1, team `ANY_TEAM`) or to an open player slot of `team`
/// (`observer` 0).
pub const WATCH: u8 = 0x38;
pub const CHANGE_RACE: u8 = 0x41;
pub const CHANGE_SLOT: u8 = 0x44;
pub const SWAP_SLOTS: u8 = 0x45;
pub const SLOT_TO_COMPUTER: u8 = 0;
pub const SLOT_TO_OPEN: u8 = 1;
pub const SLOT_TO_CLOSED: u8 = 2;
pub const ANY_TEAM: u8 = 0xff;
pub const MINIMAP_PING: u8 = 0x58;
pub const MERGE_DARK_ARCHON: u8 = 0x5a;
/// The chat command: the id, the sending player's byte, then 80 bytes of NUL-terminated text.
pub const CHAT: u8 = 0x5c;
/// The extended unit limits' versions of the right click, targeted order and unload packets, with 4-byte unit ids.
pub const EXTENDED_ORDER_FIRST: u8 = 0x60;
pub const EXTENDED_ORDER_LAST: u8 = 0x62;
pub const SELECT_EXTENDED: u8 = 0x63;
pub const DESELECT_EXTENDED: u8 = 0x65;

/// `[RIGHT_CLICK, x: u16, y: u16, target: u16, marker: u16, queued]`.
pub fn right_click(x: u16, y: u16, target: u16, marker: u16, queued: bool) -> [u8; 10] {
    let mut bytes = [0u8; 10];
    bytes[0] = RIGHT_CLICK;
    bytes[1..3].copy_from_slice(&x.to_le_bytes());
    bytes[3..5].copy_from_slice(&y.to_le_bytes());
    bytes[5..7].copy_from_slice(&target.to_le_bytes());
    bytes[7..9].copy_from_slice(&marker.to_le_bytes());
    bytes[9] = u8::from(queued);
    bytes
}

/// `[TARGET_ORDER, x: u16, y: u16, target: u16, marker: u16, order, queued]`.
pub fn target_order(x: u16, y: u16, target: u16, marker: u16, order: u8, queued: bool) -> [u8; 11] {
    let mut bytes = [0u8; 11];
    bytes[0] = TARGET_ORDER;
    bytes[1..3].copy_from_slice(&x.to_le_bytes());
    bytes[3..5].copy_from_slice(&y.to_le_bytes());
    bytes[5..7].copy_from_slice(&target.to_le_bytes());
    bytes[7..9].copy_from_slice(&marker.to_le_bytes());
    bytes[9] = order;
    bytes[10] = u8::from(queued);
    bytes
}

/// `[UNLOAD, target: u16]`.
pub fn unload(target: u16) -> [u8; 3] {
    let [low, high] = target.to_le_bytes();
    [UNLOAD, low, high]
}

/// `CANCEL_TRAIN`'s slot byte for the last unit of the queue.
pub const CANCEL_TRAIN_LAST: u8 = 0xfe;

/// Command ids that have a fixed size, with their bytes, the id included.
#[rustfmt::skip]
const FIXED_BYTES: &[(u8, u8)] = &[
    (0x05, 1),
    (SAVE, SAVE_BYTES),
    (LOAD, 33),
    (RESTART, 1),
    (PLACE, 8),
    (VISION, 3),
    (ALLIANCE, 5),
    (0x0f, 2),
    (PAUSE, 1),
    (RESUME, 1),
    (CHEAT, 5),
    (HOTKEY, 3),
    (RIGHT_CLICK, 10),
    (TARGET_ORDER, 11),
    (CANCEL_CONSTRUCTION, 1),
    (CANCEL_MORPH, 1),
    (STOP, 2),
    (CARRIER_STOP, 1),
    (REAVER_STOP, 1),
    (0x1d, 1),
    (RETURN_CARGO, 2),
    (TRAIN, 3),
    (CANCEL_TRAIN, 3),
    (CLOAK, 2),
    (DECLOAK, 2),
    (MORPH, 3),
    (0x24, 1),
    (UNSIEGE, 2),
    (SIEGE, 2),
    (TRAIN_FIGHTER, 1),
    (UNLOAD_ALL, 2),
    (UNLOAD, 3),
    (MERGE_ARCHON, 1),
    (HOLD_POSITION, 2),
    (BURROW, 2),
    (UNBURROW, 2),
    (0x2e, 1),
    (LIFT, 5),
    (RESEARCH, 2),
    (CANCEL_RESEARCH, 1),
    (UPGRADE, 2),
    (CANCEL_UPGRADE, 1),
    (CANCEL_ADDON, 1),
    (MORPH_BUILDING, 3),
    (STIM_PACK, 1),
    (SYNC, 7),
    (LATENCY, 2),
    (0x56, 10),
    (0x57, 2),
    (MINIMAP_PING, 5),
    (MERGE_DARK_ARCHON, 1),
    (CHAT, 82),
    (0x5d, 5),
    (TURN_RATE, 2),
    (EXTENDED_ORDER_FIRST, 12),
    (0x61, 13),
    (EXTENDED_ORDER_LAST, 5),
    (0x66, 4),
];

const TABLE_LEN: usize = 0x67;

const COMMAND_BYTES: [u8; TABLE_LEN] = {
    let mut table = [0u8; TABLE_LEN];
    let mut index = 0;
    while index < FIXED_BYTES.len() {
        table[FIXED_BYTES[index].0 as usize] = FIXED_BYTES[index].1;
        index += 1;
    }
    table
};

/// Bytes of a command in the game's command stream, the id included; the selection kinds count their units in `second`.
pub fn command_length(id: u8, second: u8) -> Option<usize> {
    let length = match id {
        SELECT..=DESELECT => 2 + usize::from(second) * 2,
        SELECT_EXTENDED..=DESELECT_EXTENDED => 2 + usize::from(second) * 4,
        _ => usize::from(*COMMAND_BYTES.get(usize::from(id))?),
    };
    (length != 0).then_some(length)
}
