//! the remaster menu on the PS5: the touchpad's click opens and closes it over the game. It's driven by the
//! controller alone: up and down pick, left and right change, Circle opens or changes (the game's A), Cross goes
//! back (its B). Drawn w/ egui into the overlay the presenter draws over the screens, like the desktop app's menu.
//! The remaster's settings are the profile's choices, each one's first the game as it shipped, so "Original game"
//! sets them all to that.

use std::time::Instant;

use egui::epaint::Primitive;
use egui::{Align2, Color32, RichText, TextureId, ViewportId};
use zakuro_core::ps5::{app, button, set_app, APP_ROWS};
use zakuro_gpu::{Overlay, OverlayMesh, OverlayTexture, OverlayVertex};

use crate::qol::remaster::Remaster;

/// how many of the overlay's points the picture is high, 4K or 1080p: big enough to read from a couch
const HIGH: f32 = 560.0;
/// how long a toast stays, in seconds
const TOAST: f64 = 4.0;

pub struct Menu {
    ctx: egui::Context,
    start: Instant,
    pub open: bool,
    /// the page: None the sections, Some a section's settings
    section: Option<usize>,
    /// the row picked on the page
    row: usize,
    /// the buttons held last frame, so each press counts once
    held: u32,
    /// messages from the remaster, w/ the time each came
    toasts: Vec<(f64, String)>,
    /// the frames something was drawn last, so an empty overlay is sent once to clear it
    drawn: bool,
    /// the remaster's things over the game: the mini map, the enemies' HP, the block cue's star, Blocked/Countered
    pub minimap: Option<crate::qol::remaster::MinimapView>,
    pub legend: bool,
    pub enemy_hp: Vec<crate::qol::remaster::EnemyHp>,
    pub cue: Option<Instant>,
    pub splash: Option<(&'static [u8], Instant)>,
    splash_texture: Option<(usize, egui::TextureHandle)>,
    pictures: std::collections::HashMap<&'static str, Option<egui::TextureHandle>>,
    /// frames a second, w/ Show FPS on
    pub fps: Option<f32>,
}

/// a row of the sections page past the sections themselves
const APP: &str = "App settings (screens, picture, sound, buttons)";
const ORIGINAL: &str = "Original game (every setting off)";
const CLOSE: &str = "Close";

impl Menu {
    pub fn new() -> Menu {
        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| {
            style.visuals.window_fill = Color32::from_rgba_unmultiplied(20, 18, 30, 235);
            style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        });
        Menu { ctx, start: Instant::now(), open: false, section: None, row: 0, held: 0, toasts: Vec::new(),
            drawn: false,
            minimap: None,
            legend: false,
            enemy_hp: Vec::new(),
            cue: None,
            splash: None,
            splash_texture: None,
            pictures: std::collections::HashMap::new(),
            fps: None,
        }
    }

    pub fn toast(&mut self, text: String) {
        let now = self.start.elapsed().as_secs_f64();
        self.toasts.push((now, text));
        if self.toasts.len() > 3 {
            self.toasts.remove(0);
        }
    }

    /// the DualSense's buttons this frame: true while the menu has them (the game gets none)
    pub fn input(&mut self, remaster: &mut Remaster, buttons: u32) -> bool {
        let pressed = buttons & !self.held;
        self.held = buttons;
        let press = |bit: u32| pressed & bit != 0;
        if press(button::TOUCHPAD) && buttons & button::OPTIONS == 0 {
            self.open = !self.open;
            self.section = None;
            self.row = 0;
            return true;
        }
        if !self.open {
            return false;
        }
        let sections = remaster.profile.sections;
        let rows = match self.section {
            None => sections.len() + 3,
            Some(section) if section == sections.len() => APP_ROWS.len(),
            Some(section) => sections[section].keys.iter().filter(|key| choice(remaster, key).is_some()).count(),
        };
        if press(button::UP) {
            self.row = (self.row + rows - 1) % rows.max(1);
        }
        if press(button::DOWN) {
            self.row = (self.row + 1) % rows.max(1);
        }
        let step = if press(button::RIGHT) || press(button::CIRCLE) {
            1
        } else if press(button::LEFT) {
            -1
        } else {
            0
        };
        match self.section {
            None if press(button::CIRCLE) => {
                if self.row <= sections.len() {
                    self.section = Some(self.row);
                    self.row = 0;
                } else if self.row == sections.len() + 1 {
                    for choice in remaster.profile.remaster {
                        remaster.options.set(choice.key, 0);
                    }
                    // keep, not just the options: the mod packs to load from the next start are written too
                    remaster.keep();
                    self.toast("Every remaster setting is off: the game plays as it shipped".to_owned());
                } else {
                    self.open = false;
                }
            }
            None if press(button::CROSS) => self.open = false,
            Some(_) if press(button::CROSS) => {
                self.row = self.section.take().unwrap_or(0);
            }
            Some(section) if step != 0 && section == sections.len() => {
                if let Some(row) = APP_ROWS.get(self.row) {
                    let count = row.choices.len() as i32;
                    set_app(row.key, (i32::from(app(row.key)) + step).rem_euclid(count) as u8);
                }
            }
            Some(section) if step != 0 => {
                let keys: Vec<&str> = sections[section].keys.iter().copied().filter(|key| choice(remaster, key).is_some()).collect();
                if let Some(choice) = keys.get(self.row).and_then(|key| choice(remaster, key)) {
                    choice.step(&mut remaster.options, step);
                    // keep, not just the options: Mod music and the other mod rows change the packs the next start loads
                    remaster.keep();
                }
            }
            _ => {}
        }
        true
    }

    /// what to draw over the game, none when there's nothing (and was nothing last frame either)
    pub fn overlay(&mut self, remaster: Option<&Remaster>, width: u32, height: u32) -> Option<Overlay> {
        let now = self.start.elapsed().as_secs_f64();
        self.toasts.retain(|(when, _)| now - when < TOAST);
        if self.cue.is_some_and(|since| since.elapsed().as_secs_f32() >= crate::hud::CUE_LONG) {
            self.cue = None;
        }
        if self.splash.is_some_and(|(_, since)| since.elapsed().as_secs_f32() >= 1.1) {
            self.splash = None;
        }
        let fps = self.fps.filter(|_| app("show_fps") == 1);
        let showing = fps.is_some() || self.open || !self.toasts.is_empty() || self.minimap.is_some() || !self.enemy_hp.is_empty() || self.cue.is_some() || self.splash.is_some();
        if !showing && !self.drawn {
            return None;
        }
        self.drawn = showing;
        let scale = (height as f32 / HIGH).max(1.0);
        let size = egui::vec2(width as f32 / scale, height as f32 / scale);
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            time: Some(now),
            ..Default::default()
        };
        input.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(scale);
        let (open, section, row) = (self.open, self.section, self.row);
        let toasts: Vec<String> = self.toasts.iter().map(|(_, text)| text.clone()).collect();
        let ctx = self.ctx.clone();
        let mut output = ctx.run_ui(input, |ui| {
            let ctx = ui.ctx().clone();
            // under the menu, the remaster's things over the game
            if !open {
                if let Some(map) = &self.minimap {
                    crate::hud::draw_minimap(&ctx, map, self.legend, None, &mut self.pictures);
                }
                if !self.enemy_hp.is_empty() {
                    crate::hud::draw_enemy_hp(&ctx, &self.enemy_hp);
                }
                if let Some(since) = self.cue {
                    crate::hud::draw_cue(&ctx, since.elapsed().as_secs_f32());
                }
            }
            if let Some((png, since)) = self.splash {
                let key = png.as_ptr() as usize;
                if self.splash_texture.as_ref().is_none_or(|(had, _)| *had != key) {
                    if let Ok(image) = image::load_from_memory(png) {
                        let rgba = image.to_rgba8();
                        let size = [rgba.width() as usize, rgba.height() as usize];
                        let picture = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                        self.splash_texture = Some((key, ctx.load_texture("splash", picture, egui::TextureOptions::LINEAR)));
                    }
                }
                if let Some((_, texture)) = &self.splash_texture {
                    crate::hud::draw_splash(&ctx, texture, since.elapsed().as_secs_f32());
                }
            }
            if let Some(fps) = fps {
                egui::Area::new(egui::Id::new("fps")).anchor(Align2::LEFT_TOP, egui::vec2(8.0, 6.0)).show(&ctx, |ui| {
                    ui.label(RichText::new(format!("{fps:.0} FPS")).size(16.0).color(Color32::from_rgb(120, 255, 120)).background_color(Color32::from_black_alpha(160)));
                });
            }
            if open {
                if let Some(remaster) = remaster {
                    draw_menu(&ctx, remaster, section, row);
                }
            }
            if !toasts.is_empty() {
                egui::Area::new(egui::Id::new("toasts")).anchor(Align2::CENTER_BOTTOM, egui::vec2(0.0, -24.0)).show(&ctx, |ui| {
                    for text in &toasts {
                        egui::Frame::popup(ui.style()).show(ui, |ui| {
                            ui.label(RichText::new(text).size(16.0).color(Color32::WHITE));
                        });
                    }
                });
            }
        });
        Some(to_overlay(&ctx, &mut output, width, height))
    }
}

fn choice(remaster: &Remaster, key: &str) -> Option<&'static crate::qol::Choice> {
    remaster.profile.remaster.iter().find(|choice| choice.key == key)
}

fn draw_menu(ctx: &egui::Context, remaster: &Remaster, section: Option<usize>, row: usize) {
    let picked = Color32::from_rgb(255, 200, 40);
    let line = |ui: &mut egui::Ui, at: bool, left: &str, right: &str| {
        let colour = if at { picked } else { Color32::from_gray(225) };
        ui.horizontal(|ui| {
            ui.label(RichText::new(if at { ">" } else { "  " }).size(18.0).color(picked));
            ui.label(RichText::new(left).size(18.0).color(colour));
            if !right.is_empty() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(format!("< {right} >")).size(18.0).color(colour));
                });
            }
        });
    };
    let sections = remaster.profile.sections;
    let title = match section {
        None => format!("{}: Remaster", remaster.profile.name),
        Some(section) if section == sections.len() => "App settings".to_owned(),
        Some(section) => sections[section].title.to_owned(),
    };
    egui::Window::new(RichText::new(title).size(22.0).color(Color32::WHITE))
        .anchor(Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .fixed_size(egui::vec2(720.0, 0.0))
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| {
            let note = match section {
                None => {
                    for (i, section) in sections.iter().enumerate() {
                        line(ui, row == i, section.title, "");
                    }
                    line(ui, row == sections.len(), APP, "");
                    ui.separator();
                    line(ui, row == sections.len() + 1, ORIGINAL, "");
                    line(ui, row == sections.len() + 2, CLOSE, "");
                    sections.get(row).map_or(
                        match row - sections.len() {
                            0 => "The PC version's Settings window: screens, picture filter, resolution, texture packs and mods, language, volume, buttons, the stick and FPS.",
                            1 => "Turns every remaster setting off: the game plays as it shipped. You can turn them back on here. Texture packs and game file mods are in App settings.",
                            _ => "",
                        },
                        |section| section.note,
                    )
                }
                Some(section) if section == sections.len() => {
                    let mut note = "";
                    for (i, entry) in APP_ROWS.iter().enumerate() {
                        line(ui, row == i, entry.label, entry.choices[usize::from(app(entry.key)).min(entry.choices.len() - 1)]);
                        if row == i {
                            note = entry.note;
                        }
                    }
                    note
                }
                Some(section) => {
                    let mut note = "";
                    let choices = sections[section].keys.iter().filter_map(|key| choice(remaster, key));
                    for (i, choice) in choices.enumerate() {
                        line(ui, row == i, choice.label, &choice.shown(&remaster.options));
                        if row == i {
                            note = choice.note;
                        }
                    }
                    note
                }
            };
            ui.separator();
            ui.label(RichText::new(note).size(15.0).color(Color32::from_gray(190)));
            ui.add_space(4.0);
            let (yes, no) = if app("buttons") == 1 { ("Cross", "Circle") } else { ("Circle", "Cross") };
            let help = match section {
                None => format!("Up/Down pick | {yes} open | {no} or touchpad close"),
                Some(_) => format!("Up/Down pick | Left/Right or {yes} change | {no} back | touchpad close"),
            };
            ui.label(RichText::new(help).size(13.0).color(Color32::from_gray(150)));
        });
}

/// egui's output as the presenter's overlay, in the picture's pixels (the desktop app's gui.rs does the same)
fn to_overlay(ctx: &egui::Context, output: &mut egui::FullOutput, width: u32, height: u32) -> Overlay {
    let ppp = output.pixels_per_point;
    let textures = std::mem::take(&mut output.textures_delta.set)
        .into_iter()
        .flat_map(|(id, deltas)| {
            deltas.into_iter().map(move |delta| {
                let egui::ImageData::Color(image) = &delta.image;
                OverlayTexture {
                    id: texture(id),
                    offset: delta.pos.map(|[x, y]| [x as u32, y as u32]),
                    size: [image.width() as u32, image.height() as u32],
                    pixels: image.pixels.iter().flat_map(|color| color.to_array()).collect(),
                    linear: delta.options.magnification == egui::TextureFilter::Linear,
                }
            })
        })
        .collect();
    let meshes = ctx
        .tessellate(std::mem::take(&mut output.shapes), ppp)
        .into_iter()
        .filter_map(|clipped| {
            let Primitive::Mesh(mesh) = clipped.primitive else { return None };
            let rect = clipped.clip_rect;
            let pixel = |value: f32, most: u32| ((value * ppp).round().max(0.0) as u32).min(most);
            Some(OverlayMesh {
                texture: texture(mesh.texture_id),
                clip: [pixel(rect.min.x, width), pixel(rect.min.y, height), pixel(rect.max.x, width), pixel(rect.max.y, height)],
                vertices: mesh
                    .vertices
                    .iter()
                    .map(|vertex| OverlayVertex {
                        position: [vertex.pos.x * ppp, vertex.pos.y * ppp],
                        uv: [vertex.uv.x, vertex.uv.y],
                        color: vertex.color.to_array(),
                    })
                    .collect(),
                indices: mesh.indices,
            })
        })
        .collect();
    let free = std::mem::take(&mut output.textures_delta.free).into_iter().map(texture).collect();
    Overlay { textures, meshes, free }
}

fn texture(id: TextureId) -> u64 {
    match id {
        TextureId::Managed(n) => n * 2,
        TextureId::User(n) => n * 2 + 1,
    }
}
