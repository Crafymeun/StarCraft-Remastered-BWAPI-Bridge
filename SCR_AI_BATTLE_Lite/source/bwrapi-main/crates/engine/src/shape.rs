//! A shared structure's version, derived from its shape: its owner stores the number in the structure and an opener of another
//! build finds a different one. Only integers and names that do not depend on the pointer width go in, so the x64 and x86
//! builds of one release agree.

use crate::tables::TableInfo;

/// FNV-1a over the numbers and names that make up a shape.
#[derive(Clone, Copy)]
pub struct Shape(u64);

impl Shape {
    pub const START: Self = Self(0xcbf2_9ce4_8422_2325);

    pub const fn bytes(mut self, bytes: &[u8]) -> Self {
        let mut at = 0;
        while at < bytes.len() {
            self.0 = (self.0 ^ bytes[at] as u64).wrapping_mul(0x0100_0000_01b3);
            at += 1;
        }
        self
    }

    pub const fn number(self, number: usize) -> Self {
        self.bytes(&(number as u64).to_le_bytes())
    }

    pub const fn numbers(mut self, numbers: &[usize]) -> Self {
        let mut at = 0;
        while at < numbers.len() {
            self = self.number(numbers[at]);
            at += 1;
        }
        self
    }

    pub const fn text(self, text: &str) -> Self {
        self.number(text.len()).bytes(text.as_bytes())
    }

    /// Every table's name and its columns' names, kinds and order.
    pub const fn tables(mut self, tables: &[TableInfo]) -> Self {
        let mut table = 0;
        while table < tables.len() {
            let columns = tables[table].columns;
            self = self.text(tables[table].name).number(columns.len());
            let mut column = 0;
            while column < columns.len() {
                self = self.text(columns[column].name).number(columns[column].kind as usize);
                column += 1;
            }
            table += 1;
        }
        self
    }

    pub const fn version(self) -> u32 {
        (self.0 ^ self.0 >> 32) as u32
    }
}

/// The size of a `#[repr(C)]` type and the offset of each named field, for [`Shape::numbers`].
#[macro_export]
macro_rules! layout_of {
    ($ty:ty: $($field:ident),* $(,)?) => {
        &[std::mem::size_of::<$ty>(), $(std::mem::offset_of!($ty, $field)),*]
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::columns::{CellKind, ColumnInfo};

    const fn column(name: &'static str, kind: CellKind) -> ColumnInfo {
        ColumnInfo { name, kind, doc: "" }
    }

    const fn table(name: &'static str, columns: &'static [ColumnInfo]) -> TableInfo {
        TableInfo { name, type_name: "", doc: "", rows: "", columns }
    }

    const BASE: &[TableInfo] = &[table("units", &[column("id", CellKind::U32), column("x", CellKind::I16)])];
    const SAME: &[TableInfo] = &[table("units", &[column("id", CellKind::U32), column("x", CellKind::I16)])];
    const EXTRA_COLUMN: &[TableInfo] = &[table("units", &[column("id", CellKind::U32), column("x", CellKind::I16), column("y", CellKind::I16)])];
    const RENAMED_COLUMN: &[TableInfo] = &[table("units", &[column("id", CellKind::U32), column("y", CellKind::I16)])];
    const RETYPED_COLUMN: &[TableInfo] = &[table("units", &[column("id", CellKind::U32), column("x", CellKind::I32)])];
    const MOVED_COLUMN: &[TableInfo] = &[table("units", &[column("x", CellKind::I16), column("id", CellKind::U32)])];
    const RENAMED_TABLE: &[TableInfo] = &[table("unit", &[column("id", CellKind::U32), column("x", CellKind::I16)])];

    fn of(tables: &[TableInfo]) -> u32 {
        Shape::START.tables(tables).version()
    }

    #[test]
    fn a_table_changes_the_version_by_a_column_added_renamed_retyped_or_moved() {
        for changed in [EXTRA_COLUMN, RENAMED_COLUMN, RETYPED_COLUMN, MOVED_COLUMN, RENAMED_TABLE] {
            assert_ne!(of(changed), of(BASE));
        }
        assert_eq!(of(BASE), of(SAME));
    }

    #[test]
    fn where_a_name_ends_and_the_next_starts_counts() {
        const SPLIT: &[TableInfo] = &[table("a", &[column("b", CellKind::U8)]), table("c", &[])];
        const SHIFTED: &[TableInfo] = &[table("a", &[]), table("b", &[column("c", CellKind::U8)])];
        assert_ne!(of(SPLIT), of(SHIFTED));
        assert_ne!(Shape::START.text("ab").text("c").version(), Shape::START.text("a").text("bc").version());
    }

    #[test]
    fn the_order_of_numbers_counts() {
        assert_ne!(Shape::START.numbers(&[8, 0, 4]).version(), Shape::START.numbers(&[8, 4, 0]).version());
    }
}
