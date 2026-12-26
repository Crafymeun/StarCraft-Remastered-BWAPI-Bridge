//! The game's open menu screens (glue dialogs) and their controls, read from the game's memory.

use crate::decode::text::decode;
use bwrapi_layout::dialogs::control::{
    FLAG_DISABLED, FLAG_VISIBLE, KIND_BUTTON, KIND_CHECKBOX, KIND_COMBO_BOX, KIND_DEFAULT_BUTTON, KIND_LIGHT_UP_BUTTON, KIND_LIST_BOX, KIND_OPTION,
};
use bwrapi_layout::Layout;
use bwrapi_memory::{ProcessMemory, ProcessMemoryExt};

const WALK_LIMIT: usize = 512;

pub struct Menu<'a, M: ProcessMemory + ?Sized> {
    memory: &'a M,
    layout: &'a Layout,
}

impl<M: ProcessMemory + ?Sized> Clone for Menu<'_, M> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<M: ProcessMemory + ?Sized> Copy for Menu<'_, M> {}

pub struct Controls<'m, 'a, M: ProcessMemory + ?Sized> {
    menu: &'m Menu<'a, M>,
    next: Option<usize>,
    walked: usize,
}

impl<M: ProcessMemory + ?Sized> Iterator for Controls<'_, '_, M> {
    type Item = usize;

    fn next(&mut self) -> Option<usize> {
        if self.walked >= WALK_LIMIT {
            return None;
        }
        let control = self.next?;
        self.walked += 1;
        self.next = self.menu.pointer(control + self.menu.layout.dialogs.control_next);
        Some(control)
    }
}

impl<'a, M: ProcessMemory + ?Sized> Menu<'a, M> {
    pub fn new(memory: &'a M, layout: &'a Layout) -> Self {
        Self { memory, layout }
    }

    fn width(&self) -> usize {
        self.layout.pointer_bytes
    }

    pub fn pointer(&self, address: usize) -> Option<usize> {
        self.memory.pointer_at(address, self.width())
    }

    /// The open screens, newest first as the game links them.
    pub fn list(&self) -> Vec<usize> {
        let layout = &self.layout.dialogs;
        let mut found = Vec::new();
        let mut next = self.memory.main_module().range_address(layout.first_dialog, self.width()).and_then(|at| self.pointer(at));
        while let Some(dialog) = next {
            if found.len() >= WALK_LIMIT {
                break;
            }
            found.push(dialog);
            next = self.pointer(dialog + layout.control_next);
        }
        found
    }

    pub fn controls(&self, dialog: usize) -> Controls<'_, 'a, M> {
        Controls { menu: self, next: self.pointer(dialog + self.layout.dialogs.dialog_first_control), walked: 0 }
    }

    pub fn find(&self, name: &str) -> Option<usize> {
        self.list().into_iter().find(|dialog| self.name(*dialog).eq_ignore_ascii_case(name))
    }

    pub fn id(&self, control: usize) -> Option<i16> {
        self.memory.u16_at(control + self.layout.dialogs.control_id).ok().map(|id| id as i16)
    }

    pub fn child(&self, dialog: usize, id: i16) -> Option<usize> {
        for control in self.controls(dialog) {
            if self.id(control)? == id {
                return Some(control);
            }
        }
        None
    }

    pub fn is_live(&self, control: usize) -> bool {
        self.list().into_iter().any(|dialog| dialog == control || self.controls(dialog).any(|child| child == control))
    }

    /// The longest text among the controls, leaving out the button with id `skip` and picture file names.
    pub fn message(&self, dialog: usize, skip: i16) -> String {
        let mut best = String::new();
        for control in self.controls(dialog) {
            if self.id(control) != Some(skip) {
                let text: String = self.name(control).chars().filter(|c| !c.is_control() || *c == '\n').collect();
                let text = text.trim();
                let picture = text.contains('\\') || text.contains('/') || text.to_ascii_lowercase().ends_with(".dds");
                if !picture && text.chars().count() > best.chars().count() {
                    best = text.to_owned();
                }
            }
        }
        best
    }

    fn text_bytes(&self, address: usize) -> Vec<u8> {
        self.pointer(address).map_or_else(Vec::new, |text| self.memory.c_string_at(text))
    }

    pub fn name(&self, control: usize) -> String {
        decode(&self.text_bytes(control + self.layout.dialogs.control_text)).into_owned()
    }

    pub fn is_disabled(&self, control: usize) -> bool {
        self.memory.u32_at(control + self.layout.dialogs.control_flags2).is_ok_and(|flags| flags & FLAG_DISABLED != 0)
    }

    pub fn is_visible(&self, control: usize) -> bool {
        self.memory.u32_at(control + self.layout.dialogs.control_flags).is_ok_and(|flags| flags & FLAG_VISIBLE != 0)
    }

    pub fn handler(&self, control: usize) -> Option<usize> {
        self.pointer(control + self.layout.dialogs.control_event.offset)
    }

    /// The middle of the control's area, in the screen's pixels.
    pub fn center(&self, control: usize) -> (i16, i16) {
        let area = control + self.layout.dialogs.control_area;
        let read = |index: usize| self.memory.u16_at(area + 2 * index).unwrap_or(0) as i16;
        ((read(0) + read(2)) / 2, (read(1) + read(3)) / 2)
    }

    /// Whether `control` is one of the controls a click presses: a button, an option or a check box.
    pub fn is_pressable(&self, control: usize) -> bool {
        matches!(
            self.memory.u16_at(control + self.layout.dialogs.control_type),
            Ok(KIND_DEFAULT_BUTTON | KIND_BUTTON | KIND_OPTION | KIND_CHECKBOX | KIND_LIGHT_UP_BUTTON)
        )
    }

    /// Whether `control` is a list box or a combo box, the controls whose entries `count` and `entry_text` read.
    pub fn has_entries(&self, control: usize) -> bool {
        matches!(self.memory.u16_at(control + self.layout.dialogs.control_type), Ok(KIND_LIST_BOX | KIND_COMBO_BOX))
    }

    pub fn count(&self, list: usize) -> usize {
        self.memory.u8_at(list + self.layout.dialogs.list_entries).map_or(0, usize::from)
    }

    pub fn selected(&self, list: usize) -> usize {
        self.memory.u8_at(list + self.layout.dialogs.list_selected).map_or(0, usize::from)
    }

    pub fn entry_text(&self, list: usize, index: usize) -> String {
        decode(&self.entry_bytes(list, index)).into_owned()
    }

    fn entry_bytes(&self, list: usize, index: usize) -> Vec<u8> {
        let Some(strings) = self.pointer(list + self.layout.dialogs.list_entry_strings) else { return Vec::new() };
        self.text_bytes(strings + index * self.width())
    }

    pub fn entry_value(&self, list: usize, index: usize) -> u32 {
        let Some(data) = self.pointer(list + self.layout.dialogs.list_entry_data) else { return 0 };
        self.memory.u32_at(data + index * 4).unwrap_or(0)
    }

    pub fn find_entry(&self, list: usize, text: &str) -> Option<usize> {
        (0..self.count(list)).find(|index| self.entry_text(list, *index).eq_ignore_ascii_case(text))
    }

    /// An entry of the game list shows the game's name, then a control character and the players in it.
    pub fn find_game(&self, list: usize, name: &str) -> Option<usize> {
        (0..self.count(list)).find(|index| game_name(&self.entry_text(list, *index)).eq_ignore_ascii_case(name))
    }

    /// The providers the open connection screen lists, in its order: the provider id and the name its entry shows.
    pub fn providers(&self) -> Vec<(u32, String)> {
        let layout = &self.layout.connection;
        let Some(screen) = self.memory.main_module().range_address(layout.screen, self.width()).and_then(|at| self.pointer(at)) else {
            return Vec::new();
        };
        let ring = screen + layout.providers;
        let mut found = Vec::new();
        let mut next = self.pointer(ring + layout.provider_next);
        while let Some(node) = next.filter(|node| *node != ring && found.len() < WALK_LIMIT) {
            let Ok(id) = self.memory.u32_at(node + layout.provider_id) else { break };
            let length = self.pointer(node + layout.provider_name_length).unwrap_or(0);
            let name = self.pointer(node + layout.provider_name).and_then(|text| self.memory.bytes_at(text, length).ok()).unwrap_or_default();
            found.push((id, decode(&name).into_owned()));
            next = self.pointer(node + layout.provider_next);
        }
        found
    }
}

pub struct Row {
    pub id: i32,
    pub visible: bool,
    pub disabled: bool,
    /// Entries and chosen entry of a list or combo box; 0 for any other control.
    pub entries: usize,
    pub selected: usize,
    pub text: String,
    /// The control's left, top, right and bottom as the game holds them.
    pub area: Option<[i16; 4]>,
    /// The game's control type number.
    pub kind: Option<u16>,
}

impl<M: ProcessMemory + ?Sized> Menu<'_, M> {
    fn area(&self, control: usize) -> Option<[i16; 4]> {
        let mut bytes = [0u8; 8];
        self.memory.read_into(control + self.layout.dialogs.control_area, &mut bytes).ok()?;
        Some([0, 2, 4, 6].map(|at| i16::from_le_bytes([bytes[at], bytes[at + 1]])))
    }

    pub fn row(&self, control: usize) -> Row {
        let list = self.has_entries(control);
        Row {
            area: self.area(control),
            kind: self.memory.u16_at(control + self.layout.dialogs.control_type).ok(),
            id: self.id(control).map_or(0, i32::from),
            visible: self.is_visible(control),
            disabled: self.is_disabled(control),
            entries: if list { self.count(control) } else { 0 },
            selected: if list { self.selected(control) } else { 0 },
            text: self.name(control),
        }
    }
}

fn game_name(entry: &str) -> &str {
    entry.split(char::is_control).next().unwrap_or(entry)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::{each_layout, encode_pointer, FakeMemory};

    #[test]
    fn a_game_list_entry_names_its_game_before_the_player_count() {
        assert_eq!(game_name("bwrapi\u{12}1/2"), "bwrapi");
        assert_eq!(game_name("bwrapi"), "bwrapi");
    }

    #[test]
    fn a_row_carries_the_area_and_type_the_game_holds() {
        each_layout(|layout| {
            let memory = FakeMemory::new(layout);
            let (control, d) = (0x5000_0000, &layout.dialogs);
            let mut bytes = vec![0u8; 0x100];
            for (index, value) in [-3i16, 20, 300, 480].into_iter().enumerate() {
                bytes[d.control_area + 2 * index..][..2].copy_from_slice(&value.to_le_bytes());
            }
            bytes[d.control_type..][..2].copy_from_slice(&8u16.to_le_bytes());
            memory.put(control, &bytes);
            let row = Menu::new(&memory, layout).row(control);
            assert_eq!((row.area, row.kind), (Some([-3, 20, 300, 480]), Some(8)));
            let missing = Menu::new(&memory, layout).row(0x6000_0000);
            assert_eq!((missing.area, missing.kind), (None, None));
        });
    }

    #[test]
    fn providers_follow_the_connection_screen_ring() {
        each_layout(|layout| {
            let memory = FakeMemory::new(layout);
            let c = &layout.connection;
            let (screen, first, second, names) = (0x5000_0000, 0x5100_0000, 0x5200_0000, 0x5300_0000);
            let pointer = |at: usize, value: usize| memory.put(at, &encode_pointer(layout, value));
            pointer(crate::fake::MODULE_BASE + c.screen, screen);
            pointer(screen + c.providers + c.provider_next, first);
            for (node, next, id, name, at) in
                [(first, second, *b"BNAU", "Battle.net\u{ae}", names), (second, screen + c.providers, *b"UDPA", "LAN", names + 0x40)]
            {
                memory.put(node, &[0; 0x40]);
                pointer(node + c.provider_next, next);
                memory.patch(node + c.provider_id, &u32::from_be_bytes(id).to_le_bytes());
                pointer(node + c.provider_name, at);
                pointer(node + c.provider_name_length, name.len());
                memory.put(at, name.as_bytes());
            }
            let found = Menu::new(&memory, layout).providers();
            assert_eq!(found, [(u32::from_be_bytes(*b"BNAU"), "Battle.net\u{ae}".to_owned()), (u32::from_be_bytes(*b"UDPA"), "LAN".to_owned())]);
        });
    }
}
