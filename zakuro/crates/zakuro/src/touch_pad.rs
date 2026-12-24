//! the buttons and the circle pad drawn on a touch screen, for a phone or a tablet
//! they go beside the console's screens (or under them, on a phone held upright), so a finger on the bottom screen still
//! touches the bottom screen: each finger belongs to what it came down on till it's lifted

use serde::{Deserialize, Serialize};
use winit::event::TouchPhase;
use zakuro_core::services::hid::PadState;
use zakuro_gpu::Viewport;

/// when they show
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Show {
    /// on a phone or a tablet, till a controller's used, a touch brings them back
    #[default]
    Auto,
    On,
    Off,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TouchSettings {
    pub show: Show,
    /// the circle pad comes to where the thumb lands, instead of staying put
    pub floating: bool,
    /// the rest in percent: of their own size, of solid, and of the circle pad's reach
    pub size: u32,
    pub opacity: u32,
    pub radius: u32,
    pub deadzone: u32,
    /// a short buzz at each press
    pub buzz: bool,
}

impl Default for TouchSettings {
    fn default() -> Self {
        TouchSettings { show: Show::Auto, floating: true, size: 100, opacity: 45, radius: 100, deadzone: 12, buzz: true }
    }
}

impl TouchSettings {
    /// the rows of their page in the menu: what it is, its value and a word on it
    pub fn rows(&self) -> Vec<(&'static str, String, &'static str)> {
        let on = |yes: bool| if yes { "On" } else { "Off" }.to_owned();
        let show = match self.show {
            Show::Auto => "Auto",
            Show::On => "On",
            Show::Off => "Off",
        };
        vec![
            ("Touch controls", show.to_owned(), "Auto shows them on phones and tablets and hides them while a controller's used. With them off, the phone's Back button still opens the menu."),
            ("Circle pad", if self.floating { "Floating" } else { "Fixed" }.to_owned(), "Floating: it comes to where your thumb lands on the left side. Fixed: it stays in its place."),
            ("Size", format!("{}%", self.size), "How big the buttons and the circle pad are. They shrink by themselves where they'd cover the bottom screen."),
            ("Opacity", format!("{}%", self.opacity), "How solid they look. Pressed ones always light up."),
            ("Circle pad reach", format!("{}%", self.radius), "How far your thumb goes for a full push. Lower is more sensitive."),
            ("Circle pad dead zone", format!("{}%", self.deadzone), "How far your thumb goes before Mario moves at all."),
            ("Buzz when pressed", on(self.buzz), "A short vibration at each press, on phones that can."),
        ]
    }

    /// the row at index changed by step, 0 being a press on it
    pub fn change(&mut self, index: usize, step: i32) {
        let up = step >= 0;
        let turn = |value: &mut u32, by: u32, low: u32, high: u32| {
            *value = match (up, *value) {
                (true, value) if value + by > high => if step == 0 { low } else { high },
                (true, value) => value + by,
                (false, value) => value.saturating_sub(by).max(low),
            };
        };
        match index {
            0 => {
                self.show = match (self.show, up) {
                    (Show::Auto, true) | (Show::Off, false) => Show::On,
                    (Show::On, true) | (Show::Auto, false) => Show::Off,
                    _ => Show::Auto,
                }
            }
            1 => self.floating = !self.floating,
            2 => turn(&mut self.size, 10, 60, 150),
            3 => turn(&mut self.opacity, 5, 10, 100),
            4 => turn(&mut self.radius, 10, 50, 200),
            5 => turn(&mut self.deadzone, 2, 0, 40),
            6 => self.buzz = !self.buzz,
            _ => {}
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Stick,
    Button(PadState, &'static str),
    /// opens the remaster's menu, like the left stick clicked
    Menu,
    /// shows or hides the mini map
    Map,
}

/// where a control is in the window, in pixels: its middle and how far it reaches
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub control: Control,
    pub x: f32,
    pub y: f32,
    pub reach: f32,
}

/// where everything is for a window, and where a thumb may land for the floating circle pad
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Places {
    pub all: Vec<Place>,
    /// left, top, right, bottom
    zone: [f32; 4],
    bottom: Option<Viewport>,
}

/// the part of a window held upright the screens take, from the top: what they need, leaving the controls the rest
pub fn upright_part(width: f32, height: f32) -> f32 {
    // the screens one over the other as wide as the window, 400 by 480
    ((width * 1.2 + height * 0.02) / height).clamp(0.3, 0.64)
}

impl Places {
    /// screens_end is where the screens' part of the window ends from the top, the window's height when they have it all
    pub fn new(width: f32, height: f32, bottom: Option<Viewport>, settings: &TouchSettings, map: bool) -> Places {
        use Control::{Button, Map, Menu, Stick};
        let upright = height > width;
        let mut all = Vec::new();
        let size = settings.size as f32 / 100.0;
        let zone;
        if upright {
            let top = height * upright_part(width, height);
            let room = height - top;
            // everything's measured in this: the width, or what fits under the screens
            let unit = width.min(room / 0.86);
            let scale = size.min(1.12);
            let mut put = |control, x: f32, y: f32, reach: f32| all.push(Place { control, x, y: top + y * unit, reach: reach * unit * scale });
            put(Button(PadState::ZL, "LT"), 0.09 * unit, 0.09, 0.062);
            put(Button(PadState::L, "L"), 0.23 * unit, 0.09, 0.062);
            put(Button(PadState::R, "R"), width - 0.23 * unit, 0.09, 0.062);
            put(Button(PadState::ZR, "RT"), width - 0.09 * unit, 0.09, 0.062);
            put(Menu, width / 2.0 - 0.07 * unit, 0.09, 0.052);
            if map {
                put(Map, width / 2.0 + 0.07 * unit, 0.09, 0.052);
            }
            put(Stick, 0.25 * unit, 0.46, 0.16);
            face(&mut |control, x, y| put(control, width - 0.25 * unit + x * unit, 0.46 + y, 0.082), 0.135);
            put(Button(PadState::SELECT, "SELECT"), width / 2.0 - 0.1 * unit, 0.77, 0.052);
            put(Button(PadState::START, "START"), width / 2.0 + 0.1 * unit, 0.77, 0.052);
            zone = [0.0, top + 0.18 * unit, width * 0.48, height];
        } else {
            // the free space beside the bottom screen: the controls shrink where they'd reach over it
            let side = bottom.map_or(width * 0.3, |bottom| bottom.x.min(width - bottom.x - bottom.width));
            let mut unit = height * size;
            if side > height * 0.18 {
                unit = unit.min(side / 0.5);
            }
            let unit = unit.min(height * 1.12);
            let low = height - 0.31 * unit;
            let mut put = |control, x: f32, y: f32, reach: f32| all.push(Place { control, x, y, reach: reach * unit });
            put(Button(PadState::L, "L"), 0.1 * unit, 0.085 * unit, 0.066);
            put(Button(PadState::ZL, "LT"), 0.26 * unit, 0.085 * unit, 0.066);
            put(Button(PadState::R, "R"), width - 0.1 * unit, 0.085 * unit, 0.066);
            put(Button(PadState::ZR, "RT"), width - 0.26 * unit, 0.085 * unit, 0.066);
            put(Menu, 0.1 * unit, 0.25 * unit, 0.056);
            if map {
                put(Map, 0.24 * unit, 0.25 * unit, 0.056);
            }
            put(Stick, 0.25 * unit, low, 0.16);
            face(&mut |control, x, y| put(control, width - 0.25 * unit + x * unit, low + y * unit, 0.08), 0.135);
            put(Button(PadState::SELECT, "SELECT"), 0.44 * unit, height - 0.07 * unit, 0.05);
            put(Button(PadState::START, "START"), width - 0.44 * unit, height - 0.07 * unit, 0.05);
            zone = [0.0, 0.36 * unit, (width * 0.4).min(bottom.map_or(f32::MAX, |bottom| if bottom.x > height * 0.18 { bottom.x } else { f32::MAX })), height];
        }
        Places { all, zone, bottom }
    }

    fn stick(&self) -> Option<&Place> {
        self.all.iter().find(|place| place.control == Control::Stick)
    }

    /// the button at a point, a little slack around each one, but none of it over the bottom screen, which a finger there is for
    fn button_at(&self, x: f32, y: f32) -> Option<Control> {
        let over = self.bottom.is_some_and(|bottom| x >= bottom.x && y >= bottom.y && x < bottom.x + bottom.width && y < bottom.y + bottom.height);
        let slack = if over { 1.0 } else { 1.22 };
        self.all
            .iter()
            .filter(|place| place.control != Control::Stick)
            .map(|place| (place, (place.x - x).hypot(place.y - y) / place.reach))
            .filter(|(_, away)| *away <= slack)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(place, _)| place.control)
    }
}

/// A, B, X and Y where the 3DS has them, around a middle
fn face(put: &mut dyn FnMut(Control, f32, f32), away: f32) {
    put(Control::Button(PadState::A, "A"), away, 0.0);
    put(Control::Button(PadState::B, "B"), 0.0, away);
    put(Control::Button(PadState::X, "X"), 0.0, -away);
    put(Control::Button(PadState::Y, "Y"), -away, 0.0);
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Held {
    /// pushed from a middle to a point
    Stick { middle: [f32; 2], to: [f32; 2] },
    /// nothing while it slid off every button
    Button(Option<Control>),
}

/// what the fingers hold
#[derive(Debug, Default)]
pub struct TouchPad {
    fingers: Vec<(u64, Held)>,
}

/// what became of a touch
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Took {
    /// nothing of it's here, it's for the bottom screen or the menus
    No,
    Yes,
    /// a button was just pressed
    Pressed(Control),
}

impl TouchPad {
    pub fn release(&mut self) {
        self.fingers.clear();
    }

    pub fn event(&mut self, phase: TouchPhase, id: u64, [x, y]: [f32; 2], places: &Places, settings: &TouchSettings) -> Took {
        let at = self.fingers.iter().position(|(finger, _)| *finger == id);
        match (phase, at) {
            (TouchPhase::Started, at) => {
                // a finger whose end never came
                if let Some(at) = at {
                    self.fingers.remove(at);
                }
                if let Some(control) = places.button_at(x, y) {
                    self.fingers.push((id, Held::Button(Some(control))));
                    return Took::Pressed(control);
                }
                let Some(stick) = places.stick() else { return Took::No };
                // one thumb at a time
                if self.fingers.iter().any(|(_, held)| matches!(held, Held::Stick { .. })) {
                    return Took::No;
                }
                let near = (stick.x - x).hypot(stick.y - y) <= stick.reach * 1.25;
                let [left, top, right, bottom] = places.zone;
                let inside = settings.floating && x >= left && y >= top && x < right && y < bottom;
                if !near && !inside {
                    return Took::No;
                }
                let middle = if settings.floating { [x, y] } else { [stick.x, stick.y] };
                self.fingers.push((id, Held::Stick { middle, to: [x, y] }));
                Took::Yes
            }
            (TouchPhase::Moved, Some(at)) => {
                match &mut self.fingers[at].1 {
                    Held::Stick { middle, to } => {
                        *to = [x, y];
                        // the floating one comes along when the thumb goes far past its edge
                        let reach = places.stick().map_or(1.0, |stick| stick.reach) * 1.6;
                        let (dx, dy) = (x - middle[0], y - middle[1]);
                        let far = dx.hypot(dy);
                        if settings.floating && far > reach {
                            *middle = [x - dx / far * reach, y - dy / far * reach];
                        }
                    }
                    Held::Button(control) => {
                        // a thumb rolls from one button to the next, the menu and the map take a press of their own
                        let now = places.button_at(x, y).filter(|now| matches!(now, Control::Button(..)) || Some(*now) == *control);
                        if now != *control {
                            *control = now;
                            if let Some(now) = now {
                                return Took::Pressed(now);
                            }
                        }
                    }
                }
                Took::Yes
            }
            (TouchPhase::Ended | TouchPhase::Cancelled, Some(at)) => {
                self.fingers.remove(at);
                Took::Yes
            }
            _ => Took::No,
        }
    }

    pub fn buttons(&self) -> PadState {
        self.fingers.iter().fold(PadState::empty(), |all, (_, held)| match held {
            Held::Button(Some(Control::Button(button, _))) => all | *button,
            _ => all,
        })
    }

    /// the circle pad's push, right and up positive, 1 at its edge, nothing inside the dead zone
    pub fn stick(&self, places: &Places, settings: &TouchSettings) -> [f32; 2] {
        let Some((middle, to)) = self.fingers.iter().find_map(|(_, held)| match held {
            Held::Stick { middle, to } => Some((middle, to)),
            _ => None,
        }) else {
            return [0.0; 2];
        };
        let reach = places.stick().map_or(1.0, |stick| stick.reach) * settings.radius as f32 / 100.0;
        let (x, y) = ((to[0] - middle[0]) / reach, (middle[1] - to[1]) / reach);
        let push = x.hypot(y);
        let dead = settings.deadzone as f32 / 100.0;
        if push <= dead || push == 0.0 {
            return [0.0; 2];
        }
        let strength = ((push - dead) / (1.0 - dead)).min(1.0);
        [x / push * strength, y / push * strength]
    }

    /// draws them, clear enough to see the game through
    pub fn draw(&self, ctx: &egui::Context, places: &Places, settings: &TouchSettings) {
        use egui::{pos2, Align2, Color32, FontId, Stroke};
        let points = ctx.pixels_per_point();
        let solid = settings.opacity as f32 / 100.0;
        let shade = |color: Color32, by: f32| color.gamma_multiply(by.clamp(0.0, 1.0));
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::new("touch pad")));
        for place in &places.all {
            let (middle, reach) = (pos2(place.x / points, place.y / points), place.reach / points);
            if place.control == Control::Stick {
                let held = self.fingers.iter().find_map(|(_, held)| match held {
                    Held::Stick { middle, to } => Some((*middle, *to)),
                    _ => None,
                });
                let (middle, knob) = match held {
                    Some(([mx, my], [x, y])) => {
                        let (dx, dy) = (x - mx, y - my);
                        let by = (place.reach / dx.hypot(dy).max(1.0)).min(1.0);
                        (pos2(mx / points, my / points), pos2((mx + dx * by) / points, (my + dy * by) / points))
                    }
                    None => (middle, middle),
                };
                let by = if held.is_some() { (solid * 1.4).min(1.0) } else { solid };
                painter.circle(middle, reach, shade(Color32::from_rgb(30, 25, 20), by * 0.55), Stroke::new(reach * 0.05, shade(Color32::WHITE, by)));
                painter.circle(knob, reach * 0.46, shade(Color32::from_rgb(240, 232, 215), by), Stroke::new(reach * 0.04, shade(Color32::from_rgb(70, 45, 25), by)));
                continue;
            }
            let pressed = self.fingers.iter().any(|(_, held)| *held == Held::Button(Some(place.control)));
            let color = match place.control {
                Control::Button(button, _) if button == PadState::A => Color32::from_rgb(205, 55, 45),
                Control::Button(button, _) if button == PadState::B => Color32::from_rgb(225, 165, 35),
                Control::Button(button, _) if button == PadState::X => Color32::from_rgb(55, 110, 200),
                Control::Button(button, _) if button == PadState::Y => Color32::from_rgb(65, 155, 75),
                _ => Color32::from_rgb(60, 50, 42),
            };
            let by = if pressed { 1.0 } else { solid };
            let reach = if pressed { reach * 1.1 } else { reach };
            painter.circle(middle, reach, shade(color, by), Stroke::new(reach * 0.07, shade(Color32::WHITE, by)));
            let ink = shade(Color32::WHITE, (by * 1.6).min(1.0));
            let stroke = Stroke::new(reach * 0.12, ink);
            match place.control {
                Control::Menu => {
                    for line in [-0.3, 0.0, 0.3] {
                        painter.line_segment([pos2(middle.x - reach * 0.42, middle.y + line * reach), pos2(middle.x + reach * 0.42, middle.y + line * reach)], stroke);
                    }
                }
                Control::Map => {
                    // a folded map w/ a pin
                    let corner = |x: f32, y: f32| pos2(middle.x + x * reach, middle.y + y * reach);
                    let outline = [corner(-0.5, -0.25), corner(-0.17, -0.4), corner(0.17, -0.25), corner(0.5, -0.4), corner(0.5, 0.3), corner(0.17, 0.45), corner(-0.17, 0.3), corner(-0.5, 0.45), corner(-0.5, -0.25)];
                    painter.add(egui::Shape::line(outline.to_vec(), Stroke::new(reach * 0.09, ink)));
                    painter.circle_filled(corner(0.0, -0.02), reach * 0.13, shade(Color32::from_rgb(255, 120, 100), (by * 1.6).min(1.0)));
                }
                Control::Button(_, name) => {
                    let size = if name.len() > 2 { 0.5 } else { 0.95 };
                    painter.text(middle, Align2::CENTER_CENTER, name, FontId::proportional(reach * size), ink);
                }
                Control::Stick => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zakuro_gpu::{layout, ScreenLayout, ScreenOrientation};

    /// phones and tablets, the long side first: 20:9, 19.5:9, 16:9, 16:10 and 4:3
    const DEVICES: [(u32, u32); 6] = [(2400, 1080), (3120, 1440), (1920, 1080), (1280, 720), (2560, 1600), (2048, 1536)];

    fn wide(width: u32, height: u32) -> Places {
        let (_, bottom) = layout(width, height, ScreenLayout::TallTop, ScreenOrientation::North, 400.0, false);
        Places::new(width as f32, height as f32, bottom, &TouchSettings::default(), true)
    }

    fn upright(width: u32, height: u32) -> Places {
        let part = (height as f32 * upright_part(width as f32, height as f32)) as u32;
        let (_, bottom) = layout(width, part, ScreenLayout::Stacked, ScreenOrientation::North, 400.0, false);
        Places::new(width as f32, height as f32, bottom, &TouchSettings::default(), true)
    }

    /// no control covers the bottom screen, another control or the window's edge, on any of them, either way up
    #[test]
    fn controls_keep_off_the_bottom_screen_and_each_other() {
        for (long, short) in DEVICES {
            for (places, width, height) in [(wide(long, short), long, short), (upright(short, long), short, long)] {
                let bottom = places.bottom.unwrap();
                for (index, place) in places.all.iter().enumerate() {
                    let which = format!("{:?} on {width}x{height}", place.control);
                    let near = [place.x.clamp(bottom.x, bottom.x + bottom.width), place.y.clamp(bottom.y, bottom.y + bottom.height)];
                    assert!((near[0] - place.x).hypot(near[1] - place.y) >= place.reach * 0.99, "{which} covers the bottom screen");
                    assert!(place.x - place.reach >= 0.0 && place.y - place.reach >= 0.0, "{which} is cut off");
                    assert!(place.x + place.reach <= width as f32 && place.y + place.reach <= height as f32, "{which} is cut off");
                    for other in &places.all[index + 1..] {
                        let away = (place.x - other.x).hypot(place.y - other.y);
                        assert!(away >= (place.reach + other.reach) * 0.98, "{which} and {:?} overlap", other.control);
                    }
                }
            }
        }
    }

    /// every point of the bottom screen's for the game, w/ the floating circle pad on too
    #[test]
    fn a_finger_on_the_bottom_screen_is_the_games() {
        for (long, short) in DEVICES {
            for places in [wide(long, short), upright(short, long)] {
                let bottom = places.bottom.unwrap();
                for step in 0..400 {
                    let (u, v) = ((step % 20) as f32 / 19.99, (step / 20) as f32 / 19.99);
                    let at = [bottom.x + u * bottom.width, bottom.y + v * bottom.height];
                    let took = TouchPad::default().event(TouchPhase::Started, 1, at, &places, &TouchSettings::default());
                    assert_eq!(took, Took::No, "{at:?} of {bottom:?}");
                }
            }
        }
    }

    #[test]
    fn fingers_hold_the_stick_and_buttons_at_once() {
        let (places, settings) = (wide(2400, 1080), TouchSettings::default());
        let find = |wanted: PadState| places.all.iter().find(|place| matches!(place.control, Control::Button(button, _) if button == wanted)).unwrap();
        let (a, b) = (find(PadState::A), find(PadState::B));
        let mut pad = TouchPad::default();
        let reach = places.stick().unwrap().reach;
        assert_eq!(pad.event(TouchPhase::Started, 7, [300.0, 800.0], &places, &settings), Took::Yes);
        assert_eq!(pad.stick(&places, &settings), [0.0; 2]);
        pad.event(TouchPhase::Moved, 7, [300.0 + reach, 800.0], &places, &settings);
        assert!(matches!(pad.event(TouchPhase::Started, 9, [a.x, a.y], &places, &settings), Took::Pressed(Control::Button(button, _)) if button == PadState::A));
        assert_eq!(pad.buttons(), PadState::A);
        let [x, y] = pad.stick(&places, &settings);
        assert!(x > 0.99 && y.abs() < 0.01, "{x} {y}");
        // up is up
        pad.event(TouchPhase::Moved, 7, [300.0, 800.0 - reach], &places, &settings);
        assert!(pad.stick(&places, &settings)[1] > 0.99);
        // the thumb rolls from A to B
        pad.event(TouchPhase::Moved, 9, [b.x, b.y], &places, &settings);
        assert_eq!(pad.buttons(), PadState::B);
        pad.event(TouchPhase::Ended, 9, [b.x, b.y], &places, &settings);
        pad.event(TouchPhase::Cancelled, 7, [0.0, 0.0], &places, &settings);
        assert_eq!((pad.buttons(), pad.stick(&places, &settings)), (PadState::empty(), [0.0; 2]));
    }

    #[test]
    fn the_dead_zone_holds_still_and_pushes_start_from_nothing() {
        let (places, settings) = (wide(2400, 1080), TouchSettings { deadzone: 20, ..TouchSettings::default() });
        let reach = places.stick().unwrap().reach;
        let mut pad = TouchPad::default();
        pad.event(TouchPhase::Started, 1, [300.0, 800.0], &places, &settings);
        pad.event(TouchPhase::Moved, 1, [300.0 + reach * 0.19, 800.0], &places, &settings);
        assert_eq!(pad.stick(&places, &settings), [0.0; 2]);
        pad.event(TouchPhase::Moved, 1, [300.0 + reach * 0.22, 800.0], &places, &settings);
        let [x, _] = pad.stick(&places, &settings);
        assert!(x > 0.0 && x < 0.05, "{x}");
    }

    #[test]
    fn every_row_changes_something_and_goes_round() {
        for index in 0..TouchSettings::default().rows().len() {
            let mut settings = TouchSettings::default();
            settings.change(index, 1);
            assert_ne!(settings, TouchSettings::default(), "row {index}");
            for _ in 0..40 {
                settings.change(index, 1);
                settings.change(index, 0);
                settings.change(index, -1);
            }
            assert!((60..=150).contains(&settings.size) && (10..=100).contains(&settings.opacity) && settings.deadzone <= 40 && settings.radius >= 50);
        }
    }

    /// ZAKURO_TOUCH_PICTURES=<folder>: what they look like on a phone, both ways up
    #[test]
    fn touch_pictures() {
        let Some(folder) = std::env::var_os("ZAKURO_TOUCH_PICTURES") else { return };
        for (name, places, size) in [("wide", wide(2400, 1080), (2400, 1080)), ("upright", upright(1080, 2400), (1080, 2400)), ("tablet", wide(2048, 1536), (2048, 1536))] {
            crate::menus::picture(size, &std::path::Path::new(&folder).join(format!("{name}.png")), |ctx| TouchPad::default().draw(ctx, &places, &TouchSettings::default()));
        }
    }
}
