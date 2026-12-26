use bwrapi_layout::CunitLayout;

pub use bwrapi_layout::orders::*;
pub use bwrapi_layout::unit_status::*;

pub fn is_gas_worker_order(order: u8) -> bool {
    matches!(order, CUNIT_ORDER_HARVEST_1..=CUNIT_ORDER_RETURN_GAS | CUNIT_ORDER_INTERRUPTED | CUNIT_ORDER_RESET_HARVEST_COLLISION)
}

/// BWAPI 4.4 UnitUpdate suppresses Completed while a Zerg morph order runs.
pub fn is_morph_order(order: u8) -> bool {
    matches!(order, CUNIT_ORDER_ZERG_BIRTH | CUNIT_ORDER_ZERG_UNIT_MORPH | CUNIT_ORDER_ZERG_BUILDING_MORPH | CUNIT_ORDER_INCOMPLETE_MORPHING)
}

pub fn is_bwapi_completed(raw_completed: bool, order: u8) -> bool {
    raw_completed && !is_morph_order(order)
}

/// A unit pointer names the record itself or its selection-table entry (record + the layout's adjustment).
pub fn cunit_slot_from_target_ptr(target_ptr: usize, region_base: usize, cunit: &CunitLayout) -> Option<usize> {
    if target_ptr == 0 {
        return None;
    }
    let direct = cunit_slot_from_ptr(target_ptr, region_base, cunit);
    if cunit.selection_ptr_adjustment == 0 {
        return direct;
    }
    direct.or_else(|| target_ptr.checked_sub(cunit.selection_ptr_adjustment).and_then(|ptr| cunit_slot_from_ptr(ptr, region_base, cunit)))
}

fn cunit_slot_from_ptr(ptr: usize, region_base: usize, cunit: &CunitLayout) -> Option<usize> {
    let offset = ptr.checked_sub(region_base)?;
    let slot = offset / cunit.record_stride;
    (slot < cunit.record_count && offset % cunit.record_stride == 0).then_some(slot)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completed_tracks_morph_start_cancel_and_finish() {
        for order in [41, 42, 43, 45] {
            assert!(!is_bwapi_completed(true, order));
            assert!(!is_bwapi_completed(false, order));
        }
        assert!(is_bwapi_completed(true, 1));
        assert!(!is_bwapi_completed(false, 1));
        assert!(is_bwapi_completed(true, 44));
    }

    #[test]
    fn target_pointers_accept_the_record_and_its_selection_pointer() {
        crate::fake::each_layout(|layout| {
            let c = &layout.cunit;
            let base = 0x1000_0000;
            let record = base + 2 * c.record_stride;
            assert_eq!(cunit_slot_from_target_ptr(record, base, c), Some(2));
            let selection = record + c.selection_ptr_adjustment;
            assert_eq!(cunit_slot_from_target_ptr(selection, base, c), Some(2));
            assert_eq!(cunit_slot_from_target_ptr(0, base, c), None);
        });
    }
}
