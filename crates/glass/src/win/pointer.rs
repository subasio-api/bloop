use windows::Win32::{Graphics::Gdi::*, UI::WindowsAndMessaging::*};

/// How the pointer looks. The viewer draws it, so that it follows the hand at once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shape {
    pub w: u16,
    pub h: u16,
    /// The point of it that touches.
    pub x: u16,
    pub y: u16,
    /// Red, green, blue and how solid, for each point.
    pub rgba: Vec<u8>,
}
/// No pointer is larger, also when Windows shows everything larger.
const LARGEST: usize = 256;

#[derive(Debug, PartialEq, Eq)]
pub enum Pointed {
    Shape(Shape),
    /// A program hid it, as games do while the mouse turns the view, or shows it
    /// again.
    Hidden(bool),
}
/// Watches the pointer of this computer.
#[derive(Default)]
pub struct Pointer {
    shape: isize,
    hidden: Option<bool>,
}
impl Pointer {
    /// What changed since the last look.
    pub fn look(&mut self) -> Vec<Pointed> {
        let mut all = vec![];
        let mut now = CURSORINFO {
            cbSize: size_of::<CURSORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: writes one structure of the size it is told.
        if unsafe { GetCursorInfo(&mut now) }.is_err() {
            return all;
        }
        // While a finger or a pen is used there is none either, but nothing is locked.
        let there = now.flags == CURSOR_SHOWING && !now.hCursor.is_invalid();
        let hidden = !there && now.flags != CURSOR_SUPPRESSED;
        if self.hidden != Some(hidden) {
            self.hidden = Some(hidden);
            all.push(Pointed::Hidden(hidden));
        }
        if there && self.shape != now.hCursor.0 as isize {
            self.shape = now.hCursor.0 as isize;
            all.extend(shape(now.hCursor).map(Pointed::Shape));
        }
        all
    }
}
fn shape(cursor: HCURSOR) -> Option<Shape> {
    let mut about = ICONINFO::default();
    // SAFETY: the two pictures it gives are ours to delete, which is done.
    unsafe {
        GetIconInfo(cursor.into(), &mut about).ok()?;
        let color = points(about.hbmColor);
        let mask = points(about.hbmMask);
        let _ = DeleteObject(about.hbmColor.into());
        let _ = DeleteObject(about.hbmMask.into());
        let (w, h, mask) = mask?;
        let (h, rgba) = match color {
            Some((cw, ch, color)) if (cw, ch) == (w, h) => (h, colored(&color, &mask)),
            Some(_) => return None,
            // Without colors there are two masks, one below the other.
            None => (h / 2, inverted(w, h / 2, &mask)),
        };
        let (x, y) = (about.xHotspot, about.yHotspot);
        Some(Shape {
            w: w as u16,
            h: h as u16,
            x: x.min(w as u32 - 1) as u16,
            y: y.min(h as u32 - 1) as u16,
            rgba,
        })
    }
}
/// The points of a picture as blue, green, red and one more, from the top.
unsafe fn points(picture: HBITMAP) -> Option<(usize, usize, Vec<u8>)> {
    if picture.is_invalid() {
        return None;
    }
    // SAFETY: the buffer is as large as the size that is asked for.
    unsafe {
        let mut about = BITMAP::default();
        let size = size_of::<BITMAP>() as i32;
        GetObjectW(picture.into(), size, Some((&raw mut about).cast()));
        let (w, h) = (
            about.bmWidth.max(0) as usize,
            about.bmHeight.max(0) as usize,
        );
        if w == 0 || h < 2 || w > LARGEST || h > 2 * LARGEST {
            return None;
        }
        let mut all = vec![0; w * h * 4];
        let mut like = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let screen = GetDC(None);
        let to = Some(all.as_mut_ptr().cast());
        let lines = GetDIBits(screen, picture, 0, h as u32, to, &mut like, DIB_RGB_COLORS);
        ReleaseDC(None, screen);
        (lines == h as i32).then_some((w, h, all))
    }
}
fn colored(color: &[u8], mask: &[u8]) -> Vec<u8> {
    let (color, mask) = (color.as_chunks::<4>().0, mask.as_chunks::<4>().0);
    // Old ones don't say how solid they are. There the mask does.
    let old = color.iter().all(|p| p[3] == 0);
    let all = color.iter().zip(mask).flat_map(|(p, m)| {
        let solid = if !old {
            p[3]
        } else if m[0] == 0 {
            255
        } else {
            0
        };
        [p[2], p[1], p[0], solid]
    });
    all.collect()
}
/// Black, white, clear, and "the opposite of what is below", such as the line in a
/// text. What is below isn't known where it is drawn, so that becomes black with a
/// white edge.
fn inverted(w: usize, h: usize, mask: &[u8]) -> Vec<u8> {
    let mask = mask.as_chunks::<4>().0;
    let on = |part: usize, x: usize, y: usize| mask[(part * h + y) * w + x][0] != 0;
    let opposite = |x: usize, y: usize| on(0, x, y) && on(1, x, y);
    let mut all = vec![0; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let near = (y.saturating_sub(1)..=(y + 1).min(h - 1))
                .flat_map(|b| (x.saturating_sub(1)..=(x + 1).min(w - 1)).map(move |a| (a, b)));
            let point: [u8; 4] = match (on(0, x, y), on(1, x, y)) {
                (false, white) => [if white { 255 } else { 0 }; 3].into_iter().chain([255]),
                (true, true) => [0; 3].into_iter().chain([255]),
                (true, false) if near.into_iter().any(|(a, b)| opposite(a, b)) => {
                    [255; 3].into_iter().chain([255])
                }
                _ => [0; 3].into_iter().chain([0]),
            }
            .collect::<Vec<u8>>()
            .try_into()
            .expect("four of them");
            all[(y * w + x) * 4..][..4].copy_from_slice(&point);
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_in_a_text_can_be_seen_on_black_and_on_white() {
        // Three by two: the middle column is "opposite", the rest is clear.
        let row = [[255; 4], [255; 4], [255; 4]];
        let line = [[0; 4], [255; 4], [0; 4]];
        let mask: Vec<u8> = [row, row, line, line].concat().concat();
        let all = inverted(3, 2, &mask);
        let (black, white) = ([0, 0, 0, 255], [255; 4]);
        let points: Vec<_> = all.as_chunks::<4>().0.to_vec();
        assert_eq!(points, [white, black, white, white, black, white]);
    }
    #[test]
    fn old_and_new_pointers_are_as_solid_as_they_should_be() {
        let mask = [[0; 4], [255; 4]].concat();
        let old = [[1, 2, 3, 0], [4, 5, 6, 0]].concat();
        assert_eq!(colored(&old, &mask), [3, 2, 1, 255, 6, 5, 4, 0]);
        let new = [[1, 2, 3, 9], [4, 5, 6, 0]].concat();
        assert_eq!(colored(&new, &mask), [3, 2, 1, 9, 6, 5, 4, 0]);
    }
    /// Those of Windows itself.
    #[test]
    fn the_usual_pointers_have_a_shape() {
        for (name, all) in [
            ("arrow", IDC_ARROW),
            ("text", IDC_IBEAM),
            ("hand", IDC_HAND),
        ] {
            // SAFETY: names of Windows' own list.
            let Ok(cursor) = (unsafe { LoadCursorW(None, all) }) else {
                continue;
            };
            let s = shape(cursor).expect(name);
            assert_eq!(s.rgba.len(), usize::from(s.w) * usize::from(s.h) * 4);
            assert!(s.x < s.w && s.y < s.h);
            let solid = s
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[3] > 0)
                .count();
            assert!(solid > 10 && solid < s.rgba.len() / 4, "{name}: {solid}");
        }
    }
}
