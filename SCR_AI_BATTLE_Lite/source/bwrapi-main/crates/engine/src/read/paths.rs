use bwrapi_layout::path::*;
use bwrapi_layout::read_pointer;

use super::pool::Pool;
use super::{i16_at, u32_at};
use crate::engine::Target;
use crate::tables::*;

/// The game's path array, lent in place or copied once into `buffer`.
fn array<'a>(target: &'a Target, buffer: &'a mut Vec<u8>) -> Option<(usize, &'a [u8])> {
    let base = target.module_pointer(target.layout.cunit.path_array_pointer_rva)?;
    let len = PATH_COUNT * PATH_RECORD_BYTES;
    if let Some(raw) = target.borrow(base, len) {
        return Some((base, raw));
    }
    buffer.resize(len, 0);
    target.read(base, buffer).ok()?;
    Some((base, buffer))
}

/// One `Paths` row per live unit whose path pointer names a record of the array, and its waypoints in `PathPoints`; only the wanted tables are filled.
pub(super) fn read(target: &Target, pool: &Pool, buffer: &mut Vec<u8>, sources: u64, paths: &mut Paths, points: &mut PathPoints) -> bool {
    let Some((base, array)) = array(target, buffer) else { return false };
    let (want_paths, want_points) = (sources & source::PATHS != 0, sources & source::PATH_POINTS != 0);
    for slot in pool.live_slots() {
        let Some(pointer) = read_pointer(pool.record(slot), target.layout.cunit.path_ptr_offset, target.layout.pointer_bytes) else { continue };
        let Some(offset) = pointer.checked_sub(base).filter(|offset| offset % PATH_RECORD_BYTES == 0 && offset / PATH_RECORD_BYTES < PATH_COUNT)
        else {
            continue;
        };
        let record = &array[offset..][..PATH_RECORD_BYTES];
        let unit = pool.id(slot);
        let count = record[PATH_POINT_COUNT].min(PATH_POINTS_MAX as u8);
        if want_paths {
            paths.push(PathRow {
                unit,
                start_x: i16_at(record, PATH_START),
                start_y: i16_at(record, PATH_START + 2),
                next_x: i16_at(record, PATH_NEXT),
                next_y: i16_at(record, PATH_NEXT + 2),
                end_x: i16_at(record, PATH_END),
                end_y: i16_at(record, PATH_END + 2),
                created_frame: u32_at(record, PATH_CREATED_FRAME),
                points: count,
                current: record[PATH_CURRENT_POINT],
            });
        }
        if want_points {
            for index in 0..count {
                let at = PATH_POINTS + usize::from(index) * 4;
                points.push(PathPointRow { unit, index, x: i16_at(record, at), y: i16_at(record, at + 2) });
            }
        }
    }
    true
}
