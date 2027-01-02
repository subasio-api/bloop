use super::*;
use crate::{input::Touch, keys, wire::Shut};
use windows::Win32::{
    Security::*,
    System::{StationsAndDesktops::*, Threading::*},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

/// Whether Windows lets mouse and keys through now.
pub fn shut() -> Option<Shut> {
    // SAFETY: only asks. What is opened is closed again.
    unsafe {
        let Ok(desk) = OpenInputDesktop(Default::default(), false, DESKTOP_SWITCHDESKTOP) else {
            return Some(Shut::Windows);
        };
        let _ = CloseDesktop(desk);
        let front = GetForegroundWindow();
        let mut pid = 0;
        if front.is_invalid() || GetWindowThreadProcessId(front, Some(&mut pid)) == 0 {
            return None;
        }
        let ours = high(GetCurrentProcess()).unwrap_or(false);
        let program = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        // If it doesn't even say, it is of Windows itself.
        let theirs = high(program).unwrap_or(true);
        let _ = CloseHandle(program);
        (theirs && !ours).then_some(Shut::Administrator)
    }
}
unsafe fn high(program: HANDLE) -> Option<bool> {
    // SAFETY: writes one structure of the size it is told. The token is closed.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(program, TOKEN_QUERY, &mut token).ok()?;
        let mut is = TOKEN_ELEVATION::default();
        let (to, mut len) = (
            Some((&raw mut is).cast()),
            size_of::<TOKEN_ELEVATION>() as u32,
        );
        let done = GetTokenInformation(token, TokenElevation, to, len, &mut len);
        let _ = CloseHandle(token);
        done.ok().map(|()| is.TokenIsElevated != 0)
    }
}

/// Mouse and keys of this computer, moved from elsewhere. Lets go of everything
/// when it is dropped.
pub struct Fingers {
    /// Of the screen that is seen.
    place: RECT,
    buttons: u8,
    keys: Vec<u8>,
}
/// A point of the screen as Windows wants it: 0 to 65535 across all screens.
fn across(at: u16, from: i32, to: i32, first: i32, wide: i32) -> i32 {
    let (len, wide) = (i64::from((to - from - 1).max(0)), i64::from(wide.max(1)));
    let point = i64::from(from) + (i64::from(at) * len + 32_767) / 65_535 - i64::from(first);
    // Windows rounds down when it goes back, so this rounds up.
    ((point * 65_536 + wide - 1) / wide) as i32
}
fn mouse(dx: i32, dy: i32, data: i32, flags: MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: data as u32,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}
fn key(key: u8, down: bool) -> Option<INPUT> {
    let scan = keys::to_windows(key)?;
    let mut flags = KEYEVENTF_SCANCODE;
    if scan >> 8 == 0xE0 {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if !down {
        flags |= KEYEVENTF_KEYUP;
    }
    Some(INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(0),
                wScan: scan & 0xFF,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    })
}
impl Fingers {
    pub fn new(monitor: &Monitor) -> Self {
        Self {
            place: monitor.place,
            buttons: 0,
            keys: vec![],
        }
    }
    /// The screen changed, or another one is seen.
    pub fn over(&mut self, monitor: &Monitor) {
        self.place = monitor.place;
    }
    fn what(&mut self, touch: &Touch) -> Vec<INPUT> {
        match *touch {
            Touch::Move { x, y } => vec![mouse(x, y, 0, MOUSEEVENTF_MOVE)],
            Touch::At { x, y } => {
                super::screen::real_points();
                // SAFETY: only asks.
                let [left, top, w, h] = [
                    SM_XVIRTUALSCREEN,
                    SM_YVIRTUALSCREEN,
                    SM_CXVIRTUALSCREEN,
                    SM_CYVIRTUALSCREEN,
                ]
                .map(|what| unsafe { GetSystemMetrics(what) });
                let p = self.place;
                let x = across(x, p.left, p.right, left, w);
                let y = across(y, p.top, p.bottom, top, h);
                let flags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
                vec![mouse(x, y, 0, flags)]
            }
            Touch::Wheel { x, y } => {
                let turns = [(y, MOUSEEVENTF_WHEEL), (x, MOUSEEVENTF_HWHEEL)];
                (turns.into_iter().filter(|(by, _)| *by != 0))
                    .map(|(by, flags)| mouse(0, 0, by, flags))
                    .collect()
            }
            Touch::Button { button, down } => {
                let (press, release, which) = match button {
                    0 => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 0),
                    1 => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, 0),
                    2 => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, 0),
                    3 | 4 => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, i32::from(button) - 2),
                    _ => return vec![],
                };
                let bit = 1 << button;
                // It may be the person at this computer who holds it.
                if !down && self.buttons & bit == 0 {
                    return vec![];
                }
                self.buttons = if down {
                    self.buttons | bit
                } else {
                    self.buttons & !bit
                };
                vec![mouse(0, 0, which, if down { press } else { release })]
            }
            Touch::Key { key: k, down } => {
                if !down && !self.keys.contains(&k) {
                    return vec![];
                }
                self.keys.retain(|held| *held != k);
                if down {
                    self.keys.push(k);
                }
                key(k, down).into_iter().collect()
            }
        }
    }
    /// All of it at once, so nothing else comes in between.
    pub fn touch(&mut self, touches: &[Touch]) -> crate::Result<()> {
        let all: Vec<INPUT> = touches.iter().flat_map(|t| self.what(t)).collect();
        if all.is_empty() {
            return Ok(());
        }
        // SAFETY: Windows is told how large each one is.
        let done = unsafe { SendInput(&all, size_of::<INPUT>() as i32) };
        if done as usize != all.len() {
            let why = shut().unwrap_or(Shut::Windows);
            return Err(why.words().into());
        }
        Ok(())
    }
    pub fn let_go(&mut self) {
        let keys = self.keys.clone().into_iter();
        let keys = keys.map(|key| Touch::Key { key, down: false });
        let held = self.buttons;
        let buttons = (0..5).filter(|b| held >> b & 1 == 1);
        let buttons = buttons.map(|button| Touch::Button {
            button,
            down: false,
        });
        let all: Vec<_> = keys.chain(buttons).collect();
        let _ = self.touch(&all);
    }
}
impl Drop for Fingers {
    fn drop(&mut self) {
        self.let_go();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Goes back the way Windows does.
    #[test]
    fn a_point_is_the_same_on_both_computers() {
        for (first, wide) in [
            (0, 1920),
            (0, 2560),
            (-1920, 5760),
            (-3840, 7680),
            (0, 1366),
        ] {
            for (from, to) in [
                (first, first + 1366),
                (0, 1366),
                (first + wide - 1280, first + wide),
            ] {
                for point in 0..to - from {
                    let at = i64::from(point) * 65_535 / i64::from(to - from - 1);
                    let x = i64::from(across(at as u16, from, to, first, wide));
                    let back = x * i64::from(wide) / 65_536 + i64::from(first);
                    assert_eq!(back, i64::from(from + point), "{first} {wide} {from} {to}");
                }
            }
        }
    }
    #[test]
    fn keys_of_the_second_set_say_so() {
        let about = |k, down| {
            // SAFETY: it was made as a key.
            let i = unsafe { key(k, down).unwrap().Anonymous.ki };
            (i.wVk.0, i.wScan, i.dwFlags)
        };
        // W, and the arrow to the right.
        assert_eq!(about(0x1A, true), (0, 0x11, KEYEVENTF_SCANCODE));
        let right = KEYEVENTF_SCANCODE | KEYEVENTF_EXTENDEDKEY;
        assert_eq!(about(0x4F, true), (0, 0x4D, right));
        assert_eq!(about(0x4F, false), (0, 0x4D, right | KEYEVENTF_KEYUP));
        assert!(key(0xFF, true).is_none());
    }
    #[test]
    fn what_is_held_is_known() {
        let mut f = Fingers {
            place: RECT::default(),
            buttons: 0,
            keys: vec![],
        };
        // Only made, not sent to Windows.
        f.what(&Touch::Key { key: 4, down: true });
        f.what(&Touch::Key { key: 4, down: true });
        f.what(&Touch::Button {
            button: 1,
            down: true,
        });
        assert_eq!((f.keys.len(), f.buttons), (1, 2));
        f.what(&Touch::Key {
            key: 4,
            down: false,
        });
        f.what(&Touch::Button {
            button: 1,
            down: false,
        });
        assert!(
            f.what(&Touch::Button {
                button: 7,
                down: true
            })
            .is_empty()
        );
        assert_eq!((f.keys.len(), f.buttons), (0, 0));
    }
    /// Windows gives a new thread the size of the desktop in points of its own, which
    /// are others as soon as two screens are scaled differently.
    #[test]
    fn a_place_is_the_same_from_whichever_thread_it_is_touched() {
        let place = |real: bool| {
            let there = move || {
                if real {
                    super::super::screen::real_points();
                }
                let monitor = super::super::monitors().ok()?.into_iter().next()?;
                Some(monitor)
            };
            let monitor = std::thread::spawn(there).join().unwrap()?;
            let touch = move || {
                if real {
                    super::super::screen::real_points();
                }
                let input = Fingers::new(&monitor).what(&Touch::At {
                    x: 32_768,
                    y: 32_768,
                });
                // SAFETY: a place is always one of the mouse.
                let at = unsafe { input[0].Anonymous.mi };
                (at.dx, at.dy)
            };
            Some(std::thread::spawn(touch).join().unwrap())
        };
        assert_eq!(place(false), place(true));
    }
}
