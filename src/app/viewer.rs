use super::*;
use crate::render::Mode;
use egui::{PointerButton, Sense, Stroke, Ui};
use glam::Vec3;
use std::f32::consts::{FRAC_PI_2, PI};

pub(super) fn interact(ui: &Ui, r: Rect, doc: &mut Document) {
    let resp = ui.interact(r, ui.id().with("viewport"), Sense::click_and_drag());
    let delta = resp.drag_delta();
    let delta = glam::Vec2::new(delta.x, delta.y);
    let primary = resp.dragged_by(PointerButton::Primary);
    let pan = resp.dragged_by(PointerButton::Secondary)
        || resp.dragged_by(PointerButton::Middle)
        || (primary && ui.input(|i| i.modifiers.shift));
    if pan {
        doc.auto_frame = false;
        doc.camera.pan(delta, r.height());
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if primary {
        doc.rotate = false;
        doc.camera.orbit(delta);
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    if resp.hovered()
        && let Some(p) = resp.hover_pos()
    {
        let c = glam::Vec2::new(
            (p.x - r.center().x) * 2. / r.width(),
            (r.center().y - p.y) * 2. / r.height(),
        );
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0. {
            doc.auto_frame = false;
            doc.camera.zoom(scroll, c);
        }
        if resp.double_clicked() {
            let scene = &doc.model.scene;
            if let Some((point, _)) = doc
                .camera
                .pick(c, scene, &doc.pose, |p| doc.settings.visible(p))
            {
                doc.camera.focus = point;
                doc.auto_frame = false;
            } else {
                doc.fit();
            }
        }
    }
}

pub(super) fn overlay(ui: &mut Ui, r: Rect, doc: &mut Document, cinema: &mut bool) {
    if !*cinema {
        toolbar(ui, r, doc);
        gizmo(ui, r, doc);
        let pr = rect(
            r.left() + 16.,
            r.bottom() - 46.,
            if doc.camera.ortho { 151. } else { 132. },
            30.,
        );
        let resp = hit(ui, "projection", pr);
        box_fill(
            ui,
            pr,
            7,
            if resp.hovered() {
                HOVER
            } else {
                Color32::from_black_alpha(65)
            },
        );
        glyph(
            ui,
            pos2(pr.left() + 16., pr.center().y),
            icon::PERSPECTIVE,
            17.,
            SOFT,
        );
        text(
            ui,
            pos2(pr.left() + 32., pr.center().y - 0.5),
            if doc.camera.ortho {
                "Orthographic"
            } else {
                "Perspective"
            },
            font(13.),
            TEXT,
        );
        glyph(
            ui,
            pos2(pr.right() - 14., pr.center().y),
            icon::ARROWS_LEFT_RIGHT,
            12.,
            DIM,
        );
        if resp.on_hover_text("Switch projection   O").clicked() {
            doc.camera.ortho = !doc.camera.ortho;
        }
    }
    let full = rect(r.right() - 51., r.bottom() - 49., 35., 34.);
    if !*cinema || ui.rect_contains_pointer(full.expand(30.)) {
        box_fill(ui, full, 7, Color32::from_black_alpha(66));
        if button(
            ui,
            "cinema",
            full,
            if *cinema {
                icon::CORNERS_IN
            } else {
                icon::CORNERS_OUT
            },
            "Model only   F11",
            false,
        )
        .clicked()
        {
            *cinema = !*cinema;
        }
    }
}

fn toolbar(ui: &mut Ui, r: Rect, doc: &mut Document) {
    let x = r.left() + 16.;
    let top = r.top() + 16.;
    let menus = [
        (Mode::Material, icon::SPHERE, "Material"),
        (Mode::Clay, icon::CIRCLE_HALF_TILT, "Clay"),
        (Mode::Base, icon::PALETTE, "Base color"),
        (Mode::Normals, icon::VECTOR_THREE, "Normals"),
    ];
    let current = menus[doc.settings.mode as usize];
    let choice = rect(x, top, 134., 38.);
    let resp = hit(ui, "mode", choice);
    let fill = Color32::from_rgba_unmultiplied(25, 30, 38, 245);
    let edge = Color32::from_white_alpha(26);
    box_fill(ui, choice, 8, if resp.hovered() { HOVER } else { fill });
    outline(ui, choice, 8, edge);
    glyph(ui, pos2(x + 20., top + 19.), current.1, 19., TEAL);
    text(ui, pos2(x + 38., top + 18.), current.2, strong(13.5), TEXT);
    glyph(
        ui,
        pos2(choice.right() - 16., top + 19.),
        icon::CARET_DOWN,
        13.,
        DIM,
    );
    list_menu(&resp, 175., |ui| {
        for (m, ic, title) in menus {
            if menu_row(ui, title, ic, title, m == doc.settings.mode) {
                doc.settings.mode = m;
            }
        }
    });
    let has_bones = doc.model.scene.bones() > 0;
    let has_faces = doc.model.scene.triangles() > 0;
    let size = if r.width() < 585. { 30. } else { 35. };
    let controls = rect(
        choice.right() + 8.,
        top,
        size * (4 + usize::from(has_bones) + usize::from(has_faces)) as f32 + 10.,
        38.,
    );
    box_fill(ui, controls, 8, fill);
    outline(ui, controls, 8, edge);
    let mut index = 0;
    let mut next = || {
        let r = center_rect(
            pos2(
                controls.left() + 5. + size * (index as f32 + 0.5),
                controls.center().y,
            ),
            size - 3.,
            29.,
        );
        index += 1;
        r
    };
    if button(
        ui,
        "grid",
        next(),
        icon::GRID_FOUR,
        "Ground grid   G",
        doc.settings.grid,
    )
    .clicked()
    {
        doc.settings.grid = !doc.settings.grid;
    }
    if has_faces
        && button(
            ui,
            "wire",
            next(),
            icon::CUBE_TRANSPARENT,
            "Wireframe   W",
            doc.settings.wire,
        )
        .clicked()
    {
        doc.settings.wire = !doc.settings.wire;
    }
    if has_bones
        && button(
            ui,
            "bones",
            next(),
            icon::BONE,
            "Skeleton   B",
            doc.skeleton,
        )
        .clicked()
    {
        doc.skeleton = !doc.skeleton;
    }
    if button(
        ui,
        "turn",
        next(),
        icon::ARROWS_CLOCKWISE,
        "Auto-rotate   T",
        doc.rotate,
    )
    .clicked()
    {
        doc.rotate = !doc.rotate;
    }
    if button(
        ui,
        "fit",
        next(),
        icon::SCAN,
        "Fit visible parts   F",
        false,
    )
    .clicked()
    {
        doc.fit();
    }
    let settings = button(
        ui,
        "settings",
        next(),
        icon::SLIDERS_HORIZONTAL,
        "Lighting and display",
        false,
    );
    egui::Popup::menu(&settings)
        .width(265.)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(253.);
            egui::Frame::NONE.inner_margin(8).show(ui, |ui| {
                ui.set_width(237.);
                ui.spacing_mut().item_spacing.y = 9.;
                ui.label(egui::RichText::new("Studio").font(strong(16.)));
                ui.horizontal(|ui| {
                    for (i, label) in ["Slate", "Light", "Black"].into_iter().enumerate() {
                        ui.selectable_value(&mut doc.settings.theme, i as i32, label);
                    }
                });
                ui.separator();
                ui.spacing_mut().slider_width = 165.;
                if doc.model.scene.points() > 0 {
                    ui.label("Point size");
                    ui.add(
                        egui::Slider::new(&mut doc.settings.point_size, 1.0..=18.0)
                            .fixed_decimals(0)
                            .suffix(" px"),
                    );
                }
                if has_faces {
                    ui.label("Exposure");
                    ui.add(
                        egui::Slider::new(&mut doc.settings.exposure, -3.0..=3.0)
                            .fixed_decimals(1)
                            .suffix(" EV"),
                    );
                    ui.label("Light direction");
                    ui.add(
                        egui::Slider::new(&mut doc.settings.lighting, -180.0..=180.0)
                            .fixed_decimals(0)
                            .suffix("°"),
                    );
                    ui.checkbox(&mut doc.settings.shadow, "Shadows");
                    ui.checkbox(&mut doc.settings.two_sided, "Show back faces");
                    ui.checkbox(&mut doc.settings.flip_green, "Flip green normal channel");
                }
                ui.separator();
                if ui.button("Reset to defaults").clicked() {
                    let defaults = Settings::default();
                    doc.settings.theme = defaults.theme;
                    doc.settings.exposure = defaults.exposure;
                    doc.settings.lighting = defaults.lighting;
                    doc.settings.point_size = defaults.point_size;
                    doc.settings.flip_green = false;
                    doc.settings.two_sided = false;
                    doc.settings.shadow = true;
                }
            });
        });
}

pub(super) fn bones(ui: &Ui, r: Rect, doc: &Document, selected: Option<usize>) {
    let matrix = doc.camera.vp();
    let nodes = &doc.model.scene.nodes;
    let mut points = vec![None; nodes.len()];
    let painter = ui.painter().with_clip_rect(r);
    for (i, n) in nodes.iter().enumerate().filter(|(_, n)| n.bone) {
        let clip = matrix * doc.pose.world[i].w_axis;
        if clip.w <= 0. || clip.z.abs() > clip.w {
            continue;
        }
        let ndc = clip / clip.w;
        let p = r.center() + vec2(ndc.x * r.width(), -ndc.y * r.height()) * 0.5;
        points[i] = Some(p);
        if selected == Some(i) {
            painter.circle_filled(p, 6., GOLD);
            painter.text(
                p + vec2(8., -10.),
                egui::Align2::LEFT_CENTER,
                &n.name,
                strong(14.),
                GOLD,
            );
        }
    }
    for (i, n) in nodes.iter().enumerate() {
        if let Some(a) = points[i]
            && let Some(b) = n.parent.and_then(|id| points[id])
        {
            let c = if selected == Some(i) { GOLD } else { TEAL };
            painter.line_segment([a, b], Stroke::new(3.6, Color32::from_black_alpha(165)));
            painter.line_segment([a, b], Stroke::new(1.7, c));
        }
    }
    for p in points.iter().flatten() {
        painter.circle(*p, 2.4, INK, Stroke::new(1.1, TEAL));
    }
}

fn gizmo(ui: &Ui, r: Rect, doc: &mut Document) {
    if r.width() < 500. || r.height() < 200. {
        return;
    }
    let origin = pos2(r.right() - 62., r.top() + 65.);
    let mut axes = Vec::new();
    for (axis, name, c, yaw, pitch) in [
        (Vec3::X, "X", RED, FRAC_PI_2, 0.),
        (Vec3::Y, "Y", GREEN, 0., FRAC_PI_2),
        (Vec3::Z, "Z", BLUE, 0., 0.),
        (-Vec3::X, "−X", RED, -FRAC_PI_2, 0.),
        (-Vec3::Y, "−Y", GREEN, 0., -FRAC_PI_2),
        (-Vec3::Z, "−Z", BLUE, PI, 0.),
    ] {
        let offset = vec2(doc.camera.right().dot(axis), -doc.camera.up().dot(axis)) * 35.;
        axes.push((
            doc.camera.direction().dot(axis),
            origin + offset,
            name,
            c,
            yaw,
            pitch,
        ));
    }
    axes.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (z, p, name, c, _, _) in &axes {
        let pos = !name.starts_with('−');
        if *z > -0.97 {
            ui.painter().line_segment(
                [origin, *p],
                Stroke::new(
                    if pos { 2. } else { 1.3 },
                    if pos { *c } else { c.gamma_multiply(0.42) },
                ),
            );
        }
    }
    for (z, p, name, c, yaw, pitch) in axes {
        if z < -0.97 {
            continue;
        }
        let pos = !name.starts_with('−');
        let response = hit(ui, ("axis", name), center_rect(p, 21., 21.));
        let hover = response.hovered();
        let size = if pos || hover { 10. } else { 5. };
        if pos || hover {
            ui.painter()
                .circle_filled(p, size, if hover { TEXT } else { c });
            center(ui, p, name, strong(11.), BG);
        } else {
            ui.painter().circle(p, size, RAISED, Stroke::new(1.4, c));
        }
        if response.on_hover_text(format!("View {name}")).clicked() {
            doc.rotate = false;
            doc.camera.pitch = pitch;
            doc.camera.yaw = yaw;
            doc.fit();
        }
    }
}

impl App {
    pub(super) fn empty(&mut self, ui: &mut Ui, frame: &eframe::Frame) {
        let center_pt = ui.max_rect().center();
        let r = center_rect(center_pt, 452., 280.);
        box_fill(ui, r, 16, PANEL);
        outline(ui, r, 16, LINE);
        let x = center_pt.x;
        let y = r.top();
        ui.painter().image(
            self.logo.id(),
            center_rect(pos2(x, y + 60.), 53., 53.),
            rect(0., 0., 1., 1.),
            Color32::WHITE,
        );
        center(ui, pos2(x, y + 118.), "Open 3D model", strong(24.), TEXT);
        center(
            ui,
            pos2(x, y + 154.),
            "Drop a 3D model here",
            font(15.),
            SOFT,
        );
        if action(
            ui,
            "browse",
            center_rect(pos2(x, y + 219.), 163., 41.),
            icon::FOLDER_OPEN,
            "Choose file",
        )
        .clicked()
        {
            self.browse(frame, false);
        }
    }
    pub(super) fn notices(&mut self, ctx: &egui::Context, ui: &mut Ui) {
        let r = ui.max_rect();
        let x = r.center().x;
        let y = r.center().y;
        if let Some(path) = &self.loading {
            box_fill(ui, r, 0, Color32::from_black_alpha(105));
            let card = center_rect(r.center(), 348., 116.);
            box_fill(ui, card, 11, PANEL);
            outline(ui, card, 11, LINE);
            glyph(ui, pos2(card.left() + 32., y - 24.), icon::CUBE, 22., TEAL);
            limited(
                ui,
                rect(card.left() + 54., y - 43., 270., 36.),
                &model::filename(path),
                strong(16.),
                TEXT,
            );
            text(
                ui,
                pos2(card.left() + 22., y + 6.),
                &self.progress.0,
                font(13.5),
                SOFT,
            );
            right(
                ui,
                pos2(card.right() - 22., y + 6.),
                &format!("{:.0} %", self.progress.1 * 100.),
                font(13.),
                DIM,
            );
            box_fill(ui, rect(x - 152., y + 28., 304., 4.), 2, LINE);
            box_fill(
                ui,
                rect(x - 152., y + 28., 304. * self.progress.1, 4.),
                2,
                TEAL,
            );
        } else if self.exporting.is_some() {
            let rr = center_rect(pos2(x, r.bottom() - 72.), 202., 38.);
            box_fill(ui, rr, 7, PANEL);
            center(ui, rr.center(), "Exporting textures…", font(13.5), TEXT);
            ctx.request_repaint_after(Duration::from_millis(50));
        } else if let Some((start, s)) = &self.toast {
            if start.elapsed() < Duration::from_secs(3) {
                let rr = center_rect(pos2(x, r.bottom() - 72.), (r.width() - 30.).min(366.), 38.);
                box_fill(ui, rr, 7, PANEL);
                glyph(
                    ui,
                    pos2(rr.left() + 19., rr.center().y),
                    icon::CHECK_CIRCLE,
                    17.,
                    TEAL,
                );
                limited(
                    ui,
                    rect(rr.left() + 36., rr.top(), rr.width() - 50., rr.height()),
                    s,
                    font(13.5),
                    TEXT,
                );
                ctx.request_repaint_after(
                    Duration::from_secs(3) - start.elapsed().min(Duration::from_secs(3)),
                );
            } else {
                self.toast = None;
            }
        }
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            box_fill(ui, r, 0, Color32::from_rgba_unmultiplied(8, 21, 24, 217));
            outline(ui, r.shrink(12.), 12, TEAL);
            glyph(ui, pos2(x, y - 37.), icon::FILE_ARROW_DOWN, 43., TEAL);
            center(ui, pos2(x, y + 14.), "Drop model here", strong(22.), TEXT);
            center(ui, pos2(x, y + 50.), model::FORMAT_LABEL, font(15.), DIM);
        }
    }
    pub(super) fn dialogs(&mut self, ctx: &egui::Context) {
        if self.help {
            let response = egui::Modal::new(egui::Id::new("help_dialog")).show(ctx, |ui| {
                ui.set_width(458.);
                ui.heading("Controls");
                ui.add_space(5.);
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 150.).max(130.))
                    .show(ui, |ui| {
                        ui.spacing_mut().interact_size.y = 21.;
                        egui::Grid::new("keys").spacing([24., 7.]).show(ui, |ui| {
                            for (key, action) in [
                                ("Ctrl+O", "Open model"),
                                ("Ctrl+Shift+O", "Open folder"),
                                ("Page Up / Page Down", "Switch file in folder"),
                                ("Left mouse button", "Orbit model"),
                                ("Right / middle button", "Pan"),
                                ("Right-click texture", "Export one or all textures"),
                                ("Scroll wheel", "Zoom to pointer"),
                                ("Double-click", "Set orbit center"),
                                ("F / R", "Fit model / reset view"),
                                ("1 / 3 / 7", "Front / right / top"),
                                ("O / T", "Projection / auto-rotate"),
                                ("G / W / B", "Grid / wireframe / skeleton"),
                                ("Space", "Play or pause"),
                                ("↑ / ↓", "Switch animation"),
                                ("← / →", "Step back or forward"),
                                ("Home / End / L", "First frame / last frame / loop"),
                                ("Ctrl+S", "Save view as PNG"),
                                ("Ctrl+Shift+S", "Save scan as JSON"),
                                ("F5 / Tab / F11", "Reload / sidebar / model only"),
                            ] {
                                ui.label(egui::RichText::new(key).color(TEAL).font(strong(13.5)));
                                ui.label(action);
                                ui.end_row();
                            }
                        });
                    });
                ui.add_space(6.);
                if ui.button("Close").clicked() {
                    ui.close();
                }
            });
            if response.should_close() {
                self.help = false;
            }
        }
        if let Some(err) = self.error.clone() {
            let response = egui::Modal::new(egui::Id::new("error_dialog")).show(ctx, |ui| {
                ui.set_width(405.);
                ui.heading("RustView");
                ui.add_space(6.);
                egui::ScrollArea::vertical()
                    .max_height(240.)
                    .show(ui, |ui| {
                        ui.label(err);
                    });
                ui.add_space(8.);
                if ui.button("Close").clicked() {
                    ui.close();
                }
            });
            if response.should_close() {
                self.error = None;
            }
        }
    }
}
