//! What the ABI declares, as its definitions state it: `export!`, `abi_struct!`, `abi_enum!` and `constants!` keep each
//! item's Rust definition and its description in one place, and `generate` writes the header, the bindings and the
//! reference from the descriptions.

use std::ffi::{c_char, c_void};

/// A type's names in C, C# and Python ctypes. `{}` in the C name marks where a parameter's name goes.
pub struct Names {
    pub c: String,
    pub csharp: String,
    pub python: String,
}

fn names(c: impl Into<String>, csharp: impl Into<String>, python: impl Into<String>) -> Names {
    Names { c: c.into(), csharp: csharp.into(), python: python.into() }
}

/// A type a struct field has.
pub trait FieldType {
    fn names() -> Names;
    /// The names of the field when its bytes are UTF-8 text.
    fn text_names() -> Names {
        Self::names()
    }
}

/// A type a function takes.
pub trait ParamType {
    fn names() -> Names;
    /// A string the C# binding marshals as UTF-8.
    const UTF8: bool = false;
}

/// A type a function returns.
pub trait ResultType {
    const C: &'static str;
    const CSHARP: &'static str;
    const PYTHON: &'static str;
}

pub struct Field {
    pub name: &'static str,
    pub doc: &'static [&'static str],
    pub names: fn() -> Names,
    pub csharp: Option<&'static str>,
}

pub struct Struct {
    pub name: &'static str,
    pub doc: &'static [&'static str],
    pub fields: &'static [Field],
}

impl Struct {
    pub fn python(&self) -> &'static str {
        self.name.strip_prefix("Bwr").unwrap_or(self.name)
    }
}

/// A `#[repr(C)]` struct of the ABI.
pub trait AbiStruct {
    const STRUCT: Struct;
}

/// A type of the ABI with a description of its own.
pub trait Documented {
    const DOC: &'static [&'static str];
}

pub struct Param {
    pub name: &'static str,
    pub names: fn() -> Names,
    pub utf8: bool,
    pub csharp: Option<&'static str>,
}

pub struct Export {
    pub name: &'static str,
    pub doc: &'static [&'static str],
    pub params: &'static [Param],
    pub result_c: &'static str,
    pub result_csharp: &'static str,
    pub result_python: &'static str,
}

/// A table of named values; its description lists each entry as `- \`NAME\`: …`.
pub struct Constants<T: 'static, const N: usize> {
    pub doc: &'static [&'static str],
    pub entries: [(&'static str, T); N],
}

/// Doc lines as the description text: each line without the space that follows `///`.
pub fn text(doc: &[&str]) -> String {
    doc.iter().map(|line| line.strip_prefix(' ').unwrap_or(line)).collect::<Vec<_>>().join("\n")
}

/// Declares an exported function and its description, `<name>::EXPORT`. A parameter's `#[csharp = "…"]`
/// is its whole C# declaration where the type alone does not give it.
macro_rules! export {
    (
        $(#[doc = $doc:literal])*
        pub unsafe extern "C" fn $name:ident($($(#[csharp = $csharp:literal])? $param:ident: $ty:ty),* $(,)?) $(-> $result:ty)? $body:block
    ) => {
        $(#[doc = $doc])*
        #[no_mangle]
        pub unsafe extern "C" fn $name($($param: $ty),*) $(-> $result)? $body

        export!(@describe $name, [$($doc),*], [$({ $param, $ty, [$($csharp)?] })*], [$($result)?]);
    };
    (
        $(#[doc = $doc:literal])*
        pub extern "C" fn $name:ident($($(#[csharp = $csharp:literal])? $param:ident: $ty:ty),* $(,)?) $(-> $result:ty)? $body:block
    ) => {
        $(#[doc = $doc])*
        #[no_mangle]
        pub extern "C" fn $name($($param: $ty),*) $(-> $result)? $body

        export!(@describe $name, [$($doc),*], [$({ $param, $ty, [$($csharp)?] })*], [$($result)?]);
    };
    (@describe $name:ident, [$($doc:literal),*], [$({ $param:ident, $ty:ty, [$($csharp:literal)?] })*], [$($result:ty)?]) => {
        #[doc(hidden)]
        pub(crate) mod $name {
            #[allow(unused_imports)]
            use super::*;

            /// Unused when `generate::FUNCTIONS` does not list the function: the reference would miss it.
            #[deny(dead_code)]
            pub(crate) const EXPORT: $crate::abi::Export = $crate::abi::Export {
                name: stringify!($name),
                doc: &[$($doc),*],
                params: &[$($crate::abi::Param {
                    name: stringify!($param),
                    names: <$ty as $crate::abi::ParamType>::names,
                    utf8: <$ty as $crate::abi::ParamType>::UTF8,
                    csharp: export!(@option $($csharp)?),
                }),*],
                result_c: <export!(@result $($result)?) as $crate::abi::ResultType>::C,
                result_csharp: <export!(@result $($result)?) as $crate::abi::ResultType>::CSHARP,
                result_python: <export!(@result $($result)?) as $crate::abi::ResultType>::PYTHON,
            };
        }
    };
    (@option) => { None };
    (@option $csharp:literal) => { Some($csharp) };
    (@result) => { () };
    (@result $result:ty) => { $result };
}

/// Declares a struct of the ABI and its description. A field's `#[csharp = "…"]` is its C# type where the Rust type
/// alone does not give it, `#[abi(text)]` marks bytes of UTF-8 text, and `#[abi(tables)]` the frame's table pointers,
/// which the generator writes from the engine tables.
macro_rules! abi_struct {
    (
        $(#[doc = $doc:literal])*
        #[repr(C)]
        $(#[derive($($derive:ident),*)])?
        pub struct $name:ident {
            $(
                $(#[doc = $field_doc:literal])*
                $(#[csharp = $csharp:literal])?
                $(#[abi($marker:ident)])?
                pub $field:ident: $ty:ty,
            )*
        }
    ) => {
        $(#[doc = $doc])*
        #[repr(C)]
        $(#[derive($($derive),*)])?
        pub struct $name {
            $(
                $(#[doc = $field_doc])*
                pub $field: $ty,
            )*
        }

        impl $crate::abi::AbiStruct for $name {
            const STRUCT: $crate::abi::Struct = $crate::abi::Struct {
                name: stringify!($name),
                doc: &[$($doc),*],
                fields: abi_struct!(@fields [] $({
                    $field, [$($field_doc),*], $ty, [$($csharp)?], [$($marker)?]
                })*),
            };
        }
    };
    (@fields [$($done:expr,)*]) => { &[$($done,)*] };
    (@fields [$($done:expr,)*] { $field:ident, [$($doc:literal),*], $ty:ty, [$($csharp:literal)?], [tables] } $($rest:tt)*) => {
        abi_struct!(@fields [$($done,)*] $($rest)*)
    };
    (@fields [$($done:expr,)*] { $field:ident, [$($doc:literal),*], $ty:ty, [$($csharp:literal)?], [$($marker:ident)?] } $($rest:tt)*) => {
        abi_struct!(@fields [$($done,)* $crate::abi::Field {
            name: stringify!($field),
            doc: &[$($doc),*],
            names: abi_struct!(@names $ty, $($marker)?),
            csharp: export!(@option $($csharp)?),
        },] $($rest)*)
    };
    (@names $ty:ty,) => { <$ty as $crate::abi::FieldType>::names };
    (@names $ty:ty, text) => { <$ty as $crate::abi::FieldType>::text_names };
}

/// Declares the status enum of the ABI, its variants and their descriptions.
macro_rules! abi_enum {
    (
        $(#[doc = $doc:literal])*
        #[repr(u32)]
        $(#[derive($($derive:ident),*)])?
        pub enum $name:ident {
            $(
                $(#[doc = $variant_doc:literal])*
                $variant:ident = $value:literal,
            )*
        }
    ) => {
        $(#[doc = $doc])*
        #[repr(u32)]
        $(#[derive($($derive),*)])?
        pub enum $name {
            $(
                $(#[doc = $variant_doc])*
                $variant = $value,
            )*
        }

        impl $crate::abi::Documented for $name {
            const DOC: &'static [&'static str] = &[$($doc),*];
        }

        impl $name {
            pub(crate) const VARIANTS: &'static [(&'static str, u32, &'static [&'static str])] =
                &[$((stringify!($variant), $value, &[$($variant_doc),*])),*];
        }
    };
}

/// Declares a type alias of the ABI and its description.
macro_rules! typedef {
    ($(#[doc = $doc:literal])* pub type $name:ident = $ty:ty;) => {
        $(#[doc = $doc])*
        pub type $name = $ty;

        impl $crate::abi::Documented for $name {
            const DOC: &'static [&'static str] = &[$($doc),*];
        }
    };
}

/// Declares a table of named values: its description, then `- \`NAME\`: …` for each entry.
macro_rules! constants {
    (
        $(#[doc = $doc:literal])*
        pub const $name:ident: [(&str, $ty:ty); $count:literal] = $entries:expr;
    ) => {
        $(#[doc = $doc])*
        pub const $name: $crate::abi::Constants<$ty, $count> = $crate::abi::Constants {
            doc: &[$($doc),*],
            entries: $entries,
        };
    };
}

macro_rules! scalar {
    ($($ty:ty: $c:literal, $csharp:literal, $python:literal;)*) => {
        $(
            impl FieldType for $ty {
                fn names() -> Names {
                    names($c, $csharp, $python)
                }
            }

            impl ParamType for $ty {
                fn names() -> Names {
                    names($c, $csharp, $python)
                }
            }
        )*
    };
}

scalar! {
    u8: "uint8_t", "byte", "c_uint8";
    u16: "uint16_t", "ushort", "c_uint16";
    u32: "uint32_t", "uint", "c_uint32";
    u64: "uint64_t", "ulong", "c_uint64";
    i8: "int8_t", "sbyte", "c_int8";
    i16: "int16_t", "short", "c_int16";
    i32: "int32_t", "int", "c_int32";
    f32: "float", "float", "c_float";
}

impl<T: FieldType, const N: usize> FieldType for [T; N] {
    fn names() -> Names {
        let element = T::names();
        names(format!("{}[{N}]", element.c), format!("fixed {}[{N}]", element.csharp), format!("{} * {N}", element.python))
    }

    fn text_names() -> Names {
        names(format!("char[{N}]"), format!("fixed byte[{N}]"), format!("c_char * {N}"))
    }
}

impl FieldType for *const u8 {
    fn names() -> Names {
        names("const uint8_t*", "byte*", "POINTER(c_uint8)")
    }

    fn text_names() -> Names {
        <*const c_char as FieldType>::names()
    }
}

impl FieldType for *const u64 {
    fn names() -> Names {
        names("const uint64_t*", "ulong*", "POINTER(c_uint64)")
    }
}

impl FieldType for *const c_char {
    fn names() -> Names {
        names("const char*", "byte*", "c_char_p")
    }
}

impl<T: AbiStruct> FieldType for *const T {
    fn names() -> Names {
        let abi = T::STRUCT;
        names(format!("const {}*", abi.name), format!("{}*", abi.name), format!("POINTER({})", abi.python()))
    }
}

impl<T: AbiStruct> ParamType for *const T {
    fn names() -> Names {
        let abi = T::STRUCT;
        names(format!("const {}*", abi.name), format!("{}*", abi.name), format!("POINTER({})", abi.python()))
    }
}

impl<T: AbiStruct> ParamType for *mut T {
    fn names() -> Names {
        let abi = T::STRUCT;
        names(format!("{}*", abi.name), format!("{}*", abi.name), format!("POINTER({})", abi.python()))
    }
}

macro_rules! param {
    ($($ty:ty: $c:literal, $csharp:literal, $python:literal $(, $utf8:literal)?;)*) => {
        $(
            impl ParamType for $ty {
                fn names() -> Names {
                    names($c, $csharp, $python)
                }
                $(const UTF8: bool = $utf8;)?
            }
        )*
    };
}

param! {
    *const f32: "const float*", "float*", "POINTER(c_float)";
    *const i32: "const int32_t*", "int*", "POINTER(c_int32)";
    *const u64: "const uint64_t*", "ulong*", "POINTER(c_uint64)";
    *const u32: "const uint32_t*", "uint*", "POINTER(c_uint32)";
    *mut c_void: "void*", "nint", "c_void_p";
    *mut crate::BwrSession: "BwrSession*", "nint", "c_void_p";
    *const crate::BwrSession: "const BwrSession*", "nint", "c_void_p";
    *mut *mut crate::BwrSession: "BwrSession**", "out nint", "POINTER(c_void_p)";
    *mut *const crate::BwrFrame: "const BwrFrame**", "out BwrFrame*", "POINTER(POINTER(Frame))";
    *mut *const crate::BwrPictures: "const BwrPictures**", "out BwrPictures*", "POINTER(POINTER(Pictures))";
    *const c_char: "const char*", "string", "c_char_p", true;
    *mut c_char: "char*", "byte*", "c_void_p";
    *mut u8: "uint8_t*", "byte*", "c_void_p";
    *const u8: "const uint8_t*", "byte*", "c_void_p";
    *mut u32: "uint32_t*", "out uint", "POINTER(c_uint32)";
    *mut i32: "int32_t*", "out int", "POINTER(c_int32)";
    *mut u64: "uint64_t*", "out ulong", "POINTER(c_uint64)";
    Option<extern "C" fn(*mut c_void)>: "void (*{})(void* user)", "nint", "CFUNCTYPE(None, c_void_p)";
    Option<crate::BwrInputCallback>: "BwrInputCallback", "nint", "CFUNCTYPE(c_int32, POINTER(Input), c_void_p)";
}

macro_rules! result {
    ($($ty:ty: $c:literal, $csharp:literal, $python:literal;)*) => {
        $(
            impl ResultType for $ty {
                const C: &'static str = $c;
                const CSHARP: &'static str = $csharp;
                const PYTHON: &'static str = $python;
            }
        )*
    };
}

result! {
    (): "void", "void", "None";
    u32: "uint32_t", "uint", "c_uint32";
    crate::BwrStatus: "BwrStatus", "BwrStatus", "c_uint32";
    *const c_char: "const char*", "nint", "c_char_p";
}
