//! Controls are driven through their event handler on the game thread: an activate event presses a button,
//! a select event with the entry index as its parameter picks an entry of a list or combo box.

use std::cell::RefCell;
use std::ops::Deref;

use bwrapi_engine::menu::Menu;
use bwrapi_layout::event::{DIALOG_ACTIVATE as ACTIVATE, DIALOG_SELECT as SELECT, DIALOG_USER as USER_EVENT};
use bwrapi_layout::Layout;
use bwrapi_memory::InProcessMemory;
use windows_sys::Win32::System::SystemInformation::GetTickCount;

#[derive(Clone, Copy, Debug)]
pub(crate) enum Act {
    Press(usize),
    Select(usize, usize),
}

pub(crate) struct Dialogs<'a> {
    menu: Menu<'a, InProcessMemory>,
    memory: &'a InProcessMemory,
    layout: &'a Layout,
    plan: Option<RefCell<Vec<Act>>>,
}

impl<'a> Deref for Dialogs<'a> {
    type Target = Menu<'a, InProcessMemory>;

    fn deref(&self) -> &Self::Target {
        &self.menu
    }
}

impl<'a> Dialogs<'a> {
    pub(crate) fn new(memory: &'a InProcessMemory, layout: &'a Layout) -> Self {
        Self { menu: Menu::new(memory, layout), memory, layout, plan: None }
    }

    /// Records presses and selections for [`Self::perform`]. A press changes the screen, so nothing is recorded after one.
    pub(crate) fn recording(memory: &'a InProcessMemory, layout: &'a Layout) -> Self {
        Self { menu: Menu::new(memory, layout), memory, layout, plan: Some(RefCell::new(Vec::new())) }
    }

    /// The number a game type's setting stands for (its teams, players, resources or minutes), which the setting's entry
    /// of the create screen's list begins with; `None` for a setting the game has no rules for.
    pub(crate) fn setting_value(&self, game_type: u32, subtype: u32) -> Option<u32> {
        use bwrapi_memory::ProcessMemory;
        let module = self.memory.main_module().base_address;
        let settings = unsafe { self.layout.match_setup.game_type_settings.at(module)(game_type as usize, 0, subtype as usize) };
        (settings != 0).then(|| unsafe { ((settings + bwrapi_layout::setup::game_data::SETTINGS_VALUE) as *const u32).read_unaligned() })
    }

    pub(crate) fn take_plan(&self) -> Vec<Act> {
        self.plan.as_ref().map(|plan| plan.take()).unwrap_or_default()
    }

    fn record(&self, act: Act) -> Option<bool> {
        let plan = self.plan.as_ref()?;
        let mut plan = plan.borrow_mut();
        if matches!(plan.last(), Some(Act::Press(_))) {
            return Some(false);
        }
        plan.push(act);
        Some(true)
    }

    pub(crate) fn has_acts(&self) -> bool {
        self.plan.as_ref().is_some_and(|plan| !plan.borrow().is_empty())
    }

    pub(crate) fn perform(&self, acts: &[Act]) {
        for act in acts {
            match *act {
                Act::Press(control) if self.is_live(control) => {
                    self.press_now(control);
                }
                Act::Select(list, index) if self.is_live(list) => {
                    self.select_now(list, index);
                }
                _ => return,
            }
        }
    }

    fn send(&self, control: usize, ext_type: usize, ext_param: usize, x: i16, y: i16) -> bool {
        let layout = &self.layout.dialogs;
        let Some(handler) = self.handler(control) else { return false };
        let mut event = vec![0u8; layout.event_bytes];
        let width = self.layout.pointer_bytes;
        event[layout.event_ext_type..layout.event_ext_type + width].copy_from_slice(&ext_type.to_le_bytes()[..width]);
        event[layout.event_ext_param..layout.event_ext_param + width].copy_from_slice(&ext_param.to_le_bytes()[..width]);
        event[layout.event_kind..layout.event_kind + 2].copy_from_slice(&USER_EVENT.to_le_bytes());
        event[layout.event_x..layout.event_x + 2].copy_from_slice(&x.to_le_bytes());
        event[layout.event_y..layout.event_y + 2].copy_from_slice(&y.to_le_bytes());
        event[layout.event_time..layout.event_time + 4].copy_from_slice(&unsafe { GetTickCount() }.to_le_bytes());
        unsafe { layout.control_event.at(handler)(control, event.as_mut_ptr() as usize) };
        true
    }

    pub(crate) fn press(&self, control: usize) -> bool {
        self.record(Act::Press(control)).unwrap_or_else(|| self.press_now(control))
    }

    fn press_now(&self, control: usize) -> bool {
        let (x, y) = self.center(control);
        self.send(control, ACTIVATE, 0, x, y)
    }

    pub(crate) fn select_index(&self, list: usize, index: usize) -> bool {
        index < self.count(list) && self.record(Act::Select(list, index)).unwrap_or_else(|| self.select_now(list, index))
    }

    fn select_now(&self, list: usize, index: usize) -> bool {
        index < self.count(list) && self.send(list, SELECT, index, 0, 0)
    }

    pub(crate) fn select_value(&self, list: usize, value: u32) -> bool {
        (0..self.count(list)).find(|index| self.entry_value(list, *index) == value).is_some_and(|index| self.select_index(list, index))
    }

    pub(crate) fn select_text(&self, list: usize, text: &str) -> bool {
        self.find_entry(list, text).is_some_and(|index| self.select_index(list, index))
    }
}
