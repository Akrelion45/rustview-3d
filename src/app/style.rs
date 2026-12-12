use super::*;
use egui::{Align2, FontFamily, FontId, Response, Sense, Stroke, StrokeKind};
use egui_phosphor::regular as icon;
use std::hash::Hash;

pub const BG: Color32 = Color32::from_rgb(19, 22, 28);
pub const PANEL: Color32 = Color32::from_rgb(25, 29, 36);
pub const RAISED: Color32 = Color32::from_rgb(34, 39, 48);
pub const LINE: Color32 = Color32::from_rgb(47, 54, 64);
pub const HOVER: Color32 = Color32::from_rgb(43, 50, 60);
pub const TEXT: Color32 = Color32::from_rgb(237, 241, 247);
pub const SOFT: Color32 = Color32::from_rgb(188, 198, 213);
pub const DIM: Color32 = Color32::from_rgb(145, 157, 175);
pub const TEAL: Color32 = Color32::from_rgb(100, 228, 201);
pub const TINT: Color32 = Color32::from_rgb(31, 60, 61);
pub const INK: Color32 = Color32::from_rgb(11, 44, 40);
pub const GOLD: Color32 = Color32::from_rgb(244, 192, 109);
pub const RED: Color32 = Color32::from_rgb(255, 131, 138);
pub const BLUE: Color32 = Color32::from_rgb(126, 182, 251);
pub const GREEN: Color32 = Color32::from_rgb(148, 215, 146);

pub fn font(size: f32) -> FontId {
    FontId::proportional(size)
}
pub fn strong(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("Semibold".into()))
}
pub fn symbols(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("Icons".into()))
}

// Some asset libraries use East Asian names even on an English desktop.
// Load the larger system fonts only when a model actually needs them.
#[cfg(windows)]
pub fn ensure_name_fonts(ctx: &egui::Context, model: &Model, files: &[PathBuf]) {
    use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
    let Some(windows) = std::env::var_os("WINDIR") else {
        return;
    };
    let fonts = PathBuf::from(windows).join("Fonts");
    let scene = &model.scene;
    let names = files
        .iter()
        .filter_map(|p| p.file_name()?.to_str())
        .chain(
            model
                .clips
                .iter()
                .flat_map(|c| [c.original_name(), c.source_file().unwrap_or_default()]),
        )
        .chain(scene.nodes.iter().map(|n| n.name.as_str()))
        .chain(scene.meshes.iter().map(|m| m.name.as_str()))
        .chain(scene.materials.iter().map(|m| m.name.as_str()))
        .chain(scene.images.iter().map(|i| i.name.as_str()));
    let (mut han, mut kana, mut hangul) = (false, false, false);
    for ch in names.filter(|s| !s.is_ascii()).flat_map(str::chars) {
        match ch as u32 {
            0x3400..=0x9fff | 0xf900..=0xfaff => han = true,
            0x3040..=0x30ff | 0xff66..=0xff9f => kana = true,
            0x1100..=0x11ff | 0x3130..=0x318f | 0xac00..=0xd7af => hangul = true,
            _ => {}
        }
    }
    let add = |choices: &[&str]| {
        for &name in choices {
            if ctx.fonts(|f| f.definitions().font_data.contains_key(name)) {
                return;
            }
            if let Ok(data) = std::fs::read(fonts.join(name)) {
                let families = [
                    FontFamily::Proportional,
                    FontFamily::Name("Semibold".into()),
                ]
                .map(|family| InsertFontFamily {
                    family,
                    priority: FontPriority::Lowest,
                });
                ctx.add_font(FontInsert::new(
                    name,
                    egui::FontData::from_owned(data),
                    families.into(),
                ));
                ctx.request_repaint();
                return;
            }
        }
    };
    if kana {
        add(&["YuGothM.ttc", "msgothic.ttc", "msyh.ttc"]);
    } else if han {
        add(&["msyh.ttc", "msjh.ttc", "simsun.ttc", "msgothic.ttc"]);
    }
    if hangul {
        add(&["malgun.ttf", "gulim.ttc"]);
    }
}

pub fn configure(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    let mut fonts = egui::FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    let system = std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join("Fonts");
    let mut family = fonts.families[&FontFamily::Proportional].clone();
    if let Ok(data) = std::fs::read(system.join("segoeui.ttf")) {
        fonts
            .font_data
            .insert("Segoe".into(), egui::FontData::from_owned(data).into());
        family.insert(0, "Segoe".into());
    }
    fonts
        .families
        .insert(FontFamily::Proportional, family.clone());
    if let Ok(data) = std::fs::read(system.join("seguisb.ttf")) {
        fonts
            .font_data
            .insert("Semibold".into(), egui::FontData::from_owned(data).into());
        family.insert(0, "Semibold".into());
    }
    fonts
        .families
        .insert(FontFamily::Name("Semibold".into()), family);
    fonts
        .families
        .insert(FontFamily::Name("Icons".into()), vec!["phosphor".into()]);
    ctx.set_fonts(fonts);
    let mut style = egui::Style::default();
    let mut vis = egui::Visuals::dark();
    vis.override_text_color = Some(TEXT);
    vis.weak_text_color = Some(DIM);
    vis.window_fill = PANEL;
    vis.window_stroke = Stroke::new(1., LINE);
    vis.panel_fill = PANEL;
    vis.extreme_bg_color = BG;
    vis.faint_bg_color = RAISED;
    vis.selection.bg_fill = TINT;
    vis.selection.stroke = Stroke::new(1.5, TEAL);
    vis.widgets.noninteractive.bg_stroke = Stroke::new(1., LINE);
    vis.widgets.noninteractive.fg_stroke = Stroke::new(1., SOFT);
    vis.widgets.inactive.bg_fill = RAISED;
    vis.widgets.inactive.weak_bg_fill = RAISED;
    vis.widgets.inactive.fg_stroke = Stroke::new(1., SOFT);
    vis.widgets.inactive.bg_stroke = Stroke::new(1., LINE);
    vis.widgets.hovered.bg_fill = HOVER;
    vis.widgets.hovered.weak_bg_fill = HOVER;
    vis.widgets.hovered.fg_stroke = Stroke::new(1., TEXT);
    vis.widgets.hovered.bg_stroke = Stroke::new(1., DIM);
    vis.widgets.active.weak_bg_fill = TINT;
    vis.widgets.active.bg_stroke = Stroke::new(1., TEAL);
    vis.widgets.active.fg_stroke = Stroke::new(1., TEAL);
    vis.widgets.open = vis.widgets.active;
    vis.menu_corner_radius = egui::CornerRadius::same(9);
    vis.window_corner_radius = egui::CornerRadius::same(10);
    vis.slider_trailing_fill = true;
    style.visuals = vis;
    style.spacing.item_spacing = vec2(7., 6.);
    style.spacing.button_padding = vec2(9., 6.);
    style.spacing.interact_size = vec2(34., 28.);
    style.spacing.menu_margin = egui::Margin::same(6);
    style.spacing.window_margin = egui::Margin::same(18);
    style.text_styles.insert(egui::TextStyle::Body, font(14.));
    style.text_styles.insert(egui::TextStyle::Small, font(12.));
    style
        .text_styles
        .insert(egui::TextStyle::Button, strong(14.));
    style
        .text_styles
        .insert(egui::TextStyle::Heading, strong(19.));
    style.interaction.tooltip_delay = 0.4;
    ctx.set_style(style);
}

pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w.max(0.), h.max(0.)))
}
pub fn center_rect(center: Pos2, w: f32, h: f32) -> Rect {
    Rect::from_center_size(center, vec2(w, h))
}
pub fn box_fill(ui: &egui::Ui, r: Rect, radius: u8, fill: Color32) {
    ui.painter().rect_filled(r, radius, fill);
}
pub fn outline(ui: &egui::Ui, r: Rect, radius: u8, c: Color32) {
    ui.painter()
        .rect_stroke(r, radius, Stroke::new(1., c), StrokeKind::Inside);
}
pub fn line(ui: &egui::Ui, a: Pos2, b: Pos2, c: Color32) {
    ui.painter().line_segment([a, b], Stroke::new(1., c));
}
pub fn hline(ui: &egui::Ui, x: f32, y: f32, w: f32) {
    line(ui, pos2(x, y), pos2(x + w, y), LINE);
}
pub fn vline(ui: &egui::Ui, x: f32, cy: f32, h: f32) {
    line(ui, pos2(x, cy - h / 2.), pos2(x, cy + h / 2.), LINE);
}
pub fn text(ui: &egui::Ui, p: Pos2, s: &str, f: FontId, c: Color32) {
    ui.painter().text(p, Align2::LEFT_CENTER, s, f, c);
}
pub fn right(ui: &egui::Ui, p: Pos2, s: &str, f: FontId, c: Color32) {
    ui.painter().text(p, Align2::RIGHT_CENTER, s, f, c);
}
pub fn center(ui: &egui::Ui, p: Pos2, s: &str, f: FontId, c: Color32) {
    ui.painter().text(p, Align2::CENTER_CENTER, s, f, c);
}
pub fn glyph(ui: &egui::Ui, p: Pos2, s: &str, size: f32, c: Color32) {
    center(ui, p, s, symbols(size), c);
}
pub fn limited(ui: &egui::Ui, r: Rect, s: &str, f: FontId, c: Color32) {
    if r.width() < 1. {
        return;
    }
    let mut job = egui::text::LayoutJob::simple_singleline(s.to_owned(), f, c);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job.wrap.max_width = r.width();
    let g = ui.painter().layout_job(job);
    ui.painter()
        .galley(pos2(r.left(), r.center().y - g.size().y / 2.), g, c);
}
pub fn hit(ui: &egui::Ui, id: impl Hash, r: Rect) -> Response {
    ui.interact(r, ui.id().with(id), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}
pub fn button(ui: &egui::Ui, id: impl Hash, r: Rect, s: &str, tip: &str, active: bool) -> Response {
    let response = hit(ui, id, r);
    let hover = response.hovered();
    if active || hover {
        box_fill(ui, r, 6, if active { TINT } else { HOVER });
    }
    glyph(
        ui,
        r.center(),
        s,
        19.,
        if active {
            TEAL
        } else if hover {
            TEXT
        } else {
            SOFT
        },
    );
    response.on_hover_text(tip)
}
pub fn action(ui: &egui::Ui, id: impl Hash, r: Rect, ic: &str, title: &str) -> Response {
    let response = hit(ui, id, r);
    box_fill(
        ui,
        r,
        7,
        if response.is_pointer_button_down_on() {
            Color32::from_rgb(66, 196, 171)
        } else if response.hovered() {
            Color32::from_rgb(139, 245, 219)
        } else {
            TEAL
        },
    );
    let width = ui
        .painter()
        .layout_no_wrap(title.into(), strong(14.), INK)
        .size()
        .x;
    let x = r.center().x - (width + 25.) / 2.;
    glyph(ui, pos2(x + 9., r.center().y), ic, 19., INK);
    text(
        ui,
        pos2(x + 25., r.center().y - 0.5),
        title,
        strong(14.),
        INK,
    );
    response
}
pub fn menu_row(ui: &mut egui::Ui, id: impl Hash, ic: &str, title: &str, selected: bool) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 31.), Sense::hover());
    let response = hit(ui, id, r);
    if response.hovered() || selected {
        box_fill(ui, r, 5, if selected { TINT } else { HOVER });
    }
    let c = if selected { TEAL } else { TEXT };
    let y = r.center().y;
    if !ic.is_empty() {
        glyph(ui, pos2(r.left() + 17., y), ic, 17., c);
    }
    let x = if ic.is_empty() {
        r.left() + 10.
    } else {
        r.left() + 34.
    };
    limited(
        ui,
        rect(x, r.top(), r.right() - x - 26., r.height()),
        title,
        font(14.),
        c,
    );
    if selected {
        glyph(ui, pos2(r.right() - 14., y), icon::CHECK, 15., TEAL);
    }
    if response.clicked() {
        ui.close();
        true
    } else {
        false
    }
}
pub fn list_menu(response: &Response, width: f32, draw: impl FnOnce(&mut egui::Ui)) {
    egui::Popup::menu(response).width(width).show(|ui| {
        ui.set_width(width - 12.);
        ui.spacing_mut().item_spacing.y = 2.;
        draw(ui);
    });
}
pub fn pill(ui: &egui::Ui, r: Rect, label: &str, c: Color32) {
    box_fill(ui, r, 5, c.gamma_multiply(0.14));
    center(ui, r.center(), label, strong(11.5), c);
}
pub fn geometry_summary(triangles: usize, points: usize) -> String {
    let count = |n, noun| format!("{} {noun}{}", number(n), if n == 1 { "" } else { "s" });
    match (triangles, points) {
        (_, 0) => count(triangles, "triangle"),
        (0, _) => count(points, "point"),
        _ => format!(
            "{}  ·  {}",
            count(triangles, "triangle"),
            count(points, "point")
        ),
    }
}

pub fn number(n: usize) -> String {
    let mut s = n.to_string();
    let mut i = s.len();
    while i > 3 {
        i -= 3;
        s.insert(i, ',');
    }
    s
}
pub fn decimal(n: f64, digits: usize) -> String {
    format!("{n:.digits$}")
}
pub fn bytes(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{} MB", decimal(n as f64 / 1e6, 1))
    } else {
        format!("{} KB", n.div_ceil(1000))
    }
}
