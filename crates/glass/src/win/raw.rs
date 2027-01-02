//! What a graphics driver's own library expects in memory. Its headers fill
//! thousands of lines, of which a few dozen numbers are needed: where each field
//! is. They were read out of the makers' headers with a C compiler.
use windows::{
    Win32::{Foundation::*, System::LibraryLoader::*},
    core::*,
};

/// `N` times eight bytes, all zero at first, with fields at known places.
#[repr(C, align(16))]
pub struct Block<const N: usize>([u64; N]);
impl<const N: usize> Block<N> {
    pub fn new() -> Box<Self> {
        Box::new(Self([0; N]))
    }
    /// Puts `x` at `at` bytes from the beginning.
    pub fn set<T: Copy>(&mut self, at: usize, x: T) -> &mut Self {
        assert!(at + size_of::<T>() <= N * 8);
        // SAFETY: within the block, as just checked.
        unsafe { self.at(at).cast::<T>().write_unaligned(x) };
        self
    }
    /// Switches bits of the 32 at `at` on.
    pub fn flag(&mut self, at: usize, bits: u32) -> &mut Self {
        let old: u32 = self.get(at);
        self.set(at, old | bits)
    }
    pub fn off(&mut self, at: usize, bits: u32) -> &mut Self {
        let old: u32 = self.get(at);
        self.set(at, old & !bits)
    }
    /// Only for numbers and pointers, for which any bits are right.
    pub fn get<T: Copy>(&self, at: usize) -> T {
        assert!(at + size_of::<T>() <= N * 8);
        // SAFETY: within the block, as just checked.
        unsafe {
            (&raw const self.0)
                .cast::<u8>()
                .add(at)
                .cast::<T>()
                .read_unaligned()
        }
    }
    fn at(&mut self, at: usize) -> *mut u8 {
        // SAFETY: only called with a place within the block.
        unsafe { (&raw mut self.0).cast::<u8>().add(at) }
    }
    pub fn ptr(&mut self) -> *mut u8 {
        (&raw mut self.0).cast()
    }
}

/// A library of the graphics driver. Only from the folder of Windows itself, so
/// that nobody can put another one in its place.
pub fn library(name: PCWSTR) -> Option<HMODULE> {
    // SAFETY: a name that ends with a zero.
    unsafe { LoadLibraryExW(name, None, LOAD_LIBRARY_SEARCH_SYSTEM32) }.ok()
}
/// One of its functions.
///
/// # Safety
/// `F` has to be the type of that function.
pub unsafe fn function<F: Copy>(library: HMODULE, name: PCSTR) -> Option<F> {
    const { assert!(size_of::<F>() == size_of::<usize>()) };
    // SAFETY: a function's address is as large as `F`, and of its type.
    unsafe {
        let f = GetProcAddress(library, name)?;
        Some(std::mem::transmute_copy(&f))
    }
}
