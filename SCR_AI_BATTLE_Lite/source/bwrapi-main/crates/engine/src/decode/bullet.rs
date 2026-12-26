use bwrapi_layout::{read_pointer, BulletLayout, Layout};

use crate::le::get_u32;

const MAX_SLOTS: usize = 512;
const _: () = assert!(Layout::X64.bullet.capacity <= MAX_SLOTS && Layout::X86.bullet.capacity <= MAX_SLOTS);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BulletRootIdentity {
    pub(crate) pool_base: usize,
    active_head: usize,
    active_tail: usize,
}

pub struct Slots {
    slots: [u16; MAX_SLOTS],
    len: usize,
}

impl Slots {
    pub fn iter(&self) -> impl Iterator<Item = usize> + '_ {
        self.slots[..self.len].iter().map(|slot| usize::from(*slot))
    }
}

/// The slots of the active list, in list order; `None` when the list breaks (a torn read).
pub fn active_bullet_slots(layout: &Layout, root: &[u8], pool: &[u8]) -> Option<Slots> {
    let bullet = &layout.bullet;
    let identity = bullet_root_identity(layout, root)?;
    if pool.len() != bullet.capacity * bullet.record_bytes {
        return None;
    }
    let mut out = Slots { slots: [0; MAX_SLOTS], len: 0 };
    let (head, tail) = (identity.active_head, identity.active_tail);
    if head == 0 || tail == 0 {
        return (head == 0 && tail == 0).then_some(out);
    }
    let mut previous = 0usize;
    let mut current = head;
    while out.len < bullet.capacity {
        let slot = bullet_slot_from_pointer(bullet, current, identity.pool_base)?;
        let offset = slot * bullet.record_bytes;
        if read_pointer(pool, offset + bullet.prev_offset, layout.pointer_bytes)? != previous
            || get_u32(pool, offset + bullet.active_marker_offset) != Some(1)
        {
            return None;
        }
        let next = read_pointer(pool, offset + bullet.next_offset, layout.pointer_bytes)?;
        out.slots[out.len] = slot as u16;
        out.len += 1;
        if current == tail {
            return (next == 0).then_some(out);
        }
        if next == 0 {
            return None;
        }
        previous = current;
        current = next;
    }
    None
}

pub(crate) fn bullet_root_identity(layout: &Layout, raw: &[u8]) -> Option<BulletRootIdentity> {
    let bullet = &layout.bullet;
    let pointer = |offset| read_pointer(raw, offset, layout.pointer_bytes);
    Some(BulletRootIdentity {
        pool_base: pointer(bullet.root_pool_base_offset)?,
        active_head: pointer(bullet.root_active_head_offset)?,
        active_tail: pointer(bullet.root_active_tail_offset)?,
    })
}

fn bullet_slot_from_pointer(bullet: &BulletLayout, pointer: usize, pool_base: usize) -> Option<usize> {
    let offset = pointer.checked_sub(pool_base)?;
    if offset % bullet.record_bytes != 0 {
        return None;
    }
    let slot_index = offset / bullet.record_bytes;
    (slot_index < bullet.capacity).then_some(slot_index)
}
