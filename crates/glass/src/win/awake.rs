use std::sync::{Mutex, PoisonError};
use windows::Win32::{Media::*, System::Threading::*};

/// How many there are. The last one turns it off.
static KEPT: Mutex<usize> = Mutex::new(0);

/// Windows wakes programs, its own decoder among them, only every 16 ms unless
/// one asks for more. Here that made decoding a picture take 12 ms and not 3.
/// Only for as long as this is kept, because it costs some battery.
pub struct Awake(());
impl Awake {
    #[expect(clippy::new_without_default, reason = "it does something")]
    pub fn new() -> Self {
        let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
        *kept += 1;
        if *kept == 1 {
            // Also while the window is covered, which Windows 11 leaves out otherwise.
            Self::always(true);
        }
        // SAFETY: a plain call, undone in `drop`.
        unsafe { timeBeginPeriod(1) };
        Self(())
    }
    fn always(on: bool) {
        let ignore = PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION;
        let state = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            // Named but not set: never leave it out. Not named: as Windows likes.
            ControlMask: if on { ignore } else { 0 },
            StateMask: 0,
        };
        // SAFETY: Windows is told how large the value is. Older ones refuse it.
        let _ = unsafe {
            SetProcessInformation(
                GetCurrentProcess(),
                ProcessPowerThrottling,
                (&raw const state).cast(),
                size_of_val(&state) as u32,
            )
        };
    }
}
impl Drop for Awake {
    fn drop(&mut self) {
        // SAFETY: undoes what `new` did.
        unsafe { timeEndPeriod(1) };
        let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
        *kept -= 1;
        if *kept == 0 {
            Self::always(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    /// Fails without it: then ten short sleeps take about 156 ms.
    #[test]
    fn a_short_sleep_is_short() {
        let _awake = super::Awake::new();
        // Another program may hold it up, so the best of some counts.
        let took = (0..10).map(|_| {
            let from = Instant::now();
            (0..10).for_each(|_| std::thread::sleep(Duration::from_millis(1)));
            from.elapsed()
        });
        assert!(took.min().unwrap() < Duration::from_millis(60));
    }
}
