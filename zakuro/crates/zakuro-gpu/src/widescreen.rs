//! widescreen for games that never had it: the top screen's 3D drawn wider, so a 16:9 top screen shows more of the
//! scene instead of stretching it
//!
//! a game hands the vertex shader its projection as four rows of float uniforms. a perspective one, alone or already
//! multiplied into the model and view, has a last row that isn't (0, 0, 0, 1), and on the top screen its across row
//! is 240/400 the length of its up and down one. scaling that across row by 5:3 over the wider shape draws that much
//! more of the scene into the same 400 pixels, which the presenter then shows that much wider. flat 2D projections,
//! the HUD's and menus', have the plain last row and are left alone, so they keep their shape

use std::sync::atomic::{AtomicU32, Ordering};

use crate::shader::{Vec4, FLOAT_UNIFORMS};

/// the top screen's shape as width over height, 0 for the console's own, which turns this off
static ASPECT: AtomicU32 = AtomicU32::new(0);

/// the console's top screen, 400 by 240
const CONSOLE_ASPECT: f32 = 400.0 / 240.0;

/// how close a matrix's across row has to be to 240/400 of its up and down one
const TOLERANCE: f32 = 0.01;

/// sets the shape the top screen's shown at, width over height, the console's own 5:3 or less turning widescreen off
pub fn set_aspect(aspect: f32) {
    let aspect = if aspect > CONSOLE_ASPECT + 0.01 { aspect } else { 0.0 };
    ASPECT.store(aspect.to_bits(), Ordering::Relaxed);
}

/// the top screen's shape while widescreen is on, width over height
pub fn wide_aspect() -> Option<f32> {
    aspect()
}

fn aspect() -> Option<f32> {
    let aspect = f32::from_bits(ASPECT.load(Ordering::Relaxed));
    (aspect > 0.0).then_some(aspect)
}

/// is this draw going to the top screen, a 240 by 400 buffer, the console's screens being on their sides
pub fn draws_top_screen(dimensions: u32) -> bool {
    let width = dimensions & 0x7FF;
    let height = ((dimensions >> 12) & 0x3FF) + 1;
    // some games draw it into a bigger one and copy the 240 by 400 out: 256 by 416 (Mario & Luigi: Dream Team),
    // 512 by 400 (Paper Mario: Sticker Star)
    (width == 240 && height == 400) || (width == 256 && height == 416) || (width == 512 && height == 400)
}

/// logs each new buffer size drawn to, and the projection-like matrices drawn with, once each (ZAKURO_WS_DEBUG)
pub fn debug(dimensions: u32, uniforms: &[Vec4; FLOAT_UNIFORMS]) {
    use std::sync::Mutex;
    static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let width = dimensions & 0x7FF;
    let height = ((dimensions >> 12) & 0x3FF) + 1;
    let mut found = Vec::new();
    let mut i = 0;
    while i + 4 <= FLOAT_UNIFORMS {
        let rows = [uniforms[i], uniforms[i + 1], uniforms[i + 2], uniforms[i + 3]];
        let (a, b, depth, w) = (length(rows[0]), length(rows[1]), length(rows[2]), length(rows[3]));
        if w > 1e-4 && depth > 1e-4 && a > 1e-4 && b > 1e-4 && rows[3][3].abs() < 0.5 {
            found.push(format!("c{i} ratio {:.4} rows {:?}", a.min(b) / a.max(b), rows.map(|r| r.map(|v| (v * 1000.0).round() / 1000.0))));
            i += 4;
            continue;
        }
        i += 1;
    }
    let key = format!("{width}x{height} {}", found.iter().map(|f| f.split(" rows").next().unwrap_or("").to_owned()).collect::<Vec<_>>().join(";"));
    let mut seen = SEEN.lock().unwrap();
    if seen.len() < 60 && !seen.contains(&key) {
        seen.push(key);
        log::info!("ws-debug: buffer {width}x{height}, perspectives: {}", found.join(" | "));
    }
}

fn length([x, y, z, _]: Vec4) -> f32 {
    (x * x + y * y + z * z).sqrt()
}

/// do these two rows, of these lengths, point the same way or the opposite one
fn parallel(a: Vec4, b: Vec4, lengths: f32) -> bool {
    (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]).abs() > 0.999 * lengths
}

/// widens every perspective projection in the uniforms, giving back how many it changed. none while it's off
pub fn widen(uniforms: &mut [Vec4; FLOAT_UNIFORMS]) -> usize {
    let Some(aspect) = aspect() else { return 0 };
    let squeeze = CONSOLE_ASPECT / aspect;
    let expected = 1.0 / CONSOLE_ASPECT;
    let mut widened = 0;
    let mut i = 0;
    while i + 4 <= FLOAT_UNIFORMS {
        let rows = [uniforms[i], uniforms[i + 1], uniforms[i + 2], uniforms[i + 3]];
        let (a, b, depth, w) = (length(rows[0]), length(rows[1]), length(rows[2]), length(rows[3]));
        // a perspective's last row reaches into x, y or z, and its depth row's there too
        // and both go by the distance from the camera, so they point the same way. rows of model matrices next to each
        // other can have the lengths too, by chance, but not that
        if w > 1e-4 && depth > 1e-4 && a > 1e-4 && b > 1e-4 && parallel(rows[2], rows[3], depth * w) {
            let (across, ratio) = if a < b { (i, a / b) } else { (i + 1, b / a) };
            if (ratio - expected).abs() < TOLERANCE {
                uniforms[across] = uniforms[across].map(|v| v * squeeze);
                widened += 1;
                // its four rows are spoken for
                i += 4;
                continue;
            }
        }
        i += 1;
    }
    widened
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_matrix(at: usize, rows: [Vec4; 4]) -> Box<[Vec4; FLOAT_UNIFORMS]> {
        let mut uniforms = Box::new([[0.0; 4]; FLOAT_UNIFORMS]);
        uniforms[at..at + 4].copy_from_slice(&rows);
        uniforms
    }

    /// a top screen perspective, turned on its side like the console's, the across row 0.6 of the other
    fn perspective() -> [Vec4; 4] {
        let cot = 1.5;
        [[0.0, cot, 0.0, 0.0], [-cot * 0.6, 0.0, 0.0, 0.0], [0.0, 0.0, -1.01, -2.0], [0.0, 0.0, -1.0, 0.0]]
    }

    #[test]
    fn a_perspective_is_drawn_wider() {
        set_aspect(16.0 / 9.0);
        let mut uniforms = with_matrix(4, perspective());
        assert_eq!(widen(&mut uniforms), 1);
        let squeeze = (400.0 / 240.0) / (16.0 / 9.0);
        assert!((uniforms[5][0] - (-1.5 * 0.6 * squeeze)).abs() < 1e-5, "{:?}", uniforms[5]);
        assert_eq!(uniforms[4], [0.0, 1.5, 0.0, 0.0], "the up and down row stays");
    }

    #[test]
    fn the_hud_keeps_its_shape() {
        set_aspect(16.0 / 9.0);
        // 400 by 240 flat, its last row plain
        let ortho = [[0.0, 2.0 / 240.0, 0.0, -1.0], [-2.0 / 400.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
        let mut uniforms = with_matrix(0, ortho);
        assert_eq!(widen(&mut uniforms), 0);
        assert_eq!(uniforms[1], ortho[1]);
    }

    #[test]
    fn the_consoles_own_shape_changes_nothing() {
        set_aspect(400.0 / 240.0);
        let mut uniforms = with_matrix(0, perspective());
        assert_eq!(widen(&mut uniforms), 0);
        set_aspect(16.0 / 9.0);
    }

    #[test]
    fn only_the_top_screens_buffer_counts() {
        assert!(draws_top_screen(240 | (399 << 12) | 1 << 24));
        assert!(draws_top_screen(512 | (399 << 12) | 1 << 24), "Sticker Star's");
        assert!(!draws_top_screen(240 | (319 << 12) | 1 << 24));
    }
}
