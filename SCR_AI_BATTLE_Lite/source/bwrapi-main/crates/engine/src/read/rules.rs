//! A DAT file is a list of load descriptors (destination address, element width, element count); a `Dat*` column is one table or one lane of an interleaved table.

use std::sync::Arc;

use bwrapi_layout::dat::*;
use bwrapi_layout::Layout;
use bwrapi_memory::{ProcessMemory, ProcessMemoryExt};

use crate::columns::{Table, Text};
use crate::engine::Target;
use crate::tables::*;
use bwrapi_layout::unit_type;

pub(crate) struct Field {
    pub descriptor: usize,
    pub lane: usize,
    pub lanes: usize,
    /// The file holds values only for the rows from here on.
    pub first_row: usize,
}

fn plain(descriptors: impl IntoIterator<Item = usize>) -> Vec<Field> {
    descriptors.into_iter().map(|descriptor| Field { descriptor, lane: 0, lanes: 1, first_row: 0 }).collect()
}

const FIRST_BUILDING: usize = unit_type::COMMAND_CENTER as usize;

const fn count(descriptors: std::ops::Range<usize>) -> usize {
    descriptors.end - descriptors.start
}

const _: () = {
    const UNIT_BOX_FIELDS: usize = 2 + 2 + 4;
    assert!(count(UNIT_DESCRIPTORS_BEFORE_BOXES) + UNIT_BOX_FIELDS + count(UNIT_DESCRIPTORS_AFTER_BOXES) == DatUnits::COLUMNS.len());
    assert!(count(WEAPON_DESCRIPTORS) == DatWeapons::COLUMNS.len());
    assert!(count(UPGRADE_DESCRIPTORS) == DatUpgrades::COLUMNS.len());
    assert!(count(TECH_DESCRIPTORS) == DatTech::COLUMNS.len());
    assert!(count(FLINGY_DESCRIPTORS) == DatFlingy::COLUMNS.len());
    assert!(count(SPRITE_DESCRIPTORS) == DatSprites::COLUMNS.len());
    assert!(count(IMAGE_DESCRIPTORS) == DatImages::COLUMNS.len());
    assert!(count(ORDER_DESCRIPTORS) == DatOrders::COLUMNS.len());
};

fn units() -> Vec<Field> {
    let lane = |descriptor, lane, lanes, first_row| Field { descriptor, lane, lanes, first_row };
    let mut fields = plain(UNIT_DESCRIPTORS_BEFORE_BOXES);
    fields[UNIT_INFESTATION_DESCRIPTOR].first_row = FIRST_BUILDING;
    fields.extend([
        lane(UNIT_PLACEMENT_BOX_DESCRIPTOR, 0, 2, 0),
        lane(UNIT_PLACEMENT_BOX_DESCRIPTOR, 1, 2, 0),
        lane(UNIT_ADDON_POSITION_DESCRIPTOR, 0, 2, FIRST_BUILDING),
        lane(UNIT_ADDON_POSITION_DESCRIPTOR, 1, 2, FIRST_BUILDING),
    ]);
    fields.extend((0..4).map(|part| lane(UNIT_DIMENSIONS_DESCRIPTOR, part, 4, 0)));
    fields.extend(plain(UNIT_DESCRIPTORS_AFTER_BOXES));
    fields
}

fn sprites() -> Vec<Field> {
    let mut fields = plain(SPRITE_DESCRIPTORS);
    for descriptor in SPRITE_SELECTABLE_DESCRIPTORS {
        fields[descriptor].first_row = SPRITE_FIRST_SELECTABLE;
    }
    fields
}

macro_rules! load {
    ($done:ident, $wanted:ident, $bit:expr, $slot:expr, $table:expr) => {
        if $wanted & $bit != 0 {
            if let Some(table) = $table {
                $slot = Arc::new(table);
                $done |= $bit;
            }
        }
    };
}

fn dat_fields(source: u64) -> Option<Vec<Field>> {
    Some(match source {
        source::DAT_UNITS => units(),
        source::DAT_WEAPONS => plain(WEAPON_DESCRIPTORS),
        source::DAT_UPGRADES => plain(UPGRADE_DESCRIPTORS),
        source::DAT_TECH => plain(TECH_DESCRIPTORS),
        source::DAT_FLINGY => plain(FLINGY_DESCRIPTORS),
        source::DAT_SPRITES => sprites(),
        source::DAT_IMAGES => plain(IMAGE_DESCRIPTORS),
        source::DAT_ORDERS => plain(ORDER_DESCRIPTORS),
        _ => return None,
    })
}

pub(crate) fn dat_source(layout: &Layout, source: u64) -> Option<(usize, Vec<Field>)> {
    let dat = &layout.dat;
    let array = match source {
        source::DAT_UNITS => dat.units,
        source::DAT_WEAPONS => dat.weapons,
        source::DAT_UPGRADES => dat.upgrades,
        source::DAT_TECH => dat.tech,
        source::DAT_FLINGY => dat.flingy,
        source::DAT_SPRITES => dat.sprites,
        source::DAT_IMAGES => dat.images,
        source::DAT_ORDERS => dat.orders,
        _ => return None,
    };
    Some((array, dat_fields(source)?))
}

/// The sources whose values the game's DAT files hold.
pub const DAT_TABLES: u64 = source::DAT_UNITS
    | source::DAT_WEAPONS
    | source::DAT_UPGRADES
    | source::DAT_TECH
    | source::DAT_FLINGY
    | source::DAT_SPRITES
    | source::DAT_IMAGES
    | source::DAT_ORDERS;

/// Element width in bytes and element count of one field.
type Shape = (usize, usize);

const UNIT_TYPES: usize = 228;
const BUILDING_TYPES: usize = 96;
const UNIT_TYPES_WITH_SOUNDS: usize = 106;
const WEAPON_TYPES: usize = 130;
const UPGRADE_TYPES: usize = 61;
const TECH_TYPES: usize = 44;
const FLINGY_TYPES: usize = 209;
const SPRITE_TYPES: usize = 517;
const IMAGE_TYPES: usize = 999;
const ORDER_TYPES: usize = 189;

fn runs(widths: &[usize], count: usize) -> impl Iterator<Item = Shape> + '_ {
    widths.iter().map(move |width| (*width, count))
}

/// The data file of a DAT table and the fields it holds one after another, in the order of the descriptors that load them.
/// The interleaved fields (placement box, addon position, dimensions) are one run each.
pub(crate) fn dat_format(source: u64) -> Option<(&'static str, Vec<Shape>)> {
    let mut fields = Vec::new();
    let name = match source {
        source::DAT_UNITS => {
            fields.extend(runs(&[1, 2, 2], UNIT_TYPES));
            fields.push((2, BUILDING_TYPES));
            fields.extend(runs(&[4, 1, 1, 2, 4], UNIT_TYPES));
            fields.extend(runs(&[1; 13], UNIT_TYPES));
            fields.extend(runs(&[4], UNIT_TYPES));
            fields.extend(runs(&[1; 6], UNIT_TYPES));
            fields.extend(
                [
                    UNIT_TYPES_WITH_SOUNDS,
                    UNIT_TYPES,
                    UNIT_TYPES,
                    UNIT_TYPES_WITH_SOUNDS,
                    UNIT_TYPES_WITH_SOUNDS,
                    UNIT_TYPES_WITH_SOUNDS,
                    UNIT_TYPES_WITH_SOUNDS,
                ]
                .map(|count| (2, count)),
            );
            fields.extend([(2, 2 * UNIT_TYPES), (2, 2 * BUILDING_TYPES), (2, 4 * UNIT_TYPES)]);
            fields.extend(runs(&[2; 5], UNIT_TYPES));
            fields.extend(runs(&[1; 5], UNIT_TYPES));
            fields.extend(runs(&[2, 2, 2, 1, 2], UNIT_TYPES));
            "arr/units.dat"
        }
        source::DAT_WEAPONS => {
            fields.extend(runs(&[2, 4, 1, 2, 4, 4, 1, 1, 1, 1, 1, 2, 2, 2, 2, 2, 1, 1, 1, 1, 1, 1, 2, 2], WEAPON_TYPES));
            "arr/weapons.dat"
        }
        source::DAT_UPGRADES => {
            fields.extend(runs(&[2, 2, 2, 2, 2, 2, 2, 2, 2, 1, 1, 1], UPGRADE_TYPES));
            "arr/upgrades.dat"
        }
        source::DAT_TECH => {
            fields.extend(runs(&[2, 2, 2, 2, 4], TECH_TYPES));
            // The game's list has a second 4-byte field here that the file holds no values for.
            fields.push((4, 0));
            fields.extend(runs(&[2, 2, 1, 1, 1], TECH_TYPES));
            "arr/techdata.dat"
        }
        source::DAT_FLINGY => {
            fields.extend(runs(&[2, 4, 2, 4, 1, 1, 1], FLINGY_TYPES));
            "arr/flingy.dat"
        }
        source::DAT_SPRITES => {
            let selectable = SPRITE_TYPES - SPRITE_FIRST_SELECTABLE;
            fields.extend([(2, SPRITE_TYPES), (1, selectable), (1, SPRITE_TYPES), (1, SPRITE_TYPES), (1, selectable), (1, selectable)]);
            "arr/sprites.dat"
        }
        source::DAT_IMAGES => {
            fields.extend(runs(&[4, 1, 1, 1, 1, 1, 1, 4, 4, 4, 4, 4, 4, 4], IMAGE_TYPES));
            "arr/images.dat"
        }
        source::DAT_ORDERS => {
            fields.extend(runs(&[2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 2, 2, 1], ORDER_TYPES));
            "arr/orders.dat"
        }
        _ => return None,
    };
    Some((name, fields))
}

/// Reads the rule tables of `wanted` from the game's memory.
pub(crate) fn read(target: &Target, wanted: u64, tables: &mut MatchTables) -> u64 {
    let mut done = 0;
    load!(done, wanted, source::SOUND_EFFECTS, tables.sound_effects, sound_effects(target));
    load!(done, wanted, source::DAT_UNITS, tables.dat_units, dat_memory(target, source::DAT_UNITS));
    load!(done, wanted, source::DAT_WEAPONS, tables.dat_weapons, dat_memory(target, source::DAT_WEAPONS));
    load!(done, wanted, source::DAT_UPGRADES, tables.dat_upgrades, dat_memory(target, source::DAT_UPGRADES));
    load!(done, wanted, source::DAT_TECH, tables.dat_tech, dat_memory(target, source::DAT_TECH));
    load!(done, wanted, source::DAT_FLINGY, tables.dat_flingy, dat_memory(target, source::DAT_FLINGY));
    load!(done, wanted, source::DAT_SPRITES, tables.dat_sprites, dat_memory(target, source::DAT_SPRITES));
    load!(done, wanted, source::DAT_IMAGES, tables.dat_images, dat_memory(target, source::DAT_IMAGES));
    load!(done, wanted, source::DAT_ORDERS, tables.dat_orders, dat_memory(target, source::DAT_ORDERS));
    done
}

/// Reads the DAT tables of `wanted` from the game's data files, which `files` reads by name; a table whose file is
/// missing or is not laid out as the format says is left out.
pub(crate) fn read_files(wanted: u64, tables: &mut MatchTables, files: &dyn Fn(&str) -> Option<Vec<u8>>) -> u64 {
    let mut done = 0;
    load!(done, wanted, source::DAT_UNITS, tables.dat_units, dat_file(source::DAT_UNITS, files));
    load!(done, wanted, source::DAT_WEAPONS, tables.dat_weapons, dat_file(source::DAT_WEAPONS, files));
    load!(done, wanted, source::DAT_UPGRADES, tables.dat_upgrades, dat_file(source::DAT_UPGRADES, files));
    load!(done, wanted, source::DAT_TECH, tables.dat_tech, dat_file(source::DAT_TECH, files));
    load!(done, wanted, source::DAT_FLINGY, tables.dat_flingy, dat_file(source::DAT_FLINGY, files));
    load!(done, wanted, source::DAT_SPRITES, tables.dat_sprites, dat_file(source::DAT_SPRITES, files));
    load!(done, wanted, source::DAT_IMAGES, tables.dat_images, dat_file(source::DAT_IMAGES, files));
    load!(done, wanted, source::DAT_ORDERS, tables.dat_orders, dat_file(source::DAT_ORDERS, files));
    done
}

const ELEMENT_LIMIT: usize = 1 << 12;

struct Descriptor {
    destination: usize,
    element: usize,
    elements: usize,
}

fn descriptor_at(raw: &[u8], index: usize, layout: &Layout) -> Option<Descriptor> {
    let (width, stride) = (layout.pointer_bytes, layout.dat.descriptor_bytes);
    let at = index * stride;
    let destination = bwrapi_layout::read_pointer(raw, at, width)?;
    let element = u32::from_le_bytes(raw.get(at + width..at + width + 4)?.try_into().ok()?) as usize;
    let elements = u32::from_le_bytes(raw.get(at + width + 4..at + width + 8)?.try_into().ok()?) as usize;
    (elements <= ELEMENT_LIMIT).then_some(Descriptor { destination, element, elements })
}

/// Lays the values of each descriptor (`values`, indexed like `shapes`) into the columns `fields` name.
fn assemble<T: Table + Default>(fields: &[Field], shapes: &[Option<Shape>], values: &[Option<Vec<u8>>]) -> T {
    let mut table = T::default();
    let shape = |field: &Field| shapes.get(field.descriptor).copied().flatten();
    let rows = fields.iter().filter_map(|field| shape(field).map(|(_, elements)| field.first_row + elements / field.lanes)).max().unwrap_or(0);
    table.set_rows(rows);
    for (column, field) in fields.iter().enumerate() {
        let (Some((element, elements)), Some(Some(values))) = (shape(field), values.get(field.descriptor)) else { continue };
        if element != T::COLUMNS[column].kind.bytes() {
            continue;
        }
        let into = table.column_mut_ptr(column);
        for row in 0..elements / field.lanes {
            let from = (row * field.lanes + field.lane) * element;
            // `set_rows` sized every column for the longest one.
            unsafe { std::ptr::copy_nonoverlapping(values.as_ptr().add(from), into.add((field.first_row + row) * element), element) };
        }
    }
    table
}

/// The DAT table of `source` as the game's memory holds it, found through the descriptors at its array.
fn dat_memory<T: Table + Default>(target: &Target, source: u64) -> Option<T> {
    let (array, fields) = dat_source(target.layout, source)?;
    let stride = target.layout.dat.descriptor_bytes;
    let count = fields.iter().map(|field| field.descriptor + 1).max().unwrap_or(0);
    let mut raw = vec![0; count * stride];
    target.read_module(array, &mut raw).ok()?;
    let descriptors: Vec<_> = (0..count).map(|index| descriptor_at(&raw, index, target.layout)).collect();
    let mut values = vec![None; count];
    for (column, field) in fields.iter().enumerate() {
        let Some(Descriptor { destination, element, elements }) = descriptors[field.descriptor] else { continue };
        if destination == 0 || element != T::COLUMNS[column].kind.bytes() || values[field.descriptor].is_some() {
            continue;
        }
        let mut bytes = vec![0; element * elements];
        target.read(destination, &mut bytes).ok()?;
        values[field.descriptor] = Some(bytes);
    }
    let shapes: Vec<_> = descriptors.iter().map(|descriptor| descriptor.as_ref().map(|found| (found.element, found.elements))).collect();
    Some(assemble(&fields, &shapes, &values))
}

/// The DAT table of `source` from its data file, `None` when the file is missing or its size is not that of the format.
fn dat_file<T: Table + Default>(source: u64, files: &dyn Fn(&str) -> Option<Vec<u8>>) -> Option<T> {
    let (name, format) = dat_format(source)?;
    let file = files(name)?;
    let mut values = Vec::with_capacity(format.len());
    let mut at = 0;
    for (element, elements) in &format {
        let end = at + element * elements;
        values.push(Some(file.get(at..end)?.to_vec()));
        at = end;
    }
    (at == file.len()).then_some(())?;
    let shapes: Vec<_> = format.into_iter().map(Some).collect();
    Some(assemble(&dat_fields(source)?, &shapes, &values))
}

const SOUND_EFFECT_LIMIT: usize = 1 << 16;

fn sound_effects(target: &Target) -> Option<SoundEffects> {
    let mut table = SoundEffects::default();
    let sound = &target.layout.sound;
    let width = target.layout.pointer_bytes;
    let (entries, count) = (target.module_word(sound.table)?, target.module_word(sound.count)?);
    let count = count.min(SOUND_EFFECT_LIMIT);
    let mut raw = vec![0; count * sound.entry_bytes];
    target.read(entries, &mut raw).ok()?;
    for (id, entry) in raw.chunks_exact(sound.entry_bytes).enumerate() {
        let name = sound.name_offset;
        let (Some(data), Some(length)) = (bwrapi_layout::read_pointer(entry, name, width), bwrapi_layout::read_pointer(entry, name + width, width))
        else {
            continue;
        };
        // A short name lives in the entry itself, a long one on the heap.
        let inside = data.checked_sub(entries).filter(|at| at.checked_add(length).is_some_and(|end| end <= raw.len()));
        let name = match inside {
            Some(at) => table.add_game_text(&raw[at..at + length]),
            None => target.memory.bytes_at(data, length).map_or(Text::default(), |text| table.add_game_text(&text)),
        };
        table.id.push(id as u32);
        table.name.push(name);
    }
    Some(table)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DatCell {
    pub address: usize,
    pub bytes: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DatCellError {
    /// No such table, column or row, or the game's column is not as wide as the table's.
    Rejected,
    /// The game's descriptors could not be read or have no destination yet.
    Unavailable,
}

/// Address of the cell at `row` of column `column` of the DAT table of `source` (a `DAT_*` source bit), found through the descriptors the table is read from.
pub fn dat_cell(memory: &dyn ProcessMemory, layout: &Layout, source: u64, column: usize, row: usize) -> Result<DatCell, DatCellError> {
    let (array, fields) = dat_source(layout, source).ok_or(DatCellError::Rejected)?;
    let field = fields.get(column).ok_or(DatCellError::Rejected)?;
    let bytes = TABLES[source.trailing_zeros() as usize].columns[column].kind.bytes();
    let mut raw = vec![0; (field.descriptor + 1) * layout.dat.descriptor_bytes];
    memory.read_module(array, &mut raw).map_err(|_| DatCellError::Unavailable)?;
    let Descriptor { destination, element, elements } = descriptor_at(&raw, field.descriptor, layout).ok_or(DatCellError::Unavailable)?;
    if destination == 0 {
        return Err(DatCellError::Unavailable);
    }
    let index = row.checked_sub(field.first_row).filter(|index| index * field.lanes + field.lane < elements);
    match index {
        Some(index) if element == bytes => Ok(DatCell { address: destination + (index * field.lanes + field.lane) * element, bytes }),
        _ => Err(DatCellError::Rejected),
    }
}

/// A `SET_DAT` names a cell of a DAT table: `type_id` is a `DAT_*` table number (the bit number of its source), `slot` a
/// column of it, `x` a row and `y` the value for the column's width.
pub fn check_dat_write(command: &crate::command::UnitCommand) -> Result<(), crate::command::Refusal> {
    use crate::command::Refusal;
    use crate::tables::{source, TABLES};
    let table = (command.type_id as usize).checked_sub(source::DAT_UNITS.trailing_zeros() as usize);
    let table = table.filter(|index| *index < 8).map(|_| &TABLES[command.type_id as usize]);
    let Some(table) = table else { return Err(Refusal::DatTable) };
    let Some(column) = table.columns.get(command.slot as usize) else { return Err(Refusal::DatColumn) };
    if command.x < 0 {
        return Err(Refusal::DatRow);
    }
    let fits = match column.kind.bytes() {
        1 => (0..=0xff).contains(&command.y),
        2 => (0..=0xffff).contains(&command.y),
        _ => true,
    };
    if fits {
        Ok(())
    } else {
        Err(Refusal::DatValue)
    }
}
