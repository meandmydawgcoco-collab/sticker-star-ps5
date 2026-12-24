//! what the remaster draws over the game, shared by the desktop app and the PS5: the mini map, the enemies' HP,
//! the block cue's star and the Blocked/Countered pictures

use egui::{Color32, Vec2};

/// how long the block cue's star shows, in seconds
pub const CUE_LONG: f32 = 0.5;
/// when it's biggest: the moment to press (the remaster sends the cue 10 frames ahead)
pub const CUE_PEAK: f32 = 10.0 / 60.0;

/// the block cue's star on Mario's glove, age seconds after the cue
pub fn draw_cue(ctx: &egui::Context, age: f32) {
    // a four-point star on Mario's glove in battle, like the game's own before a hammer's best moment:
    // growing till CUE_PEAK, the moment to press, a flash there, then fading
    let mut rect = ctx.content_rect();
    rect.set_height(rect.height() * zakuro_gpu::area()[3]);
    let center = egui::pos2(rect.left() + rect.width() * 0.17, rect.top() + rect.height() * 0.6);
    let grow = if age < CUE_PEAK { 0.25 + 0.75 * age / CUE_PEAK } else { 1.0 + 0.35 * (1.0 - (age - CUE_PEAK) / 0.08).max(0.0) };
    let fade = ((CUE_LONG - age) / 0.15).clamp(0.0, 1.0);
    let long = rect.height() * 0.14 * grow;
    let thin = long * 0.22;
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("cue")));
    let gold = Color32::from_rgba_unmultiplied(255, 235, 120, (230.0 * fade) as u8);
    let white = Color32::from_rgba_unmultiplied(255, 255, 255, (255.0 * fade) as u8);
    for (size, color) in [(1.0, gold), (0.6, white)] {
        let (l, t) = (long * size, thin * size);
        let points = vec![
            center + Vec2::new(0.0, -l),
            center + Vec2::new(t, -t),
            center + Vec2::new(l, 0.0),
            center + Vec2::new(t, t),
            center + Vec2::new(0.0, l),
            center + Vec2::new(-t, t),
            center + Vec2::new(-l, 0.0),
            center + Vec2::new(-t, -t),
        ];
        painter.add(egui::Shape::convex_polygon(points, color, egui::Stroke::NONE));
    }
    painter.circle_filled(center, thin * 1.2, white);
}

/// a Blocked/Countered picture, age seconds after it came (gone after 1.1)
pub fn draw_splash(ctx: &egui::Context, texture: &egui::TextureHandle, age: f32) {
    // pops in big, settles, fades out over the last 0.3 seconds
    let pop = if age < 0.12 { 0.6 + age / 0.12 * 0.55 } else if age < 0.22 { 1.15 - (age - 0.12) / 0.1 * 0.15 } else { 1.0 };
    let alpha = ((1.1 - age) / 0.3).clamp(0.0, 1.0);
    let height = ctx.content_rect().height() * 0.3 * pop;
    let aspect = texture.size()[0] as f32 / texture.size()[1] as f32;
    egui::Area::new(egui::Id::new("splash"))
        .anchor(egui::Align2::CENTER_CENTER, Vec2::new(0.0, -ctx.content_rect().height() * 0.12))
        .interactable(false)
        .show(ctx, |ui| {
            ui.add(egui::Image::new(texture).fit_to_exact_size(Vec2::new(height * aspect, height)).tint(egui::Color32::from_white_alpha((alpha * 255.0) as u8)));
        });
}

/// the options the mini map's icon list changes, its groups' in MAP_GROUPS order
const MAP_GROUP_KEYS: [&str; 5] = ["map_enemies", "map_secrets", "map_items", "map_places", "map_coins"];

/// each group's kinds (MapIcon.kind): the name a tooltip gives it, and its picture in <mods>/minimap-icons
pub const MAP_KINDS: [&[(&str, &str)]; 5] = [
    &[("Enemy", "enemy")],
    &[("HP-Up Heart", "hp_up"), ("Hidden block", "hidden_block"), ("Block only Paperize finds", "secret_door"), ("Luigi", "luigi")],
    &[("Comet Piece", "comet_piece"), ("Thing", "thing"), ("Scrap", "scrap"), ("? Block", "question_block"), ("Sticker", "sticker"), ("Star", "star"), ("Heart", "heart"), ("Paperize spot", "secret_door")],
    &[("Save Block", "save_block"), ("Heart Block", "heart_block"), ("Exit", "exit"), ("Pipe", "pipe"), ("Door", "door"), ("Toad", "toad"), ("Sign", "sign"), ("Switch", "switch")],
    &[("Coin", "coin")],
];

/// the kinds that are worth a pip on the map's edge when they're off it (zoomed in)
fn map_pinned(icon: &crate::qol::remaster::MapIcon) -> bool {
    // HP-Ups, Luigi, Comet Pieces, Things, scraps; Save Blocks, exits and pipes
    match icon.group {
        1 => matches!(icon.kind, 0 | 3),
        2 => icon.kind <= 2 && !icon.done,
        3 => matches!(icon.kind, 0 | 2 | 3),
        _ => false,
    }
}

/// a group's color on the mini map
fn map_color(group: u8) -> Color32 {
    match group {
        0 => Color32::from_rgb(235, 60, 50),
        1 => Color32::from_rgb(190, 110, 255),
        2 => Color32::from_rgb(255, 205, 40),
        _ => Color32::from_rgb(80, 220, 120),
    }
}

/// an icon w/o a picture: a group's shape (enemy a triangle, secret a diamond, collectible a circle, place a square)
fn map_shape(painter: &egui::Painter, at: egui::Pos2, size: f32, group: u8, fade: f32) {
    let color = map_color(group).gamma_multiply(fade);
    let edge = egui::Stroke::new((size * 0.25).max(1.0), Color32::from_black_alpha((200.0 * fade) as u8));
    match group {
        0 => {
            let points = vec![at + Vec2::new(0.0, -size), at + Vec2::new(size * 0.9, size * 0.7), at + Vec2::new(-size * 0.9, size * 0.7)];
            painter.add(egui::Shape::convex_polygon(points, color, edge));
        }
        1 => {
            let points = vec![at + Vec2::new(0.0, -size), at + Vec2::new(size, 0.0), at + Vec2::new(0.0, size), at + Vec2::new(-size, 0.0)];
            painter.add(egui::Shape::convex_polygon(points, color, edge));
        }
        2 => {
            painter.circle(at, size * 0.8, color, edge);
        }
        _ => {
            painter.rect(egui::Rect::from_center_size(at, Vec2::splat(size * 1.5)), 1.0, color, edge, egui::StrokeKind::Middle);
        }
    }
}

/// the mini map's own pictures (tools/make_map_icons.py draws them)
pub const MAP_PICTURES: &[(&str, &[u8])] = &[
    ("coin", include_bytes!("games/map_icons/coin.png")),
    ("comet_piece", include_bytes!("games/map_icons/comet_piece.png")),
    ("door", include_bytes!("games/map_icons/door.png")),
    ("enemy", include_bytes!("games/map_icons/enemy.png")),
    ("exit", include_bytes!("games/map_icons/exit.png")),
    ("heart", include_bytes!("games/map_icons/heart.png")),
    ("heart_block", include_bytes!("games/map_icons/heart_block.png")),
    ("hidden_block", include_bytes!("games/map_icons/hidden_block.png")),
    ("hp_up", include_bytes!("games/map_icons/hp_up.png")),
    ("luigi", include_bytes!("games/map_icons/luigi.png")),
    ("mario", include_bytes!("games/map_icons/mario.png")),
    ("pipe", include_bytes!("games/map_icons/pipe.png")),
    ("question_block", include_bytes!("games/map_icons/question_block.png")),
    ("save_block", include_bytes!("games/map_icons/save_block.png")),
    ("scrap", include_bytes!("games/map_icons/scrap.png")),
    ("secret_door", include_bytes!("games/map_icons/secret_door.png")),
    ("sign", include_bytes!("games/map_icons/sign.png")),
    ("star", include_bytes!("games/map_icons/star.png")),
    ("sticker", include_bytes!("games/map_icons/sticker.png")),
    ("switch", include_bytes!("games/map_icons/switch.png")),
    ("thing", include_bytes!("games/map_icons/thing.png")),
    ("toad", include_bytes!("games/map_icons/toad.png")),
];

/// an icon's picture: the player's own from dir when there's one, else the one built in
fn map_picture(ctx: &egui::Context, dir: Option<&std::path::Path>, name: &'static str, pictures: &mut std::collections::HashMap<&'static str, Option<egui::TextureHandle>>) -> Option<egui::TextureId> {
    if name.is_empty() {
        return None;
    }
    pictures
        .entry(name)
        .or_insert_with(|| {
            let own = dir.and_then(|dir| image::open(dir.join(format!("{name}.png"))).ok());
            let built_in = || MAP_PICTURES.iter().find(|(known, _)| *known == name).and_then(|(_, png)| image::load_from_memory(png).ok());
            let image = own.or_else(built_in)?.to_rgba8();
            let size = [image.width() as usize, image.height() as usize];
            Some(ctx.load_texture(format!("minimap_{name}"), egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw()), egui::TextureOptions::LINEAR))
        })
        .as_ref()
        .map(egui::TextureHandle::id)
}

/// an icon: its picture when the player has one, else its group's shape; fade dims it (another floor)
fn map_icon(painter: &egui::Painter, at: egui::Pos2, size: f32, group: u8, picture: Option<egui::TextureId>, fade: f32) {
    match picture {
        Some(texture) => {
            let rect = egui::Rect::from_center_size(at, Vec2::splat(size * 2.6));
            painter.image(texture, rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(fade));
        }
        None => map_shape(painter, at, size, group, fade),
    }
}


/// the enemies' HP in battle: a bar each, front to back, on the right
pub fn draw_enemy_hp(ctx: &egui::Context, enemies: &[crate::qol::remaster::EnemyHp]) {
    let screen = ctx.content_rect();
    // the top screen's height: the window's, or its upper part when the screens are one over the other
    let tall = (screen.height() * zakuro_gpu::area()[3]).min(screen.width() * 0.57);
    let scale = (tall / 540.0).clamp(0.65, 2.4);
    let (wide, high, gap) = (150.0 * scale, 22.0 * scale, 5.0 * scale);
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::new("enemy hp")));
    let ink = Color32::from_rgb(70, 45, 25);
    // under the game's own bar of them all together, and the name it shows there
    let top = screen.top() + tall * 0.40;
    for (index, enemy) in enemies.iter().enumerate() {
        let rect = egui::Rect::from_min_size(egui::pos2(screen.right() - wide - 14.0 * scale, top + index as f32 * (high + gap)), Vec2::new(wide, high));
        painter.rect_filled(rect.expand(2.0 * scale), 6.0 * scale, if enemy.picked { Color32::from_rgb(220, 50, 35) } else { Color32::WHITE });
        painter.rect_filled(rect, 5.0 * scale, Color32::from_rgb(246, 233, 196));
        let part = (enemy.hp as f32 / enemy.max.max(1) as f32).clamp(0.0, 1.0);
        let color = match part {
            part if part > 0.5 => Color32::from_rgb(120, 195, 90),
            part if part > 0.25 => Color32::from_rgb(240, 190, 60),
            _ => Color32::from_rgb(230, 100, 70),
        };
        painter.rect_filled(egui::Rect::from_min_size(rect.min, Vec2::new(wide * part, high)), 5.0 * scale, color);
        let font = egui::FontId::proportional(14.0 * scale);
        painter.text(rect.left_center() + Vec2::new(8.0 * scale, 0.0), egui::Align2::LEFT_CENTER, format!("{}{}", index + 1, if enemy.picked { "  target" } else { "" }), font.clone(), ink);
        painter.text(rect.right_center() - Vec2::new(8.0 * scale, 0.0), egui::Align2::RIGHT_CENTER, format!("{} / {}", enemy.hp, enemy.max), font, ink);
    }
}

/// the mini map (the top right corner, or where it's been dragged), and its icon list under it when it's open; the
/// options changed by clicking the list or dragging the map
pub fn draw_minimap(ctx: &egui::Context, map: &crate::qol::remaster::MinimapView, legend: bool, edge: Option<f32>, pictures: &mut std::collections::HashMap<&'static str, Option<egui::TextureHandle>>) -> Vec<(&'static str, i64)> {
    use crate::qol::remaster::MapIcon;
    let mut changes = Vec::new();
    let mut rect = ctx.content_rect();
    // a phone held upright has the touch controls below
    rect.set_height(rect.height() * zakuro_gpu::area()[3]);
    let side = rect.height() * map.size;
    // the bounds: the room's floor when it's known, else where Mario's walked and what's in the room
    let (mut low, mut high) = (map.mario, map.mario);
    let mut grow = |p: [f32; 2], pad: f32| {
        for axis in 0..2 {
            low[axis] = low[axis].min(p[axis] - pad);
            high[axis] = high[axis].max(p[axis] + pad);
        }
    };
    if map.floor.is_empty() {
        map.trail.iter().for_each(|p| grow(*p, 0.0));
        map.icons.iter().filter(|icon| map.groups.get(usize::from(icon.group)).copied().unwrap_or(false)).for_each(|icon| grow([icon.x, icon.depth], 0.0));
    } else {
        map.floor.iter().flat_map(|band| band.triangles.iter().flatten()).for_each(|p| grow(*p, 0.0));
    }
    // the panel's shape follows the room's, long rooms get a wide one; at least 300 units across, so a few steps
    // don't fill it
    let across: [f32; 2] = std::array::from_fn(|axis| (high[axis] - low[axis]).max(300.0));
    let shape = if map.floor.is_empty() { 1.0 } else { (across[0] / across[1]).clamp(0.6, 3.2).sqrt() };
    let panel = Vec2::new(side * shape, side / shape);
    let right = edge.map_or(rect.right(), |edge| rect.left() + edge * rect.width());
    let corner = egui::pos2(right - panel.x - rect.height() * 0.03, rect.top() + rect.height() * 0.1);
    let start = map.at.map_or(corner, |[left, top]| egui::pos2(rect.left() + left * rect.width(), rect.top() + top * rect.height()));
    // the map is a small area of its own, so it can be dragged (a double-click puts it back in the corner)
    let area = egui::Area::new(egui::Id::new("minimap_frame")).fixed_pos(start).order(egui::Order::Foreground).show(ctx, |ui| ui.allocate_response(panel, egui::Sense::click_and_drag()));
    let response = area.inner;
    // how far it's been dragged so far, kept between frames till it's let go
    let moved_id = egui::Id::new("minimap_moved");
    let mut moved: Vec2 = ctx.data(|data| data.get_temp(moved_id)).unwrap_or(Vec2::ZERO);
    if response.drag_started() {
        moved = Vec2::ZERO;
    }
    if response.dragged() {
        moved += response.drag_delta();
    }
    ctx.data_mut(|data| data.insert_temp(moved_id, if response.drag_stopped() || !response.dragged() { Vec2::ZERO } else { moved }));
    let frame = response.rect.translate(moved);
    if response.drag_stopped() {
        let left = ((frame.left() - rect.left()) / rect.width()).clamp(0.0, 0.95);
        let top = ((frame.top() - rect.top()) / rect.height()).clamp(0.0, 0.95);
        changes.push(("map_left", (left * 1000.0) as i64));
        changes.push(("map_top", (top * 1000.0) as i64));
    }
    if response.double_clicked() {
        changes.push(("map_left", -1));
        changes.push(("map_top", -1));
    }
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("minimap"))).with_clip_rect(frame);
    let fade = |color: Color32| color.gamma_multiply(map.opacity);
    painter.rect_filled(frame, side * 0.06, fade(Color32::from_rgba_unmultiplied(15, 22, 40, 205)));
    // the same scale both ways, north (far from the camera) up; zoomed in it follows Mario, w/o going past the room's
    // edge
    let scale = (panel.x / across[0]).min(panel.y / across[1]) * 0.86 * map.zoom.max(1.0);
    let middle: [f32; 2] = std::array::from_fn(|axis| {
        let half = (if axis == 0 { panel.x } else { panel.y }) / scale / 2.0;
        let (from, to) = (low[axis] - 60.0 + half, high[axis] + 60.0 - half);
        if map.zoom > 1.0 && from < to { map.mario[axis].clamp(from, to) } else { (low[axis] + high[axis]) / 2.0 }
    });
    let at = |p: [f32; 2]| frame.center() + Vec2::new((p[0] - middle[0]) * scale, (p[1] - middle[1]) * scale);
    // the floor lowest first, each piece's edge under it, so what's higher is drawn around and over what's lower,
    // and lighter; a soft wide line around it all
    let (lowest, highest) = (map.floor.first().map_or(0.0, |band| band.height), map.floor.last().map_or(0.0, |band| band.height));
    let glow = egui::Stroke::new((side * 0.022).max(2.0), fade(Color32::from_rgba_unmultiplied(80, 230, 230, 45)));
    let edge = egui::Stroke::new((side * 0.010).max(1.6), fade(Color32::from_rgb(110, 235, 235)));
    for line in map.floor.iter().flat_map(|band| band.edges.iter()) {
        painter.line_segment([at([line[0], line[1]]), at([line[2], line[3]])], glow);
    }
    for band in map.floor.iter() {
        for line in &band.edges {
            painter.line_segment([at([line[0], line[1]]), at([line[2], line[3]])], edge);
        }
        let up = if highest > lowest { (band.height - lowest) / (highest - lowest) } else { 0.0 };
        let shade = |from: f32, to: f32| (from + (to - from) * up) as u8;
        let color = fade(Color32::from_rgb(shade(38.0, 88.0), shade(70.0, 142.0), shade(92.0, 152.0)));
        // one mesh w/o soft edges, else its triangles' seams show
        let mut mesh = egui::Mesh::default();
        for triangle in &band.triangles {
            let first = mesh.vertices.len() as u32;
            triangle.iter().for_each(|p| mesh.colored_vertex(at(*p), color));
            mesh.add_triangle(first, first + 1, first + 2);
        }
        painter.add(egui::Shape::mesh(mesh));
    }
    // the trail as dots, like the mockup's path
    let path = fade(Color32::from_rgba_unmultiplied(250, 235, 180, 210));
    let apart = (side * 0.028).max(5.0);
    let mut dot: Option<egui::Pos2> = None;
    for point in map.trail.iter().rev() {
        let spot = at(*point);
        if dot.is_none_or(|before| before.distance(spot) >= apart) {
            painter.circle_filled(spot, (side * 0.007).max(1.2), path);
            dot = Some(spot);
        }
    }
    // icons: dimmed and smaller on another floor (more than a floor's height up or down), w/ an arrow saying which
    let icon_size = (side * 0.032).max(4.0);
    let inner = frame.shrink(icon_size * 1.3);
    let hover = ctx.pointer_hover_pos();
    let mut tip: Option<(egui::Pos2, String)> = None;
    let dir = map.pictures.as_deref();
    // the ones worth seeing drawn last, over the rest
    let mut shown: Vec<&MapIcon> = map.icons.iter().filter(|icon| map.groups.get(usize::from(icon.group)).copied().unwrap_or(false)).collect();
    shown.sort_by_key(|icon| match (icon.group, icon.kind) {
        (4, _) => 0,
        (3, 5..) => 1,
        (3, _) | (2, 3..) => 2,
        (0, _) => 3,
        _ => 4,
    });
    for icon in shown {
        let (name, file) = MAP_KINDS.get(usize::from(icon.group)).and_then(|kinds| kinds.get(usize::from(icon.kind))).copied().unwrap_or(("?", ""));
        let picture = map_picture(ctx, dir, file, pictures);
        let mut spot = at([icon.x, icon.depth]);
        let mut size = icon_size;
        let rise = icon.height - map.mario_height;
        let other_floor = rise.abs() > 60.0;
        let mut dim = if icon.done { 0.4 } else if other_floor { 0.6 } else { 1.0 };
        if !inner.contains(spot) {
            // off the map (zoomed in): the important ones become a small pip on the edge, toward where they are
            if !map_pinned(icon) {
                continue;
            }
            spot = egui::pos2(spot.x.clamp(inner.left(), inner.right()), spot.y.clamp(inner.top(), inner.bottom()));
            size *= 0.7;
            dim *= 0.8;
        } else if other_floor {
            size *= 0.75;
        }
        map_icon(&painter, spot, size, icon.group, picture, dim * map.opacity.max(0.5));
        if other_floor {
            let tip = spot + Vec2::new(size * 1.2, -size);
            let way = if rise > 0.0 { -1.0 } else { 1.0 };
            let (wide, high) = ((size * 0.5).max(2.5), (size * 0.5).max(2.5) * way);
            painter.add(egui::Shape::convex_polygon(vec![tip + Vec2::new(0.0, high), tip + Vec2::new(wide, -high), tip + Vec2::new(-wide, -high)], Color32::WHITE, egui::Stroke::new(1.0, Color32::BLACK)));
        }
        if hover.is_some_and(|pointer| pointer.distance(spot) < size * 1.4) {
            let mut said = if icon.name.is_empty() { name.to_owned() } else { icon.name.clone() };
            if icon.done {
                said.push_str(" (got)");
            }
            if other_floor {
                said.push_str(if rise > 0.0 { ", higher up" } else { ", lower down" });
            }
            tip = Some((spot, said));
        }
    }
    // Mario: the cap picture when there's one, else a red dot, w/ a point ahead of him the way he walks
    let mario = at(map.mario);
    if let Some([dx, dd]) = map.facing {
        let ahead = Vec2::new(dx, dd).normalized();
        let beside = Vec2::new(-ahead.y, ahead.x);
        let tip = mario + ahead * icon_size * 2.5;
        let back = mario + ahead * icon_size * 1.5;
        painter.add(egui::Shape::convex_polygon(vec![tip, back + beside * icon_size * 0.7, back - beside * icon_size * 0.7], Color32::WHITE, egui::Stroke::new(1.0, Color32::from_black_alpha(200))));
    }
    match map_picture(ctx, dir, "mario", pictures) {
        Some(texture) => {
            painter.image(texture, egui::Rect::from_center_size(mario, Vec2::splat(icon_size * 3.0)), egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
        }
        None => {
            painter.circle_filled(mario, side * 0.045, Color32::from_rgb(230, 40, 40));
            painter.circle_stroke(mario, side * 0.045, egui::Stroke::new(1.5, Color32::WHITE));
        }
    }
    let border = egui::Painter::new(ctx.clone(), painter.layer_id(), rect);
    border.rect_stroke(frame, side * 0.06, egui::Stroke::new(2.0, fade(Color32::from_rgba_unmultiplied(255, 255, 255, 200))), egui::StrokeKind::Inside);
    if let Some((spot, name)) = tip {
        let font = egui::FontId::proportional((side * 0.07).max(12.0));
        let text = border.layout_no_wrap(name, font, Color32::WHITE);
        let place = egui::Rect::from_min_size(spot + Vec2::new(icon_size * 1.5, -text.size().y / 2.0), text.size()).expand(4.0);
        border.rect_filled(place, 4.0, Color32::from_rgba_unmultiplied(20, 25, 40, 235));
        border.rect_stroke(place, 4.0, egui::Stroke::new(1.0, Color32::from_gray(160)), egui::StrokeKind::Inside);
        border.galley(place.min + Vec2::splat(4.0), text, Color32::WHITE);
    }
    if !legend {
        return changes;
    }
    // the icon list: each group's look and an on/off box, the zoom, opacity and size, clickable with the mouse
    let below = frame.bottom() + rect.height() * 0.015;
    let legend_wide = side.max(230.0);
    let legend_at = if below + rect.height() * 0.4 > rect.bottom() { egui::pos2(frame.left() - legend_wide * 1.05, frame.top()) } else { egui::pos2(frame.left(), below) };
    egui::Area::new(egui::Id::new("minimap_legend"))
        .fixed_pos(legend_at)
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(legend_wide);
                ui.label(egui::RichText::new(format!("Mini map  ·  {}", map.room)).strong());
                for (index, name) in crate::qol::remaster::MAP_GROUPS.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let (spot, _) = ui.allocate_exact_size(Vec2::splat(18.0), egui::Sense::hover());
                        let file = MAP_KINDS[index].iter().map(|kind| kind.1).find(|file| !file.is_empty()).unwrap_or("");
                        let picture = map_picture(ui.ctx(), dir, file, pictures);
                        map_icon(ui.painter(), spot.center(), 7.0, index as u8, picture, 1.0);
                        let mut on = map.groups[index];
                        let count = map.icons.iter().filter(|icon| usize::from(icon.group) == index).count();
                        if ui.checkbox(&mut on, format!("{name} ({count})")).changed() {
                            changes.push((MAP_GROUP_KEYS[index], i64::from(on)));
                        }
                    });
                }
                ui.separator();
                let row = |ui: &mut egui::Ui, label: &str, key: &'static str, choices: &[&str], now: usize, changes: &mut Vec<(&'static str, i64)>| {
                    ui.horizontal(|ui| {
                        ui.label(label);
                        for (index, choice) in choices.iter().enumerate() {
                            if ui.selectable_label(now == index, *choice).clicked() {
                                changes.push((key, index as i64));
                            }
                        }
                    });
                };
                row(ui, "Zoom", "map_zoom", &["Room", "2x", "3x", "4x"], (map.zoom as usize).saturating_sub(1), &mut changes);
                let opacity = [1.0, 0.85, 0.7, 0.5].iter().position(|value| (map.opacity - value).abs() < 0.01).unwrap_or(1);
                row(ui, "Opacity", "map_opacity", &["100%", "85%", "70%", "50%"], opacity, &mut changes);
                let size = [0.22, 0.28, 0.36].iter().position(|value| (map.size - value).abs() < 0.01).unwrap_or(1);
                row(ui, "Size", "map_size", &["S", "M", "L"], size, &mut changes);
                let mut debug = map.debug;
                if ui.checkbox(&mut debug, "Debug readout").changed() {
                    changes.push(("map_debug", i64::from(debug)));
                }
                ui.label(egui::RichText::new("Drag the map to move it, double-click it to put it back. M hides it, N this list. Right stick: up hides the map, down this list, left / right zoom.").small());
            });
        });
    changes
}
