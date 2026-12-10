//! What the tray icon shows (item 95): normal, a dot for something new, receiving (with the
//! percent in the tooltip), or Do not disturb. Pure: the state in, the mark and words out.

/// What is true right now. The window reports `unread` and `receiving`; Do not disturb is the
/// tray menu's own switch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrayState {
    /// Something arrived while the window wasn't looked at.
    pub unread: bool,
    /// Percent of the files coming in now, if any are.
    pub receiving: Option<u8>,
    pub dnd: bool,
}

/// The dot drawn on the icon, in its corner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    None,
    Unread,
    Receiving,
    Dnd,
}

impl TrayState {
    /// One mark at a time. Do not disturb wins, so the dot never calls for attention the person
    /// asked not to get; a transfer in progress comes before something merely unread.
    pub fn mark(&self) -> Mark {
        if self.dnd {
            Mark::Dnd
        } else if self.receiving.is_some() {
            Mark::Receiving
        } else if self.unread {
            Mark::Unread
        } else {
            Mark::None
        }
    }

    pub fn tooltip(&self) -> String {
        let mut text = String::from("bloop");
        if self.dnd {
            text.push_str(" · Do not disturb");
        }
        if let Some(percent) = self.receiving {
            text.push_str(&format!(" · receiving {}%", percent.min(100)));
        }
        if self.unread && !self.dnd {
            text.push_str(" · something new");
        }
        text
    }
}

/// RGBA of the dot's colour for each mark.
fn colour(mark: Mark) -> Option<[u8; 4]> {
    match mark {
        Mark::None => None,
        Mark::Unread => Some([0xf5, 0x9e, 0x0b, 0xff]),
        Mark::Receiving => Some([0x22, 0xd3, 0xee, 0xff]),
        Mark::Dnd => Some([0x9c, 0xa3, 0xaf, 0xff]),
    }
}

/// `rgba` (width × height × 4) with the mark's dot drawn in the bottom-right corner; the same
/// pixels for `Mark::None`.
pub fn with_mark(rgba: &[u8], width: u32, height: u32, mark: Mark) -> Vec<u8> {
    let mut out = rgba.to_vec();
    let Some(dot) = colour(mark) else { return out };
    let radius = (width.min(height) as f32 * 0.22).max(2.0);
    let (cx, cy) = (width as f32 - radius - 1.0, height as f32 - radius - 1.0);
    for y in 0..height {
        for x in 0..width {
            let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
            if dx * dx + dy * dy <= radius * radius {
                let at = ((y * width + x) * 4) as usize;
                if let Some(px) = out.get_mut(at..at + 4) {
                    px.copy_from_slice(&dot);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(unread: bool, receiving: Option<u8>, dnd: bool) -> TrayState {
        TrayState { unread, receiving, dnd }
    }

    #[test]
    fn nothing_going_on_is_plain() {
        assert_eq!(TrayState::default().mark(), Mark::None);
        assert_eq!(TrayState::default().tooltip(), "bloop");
    }

    #[test]
    fn unread_shows_a_dot() {
        assert_eq!(s(true, None, false).mark(), Mark::Unread);
        assert_eq!(s(true, None, false).tooltip(), "bloop · something new");
    }

    #[test]
    fn receiving_comes_before_unread_and_shows_the_percent() {
        let state = s(true, Some(42), false);
        assert_eq!(state.mark(), Mark::Receiving);
        assert_eq!(state.tooltip(), "bloop · receiving 42% · something new");
        assert!(s(false, Some(250), false).tooltip().ends_with("receiving 100%"));
    }

    #[test]
    fn do_not_disturb_wins_and_hides_the_unread_words() {
        let state = s(true, None, true);
        assert_eq!(state.mark(), Mark::Dnd);
        assert_eq!(state.tooltip(), "bloop · Do not disturb");
        assert_eq!(s(false, Some(5), true).mark(), Mark::Dnd);
    }

    #[test]
    fn a_mark_changes_only_the_corner() {
        let (w, h) = (32u32, 32u32);
        let plain = vec![10u8; (w * h * 4) as usize];
        assert_eq!(with_mark(&plain, w, h, Mark::None), plain);
        let marked = with_mark(&plain, w, h, Mark::Unread);
        let at = |x: u32, y: u32| ((y * w + x) * 4) as usize;
        assert_eq!(&marked[at(26, 26)..at(26, 26) + 4], &[0xf5, 0x9e, 0x0b, 0xff]);
        assert_eq!(&marked[at(2, 2)..at(2, 2) + 4], &[10, 10, 10, 10]);
    }

    #[test]
    fn each_mark_has_its_own_colour() {
        let plain = vec![0u8; 16 * 16 * 4];
        let a = with_mark(&plain, 16, 16, Mark::Unread);
        let b = with_mark(&plain, 16, 16, Mark::Receiving);
        let c = with_mark(&plain, 16, 16, Mark::Dnd);
        assert!(a != b && b != c && a != c);
    }
}
