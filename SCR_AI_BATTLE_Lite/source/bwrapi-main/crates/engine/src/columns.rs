#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellKind {
    U8 = 1,
    U16 = 2,
    U32 = 3,
    U64 = 4,
    I16 = 5,
    I32 = 6,
    Text = 7,
    F32 = 8,
}

impl CellKind {
    pub const fn bytes(self) -> usize {
        match self {
            Self::U8 => 1,
            Self::U16 | Self::I16 => 2,
            Self::U32 | Self::I32 | Self::F32 => 4,
            Self::U64 | Self::Text => 8,
        }
    }
}

/// A text cell: `length` bytes of UTF-8 at `offset` in its table's text, followed by a NUL. An empty text is offset 0,
/// where a table's text, when it has any, starts with a NUL.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Text {
    pub offset: u32,
    pub length: u32,
}

/// Adds `text` to `pool`, the text of a table's text cells: each followed by a NUL, and empty or starting with the NUL
/// an empty cell points at.
pub(crate) fn add_text(pool: &mut Vec<u8>, text: &str) -> Text {
    if text.is_empty() {
        return Text::default();
    }
    if pool.is_empty() {
        pool.push(0);
    }
    let offset = pool.len() as u32;
    pool.extend_from_slice(text.as_bytes());
    pool.push(0);
    Text { offset, length: text.len() as u32 }
}

pub(crate) fn text_of(pool: &[u8], cell: Text) -> &str {
    let at = cell.offset as usize;
    pool.get(at..at + cell.length as usize).and_then(|bytes| std::str::from_utf8(bytes).ok()).unwrap_or("")
}

pub trait Cell: Copy {
    const UNKNOWN: Self;
    const KIND: CellKind;
}

macro_rules! cell {
    ($($ty:ty => $unknown:expr, $kind:ident;)*) => {
        $(
            impl Cell for $ty {
                const UNKNOWN: Self = $unknown;
                const KIND: CellKind = CellKind::$kind;
            }

            const _: () = assert!(std::mem::size_of::<$ty>() == CellKind::$kind.bytes());
        )*
    };
}

cell! {
    u8 => u8::MAX, U8;
    u16 => u16::MAX, U16;
    u32 => u32::MAX, U32;
    u64 => u64::MAX, U64;
    i16 => i16::MIN, I16;
    i32 => i32::MIN, I32;
    f32 => f32::NAN, F32;
    Text => Text { offset: 0, length: 0 }, Text;
}

pub const fn flag(value: bool) -> u8 {
    value as u8
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColumnInfo {
    pub name: &'static str,
    pub kind: CellKind,
    pub doc: &'static str,
}

/// A table as a type: its documentation and columns, known without a value, and the storage a reader fills and a
/// publisher copies. Only `table!` implements it.
pub trait Table {
    const DOC: &'static str;
    const COLUMNS: &'static [ColumnInfo];
    fn rows(&self) -> usize;
    fn column_ptr(&self, index: usize) -> *const u8;
    /// The text the table's text cells point into.
    fn text(&self) -> &[u8];
    fn clear(&mut self);
    fn set_rows(&mut self, rows: usize);
    /// Empties every column and makes room for `rows` cells; the cells are written through `column_mut_ptr`, then `set_len`.
    fn reserve_rows(&mut self, rows: usize);
    /// # Safety
    /// Every column holds `rows` initialized cells in its reserved room.
    unsafe fn set_len(&mut self, rows: usize);
    fn column_mut_ptr(&mut self, index: usize) -> *mut u8;
    fn text_mut(&mut self) -> &mut Vec<u8>;
}

/// The read side of any table as an object, for code that walks every table and names none: the row count and each
/// column's first cell and the text its text cells point into. A `Table` is one.
pub trait Columns {
    fn rows(&self) -> usize;
    fn column_ptr(&self, index: usize) -> *const u8;
    fn text(&self) -> &[u8];
}

impl<T: Table> Columns for T {
    fn rows(&self) -> usize {
        Table::rows(self)
    }

    fn column_ptr(&self, index: usize) -> *const u8 {
        Table::column_ptr(self, index)
    }

    fn text(&self) -> &[u8] {
        Table::text(self)
    }
}

/// The write side of any table as an object, which stays inside the crate: a publication fills a table by index. Every
/// cell type is plain bytes, so a column is filled by copying `rows * kind.bytes()` bytes. A `Table` is one.
pub(crate) trait ColumnsMut {
    fn reserve_rows(&mut self, rows: usize);
    /// # Safety
    /// Every column holds `rows` initialized cells in its reserved room.
    unsafe fn set_len(&mut self, rows: usize);
    fn column_mut_ptr(&mut self, index: usize) -> *mut u8;
    fn text_mut(&mut self) -> &mut Vec<u8>;
}

impl<T: Table> ColumnsMut for T {
    fn reserve_rows(&mut self, rows: usize) {
        Table::reserve_rows(self, rows)
    }

    unsafe fn set_len(&mut self, rows: usize) {
        unsafe { Table::set_len(self, rows) }
    }

    fn column_mut_ptr(&mut self, index: usize) -> *mut u8 {
        Table::column_mut_ptr(self, index)
    }

    fn text_mut(&mut self) -> &mut Vec<u8> {
        Table::text_mut(self)
    }
}

/// Declares a table and its row type; the `///` comments of table and columns become `DOC` and `ColumnInfo::doc`.
macro_rules! table {
    ($(#[doc = $doc:literal])* $name:ident, $row:ident { $($(#[doc = $cdoc:literal])* $col:ident: $ty:ty,)+ }) => {
        $(#[doc = $doc])*
        #[derive(Clone, Debug, Default, PartialEq)]
        pub struct $name {
            $($(#[doc = $cdoc])* pub $col: Vec<$ty>,)+
            /// The text the text cells point into.
            pub text: Vec<u8>,
        }

        /// One row of
        #[doc = concat!("[`", stringify!($name), "`].")]
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub struct $row {
            $($(#[doc = $cdoc])* pub $col: $ty,)+
        }

        impl $row {
            pub const UNKNOWN: Self = Self { $($col: <$ty as $crate::columns::Cell>::UNKNOWN,)+ };
        }

        impl $name {
            pub fn push(&mut self, row: $row) {
                $(self.$col.push(row.$col);)+
            }

            pub fn extend(&mut self, rows: &[$row]) {
                $(self.$col.extend(rows.iter().map(|row| row.$col));)+
            }

            pub fn row(&self, index: usize) -> Option<$row> {
                Some($row { $($col: *self.$col.get(index)?,)+ })
            }

            /// A text cell of this table holding `text`.
            pub fn add_text(&mut self, text: &str) -> $crate::columns::Text {
                $crate::columns::add_text(&mut self.text, text)
            }

            /// A text cell of this table holding text the game keeps (see [`crate::decode::text::decode`]).
            pub fn add_game_text(&mut self, bytes: &[u8]) -> $crate::columns::Text {
                $crate::columns::add_text(&mut self.text, &$crate::decode::text::decode(bytes))
            }

            /// The text of a text cell of this table.
            pub fn text_of(&self, cell: $crate::columns::Text) -> &str {
                $crate::columns::text_of(&self.text, cell)
            }
        }

        impl $crate::columns::Table for $name {
            const DOC: &'static str = concat!($($doc, "\n",)*);
            const COLUMNS: &'static [$crate::columns::ColumnInfo] = &[
                $($crate::columns::ColumnInfo {
                    name: stringify!($col),
                    kind: <$ty as $crate::columns::Cell>::KIND,
                    doc: concat!($($cdoc, "\n",)*),
                },)+
            ];

            fn rows(&self) -> usize {
                [$(self.$col.len(),)+][0]
            }

            fn column_ptr(&self, index: usize) -> *const u8 {
                [$(self.$col.as_ptr().cast::<u8>(),)+]
                    .get(index)
                    .copied()
                    .unwrap_or_else(|| panic!("column {index} out of range"))
            }

            fn text(&self) -> &[u8] {
                &self.text
            }

            fn clear(&mut self) {
                $(self.$col.clear();)+
                self.text.clear();
            }

            fn set_rows(&mut self, rows: usize) {
                $(self.$col.resize(rows, <$ty as $crate::columns::Cell>::UNKNOWN);)+
            }

            fn reserve_rows(&mut self, rows: usize) {
                $(
                    self.$col.clear();
                    self.$col.reserve(rows);
                )+
                self.text.clear();
            }

            unsafe fn set_len(&mut self, rows: usize) {
                $(unsafe { self.$col.set_len(rows) };)+
            }

            fn column_mut_ptr(&mut self, index: usize) -> *mut u8 {
                [$(self.$col.as_mut_ptr().cast::<u8>(),)+]
                    .get(index)
                    .copied()
                    .unwrap_or_else(|| panic!("column {index} out of range"))
            }

            fn text_mut(&mut self) -> &mut Vec<u8> {
                &mut self.text
            }
        }
    };
}

pub(crate) use table;
