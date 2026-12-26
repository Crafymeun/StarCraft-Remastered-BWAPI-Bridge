//! Function-pointer slots in game-written memory (the chat dialog's event handler, the renderer's and the input object's vtable pointers, the dialog layer's update) replaced with handlers of this DLL.

use std::cell::UnsafeCell;
use std::marker::PhantomData;
use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{
    AtomicUsize,
    Ordering::{Acquire, Release},
};

use bwrapi_layout::function::{at, Convention};
use bwrapi_layout::{read_pointer, Cdecl, ChatLayout, Entry, Layout};
use bwrapi_memory::{InProcessMemory, ProcessMemory, ProcessMemoryExt};

use crate::chat::{capturing, chat_kind, push, typed_line, ChatLine};
use crate::hook;

#[derive(Clone, Copy)]
pub(crate) struct Slot {
    find: fn(&InProcessMemory, &Layout) -> Option<usize>,
    /// The value the slot must hold in place of the game's own value `current`: a handler address, or a vtable copy built
    /// from the vtable the slot points at.
    hook: fn(usize) -> usize,
}

pub(crate) fn sync(memory: &InProcessMemory, layout: &Layout, slots: &[Slot]) {
    for slot in slots {
        fit(slot, memory, layout);
    }
}

/// Puts this module's value in the slot when the slot holds the game's own, a value in the game's image: the game wrote it
/// anew. Any other value is this module's, or another program's put over it, which may hold this module's as its own
/// original: taking that one as the original would make the two call each other. So a hook's original is always the game's.
pub(crate) fn fit(slot: &Slot, memory: &InProcessMemory, layout: &Layout) {
    let Some(address) = (slot.find)(memory, layout) else { return };
    let Some(current) = memory.word_at(address, layout.pointer_bytes).ok() else { return };
    let module = memory.main_module();
    if current.checked_sub(module.base_address).is_none_or(|offset| offset >= module.size) {
        return;
    }
    let hook = (slot.hook)(current);
    if current == hook {
        return;
    }
    unsafe { write_word(address, hook, layout.pointer_bytes) };
}

/// # Safety
/// `address` holds `width` readable bytes, 4 or 8.
pub(crate) unsafe fn read_word(address: usize, width: usize) -> usize {
    match width {
        4 => std::ptr::read_unaligned(address as *const u32) as usize,
        _ => std::ptr::read_unaligned(address as *const u64) as usize,
    }
}

/// # Safety
/// `address` holds `width` writable bytes, 4 or 8.
pub(crate) unsafe fn write_word(address: usize, value: usize, width: usize) {
    match width {
        4 => std::ptr::write_unaligned(address as *mut u32, value as u32),
        _ => std::ptr::write_unaligned(address as *mut u64, value as u64),
    }
}

/// Names the convention, arguments and result without owning any of them, so the hook cell stays `Send` and `Sync`.
type Signature<C, A, R> = fn() -> (C, A, R);

/// The game function a hook took the place of, for the hook to call on.
pub(crate) struct Original<C, A, R> {
    address: AtomicUsize,
    signature: PhantomData<Signature<C, A, R>>,
}

impl<C, A, R> Original<C, A, R> {
    pub(crate) const fn new() -> Self {
        Self { address: AtomicUsize::new(0), signature: PhantomData }
    }

    pub(crate) fn store(&self, address: usize) {
        self.address.store(address, Release);
    }

    pub(crate) fn address(&self) -> usize {
        self.address.load(Acquire)
    }

    pub(crate) fn cell(&self) -> &AtomicUsize {
        &self.address
    }
}

impl<C: Convention<A, R>, A, R> Original<C, A, R> {
    /// # Safety
    /// A function was stored.
    pub(crate) unsafe fn function(&self) -> C::Pointer {
        unsafe { at::<C, A, R>(self.address()) }
    }
}

const VTABLE_CAPACITY: usize = 64;

/// A copy of an object's vtable with one entry replaced, kept in two tables built in turn: an object that still holds the
/// copy before the shown one keeps reading it intact while the next is built.
pub(crate) struct VtableCopy<C, A, R> {
    tables: [UnsafeCell<[u64; VTABLE_CAPACITY]>; 2],
    shown: AtomicUsize,
    source: AtomicUsize,
    original: Original<C, A, R>,
}

unsafe impl<C, A, R> Sync for VtableCopy<C, A, R> {}

impl<C: Convention<A, R>, A, R> VtableCopy<C, A, R> {
    pub(crate) const fn new() -> Self {
        Self {
            tables: [UnsafeCell::new([0; VTABLE_CAPACITY]), UnsafeCell::new([0; VTABLE_CAPACITY])],
            shown: AtomicUsize::new(0),
            source: AtomicUsize::new(0),
            original: Original::new(),
        }
    }

    /// The vtable pointer the object should hold: `current` is the one it holds. A copy is built from `entries` entries of
    /// the vtable `current` points at, with entry `replaced` set to `handler`.
    pub(crate) fn fit(
        &self,
        memory: &InProcessMemory,
        layout: &Layout,
        current: usize,
        entries: usize,
        replaced: Entry<C, A, R>,
        handler: usize,
    ) -> usize {
        let replaced = replaced.index;
        let width = layout.pointer_bytes;
        let vtable = |index: usize| self.tables[index].get() as usize + width;
        if current == vtable(0) || current == vtable(1) {
            return current;
        }
        let Some(start) = current.checked_sub(width) else { return current };
        let shown = self.shown.load(Acquire);
        if current == self.source.load(Acquire) {
            return vtable(shown);
        }
        let next = shown ^ 1;
        let bytes = (entries.min(VTABLE_CAPACITY - 1) + 1) * width;
        let mut raw = [0u8; VTABLE_CAPACITY * 8];
        if memory.read_into(start, &mut raw[..bytes]).is_err() {
            return current;
        }
        let entry = vtable(next) + replaced * width;
        unsafe {
            std::ptr::copy_nonoverlapping(raw.as_ptr(), self.tables[next].get().cast::<u8>(), bytes);
            write_word(entry, handler, width);
        }
        self.original.store(read_pointer(&raw, (replaced + 1) * width, width).unwrap_or(0));
        self.source.store(current, Release);
        self.shown.store(next, Release);
        vtable(next)
    }

    /// The replaced entry's function in the vtable the last copy was built from.
    ///
    /// # Safety
    /// A copy was built.
    pub(crate) unsafe fn original(&self) -> C::Pointer {
        unsafe { self.original.function() }
    }

    /// The vtable the last copy was built from; 0 before the first.
    pub(crate) fn source(&self) -> usize {
        self.source.load(Acquire)
    }
}

/// The game writes this slot again when it sets its layers up for a match, so the render hook also fits it on every screen update.
pub(crate) const LAYER_UPDATE: Slot = Slot { find: crate::scene::layer_update_slot, hook: crate::scene::layer_update };

pub(crate) static TABLE: [Slot; 4] = [
    Slot { find: chat_event_slot, hook: chat_hook },
    Slot { find: crate::draw::renderer_slot, hook: crate::draw::renderer_vtable },
    Slot { find: crate::mouse::object_slot, hook: crate::mouse::vtable },
    LAYER_UPDATE,
];

static CHAT_ORIGINAL: Original<Cdecl, (usize, usize), u32> = Original::new();

fn chat_hook(current: usize) -> usize {
    CHAT_ORIGINAL.store(current);
    chat_event as *const () as usize
}

/// The dialog global is null outside a match, so the entry is skipped there.
fn chat_event_slot(memory: &InProcessMemory, layout: &Layout) -> Option<usize> {
    let dialog = memory.module_pointer(layout.chat.dialog, layout.pointer_bytes)?;
    dialog.checked_add(layout.dialogs.control_event.offset)
}

unsafe extern "C" fn chat_event(dialog: usize, event: usize) -> u32 {
    let taken = hook::game_state()
        .is_some_and(|(memory, layout)| panic::catch_unwind(AssertUnwindSafe(|| takes_enter_line(memory, layout, dialog, event))).unwrap_or(false));
    if taken {
        return 1;
    }
    unsafe { CHAT_ORIGINAL.function()(dialog, event) }
}

/// The game's handler clears the box only after it sends, so the line is read before the game's function runs.
fn takes_enter_line(memory: &InProcessMemory, layout: &Layout, dialog: usize, event: usize) -> bool {
    let chat = &layout.chat;
    if !capturing() || !is_enter(memory, chat, event) {
        return false;
    }
    let Some(text) = typed_line(memory, layout, chat) else { return false };
    if text.is_empty() {
        return false;
    }
    crate::bwapi::note_window_command(&text);
    push(ChatLine { kind: chat_kind::SENT, player: u32::MAX, text });
    // Send 0 drops the line, the way Escape does.
    unsafe { chat.close.at(memory.main_module().base_address)(dialog, event, 0) };
    true
}

const CARRIAGE_RETURN: u16 = 0x0d;
const LINE_FEED: u16 = 0x0a;

fn is_enter(memory: &InProcessMemory, chat: &ChatLayout, event: usize) -> bool {
    let field = |offset: usize| event.checked_add(offset).and_then(|at| memory.u16_at(at).ok());
    field(chat.event_kind) == Some(chat.event_kind_char) && matches!(field(chat.event_key), Some(CARRIAGE_RETURN) | Some(LINE_FEED))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bwrapi_layout::Cdecl;
    use bwrapi_memory::ProcessModule;
    use std::fmt::Debug;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const HOOK: usize = 0x1000;
    const GAME_IMAGE: ProcessModule = ProcessModule { base_address: 0x2000, size: 0x2000 };
    const FIRST_GAME_FUNCTION: usize = 0x2000;
    const REBUILT_GAME_FUNCTION: usize = 0x3000;
    const FOREIGN_HOOK: usize = 0x9000;

    static SLOT: AtomicUsize = AtomicUsize::new(0);
    static SAVED: AtomicUsize = AtomicUsize::new(0);

    fn hook(current: usize) -> usize {
        SAVED.store(current, Ordering::Relaxed);
        HOOK
    }

    fn found(_: &InProcessMemory, _: &Layout) -> Option<usize> {
        let address = SLOT.load(Ordering::Relaxed);
        (address != 0).then_some(address)
    }

    fn memory() -> InProcessMemory {
        InProcessMemory::with_module(ProcessModule { base_address: 0, size: usize::MAX })
    }

    fn fits_pointers_of<Word: TryFrom<usize> + Copy + PartialEq + Debug>(layout: &Layout)
    where
        Word::Error: Debug,
    {
        let word = |value: usize| Word::try_from(value).unwrap();
        let slot = Slot { find: found, hook };
        let memory = InProcessMemory::with_module(GAME_IMAGE);
        let sync = || sync(&memory, layout, std::slice::from_ref(&slot));
        let mut cell = word(FIRST_GAME_FUNCTION);
        SLOT.store(std::ptr::addr_of_mut!(cell) as usize, Ordering::Relaxed);

        sync();
        assert_eq!(cell, word(HOOK));
        assert_eq!(SAVED.load(Ordering::Relaxed), FIRST_GAME_FUNCTION);

        sync();
        assert_eq!(cell, word(HOOK));
        assert_eq!(SAVED.load(Ordering::Relaxed), FIRST_GAME_FUNCTION);

        cell = word(FOREIGN_HOOK);
        sync();
        assert_eq!(cell, word(FOREIGN_HOOK), "a hook put over this module's is left in place");
        assert_eq!(SAVED.load(Ordering::Relaxed), FIRST_GAME_FUNCTION, "and is never taken as the original");

        cell = word(0);
        sync();
        assert_eq!(cell, word(0));

        cell = word(REBUILT_GAME_FUNCTION);
        sync();
        assert_eq!(cell, word(HOOK));
        assert_eq!(SAVED.load(Ordering::Relaxed), REBUILT_GAME_FUNCTION);

        SLOT.store(0, Ordering::Relaxed);
        cell = word(FIRST_GAME_FUNCTION);
        sync();
        assert_eq!(cell, word(FIRST_GAME_FUNCTION));
        assert_eq!(SAVED.load(Ordering::Relaxed), REBUILT_GAME_FUNCTION);
    }

    #[test]
    fn fitting_saves_the_game_function_installs_and_keeps_the_hook() {
        fits_pointers_of::<u64>(&Layout::X64);
        fits_pointers_of::<u32>(&Layout::X86);
    }

    const ENTRIES: usize = 6;
    const REPLACED: usize = 2;

    fn vtable_of<Word: TryFrom<usize> + Copy>(first_function: usize) -> [Word; ENTRIES + 1]
    where
        Word::Error: Debug,
    {
        std::array::from_fn(|index| Word::try_from(if index == 0 { 0xaaaa } else { first_function + index }).unwrap())
    }

    fn copy_follows_the_vtable_it_was_built_from<Word: TryFrom<usize> + Copy>(layout: &Layout)
    where
        Word::Error: Debug,
    {
        let width = layout.pointer_bytes;
        let copy = VtableCopy::<Cdecl, (), ()>::new();
        let (first, second): ([Word; ENTRIES + 1], [Word; ENTRIES + 1]) = (vtable_of(0x100), vtable_of(0x200));
        let at = |table: &[Word; ENTRIES + 1]| table.as_ptr() as usize + width;
        let entry = |vtable: usize, index: usize| unsafe { read_word(vtable + index * width, width) };
        let fit = |current: usize| copy.fit(&memory(), layout, current, ENTRIES, bwrapi_layout::entry(REPLACED), HOOK);

        let shown = fit(at(&first));
        assert_eq!(copy.source(), at(&first));
        assert_eq!(unsafe { copy.original() } as usize, 0x100 + REPLACED + 1);
        assert_eq!(entry(shown, REPLACED), HOOK);
        assert_eq!(entry(shown, REPLACED + 1), 0x100 + REPLACED + 2);
        assert_eq!(fit(at(&first)), shown);
        assert_eq!(fit(shown), shown);

        let held: Vec<usize> = (0..ENTRIES).map(|index| entry(shown, index)).collect();
        let rebuilt = fit(at(&second));
        assert_ne!(rebuilt, shown);
        assert_eq!(copy.source(), at(&second));
        assert_eq!(unsafe { copy.original() } as usize, 0x200 + REPLACED + 1);
        assert_eq!(entry(rebuilt, REPLACED), HOOK);
        assert_eq!((0..ENTRIES).map(|index| entry(shown, index)).collect::<Vec<_>>(), held);
        assert_eq!(fit(shown), shown);
        assert_eq!(fit(at(&second)), rebuilt);
        assert_eq!(fit(0), 0);
    }

    #[test]
    fn a_rebuilt_copy_leaves_the_previous_one_intact() {
        copy_follows_the_vtable_it_was_built_from::<u64>(&Layout::X64);
        copy_follows_the_vtable_it_was_built_from::<u32>(&Layout::X86);
    }
}
