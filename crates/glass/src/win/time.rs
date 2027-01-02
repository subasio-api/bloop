use crate::Us;
use std::sync::OnceLock;
use windows::Win32::System::{Performance::*, Threading::*};
use windows::core::w;

fn per_second() -> i64 {
    static N: OnceLock<i64> = OnceLock::new();
    *N.get_or_init(|| {
        let mut n = 0;
        // SAFETY: writes one number.
        let _ = unsafe { QueryPerformanceFrequency(&mut n) };
        n.max(1)
    })
}
/// Microseconds of the clock Windows also uses to say when a picture was made.
pub fn now() -> Us {
    let mut ticks = 0;
    // SAFETY: writes one number.
    let _ = unsafe { QueryPerformanceCounter(&mut ticks) };
    from_ticks(ticks)
}
pub(super) fn from_ticks(ticks: i64) -> Us {
    (i128::from(ticks) * 1_000_000 / i128::from(per_second())) as Us
}

/// This thread goes before those of other programs, as that of a game or of sound
/// does. Without it a game that uses the whole processor holds the picture up.
pub struct Urgent(Option<windows::Win32::Foundation::HANDLE>);
impl Urgent {
    #[expect(clippy::new_without_default, reason = "it does something")]
    pub fn new() -> Self {
        let mut group = 0;
        // SAFETY: a name of Windows' own list. Undone in `drop`, on this thread, as
        // the handle can't leave it.
        unsafe {
            let handle = AvSetMmThreadCharacteristicsW(w!("Games"), &mut group).ok();
            if let Some(h) = handle {
                let _ = AvSetMmThreadPriority(h, AVRT_PRIORITY_HIGH);
            } else {
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
            }
            Self(handle)
        }
    }
}
impl Drop for Urgent {
    fn drop(&mut self) {
        // SAFETY: what `new` was given.
        unsafe {
            match self.0 {
                Some(h) => drop(AvRevertMmThreadCharacteristics(h)),
                None => drop(SetThreadPriority(
                    GetCurrentThread(),
                    THREAD_PRIORITY_NORMAL,
                )),
            }
        }
    }
}
