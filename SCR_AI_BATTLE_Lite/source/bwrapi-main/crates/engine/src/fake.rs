use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use bwrapi_layout::CunitLayout;
pub use bwrapi_layout::Layout;
use bwrapi_memory::{MemoryError, MemoryResult, ProcessMemory, ProcessModule};

pub const MODULE_BASE: usize = 0x1000_0000;

pub struct FakeMemory {
    pub module: ProcessModule,
    ranges: Mutex<Vec<(usize, Vec<u8>)>>,
    pub reads: Mutex<Vec<(usize, usize)>>,
    alive: AtomicBool,
}

pub fn each_layout(case: impl Fn(&'static Layout)) {
    for layout in Layout::SUPPORTED {
        case(layout);
    }
}

pub fn encode_pointer(layout: &Layout, value: usize) -> Vec<u8> {
    let bytes = (value as u64).to_le_bytes();
    assert!(bytes[layout.pointer_bytes..].iter().all(|byte| *byte == 0), "{value:#x} does not fit a {}-byte pointer", layout.pointer_bytes);
    bytes[..layout.pointer_bytes].to_vec()
}

impl FakeMemory {
    pub fn new(layout: &Layout) -> Self {
        Self {
            module: ProcessModule { base_address: MODULE_BASE, size: layout.module_size as usize },
            ranges: Mutex::new(vec![(MODULE_BASE, module_header(layout))]),
            reads: Mutex::new(Vec::new()),
            alive: AtomicBool::new(true),
        }
    }

    pub fn put(&self, address: usize, bytes: &[u8]) {
        self.ranges.lock().unwrap().push((address, bytes.to_vec()));
    }

    pub fn put_module(&self, rva: usize, bytes: &[u8]) {
        self.put(MODULE_BASE + rva, bytes);
    }

    pub fn patch(&self, address: usize, bytes: &[u8]) {
        let mut ranges = self.ranges.lock().unwrap();
        let (base, data) = ranges
            .iter_mut()
            .rev()
            .find(|(base, data)| address >= *base && address.checked_add(bytes.len()).is_some_and(|end| end <= base + data.len()))
            .expect("patch inside a range");
        let at = address - *base;
        data[at..at + bytes.len()].copy_from_slice(bytes);
    }

    pub fn read_exact(&self, address: usize, size: usize) -> MemoryResult<Vec<u8>> {
        self.reads.lock().unwrap().push((address, size));
        let ranges = self.ranges.lock().unwrap();
        ranges
            .iter()
            .rev()
            .find(|(base, data)| address >= *base && address.checked_add(size).is_some_and(|end| end <= base + data.len()))
            .map(|(base, data)| data[address - base..address - base + size].to_vec())
            .ok_or(MemoryError::ReadFailed { address, size, code: 0 })
    }

    pub fn reads_in(&self, start: usize, len: usize) -> usize {
        self.reads.lock().unwrap().iter().filter(|(address, _)| (start..start + len).contains(address)).count()
    }

    pub fn kill(&self) {
        self.alive.store(false, Ordering::Relaxed);
    }
}

impl ProcessMemory for FakeMemory {
    fn main_module(&self) -> ProcessModule {
        self.module
    }

    fn read_into(&self, address: usize, buffer: &mut [u8]) -> MemoryResult<()> {
        let bytes = self.read_exact(address, buffer.len())?;
        buffer.copy_from_slice(&bytes);
        Ok(())
    }

    fn is_alive(&self) -> MemoryResult<bool> {
        Ok(self.alive.load(Ordering::Relaxed))
    }
}

pub struct Shared(pub std::sync::Arc<FakeMemory>);

impl ProcessMemory for Shared {
    fn main_module(&self) -> ProcessModule {
        self.0.main_module()
    }
    fn read_into(&self, address: usize, buffer: &mut [u8]) -> MemoryResult<()> {
        self.0.read_into(address, buffer)
    }
    fn is_alive(&self) -> MemoryResult<bool> {
        self.0.is_alive()
    }
}

pub const ROOT: usize = 0x2000_0000;
const LIVE_PLAYER_TABLE: usize = 0x5800_0000;

/// Whether a live player table can be placed for the layout: the game's key puts an x64 table where a 32-bit process cannot address it.
pub fn live_player_table_fits(layout: &Layout) -> bool {
    layout.pointer_bytes <= std::mem::size_of::<usize>()
}

/// The live player table with one row per slot of the given types.
pub fn put_live_player_table(layout: &Layout, memory: &FakeMemory, types: &[u8]) {
    use bwrapi_layout::bwgame::{LOBBY_TABLE_BYTES, PLAYER_IDENTITY_ENTRY_STRIDE, PLAYER_IDENTITY_TYPE_OFFSET};
    assert!(live_player_table_fits(layout));
    let width = layout.pointer_bytes;
    let mask = u64::MAX >> (64 - width * 8);
    let lobby = layout.lobby_races;
    memory.put_module(lobby.live_subtrahend, &0u64.to_le_bytes()[..width]);
    memory.put_module(lobby.live_pointer, &((LIVE_PLAYER_TABLE as u64 ^ lobby.live_key) & mask).to_le_bytes()[..width]);
    let mut raw = vec![0u8; LOBBY_TABLE_BYTES];
    for (slot, kind) in types.iter().enumerate() {
        raw[slot * PLAYER_IDENTITY_ENTRY_STRIDE + PLAYER_IDENTITY_TYPE_OFFSET] = *kind;
    }
    memory.put(LIVE_PLAYER_TABLE, &raw);
}
pub const POOL: usize = 0x3000_0000;
/// Unmapped: a unit needs a sprite to be alive, and its render read then reads nothing.
const UNIT_SPRITE: usize = 0xf000_0000;

pub fn in_game(layout: &Layout, slots: usize) -> std::sync::Arc<FakeMemory> {
    let memory = FakeMemory::new(layout);
    write_in_game_image(layout, MODULE_BASE, ROOT, POOL, slots, &mut |address, bytes| memory.put(address, bytes));
    std::sync::Arc::new(memory)
}

fn module_header(layout: &Layout) -> Vec<u8> {
    let mut header = vec![0u8; 0x90];
    header[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
    header[0x88..0x8C].copy_from_slice(&layout.build_timestamp.to_le_bytes());
    header
}

#[derive(Clone, Copy)]
pub struct FakeUnit {
    pub unit_type: u16,
    pub owner: u8,
    pub x: i16,
    pub y: i16,
    pub uniqueness: u8,
}

pub fn put_unit(layout: &Layout, memory: &FakeMemory, slot: usize, unit: FakeUnit) {
    write_unit(layout, POOL, slot, unit, &mut |address, bytes| memory.patch(address, bytes));
}

pub(crate) fn write_in_game_image(layout: &Layout, module_base: usize, root: usize, pool: usize, slots: usize, write: &mut dyn FnMut(usize, &[u8])) {
    write(module_base, &module_header(layout));
    write(module_base + layout.scalars.session_is_in_game_offset, &1u32.to_le_bytes());
    write(module_base + layout.stage.loop_running, &[1]);
    write(module_base + layout.scenario.is_replay, &0u32.to_le_bytes());
    write(module_base + layout.menu_root.pointer, &encode_pointer(layout, (root as u64 ^ layout.menu_root.xor_key) as usize));
    write(root, &vec![0; layout.bwgame.read_bytes()]);
    let cunit = &layout.cunit;
    write(module_base + cunit.array_pointer_rva, &encode_pointer(layout, pool + cunit.selection_ptr_adjustment));
    write(module_base + cunit.capacity_pointer_rva, &(slots as u32).to_le_bytes());
    write(pool, &vec![0; slots * cunit.record_stride]);
}

pub(crate) fn write_unit(layout: &Layout, pool: usize, slot: usize, unit: FakeUnit, write: &mut dyn FnMut(usize, &[u8])) {
    let FakeUnit { unit_type, owner, x, y, uniqueness } = unit;
    let c: &CunitLayout = &layout.cunit;
    let at = pool + slot * c.record_stride;
    write(at + c.type_offset, &unit_type.to_le_bytes());
    write(at + c.owner_offset, &[owner]);
    write(at + c.position_x_offset, &x.to_le_bytes());
    write(at + c.position_y_offset, &y.to_le_bytes());
    write(at + c.hit_points_offset, &(40 * 256i32).to_le_bytes());
    write(at + c.order_offset, &[3]);
    write(at + c.sprite_ptr_offset, &encode_pointer(layout, UNIT_SPRITE));
    write(at + c.uniqueness_identifier_offset, &[uniqueness]);
    for entry in 0..5 {
        write(at + c.build_queue_type_offset + entry * 2, &228u16.to_le_bytes());
    }
}

#[cfg(test)]
pub(crate) fn engine(memory: &std::sync::Arc<FakeMemory>, sources: u64) -> crate::Engine {
    let mut engine = crate::Engine::with_memory(Box::new(Shared(std::sync::Arc::clone(memory)))).unwrap();
    engine.subscribe(sources);
    engine
}

#[cfg(test)]
pub(crate) fn record(frame: u32, body: &[u8]) -> Vec<u8> {
    let mut record = frame.to_le_bytes().to_vec();
    record.push(body.len() as u8);
    record.extend_from_slice(body);
    record
}
