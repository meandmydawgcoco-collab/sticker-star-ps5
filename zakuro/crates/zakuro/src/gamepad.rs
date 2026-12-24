//! game controllers, any the system knows, read thru gilrs,
//! plus the Switch's Pro Controller on macOS read from its reports, see pro_controller

use gilrs::{Axis, Button, EventType, Gamepad, Gilrs};
use zakuro_core::services::hid::{InputState, PadState};

use crate::pro_controller::{is_pro_controller, Controllers, Report};
use crate::settings::PadButtons;

/// how far a stick has to lean b4 it counts, some rest a bit off center
const DEADZONE: f32 = 0.15;

pub struct Gamepads {
    /// none when the system couldn't be asked for controllers
    gilrs: Option<Gilrs>,
    buttons: PadButtons,
    /// Pro Controllers read from their own reports, on macOS
    pro: Controllers,
    /// the buttons they held at the last poll, to tell which got pressed since
    pro_held: Vec<Button>,
    /// rumbles playing, kept till they're done (dropping one stops it)
    rumbles: Vec<(gilrs::ff::Effect, std::time::Instant)>,
}

/// is gilrs's reading of a controller left out, a Pro Controller's while one is read from its reports
fn left_out(pad: &Gamepad, reports: &[Report]) -> bool {
    !reports.is_empty() && is_pro_controller(pad.vendor_id(), pad.product_id(), pad.name())
}

impl Gamepads {
    pub fn new(buttons: PadButtons) -> Gamepads {
        let gilrs = Gilrs::new()
            .inspect_err(|error| log::warn!("controllers are not available, {error}"))
            .ok();
        Gamepads { gilrs, buttons, pro: Controllers::new(), pro_held: Vec::new(), rumbles: Vec::new() }
    }

    /// shakes every controller that can: the big (strong) and small (weak) motors, 0 to 65535, for ms milliseconds
    pub fn rumble(&mut self, strong: u16, weak: u16, ms: u32) {
        use gilrs::ff::{BaseEffect, BaseEffectType, EffectBuilder, Repeat, Replay, Ticks};
        let now = std::time::Instant::now();
        self.rumbles.retain(|(_, until)| *until > now);
        let Some(gilrs) = &mut self.gilrs else { return };
        let pads: Vec<_> = gilrs.gamepads().filter(|(_, pad)| pad.is_ff_supported()).map(|(id, _)| id).collect();
        if pads.is_empty() {
            log::info!("rumble: no controller here can rumble");
            return;
        }
        let play = Replay { play_for: Ticks::from_ms(ms), ..Default::default() };
        let effect = EffectBuilder::new()
            .add_effect(BaseEffect { kind: BaseEffectType::Strong { magnitude: strong }, scheduling: play, ..Default::default() })
            .add_effect(BaseEffect { kind: BaseEffectType::Weak { magnitude: weak }, scheduling: play, ..Default::default() })
            .gamepads(&pads)
            // an effect plays again and again till it's dropped, unless told how long to
            .repeat(Repeat::For(Ticks::from_ms(ms)))
            .finish(gilrs);
        match effect.and_then(|effect| effect.play().map(|()| effect)) {
            Ok(effect) => {
                log::info!("rumble: {strong} {weak} for {ms}ms on {} controller(s)", pads.len());
                self.rumbles.push((effect, now + std::time::Duration::from_millis(u64::from(ms) + 100)));
            }
            Err(error) => log::info!("rumble didn't work: {error}"),
        }
    }

    pub fn set_buttons(&mut self, buttons: PadButtons) {
        self.buttons = buttons;
    }

    /// takes in what the controllers did since the last call and returns the buttons pressed meanwhile
    pub fn poll(&mut self) -> Vec<Button> {
        // rumbles that are done are dropped, which stops them
        let now = std::time::Instant::now();
        self.rumbles.retain(|(_, until)| *until > now);
        let mut pressed = Vec::new();
        let reports = self.pro.reports();
        if let Some(gilrs) = &mut self.gilrs {
            while let Some(event) = gilrs.next_event() {
                match event.event {
                    EventType::ButtonPressed(button, _) if !left_out(&gilrs.gamepad(event.id), &reports) => pressed.push(button),
                    EventType::Connected => {
                        log::info!("controller connected, {}", gilrs.gamepad(event.id).name());
                    }
                    EventType::Disconnected => log::info!("controller disconnected"),
                    _ => {}
                }
            }
        }
        let held: Vec<Button> = reports.iter().flat_map(|report| report.buttons.iter().copied()).collect();
        pressed.extend(held.iter().filter(|button| !self.pro_held.contains(button)));
        self.pro_held = held;
        pressed
    }

    /// does a controller hold button down
    pub fn holding(&self, button: Button) -> bool {
        let reports = self.pro.reports();
        reports.iter().any(|report| report.buttons.contains(&button))
            || self.gilrs.as_ref().is_some_and(|gilrs| {
                gilrs.gamepads().any(|(_, pad)| !left_out(&pad, &reports) && pad.is_pressed(button))
            })
    }

    /// what the controllers hold down, over what the keyboard does
    pub fn apply(&self, mut state: InputState) -> InputState {
        let reports = self.pro.reports();
        for report in &reports {
            for (button, bound) in self.buttons.map() {
                if report.buttons.contains(&bound) {
                    state.buttons.set(button, true);
                }
            }
            sticks(&mut state, report.left, report.right);
        }
        let Some(gilrs) = &self.gilrs else { return state };
        for (_, pad) in gilrs.gamepads() {
            if left_out(&pad, &reports) {
                continue;
            }
            for (button, bound) in self.buttons.map() {
                if pad.is_pressed(bound) || trigger_pulled(&pad, bound) {
                    state.buttons.set(button, true);
                }
            }
            // the d pad of some controllers is a pair of axes
            let dpad = [
                (PadState::RIGHT, pad.value(Axis::DPadX) > 0.5),
                (PadState::LEFT, pad.value(Axis::DPadX) < -0.5),
                (PadState::UP, pad.value(Axis::DPadY) > 0.5),
                (PadState::DOWN, pad.value(Axis::DPadY) < -0.5),
            ];
            for (button, held) in dpad {
                if held {
                    state.buttons.set(button, true);
                }
            }
            let left = [pad.value(Axis::LeftStickX), pad.value(Axis::LeftStickY)];
            let right = [pad.value(Axis::RightStickX), pad.value(Axis::RightStickY)];
            sticks(&mut state, left, right);
        }
        state
    }
}

/// the left stick is the circle pad and the right one the C stick, up positive like the console has it,
/// each once it leans past the deadzone
fn sticks(state: &mut InputState, [x, y]: [f32; 2], [cx, cy]: [f32; 2]) {
    if x.hypot(y) > DEADZONE {
        state.circle_x = x.clamp(-1.0, 1.0);
        state.circle_y = y.clamp(-1.0, 1.0);
    }
    if cx.hypot(cy) > DEADZONE {
        state.c_stick_x = cx.clamp(-1.0, 1.0);
        state.c_stick_y = cy.clamp(-1.0, 1.0);
    }
}

/// a controller button as a person would call it
pub fn button_name(button: Button) -> &'static str {
    match button {
        Button::South => "Bottom face",
        Button::East => "Right face",
        Button::North => "Top face",
        Button::West => "Left face",
        Button::LeftTrigger => "LB / L1",
        Button::RightTrigger => "RB / R1",
        Button::LeftTrigger2 => "LT / L2",
        Button::RightTrigger2 => "RT / R2",
        Button::Select => "Back / Select",
        Button::Start => "Start",
        Button::Mode => "Home",
        Button::LeftThumb => "Left stick",
        Button::RightThumb => "Right stick",
        Button::DPadUp => "D-pad up",
        Button::DPadDown => "D-pad down",
        Button::DPadLeft => "D-pad left",
        Button::DPadRight => "D-pad right",
        Button::C => "C",
        Button::Z => "Z",
        Button::Unknown => "unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// w/ no controller, or no way to ask for one, the keyboard's input goes thru as it was
    #[test]
    fn no_controller_leaves_the_keyboard_alone() {
        let gamepads = Gamepads::new(PadButtons::default());
        if gamepads.gilrs.as_ref().is_some_and(|gilrs| gilrs.gamepads().next().is_some()) {
            return;
        }
        let state = InputState { buttons: PadState::A, circle_x: 1.0, circle_y: 0.0, touch: Some((1, 2)), ..InputState::default() };
        let applied = gamepads.apply(state);
        assert_eq!(applied.buttons, PadState::A);
        assert_eq!((applied.circle_x, applied.circle_y, applied.touch), (1.0, 0.0, Some((1, 2))));
    }
}

/// a trigger pulled past halfway: some controllers (the ROG Ally's own, w/o a known layout) give their triggers only
/// as an analog value, or as the Z axes, and never as a press
fn trigger_pulled(pad: &gilrs::Gamepad, bound: Button) -> bool {
    let axis = match bound {
        Button::LeftTrigger2 => Axis::LeftZ,
        Button::RightTrigger2 => Axis::RightZ,
        _ => return false,
    };
    let (value, z) = (pad.button_data(bound).map_or(0.0, |data| data.value()), pad.value(axis));
    let pulled = value > 0.5 || z > 0.5;
    // said once, for working out a controller that doesn't do what's expected
    static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if (pulled || pad.is_pressed(bound)) && !SAID.swap(true, std::sync::atomic::Ordering::Relaxed) {
        log::info!("{}: {bound:?} pulled, pressed {}, value {value:.2}, axis {z:.2}", pad.name(), pad.is_pressed(bound));
    }
    pulled
}
