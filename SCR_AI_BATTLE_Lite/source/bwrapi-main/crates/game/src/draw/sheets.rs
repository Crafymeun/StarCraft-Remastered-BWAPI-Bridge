//! The composed shapes of a screen update gathered into groups, each laid relative to what its shapes are placed on:
//! the screen, the map, the cursor or a target's point. A group keeps its place on a render-size sheet while its
//! shapes stay the same relative to that point, so a group that only moves is not composed again: the quad that shows
//! it moves instead.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::Arc;

use crate::anchor::Depth;
use crate::font::Shelves;
use crate::gpu::Prim;

/// The most render-size textures the composed shapes take.
pub(super) const MAX_SHEETS: usize = 8;
/// A group's room on its sheet grows in steps of this many pixels, so one that grows a little keeps its place.
const STEP: u32 = 32;

/// What the shapes of a group are laid relative to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Reference {
    Screen,
    Map,
    Mouse,
    Target {
        kind: u8,
        unit_box: u8,
        edge: u8,
        id: u64,
        name: u64,
        at: [u32; 2],
    },
    /// A moving shape, the shape of that number of its list, in a group of its own.
    Moving(u32),
}

/// A prim of a screen update: where it goes (`None` for a clip), its reference and the reference's place in render
/// pixels, which the prim is relative to, the alpha its group is drawn with, its bounds, a number that changes whenever the prim does, the shape it is of,
/// whether it may look different at every update, and whether it is the backdrop of a glass shape, which lies on
/// sheets of their own.
#[derive(Clone, Copy, Debug)]
pub(super) struct Item {
    pub(super) place: Option<Depth>,
    pub(super) reference: Reference,
    pub(super) origin: [f32; 2],
    pub(super) alpha: f32,
    pub(super) bounds: Option<[f32; 4]>,
    pub(super) version: u64,
    pub(super) shape: (usize, u32),
    pub(super) live: bool,
    pub(super) glass: bool,
}

/// A group of composed shapes: the rectangle `from` of sheet `sheet` that holds them, laid on the rectangle `to` of the
/// screen, both in 0..1 from the top left, with its alpha multiplied by `alpha`, among the game's commands at `place`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SheetPart {
    pub(crate) place: Depth,
    pub(crate) sheet: usize,
    pub(crate) from: [f32; 4],
    pub(crate) to: [f32; 4],
    pub(crate) alpha: f32,
}

/// What a sheet composes again at an update: the rectangles of its groups that changed, whether the sheet's texture
/// holds each group's last drawing at its rectangle, and their prims in sheet pixels, each group cut to its rectangle
/// and ended by a `Clip(None)`.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Work {
    pub(crate) regions: Vec<[u32; 4]>,
    pub(crate) kept: Vec<bool>,
    pub(crate) prims: Arc<Vec<Prim>>,
    keys: Vec<GroupKey>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct GroupKey {
    place: Depth,
    shape: (usize, u32),
}

struct Slot {
    key: GroupKey,
    sheet: usize,
    at: [u32; 2],
    room: [u32; 2],
    visible: [i32; 4],
    signature: u64,
    seen: u64,
    drawn: bool,
}

struct Group {
    key: GroupKey,
    reference: Reference,
    origin: [f32; 2],
    alpha: f32,
    first: usize,
    last: usize,
    bounds: Option<[f32; 4]>,
    signature: u64,
    live: bool,
    glass: bool,
    visible: Option<[i32; 4]>,
    slot: usize,
    dirty: bool,
    fresh: bool,
}

/// The groups cannot all be laid on the sheets.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Overflow;

type Quick = BuildHasherDefault<QuickHasher>;

#[derive(Default)]
pub(super) struct QuickHasher(u64);

impl Hasher for QuickHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 = mix(self.0, u64::from(*byte));
        }
    }

    fn write_u8(&mut self, value: u8) {
        self.0 = mix(self.0, u64::from(value));
    }

    fn write_u32(&mut self, value: u32) {
        self.0 = mix(self.0, u64::from(value));
    }

    fn write_u64(&mut self, value: u64) {
        self.0 = mix(self.0, value);
    }

    fn write_usize(&mut self, value: usize) {
        self.0 = mix(self.0, value as u64);
    }
}

fn mix(hash: u64, value: u64) -> u64 {
    (hash.rotate_left(5) ^ value).wrapping_mul(0x517c_c1b7_2722_0a95)
}

/// The groups of the last updates and where they lie on the sheets.
#[derive(Default)]
pub(crate) struct Sheets {
    size: [u32; 2],
    packers: Vec<Shelves>,
    /// Whether each sheet holds glass.
    glassy: Vec<bool>,
    slots: Vec<Slot>,
    index: HashMap<GroupKey, usize, Quick>,
    /// The slot of each group of the last update, by the group's place in it.
    hints: Vec<usize>,
    pending: bool,
    frame: u64,
    groups: Vec<Group>,
    open: HashMap<Depth, usize, Quick>,
    next: Vec<usize>,
    clips: Vec<Option<[f32; 4]>>,
}

impl Sheets {
    /// The number of sheets the groups take.
    pub(crate) fn count(&self) -> usize {
        self.packers.len()
    }

    /// Whether `sheet` holds glass shapes, which are composed when the game draws the sheet.
    pub(crate) fn glassy(&self, sheet: usize) -> bool {
        self.glassy.get(sheet).copied().unwrap_or(false)
    }

    /// Whether a group was forgotten since the last arrangement.
    pub(crate) fn pending(&self) -> bool {
        self.pending
    }

    /// Forgets what the groups of `work` show, so they are composed again.
    pub(crate) fn forget(&mut self, work: &Work) {
        self.pending = true;
        for key in &work.keys {
            if let Some(&slot) = self.index.get(key) {
                self.slots[slot].signature = 0;
            }
        }
    }

    /// Lays the groups of `prims` on the sheets of a screen of `size` render pixels and tells what each sheet composes
    /// again: the groups that changed, every group of a sheet that is not `known` to hold them, and all of them when
    /// `everything`. A prim is relative to its item's origin; a clip acts on every prim after it.
    pub(crate) fn arrange(
        &mut self,
        prims: &[Prim],
        items: &[Item],
        size: [u32; 2],
        known: &[bool],
        everything: bool,
    ) -> Result<(Vec<SheetPart>, Vec<Work>), Overflow> {
        if size != self.size {
            *self = Self { size, ..Self::default() };
        }
        self.frame += 1;
        self.pending = false;
        self.group(prims, items);
        let screen = [size[0] as f32, size[1] as f32];
        for group in &mut self.groups {
            let [x, y] = group.origin.map(f32::round);
            group.visible = group.bounds.and_then(|bounds| meet(bounds, [-x, -y, screen[0] - x, screen[1] - y])).and_then(|bounds| {
                let rect = [bounds[0].floor() as i32, bounds[1].floor() as i32, bounds[2].ceil() as i32, bounds[3].ceil() as i32];
                (rect[0] < rect[2] && rect[1] < rect[3]).then_some(rect)
            });
        }
        self.release_unseen();
        let mut laid = self.lay();
        if !laid {
            self.forget_all();
            laid = self.lay();
        }
        if !laid {
            self.forget_all();
            return Err(Overflow);
        }
        self.hints.clear();
        self.hints.extend(self.groups.iter().map(|group| group.slot));
        let mut parts = Vec::with_capacity(self.groups.len());
        let mut work: Vec<Work> = (0..self.packers.len()).map(|_| Work::default()).collect();
        let mut sheet_prims: Vec<Vec<Prim>> = vec![Vec::new(); self.packers.len()];
        for group in &self.groups {
            let Some(visible) = group.visible else { continue };
            let slot = &mut self.slots[group.slot];
            let (width, height) = ((visible[2] - visible[0]) as u32, (visible[3] - visible[1]) as u32);
            let region = [slot.at[0], slot.at[1], slot.at[0] + width, slot.at[1] + height];
            let [x, y] = group.origin.map(f32::round);
            let to = [x + visible[0] as f32, y + visible[1] as f32, x + visible[2] as f32, y + visible[3] as f32];
            let scale = |rect: [f32; 4]| [rect[0] / screen[0], rect[1] / screen[1], rect[2] / screen[0], rect[3] / screen[1]];
            let from = scale(region.map(|edge| edge as f32));
            parts.push(SheetPart { place: group.key.place, sheet: slot.sheet, from, to: scale(to), alpha: group.alpha });
            let sheet = &mut work[slot.sheet];
            let held = known.get(slot.sheet).copied().unwrap_or(false) && !everything;
            if !group.dirty && held {
                continue;
            }
            let shift = [slot.at[0] as f32 - visible[0] as f32, slot.at[1] as f32 - visible[1] as f32];
            let area = region.map(|edge| edge as f32);
            sheet.regions.push(region);
            sheet.keys.push(group.key);
            sheet.kept.push(held && !group.fresh);
            slot.drawn = true;
            let sheet = &mut sheet_prims[slot.sheet];
            sheet.push(Prim::Clip(Some(area)));
            let mut clip = None;
            let mut at = group.first;
            loop {
                if self.clips[at] != clip {
                    clip = self.clips[at];
                    let cut = clip.map_or(Some(area), |clip| meet(moved(clip, [shift[0] - group.origin[0], shift[1] - group.origin[1]]), area));
                    sheet.push(Prim::Clip(Some(cut.unwrap_or([area[0]; 4]))));
                }
                let screen = [x - shift[0], y - shift[1]];
                sheet.push(prims[at].moved(shift).on_screen(screen));
                if at == group.last {
                    break;
                }
                at = self.next[at];
            }
            sheet.push(Prim::Clip(None));
        }
        for (work, prims) in work.iter_mut().zip(sheet_prims) {
            work.prims = Arc::new(prims);
        }
        Ok((parts, work))
    }

    /// Gives back the room of every slot no shown group holds, and the sheets past the last that holds a slot.
    fn release_unseen(&mut self) {
        let frame = self.frame;
        for group in self.groups.iter().filter(|group| group.visible.is_some()) {
            if let Some(&at) = self.index.get(&group.key) {
                self.slots[at].seen = frame;
            }
        }
        if self.slots.iter().all(|slot| slot.seen == frame) {
            return;
        }
        for slot in self.slots.iter().filter(|slot| slot.seen != frame) {
            self.packers[slot.sheet].free(slot.at, slot.room[0]);
        }
        self.slots.retain(|slot| slot.seen == frame);
        self.index = self.slots.iter().enumerate().map(|(at, slot)| (slot.key, at)).collect();
        for group in self.groups.iter_mut() {
            if let Some(&at) = self.index.get(&group.key) {
                group.slot = at;
            }
        }
        let used = self.slots.iter().map(|slot| slot.sheet + 1).max().unwrap_or(0);
        self.packers.truncate(used);
        self.glassy.truncate(used);
    }

    /// Gathers the prims into groups: the prims of a place on one reference, until a prim of that place on another
    /// reference starts the next group.
    fn group(&mut self, prims: &[Prim], items: &[Item]) {
        self.groups.clear();
        self.open.clear();
        self.next.clear();
        self.next.resize(items.len(), usize::MAX);
        self.clips.clear();
        self.clips.resize(items.len(), None);
        let mut clip: Option<[f32; 4]> = None;
        let mut last: Option<(Depth, usize)> = None;
        for (at, (prim, item)) in prims.iter().zip(items).enumerate() {
            let Some(place) = item.place else {
                if let Prim::Clip(rect) = prim {
                    clip = rect.map(|rect| ordered(moved(rect, item.origin)));
                }
                continue;
            };
            let open = match last {
                Some((known, index)) if known == place => Some(index),
                _ => self.open.get(&place).copied(),
            };
            let index = match open {
                Some(index)
                    if (self.groups[index].reference, self.groups[index].origin, self.groups[index].alpha, self.groups[index].glass)
                        == (item.reference, item.origin, item.alpha, item.glass) =>
                {
                    index
                }
                _ => {
                    self.groups.push(Group {
                        key: GroupKey { place, shape: item.shape },
                        reference: item.reference,
                        origin: item.origin,
                        alpha: item.alpha,
                        first: at,
                        last: at,
                        bounds: None,
                        signature: 0,
                        live: false,
                        glass: item.glass,
                        visible: None,
                        slot: 0,
                        dirty: false,
                        fresh: true,
                    });
                    self.open.insert(place, self.groups.len() - 1);
                    self.groups.len() - 1
                }
            };
            last = Some((place, index));
            let group = &mut self.groups[index];
            if group.last != at {
                self.next[group.last] = at;
                group.last = at;
            }
            self.clips[at] = clip;
            let relative = clip.map(|clip| moved(clip, [-group.origin[0], -group.origin[1]]));
            group.signature = mix(group.signature, item.version);
            group.signature = match relative {
                Some(rect) => rect.iter().fold(mix(group.signature, 1), |hash, edge| mix(hash, u64::from(edge.to_bits()))),
                None => mix(group.signature, 2),
            };
            group.live |= item.live;
            if let Some(bounds) = item.bounds {
                let bounds = relative.map_or(Some(bounds), |clip| meet(bounds, clip));
                group.bounds = match (group.bounds, bounds) {
                    (Some(a), Some(b)) => Some([a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]),
                    (a, b) => a.or(b),
                };
            }
        }
    }

    fn forget_all(&mut self) {
        self.packers.clear();
        self.glassy.clear();
        self.slots.clear();
        self.index.clear();
        self.hints.clear();
    }

    /// Gives every shown group room on a sheet, keeping the room it had while it fits; false when the sheets are full.
    fn lay(&mut self) -> bool {
        let size = self.size;
        for (position, group) in self.groups.iter_mut().enumerate() {
            let Some(visible) = group.visible else { continue };
            let (width, height) = ((visible[2] - visible[0]) as u32, (visible[3] - visible[1]) as u32);
            let slots = &self.slots;
            let hinted = self.hints.get(position).copied().filter(|&at| slots.get(at).is_some_and(|slot| slot.key == group.key));
            let known = hinted.or_else(|| self.index.get(&group.key).copied());
            let slot = match known.filter(|&at| self.slots[at].room[0] >= width && self.slots[at].room[1] >= height) {
                Some(at) => at,
                None => {
                    if let Some(at) = known {
                        let outgrown = &mut self.slots[at];
                        self.packers[outgrown.sheet].free(outgrown.at, outgrown.room[0]);
                        outgrown.room = [0; 2];
                    }
                    let room = [(width + 1).next_multiple_of(STEP).min(size[0]), (height + 1).next_multiple_of(STEP).min(size[1])];
                    let glassy = &self.glassy;
                    let found = (self.packers.iter_mut().enumerate())
                        .filter(|(sheet, _)| glassy[*sheet] == group.glass)
                        .find_map(|(sheet, packer)| packer.place(room[0], room[1]).map(|at| (sheet, at)));
                    let (sheet, at) = match found {
                        Some(found) => found,
                        None if self.packers.len() < MAX_SHEETS => {
                            let mut packer = Shelves::new(size[0], size[1]);
                            let Some(at) = packer.place(room[0], room[1]) else { return false };
                            self.packers.push(packer);
                            self.glassy.push(group.glass);
                            (self.packers.len() - 1, at)
                        }
                        None => return false,
                    };
                    let fresh = Slot { key: group.key, sheet, at, room, visible, signature: 0, seen: 0, drawn: false };
                    match known {
                        Some(at) => {
                            self.slots[at] = fresh;
                            at
                        }
                        None => {
                            self.slots.push(fresh);
                            self.index.insert(group.key, self.slots.len() - 1);
                            self.slots.len() - 1
                        }
                    }
                }
            };
            let held = &mut self.slots[slot];
            group.slot = slot;
            group.dirty = group.live || held.signature != group.signature || held.visible != visible;
            group.fresh = !held.drawn || held.visible[..2] != visible[..2];
            (held.signature, held.visible, held.seen) = (group.signature, visible, self.frame);
        }
        true
    }
}

fn ordered([x0, y0, x1, y1]: [f32; 4]) -> [f32; 4] {
    [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)]
}

/// The part two rectangles share, `None` when they share none.
pub(super) fn meet(a: [f32; 4], b: [f32; 4]) -> Option<[f32; 4]> {
    let rect = [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])];
    (rect[0] < rect[2] && rect[1] < rect[3]).then_some(rect)
}

pub(super) fn moved(rect: [f32; 4], shift: [f32; 2]) -> [f32; 4] {
    [rect[0] + shift[0], rect[1] + shift[1], rect[2] + shift[0], rect[3] + shift[1]]
}

#[cfg(test)]
mod tests;
