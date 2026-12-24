//! the smart layout, the screens arranged by what the game shows: its subtitles over the top screen when the bottom one
//! is black but for them, the bottom screen small in a corner while walking around, the top one alone in battles
//! (their bottom screen's a backdrop), both screens for menus, and both turned
//! on their side for the battles held like a book. made for Mario & Luigi: Dream Team, whose parts are its modules
//! (FReal, FDream, BNormal, HugeBattle, Menu...), turned on per game w/ smart_layout

use zakuro_gpu::{BottomPiece, ScreenLayout};

use crate::settings::Orientation;

/// how the screens show for what the game's doing
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub layout: ScreenLayout,
    pub orientation: Orientation,
    pub piece: Option<BottomPiece>,
    /// the top screen as wide as the settings say, the game's 3D drawn wider, or the console's shape
    pub wide: bool,
    /// the space around the screens filled w/ them blurred, for the sideways battles' tall shape on a wide screen
    pub backdrop: bool,
    /// what it's for, for the log
    pub name: &'static str,
}

/// the modules of the game's parts held like a book, both screens turned
const SIDEWAYS: [&str; 1] = ["HugeBattle"];
/// the modules of menus, whose bottom screen gets touched
const MENUS: [&str; 6] = ["Title", "Load", "Save", "Shop", "Menu", "Colosseum"];

/// the modules of battles, whose bottom screen is a backdrop
const BATTLES: [&str; 1] = ["BNormal"];

/// how big the bottom screen's corner picture is, of the top screen's height
const CORNER: f32 = 0.3;

/// the view for the modules loaded and the bottom screen's pixels (320 by 240 RGBA), top_width the top screen's
/// width when wide, both the player's asking for both screens, hidden for the bottom screen off (its subtitles still show)
pub fn decide(modules: &[&str], bottom: &[u8], top_width: f32, both: bool, hidden: bool) -> View {
    let view = |layout, piece, name| View { layout, orientation: Orientation::North, piece, wide: true, backdrop: false, name };
    if modules.iter().any(|module| SIDEWAYS.contains(module)) {
        // held like a book, the bottom screen in the right hand: the top screen on the left, both turned a quarter left
        return View { layout: ScreenLayout::Stacked, orientation: Orientation::West, piece: None, wide: false, backdrop: true, name: "both screens on their side" };
    }
    let (dark, dim, text) = look(bottom);
    if dark && !both {
        return match text {
            Some([left, top, right, bottom]) => {
                // the words at the console's size, centered near the top screen's bottom
                let (width, height) = ((right - left) as f32, (bottom - top) as f32);
                let to_width = width / top_width;
                let to = [(1.0 - to_width) / 2.0, (240.0 - 6.0 - height) / 240.0, to_width, height / 240.0];
                let from = [left as f32 / 320.0, top as f32 / 240.0, width / 320.0, height / 240.0];
                view(ScreenLayout::TopWithPiece, Some(BottomPiece { from, to }), "subtitles over the top screen")
            }
            None => view(ScreenLayout::TopOnly, None, "top screen alone"),
        };
    }
    if both || modules.iter().any(|module| MENUS.contains(module)) {
        return view(ScreenLayout::SideBySide, None, "both screens");
    }
    // the game dims the bottom screen while people talk, and the player can turn it off
    if dim || hidden || modules.iter().any(|module| BATTLES.contains(module)) {
        return view(ScreenLayout::TopOnly, None, "top screen alone");
    }
    // the map and the like, small in the upper left, where the game's own boxes show only while the bottom screen's black
    let width = 320.0 * CORNER / top_width;
    let margin = 6.0;
    let to = [margin / top_width, margin / 240.0, width, CORNER];
    view(ScreenLayout::TopWithPiece, Some(BottomPiece { from: [0.0, 0.0, 1.0, 1.0], to }), CORNER_NAME)
}

/// the corner view's name
pub const CORNER_NAME: &str = "bottom screen in the corner";

/// both screens side by side
pub fn both_screens() -> View {
    View { layout: ScreenLayout::SideBySide, orientation: Orientation::North, piece: None, wide: true, backdrop: false, name: "both screens" }
}

/// the top screen alone
pub fn top_alone() -> View {
    View { layout: ScreenLayout::TopOnly, orientation: Orientation::North, piece: None, wide: true, backdrop: false, name: "top screen alone" }
}

/// the bottom screen as a panel centered along the top screen's top edge (the sky, clear of Mario, the enemies and
/// the HP), a bit over a third of its height, for battles whose bottom screen (the album) gets used
pub fn battle_panel(top_width: f32) -> View {
    const HEIGHT: f32 = 0.38;
    let width = 320.0 * HEIGHT / top_width;
    let margin = 4.0 / 240.0;
    let to = [(1.0 - width) / 2.0, margin, width, HEIGHT];
    View {
        layout: ScreenLayout::TopWithPiece,
        orientation: Orientation::North,
        piece: Some(BottomPiece { from: [0.0, 0.0, 1.0, 1.0], to }),
        wide: true,
        backdrop: false,
        name: "the album as a panel",
    }
}

/// is someone talking: the bottom screen dimmed the way the game does it while people talk, or black w/ words on it (the story's subtitles)
pub fn talking(bottom: &[u8]) -> bool {
    let (dark, dim, text) = look(bottom);
    dim || (dark && text.is_some())
}

/// is the bottom screen black but for some words, is it dimmed (nothing on it over about half bright),
/// and where the words are (left, top, right, bottom, w/ a margin)
fn look(bottom: &[u8]) -> (bool, bool, Option<[u32; 4]>) {
    const WIDTH: u32 = 320;
    const HEIGHT: u32 = 240;
    if bottom.len() < (WIDTH * HEIGHT * 4) as usize {
        return (false, false, None);
    }
    let (mut dark, mut bright, mut lit) = (0u32, 0u32, 0u32);
    let mut bounds = [WIDTH, HEIGHT, 0, 0];
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let at = ((y * WIDTH + x) * 4) as usize;
            let [r, g, b] = [bottom[at], bottom[at + 1], bottom[at + 2]];
            let (low, high) = (r.min(g).min(b), r.max(g).max(b));
            if high >= 150 {
                lit += 1;
            }
            if high < 40 {
                dark += 1;
            } else if low > 150 {
                bright += 1;
                bounds = [bounds[0].min(x), bounds[1].min(y), bounds[2].max(x + 1), bounds[3].max(y + 1)];
            }
        }
    }
    let total = WIDTH * HEIGHT;
    // words cover a few percent of it at most, the rest black
    let is_dark = dark + bright >= total * 97 / 100 && dark >= total * 85 / 100;
    // a lit screen always has some white on it, a dimmed one none
    let dim = !is_dark && lit < total / 100;
    if !is_dark || bright < 30 {
        return (is_dark, dim, None);
    }
    let margin = 6;
    let words = [
        bounds[0].saturating_sub(margin),
        bounds[1].saturating_sub(margin),
        (bounds[2] + margin).min(WIDTH),
        (bounds[3] + margin).min(HEIGHT),
    ];
    (true, false, Some(words))
}

/// keeps the view from flickering, a new one shows once it's been seen twice running, the subtitles' words change at once
#[derive(Debug, Default)]
pub struct Smart {
    pub shown: Option<View>,
    waiting: Option<(&'static str, u32)>,
}

impl Smart {
    /// takes in what decide says now, giving the view to show when it changed
    pub fn update(&mut self, view: View) -> Option<View> {
        match self.shown {
            Some(shown) if shown.name == view.name => {
                self.waiting = None;
                (shown != view).then(|| {
                    self.shown = Some(view);
                    view
                })
            }
            _ => {
                let seen = match self.waiting {
                    Some((name, count)) if name == view.name => count + 1,
                    _ => 1,
                };
                self.waiting = Some((view.name, seen));
                (seen >= 2 || self.shown.is_none()).then(|| {
                    self.shown = Some(view);
                    self.waiting = None;
                    view
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(paint: impl Fn(u32, u32) -> [u8; 3]) -> Vec<u8> {
        let mut pixels = Vec::new();
        for y in 0..240 {
            for x in 0..320 {
                let [r, g, b] = paint(x, y);
                pixels.extend_from_slice(&[r, g, b, 255]);
            }
        }
        pixels
    }

    #[test]
    fn words_on_black_go_over_the_top_screen() {
        let bottom = screen(|x, y| if (100..220).contains(&x) && (110..125).contains(&y) && x % 3 == 0 { [255; 3] } else { [0; 3] });
        let view = decide(&["FReal"], &bottom, 400.0, false, false);
        assert_eq!(view.layout, ScreenLayout::TopWithPiece);
        let piece = view.piece.unwrap();
        assert!((piece.from[1] - 104.0 / 240.0).abs() < 1e-4, "{piece:?}");
        assert!(piece.to[1] + piece.to[3] <= 1.0);
    }

    #[test]
    fn black_alone_shows_the_top_screen() {
        assert_eq!(decide(&["FReal"], &screen(|_, _| [0; 3]), 400.0, false, false).layout, ScreenLayout::TopOnly);
    }

    #[test]
    fn a_map_goes_in_the_corner_and_menus_show_both() {
        let map = screen(|x, y| [(x % 256) as u8, (y % 256) as u8, 90]);
        assert_eq!(decide(&["FReal"], &map, 400.0, false, false).name, "bottom screen in the corner");
        assert_eq!(decide(&["Menu"], &map, 400.0, false, false).layout, ScreenLayout::SideBySide);
        assert_eq!(decide(&["HugeBattle"], &map, 400.0, false, false).orientation, Orientation::West);
        assert_eq!(decide(&["FReal"], &map, 400.0, false, true).layout, ScreenLayout::TopOnly);
    }

    #[test]
    fn a_dimmed_map_goes_away() {
        let dimmed = screen(|x, y| [(x % 120) as u8, (y % 120) as u8, 90]);
        assert_eq!(decide(&["FReal"], &dimmed, 400.0, false, false).layout, ScreenLayout::TopOnly);
    }

    #[test]
    fn a_new_view_waits_for_a_second_look() {
        let mut smart = Smart::default();
        let map = screen(|x, y| [(x % 256) as u8, (y % 256) as u8, 90]);
        let corner = decide(&["FReal"], &map, 400.0, false, false);
        assert!(smart.update(corner).is_some());
        let alone = decide(&["FReal"], &screen(|_, _| [0; 3]), 400.0, false, false);
        assert!(smart.update(alone).is_none());
        assert!(smart.update(alone).is_some());
    }
}
