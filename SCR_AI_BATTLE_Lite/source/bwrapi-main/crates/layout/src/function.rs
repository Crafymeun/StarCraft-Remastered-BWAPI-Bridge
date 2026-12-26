//! The game's own functions: where each one is, how it is called and what it takes. `A` is the tuple of arguments and
//! `R` the result. A convention names how the 32-bit game calls the function; the 64-bit game calls every function in
//! its platform's one convention.

use core::fmt;
use core::marker::PhantomData;

/// The caller removes the arguments.
pub struct Cdecl;
/// The function removes its arguments.
pub struct Stdcall;
/// A member function: the object goes in a register, the function removes the other arguments.
pub struct Thiscall;

/// The function pointer type a convention gives a signature.
pub trait Convention<A, R> {
    type Pointer: Copy;
}

macro_rules! located {
    ($(#[$doc:meta])* $name:ident, $make:ident, $place:ident) => {
        $(#[$doc])*
        pub struct $name<C, A, R = ()> {
            pub $place: usize,
            signature: PhantomData<fn() -> (C, A, R)>,
        }

        pub const fn $make<C, A, R>($place: usize) -> $name<C, A, R> {
            $name { $place, signature: PhantomData }
        }

        impl<C, A, R> Clone for $name<C, A, R> {
            fn clone(&self) -> Self {
                *self
            }
        }

        impl<C, A, R> Copy for $name<C, A, R> {}

        impl<C, A, R> fmt::Debug for $name<C, A, R> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, concat!(stringify!($name), "({:#x})"), self.$place)
            }
        }
    };
}

located!(
    /// A function at `rva` in the game's module.
    Function, function, rva
);
located!(
    /// A function at entry `index` of an object's vtable.
    Entry, entry, index
);
located!(
    /// A function whose address the game keeps in the field at byte `offset` of an object.
    Handler, handler, offset
);

impl<C: Convention<A, R>, A, R> Function<C, A, R> {
    /// # Safety
    /// `module` is the base of the game module this layout describes.
    pub unsafe fn at(self, module: usize) -> C::Pointer {
        unsafe { at::<C, A, R>(module + self.rva) }
    }
}

impl<C: Convention<A, R>, A, R> Entry<C, A, R> {
    /// # Safety
    /// `address` is the function the entry holds.
    pub unsafe fn at(self, address: usize) -> C::Pointer {
        unsafe { at::<C, A, R>(address) }
    }
}

impl<C: Convention<A, R>, A, R> Handler<C, A, R> {
    /// # Safety
    /// `address` is the function the field holds.
    pub unsafe fn at(self, address: usize) -> C::Pointer {
        unsafe { at::<C, A, R>(address) }
    }
}

/// # Safety
/// `address` is a function of this signature.
pub unsafe fn at<C: Convention<A, R>, A, R>(address: usize) -> C::Pointer {
    const { assert!(size_of::<C::Pointer>() == size_of::<usize>()) };
    unsafe { core::mem::transmute_copy(&address) }
}

macro_rules! conventions {
    ($($argument:ident),*) => {
        impl<$($argument,)* R> Convention<($($argument,)*), R> for Cdecl {
            type Pointer = unsafe extern "C" fn($($argument),*) -> R;
        }
        impl<$($argument,)* R> Convention<($($argument,)*), R> for Stdcall {
            type Pointer = unsafe extern "system" fn($($argument),*) -> R;
        }
    };
}

macro_rules! member_conventions {
    ($this:ident $(, $argument:ident)*) => {
        conventions!($this $(, $argument)*);
        #[cfg(target_arch = "x86")]
        impl<$this, $($argument,)* R> Convention<($this, $($argument,)*), R> for Thiscall {
            type Pointer = unsafe extern "thiscall" fn($this $(, $argument)*) -> R;
        }
        #[cfg(not(target_arch = "x86"))]
        impl<$this, $($argument,)* R> Convention<($this, $($argument,)*), R> for Thiscall {
            type Pointer = unsafe extern "C" fn($this $(, $argument)*) -> R;
        }
    };
}

conventions!();
member_conventions!(A0);
member_conventions!(A0, A1);
member_conventions!(A0, A1, A2);
member_conventions!(A0, A1, A2, A3);
member_conventions!(A0, A1, A2, A3, A4);
member_conventions!(A0, A1, A2, A3, A4, A5);
member_conventions!(A0, A1, A2, A3, A4, A5, A6);
member_conventions!(A0, A1, A2, A3, A4, A5, A6, A7);
member_conventions!(A0, A1, A2, A3, A4, A5, A6, A7, A8);
member_conventions!(A0, A1, A2, A3, A4, A5, A6, A7, A8, A9);
member_conventions!(A0, A1, A2, A3, A4, A5, A6, A7, A8, A9, A10);
member_conventions!(A0, A1, A2, A3, A4, A5, A6, A7, A8, A9, A10, A11);
member_conventions!(A0, A1, A2, A3, A4, A5, A6, A7, A8, A9, A10, A11, A12);
member_conventions!(A0, A1, A2, A3, A4, A5, A6, A7, A8, A9, A10, A11, A12, A13);
member_conventions!(A0, A1, A2, A3, A4, A5, A6, A7, A8, A9, A10, A11, A12, A13, A14);
