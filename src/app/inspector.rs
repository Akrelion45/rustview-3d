use super::export::Request;
use super::*;
use crate::model::{CHANNELS, COLOR, Material, Scene};
use egui::{Frame, ScrollArea, Sense, SidePanel, Ui};
use std::collections::HashMap;

#[derive(Default, PartialEq, Eq, Clone, Copy)]
enum Tab {
    #[default]
    Model,
    Scene,
    Materials,
}

#[derive(Default)]
pub(super) struct Inspector {
    tab: Tab,
    filter: String,
    searching: bool,
    pub scroll: bool,
    previews: HashMap<usize, egui::TextureHandle>,
    pub(super) detail: Option<usize>,
    pub(super) export: Option<Request>,
    pub bone: Option<usize>,
}

impl App {
    pub(super) fn inspector(&mut self, ctx: &egui::Context) {
        let Some(doc) = &mut self.document else {
            return;
        };
        if !self.sidebar {
            return;
        }
        let state = &mut self.inspector;
        let width = (ctx.content_rect().width() - 520.).clamp(298., 460.);
        SidePanel::right("inspector")
            .default_width(322.)
            .show_separator_line(false)
            .width_range(298.0..=width)
            .resizable(true)
            .frame(Frame::NONE.fill(PANEL))
            .show(ctx, |ui| {
                let r = ui.max_rect();
                ui.set_min_width(r.width());
                let x = r.left();
                let y = r.top();
                let w = r.width();
                line(ui, r.left_top(), r.left_bottom(), LINE);
                hline(ui, x, y + 50., w);
                let mut left = x + 9.;
                for (tab, ic, title, portion) in [
                    (Tab::Model, icon::CUBE, "Model", 0.30),
                    (Tab::Scene, icon::TREE_STRUCTURE, "Scene", 0.30),
                    (Tab::Materials, icon::SWATCHES, "Materials", 0.40),
                ] {
                    let rr = rect(left, y, (w - 18.) * portion, 50.);
                    let response = hit(ui, ("tab", title), rr);
                    if response.clicked() {
                        state.tab = tab;
                        state.searching = false;
                        state.filter.clear();
                        doc.settings.highlight = None;
                    }
                    let active = state.tab == tab;
                    let c = if active {
                        TEAL
                    } else if response.hovered() {
                        TEXT
                    } else {
                        DIM
                    };
                    let f = strong(13.5);
                    let width = ui
                        .painter()
                        .layout_no_wrap(title.into(), f.clone(), c)
                        .size()
                        .x;
                    let xx = rr.center().x - (width + 22.) * 0.5;
                    glyph(ui, pos2(xx + 7., rr.center().y), ic, 16., c);
                    text(ui, pos2(xx + 22., rr.center().y - 0.5), title, f, c);
                    if active {
                        box_fill(ui, rect(left + 6., y + 48., rr.width() - 12., 2.5), 1, TEAL);
                    }
                    left = rr.right();
                }
                let content = rect(x + 1., y + 51., w - 1., r.height() - 51.);
                let mut body = child(ui, content, "inspector_body");
                match state.tab {
                    Tab::Model => state.overview(&mut body, doc),
                    Tab::Scene => state.scene(&mut body, doc),
                    Tab::Materials => state.materials(&mut body, doc, false),
                }
            });
    }
}
fn child(ui: &mut Ui, r: Rect, id: &str) -> Ui {
    let mut body = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(id)
            .max_rect(r)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    body.set_clip_rect(r.intersect(ui.clip_rect()));
    body.spacing_mut().item_spacing.y = 0.;
    body
}
fn heading(ui: &Ui, r: Rect, title: &str, count: usize) {
    let f = strong(16.);
    let w = ui
        .painter()
        .layout_no_wrap(title.into(), f.clone(), TEXT)
        .size()
        .x;
    text(ui, pos2(r.left() + 18., r.center().y - 1.), title, f, TEXT);
    let n = number(count);
    let w2 = ui
        .painter()
        .layout_no_wrap(n.clone(), strong(12.), DIM)
        .size()
        .x
        + 14.;
    let tag = rect(r.left() + w + 27., r.center().y - 10., w2, 20.);
    box_fill(ui, tag, 6, RAISED);
    center(ui, tag.center(), &n, strong(12.), SOFT);
}

impl Inspector {
    fn overview(&mut self, ui: &mut Ui, doc: &mut Document) {
        let s = &doc.model.scene;
        let r = ui.max_rect();
        let x = r.left();
        let w = r.width();
        let y = r.top();
        let short = r.height() < 530.;
        let row = if short { 22. } else { 27. };
        let header = if short { 37. } else { 46. };
        text(
            ui,
            pos2(x + 18., y + header * 0.5),
            "Overview",
            strong(16.),
            TEXT,
        );
        let tag = model::extension(&doc.model.path).to_uppercase();
        pill(
            ui,
            center_rect(pos2(r.right() - 42., y + header * 0.5), 46., 21.),
            &tag,
            TEAL,
        );
        let mut metrics = vec![(icon::CUBE, "Meshes", number(s.meshes.len()))];
        if s.triangles() > 0 || s.points() == 0 {
            metrics.push((icon::TRIANGLE, "Triangles", number(s.triangles())));
        }
        if s.points() > 0 {
            metrics.push((icon::DOTS_NINE, "Points", number(s.points())));
        }
        metrics.extend([
            (icon::DOTS_NINE, "Vertices", number(s.vertices())),
            (icon::BONE, "Bones", number(s.bones())),
            (icon::STACK, "Materials", number(s.materials.len())),
            (
                icon::CHECKERBOARD,
                "Textures",
                if s.loaded_images() == s.images.len() {
                    number(s.images.len())
                } else {
                    format!("{} / {}", s.loaded_images(), s.images.len())
                },
            ),
        ]);
        for (i, (ic, title, value)) in metrics.iter().enumerate() {
            let cy = y + header + row * (i as f32 + 0.5);
            glyph(ui, pos2(x + 26., cy), ic, 16., DIM);
            text(ui, pos2(x + 45., cy), title, font(14.), SOFT);
            right(
                ui,
                pos2(r.right() - 20., cy),
                value,
                strong(14.),
                if i + 1 == metrics.len() && s.loaded_images() != s.images.len() {
                    GOLD
                } else {
                    TEXT
                },
            );
        }
        let bottom = y + header + metrics.len() as f32 * row + if short { 4. } else { 10. };
        let dims = rect(x + 16., bottom, w - 32., if short { 31. } else { 38. });
        box_fill(ui, dims, 6, RAISED);
        let scale = doc.model.bounds.size();
        let (unit, factor, digits) = if scale.max_element() < 0.1 {
            ("mm", 1000., 1)
        } else if scale.max_element() > 20. {
            ("m", 1., 1)
        } else {
            ("m", 1., 3)
        };
        for (i, (axis, c, v)) in [
            ("X", RED, scale.x),
            ("Y", GREEN, scale.y),
            ("Z", BLUE, scale.z),
        ]
        .into_iter()
        .enumerate()
        {
            let x = dims.left() + 11. + i as f32 * (dims.width() - 22.) / 3.;
            let cy = dims.center().y;
            text(ui, pos2(x, cy), axis, strong(12.5), c);
            text(
                ui,
                pos2(x + 15., cy),
                &decimal(v as f64 * factor, digits),
                font(13.),
                TEXT,
            );
        }
        right(
            ui,
            pos2(dims.right() - 10., dims.center().y),
            unit,
            font(12.),
            DIM,
        );
        ui.interact(dims, ui.id().with("bounds"), Sense::hover())
            .on_hover_text("Rest dimensions · Width (X), height (Y), depth (Z)");
        let y = dims.bottom() + if short { 10. } else { 18. };
        hline(ui, x, y, w);
        let mut lower = child(ui, rect(x, y + 1., w, r.bottom() - y - 1.), "lower");
        if doc.model.clips.is_empty() {
            self.materials(&mut lower, doc, true);
        } else {
            self.animations(&mut lower, doc);
        }
    }

    fn search(&mut self, ui: &mut Ui, header: Rect, hint: &str) -> f32 {
        let r = center_rect(pos2(header.right() - 30., header.center().y), 30., 30.);
        let toggle = button(
            ui,
            "search",
            r,
            if self.searching {
                icon::X
            } else {
                icon::MAGNIFYING_GLASS
            },
            "Search",
            self.searching,
        );
        if toggle.clicked() {
            self.searching = !self.searching;
            self.filter.clear();
        }
        if self.searching {
            let input = rect(
                header.left() + 15.,
                header.bottom() - 4.,
                header.width() - 30.,
                30.,
            );
            let response = ui.place(
                input,
                egui::TextEdit::singleline(&mut self.filter)
                    .desired_width(input.width())
                    .margin(egui::Margin::symmetric(8, 5))
                    .hint_text(hint),
            );
            if toggle.clicked() {
                response.request_focus();
            }
            if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.filter.clear();
                self.searching = false;
            }
            input.bottom() + 10.
        } else {
            header.bottom()
        }
    }

    fn animations(&mut self, ui: &mut Ui, doc: &mut Document) {
        let r = ui.max_rect();
        let clips = &doc.model.clips;
        let head = rect(r.left(), r.top(), r.width(), 49.);
        heading(ui, head, "Animations", clips.len());
        let p = &mut doc.player;
        if button(
            ui,
            "rest",
            center_rect(pos2(head.right() - 66., head.center().y), 30., 30.),
            icon::PERSON_ARMS_SPREAD,
            "Show rest pose",
            p.clip.is_none(),
        )
        .clicked()
        {
            p.select(clips, None);
        }
        let mut top = self.search(ui, head, "Find animation …");
        let mut sources = std::collections::BTreeMap::new();
        for file in clips.iter().filter_map(|clip| clip.source_file()) {
            *sources.entry(file).or_insert(0usize) += 1;
        }
        if !sources.is_empty() && r.bottom() - top > 85. {
            let bar = rect(r.left() + 14., top, r.width() - 28., 26.);
            box_fill(ui, bar, 5, RAISED);
            glyph(
                ui,
                pos2(bar.left() + 14., bar.center().y),
                icon::LINK_SIMPLE,
                15.,
                TEAL,
            );
            let current = p.clip.and_then(|i| clips[i].source_file());
            let label = match (current, sources.first_key_value()) {
                (Some(file), _) => file.to_string(),
                (None, Some((&file, _))) if sources.len() == 1 => file.to_string(),
                _ => format!("{} linked files", sources.len()),
            };
            limited(
                ui,
                rect(bar.left() + 28., top, bar.width() - 39., 26.),
                &label,
                font(12.5),
                SOFT,
            );
            let tooltip = sources
                .iter()
                .map(|(name, n)| format!("{name}  ·  {n}"))
                .collect::<Vec<_>>()
                .join("\n");
            ui.interact(bar, ui.id().with("linked_clips"), Sense::hover())
                .on_hover_text(format!(
                    "Linked animations\n{tooltip}\n\nF5  ·  Rescan folder"
                ));
            top += 32.;
        }
        let body = rect(r.left() + 9., top, r.width() - 18., r.bottom() - top - 6.);
        if body.height() < 5. {
            return;
        }
        let query = self.filter.to_lowercase();
        let mut list = child(ui, body, "clips");
        ScrollArea::vertical()
            .id_salt("clip_scroll")
            .animated(false)
            .auto_shrink([false, false])
            .show(&mut list, |ui| {
                let mut count = 0;
                for (i, clip) in clips.iter().enumerate().filter(|(_, c)| {
                    query.is_empty()
                        || c.name.to_lowercase().contains(&query)
                        || c.source_file()
                            .is_some_and(|s| s.to_lowercase().contains(&query))
                }) {
                    let selected = p.clip == Some(i);
                    let (r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 35.), Sense::hover());
                    if selected && self.scroll {
                        ui.scroll_to_rect(r, Some(egui::Align::Center));
                        self.scroll = false;
                    }
                    count += 1;
                    if !ui.is_rect_visible(r) {
                        continue;
                    }
                    let response = hit(ui, ("clip", i), r);
                    let hover = response.hovered();
                    let cy = r.center().y;
                    if selected || hover {
                        box_fill(
                            ui,
                            r.shrink2(vec2(1., 1.)),
                            6,
                            if selected { TINT } else { RAISED },
                        );
                    }
                    let c = if selected {
                        TEAL
                    } else if hover {
                        TEXT
                    } else {
                        SOFT
                    };
                    let xx = r.left() + 19.;
                    if selected && p.playing {
                        for j in 0..4 {
                            let t = p.time as f32 * 9. + j as f32 * 1.6;
                            let h = 6. + (t.sin() + 1.) * 4.;
                            box_fill(
                                ui,
                                center_rect(pos2(xx - 5.5 + j as f32 * 3.7, cy), 2.3, h),
                                1,
                                TEAL,
                            );
                        }
                    } else {
                        glyph(
                            ui,
                            pos2(xx, cy),
                            icon::PLAY,
                            14.,
                            if selected || hover { c } else { DIM },
                        );
                    }
                    limited(
                        ui,
                        rect(xx + 17., r.top(), r.width() - 107., 35.),
                        &clip.name,
                        if selected { strong(14.) } else { font(14.) },
                        c,
                    );
                    right(
                        ui,
                        pos2(r.right() - 14., cy),
                        &format!("{} s", decimal(clip.duration, 2)),
                        font(12.5),
                        if selected { TEAL } else { DIM },
                    );
                    if response.clicked() {
                        if selected {
                            p.toggle(clips);
                        } else {
                            p.select(clips, Some(i));
                        }
                    }
                    let name = clip.original_name();
                    let seconds = decimal(clip.duration, 3);
                    response.on_hover_text(match clip.source_file() {
                        Some(file) => format!("{name}  ·  {seconds} s\nLinked from {file}"),
                        None => format!("{name}  ·  {seconds} s"),
                    });
                }
                if count == 0 {
                    ui.label(egui::RichText::new("No matches").color(DIM));
                }
            });
    }

    fn scene(&mut self, ui: &mut Ui, doc: &mut Document) {
        let s = doc.model.scene.clone();
        let r = ui.max_rect();
        let head = rect(r.left(), r.top(), r.width(), 49.);
        heading(ui, head, "Meshes", s.meshes.len());
        if button(
            ui,
            "reset_vis",
            center_rect(pos2(head.right() - 67., head.center().y), 30., 30.),
            icon::EYE,
            "Show all",
            false,
        )
        .clicked()
        {
            doc.settings.mesh_visible.fill(true);
            doc.settings.material_visible.fill(true);
        }
        let top = self.search(ui, head, "Find mesh or bone …");
        let q = self.filter.to_lowercase();
        let mut list = child(
            ui,
            rect(r.left() + 9., top, r.width() - 18., r.bottom() - top - 5.),
            "nodes",
        );
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(&mut list, |ui| {
                for (i, mesh) in s
                    .meshes
                    .iter()
                    .enumerate()
                    .filter(|(_, m)| q.is_empty() || m.name.to_lowercase().contains(&q))
                {
                    let (r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 52.), Sense::hover());
                    let x = r.left();
                    let y = r.center().y;
                    let active = doc.settings.mesh_visible[i];
                    let region = rect(x, r.top(), r.width() - 36., r.height());
                    let resp = hit(ui, ("mesh", i), region);
                    if resp.hovered() {
                        box_fill(ui, r, 6, RAISED);
                    }
                    glyph(
                        ui,
                        pos2(x + 18., y),
                        icon::CUBE,
                        18.,
                        if active { SOFT } else { DIM },
                    );
                    limited(
                        ui,
                        rect(x + 37., y - 20., r.width() - 76., 20.),
                        &mesh.name,
                        strong(14.),
                        if active { TEXT } else { DIM },
                    );
                    let mut details = geometry_summary(mesh.triangles, mesh.points);
                    if mesh.uv_sets > 0 {
                        details += &format!(
                            "  ·  {} UV set{}",
                            mesh.uv_sets,
                            if mesh.uv_sets == 1 { "" } else { "s" }
                        );
                    }
                    limited(
                        ui,
                        rect(x + 37., y, r.width() - 76., 20.),
                        &details,
                        font(12.),
                        DIM,
                    );
                    if button(
                        ui,
                        ("visible", i),
                        center_rect(pos2(r.right() - 18., y), 30., 30.),
                        if active { icon::EYE } else { icon::EYE_SLASH },
                        "Toggle visibility",
                        false,
                    )
                    .clicked()
                    {
                        doc.settings.mesh_visible[i] = !active;
                    }
                    if resp.clicked() {
                        doc.settings.mesh_visible[i] = true;
                        let b = doc.pose.bounds(&s, |part| part.mesh == i);
                        doc.camera.fit(b);
                        doc.auto_frame = false;
                    }
                    resp.on_hover_text(format!("Frame {}\n{details}", mesh.name));
                }
                let count = s.bones();
                if count > 0 {
                    ui.add_space(12.);
                    let (header, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 47.), Sense::hover());
                    hline(ui, header.left(), header.top(), header.width());
                    heading(ui, header.expand2(vec2(9., 0.)), "Skeleton", count);
                    if button(
                        ui,
                        "show_bones",
                        center_rect(pos2(header.right() - 18., header.center().y), 30., 30.),
                        icon::BONE,
                        "Show skeleton   B",
                        doc.skeleton,
                    )
                    .clicked()
                    {
                        doc.skeleton = !doc.skeleton;
                    }
                    let mut children = vec![Vec::<usize>::new(); s.nodes.len() + 1];
                    for (i, n) in s.nodes.iter().enumerate().filter(|(_, n)| n.bone) {
                        let parent = n
                            .parent
                            .filter(|&p| s.nodes[p].bone)
                            .unwrap_or(s.nodes.len());
                        children[parent].push(i);
                    }
                    let mut stack: Vec<_> = children[s.nodes.len()]
                        .iter()
                        .rev()
                        .map(|&j| (j, 0usize))
                        .collect();
                    while let Some((i, depth)) = stack.pop() {
                        let name = &s.nodes[i].name;
                        stack.extend(children[i].iter().rev().map(|&j| (j, depth + 1)));
                        if !q.is_empty() && !name.to_lowercase().contains(&q) {
                            continue;
                        }
                        let (r, _) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 27.), Sense::hover());
                        if !ui.is_rect_visible(r) {
                            continue;
                        }
                        let resp = hit(ui, ("joint", i), r);
                        let selected = self.bone == Some(i);
                        if selected || resp.hovered() {
                            box_fill(ui, r, 5, if selected { TINT } else { RAISED });
                        }
                        let x = r.left() + 15. + (depth.min(12) * 10) as f32;
                        glyph(
                            ui,
                            pos2(x, r.center().y),
                            icon::BONE,
                            13.,
                            if selected { TEAL } else { DIM },
                        );
                        limited(
                            ui,
                            rect(x + 14., r.top(), r.right() - x - 19., 27.),
                            name,
                            font(13.),
                            if selected { TEAL } else { SOFT },
                        );
                        if resp.clicked() {
                            self.bone = if selected { None } else { Some(i) };
                            doc.skeleton = true;
                        }
                        if resp.double_clicked() {
                            doc.camera.focus = doc.pose.world[i].w_axis.truncate();
                        }
                        resp.on_hover_text(name);
                    }
                }
            });
    }

    fn preview(&mut self, ui: &Ui, s: &Scene, index: usize, r: Rect) {
        let info = &s.images[index];
        if info.width == 0 {
            glyph(ui, r.center(), icon::WARNING, 18., GOLD);
            return;
        }
        let handle = self.previews.entry(index).or_insert_with(|| {
            let size = [
                info.preview.width() as usize,
                info.preview.height() as usize,
            ];
            ui.ctx().load_texture(
                format!("image-{index}"),
                egui::ColorImage::from_rgba_unmultiplied(size, info.preview.as_raw()),
                egui::TextureOptions::LINEAR,
            )
        });
        let aspect = info.width as f32 / info.height as f32;
        let tex = if aspect > 1. {
            center_rect(r.center(), r.width(), r.width() / aspect)
        } else {
            center_rect(r.center(), r.height() * aspect, r.height())
        };
        box_fill(ui, r, 5, BG);
        ui.painter().add(
            egui::epaint::RectShape::filled(tex, 4, Color32::WHITE)
                .with_texture(handle.id(), rect(0., 0., 1., 1.)),
        );
    }

    fn texture_menu(&mut self, response: &egui::Response, scene: &Scene, index: usize) {
        let info = &scene.images[index];
        let Some(original) = &info.original else {
            return;
        };
        egui::Popup::context_menu(response).width(212.).show(|ui| {
            ui.set_width(200.);
            ui.spacing_mut().item_spacing.y = 2.;
            let (r, _) = ui.allocate_exact_size(vec2(200., 25.), Sense::hover());
            limited(ui, r.shrink2(vec2(10., 0.)), &info.name, strong(13.), SOFT);
            ui.separator();
            let ext = original.format.extensions_str()[0].to_uppercase();
            if menu_row(
                ui,
                "one",
                icon::DOWNLOAD_SIMPLE,
                &format!("Export {ext}…"),
                false,
            ) {
                self.export = Some(Request::One(index));
            }
            let all = format!("Export all ({})…", scene.loaded_images());
            if menu_row(ui, "all", icon::IMAGES, &all, false) {
                self.export = Some(Request::All);
            }
        });
    }

    fn detail(&mut self, ui: &mut Ui, s: &Scene, m: &Material) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.), Sense::hover());
        let label = if m.maps[2].is_some() {
            "Roughness and metalness from texture".into()
        } else {
            format!(
                "Roughness {}   ·   Metalness {}",
                decimal(m.roughness as f64, 2),
                decimal(m.metallic as f64, 2)
            )
        };
        text(
            ui,
            pos2(r.left() + 12., r.center().y),
            &label,
            font(12.5),
            DIM,
        );
        let mut used = Vec::new();
        for (i, map) in m.maps.iter().enumerate() {
            let Some(map) = map else { continue };
            if used.contains(&map.image) {
                continue;
            }
            used.push(map.image);
            let info = &s.images[map.image];
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 47.), Sense::hover());
            let response = ui.interact(r, ui.id().with(("map", map.image)), Sense::click());
            if info.original.is_some() && (response.hovered() || response.context_menu_opened()) {
                box_fill(ui, r.shrink2(vec2(0., 1.)), 5, RAISED);
            }
            let cy = r.center().y;
            let xx = r.left() + 55.;
            self.preview(
                ui,
                s,
                map.image,
                center_rect(pos2(r.left() + 27., cy), 34., 34.),
            );
            let channels = m
                .maps
                .iter()
                .enumerate()
                .filter_map(|(j, o)| o.filter(|o| o.image == map.image).map(|_| CHANNELS[j]))
                .collect::<Vec<_>>();
            let title = if channels.len() == 1 {
                CHANNELS[i]
            } else if channels.len() >= 3 {
                "ORM"
            } else {
                "Roughness / metalness"
            };
            text(ui, pos2(xx, cy - 9.), title, strong(13.), TEXT);
            let res = if info.width == 0 {
                "Missing".into()
            } else {
                format!("{} × {}", info.width, info.height)
            };
            right(
                ui,
                pos2(r.right() - 10., cy - 9.),
                &res,
                font(11.5),
                if info.width == 0 { GOLD } else { DIM },
            );
            limited(
                ui,
                rect(xx, cy, r.right() - xx - 8., 20.),
                &info.name,
                font(12.),
                DIM,
            );
            self.texture_menu(&response, s, map.image);
            response.on_hover_text(format!(
                "{}\n{}\n{}{}",
                info.name,
                channels.join(" · "),
                if info.embedded {
                    "Embedded"
                } else {
                    "External"
                },
                if info.original.is_some() {
                    "\nRight-click to export"
                } else {
                    ""
                }
            ));
        }
        ui.add_space(9.);
    }

    fn materials(&mut self, ui: &mut Ui, doc: &mut Document, summary: bool) {
        let s = doc.model.scene.clone();
        let r = ui.max_rect();
        let head = rect(r.left(), r.top(), r.width(), 49.);
        heading(ui, head, "Materials", s.materials.len());
        if s.loaded_images() > 0
            && button(
                ui,
                "export_textures",
                center_rect(
                    pos2(
                        r.right() - if summary { 66. } else { 102. },
                        head.center().y,
                    ),
                    30.,
                    30.,
                ),
                icon::DOWNLOAD_SIMPLE,
                "Export all textures to a folder",
                false,
            )
            .clicked()
        {
            self.export = Some(Request::All);
        }
        let top = if summary {
            if button(
                ui,
                "jump_materials",
                center_rect(pos2(r.right() - 28., head.center().y), 30., 30.),
                icon::CARET_RIGHT,
                "Inspect materials",
                false,
            )
            .clicked()
            {
                self.tab = Tab::Materials;
            }
            head.bottom()
        } else {
            if button(
                ui,
                "restore",
                center_rect(pos2(r.right() - 66., head.center().y), 30., 30.),
                icon::EYE,
                "Show all materials",
                false,
            )
            .clicked()
            {
                doc.settings.material_visible.fill(true);
                doc.settings.highlight = None;
            }
            self.search(ui, head, "Find material …")
        };
        let mut list = child(
            ui,
            rect(r.left() + 9., top, r.width() - 18., r.bottom() - top - 5.),
            "materials",
        );
        let query = self.filter.to_lowercase();
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(&mut list, |ui| {
                for (i, mat) in s
                    .materials
                    .iter()
                    .enumerate()
                    .filter(|(_, m)| query.is_empty() || m.name.to_lowercase().contains(&query))
                {
                    let h = if summary { 44. } else { 50. };
                    let (r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
                    let y = r.center().y;
                    let x = r.left();
                    let active = !summary && self.detail == Some(i);
                    let visible = doc.settings.material_visible[i];
                    let resp = hit(
                        ui,
                        ("material", i),
                        rect(x, r.top(), r.width() - if summary { 0. } else { 69. }, h),
                    );
                    if active || resp.hovered() {
                        box_fill(
                            ui,
                            r.shrink2(vec2(0., 1.)),
                            6,
                            if active { TINT } else { RAISED },
                        );
                    }
                    let swatch = center_rect(pos2(x + 23., y), 31., 31.);
                    if let Some(slot) = mat.maps[COLOR] {
                        self.preview(ui, &s, slot.image, swatch);
                    } else {
                        let [red, green, blue] = mat
                            .base
                            .truncate()
                            .to_array()
                            .map(|v| (v.powf(1. / 2.2) * 255.) as u8);
                        box_fill(ui, swatch, 5, Color32::from_rgb(red, green, blue));
                    }
                    limited(
                        ui,
                        rect(
                            x + 49.,
                            r.top(),
                            r.width() - if summary { 66. } else { 119. },
                            h,
                        ),
                        &mat.name,
                        if active { strong(13.5) } else { font(13.5) },
                        if active {
                            TEAL
                        } else if visible {
                            TEXT
                        } else {
                            DIM
                        },
                    );
                    if resp.clicked() {
                        self.tab = Tab::Materials;
                        self.detail = if active { None } else { Some(i) };
                    }
                    if let Some(slot) = mat.maps[COLOR]
                        && s.images[slot.image].original.is_some()
                    {
                        self.texture_menu(&resp, &s, slot.image);
                        resp.on_hover_text(format!(
                            "{}\nRight-click to export the base color or all textures",
                            mat.name
                        ));
                    } else {
                        resp.on_hover_text(&mat.name);
                    }
                    if !summary {
                        let marked = doc.settings.highlight == Some(i);
                        if button(
                            ui,
                            ("locate", i),
                            center_rect(pos2(r.right() - 51., y), 29., 29.),
                            icon::CROSSHAIR,
                            "Highlight on model",
                            marked,
                        )
                        .clicked()
                        {
                            doc.settings.highlight = if marked { None } else { Some(i) };
                        }
                        if button(
                            ui,
                            ("mat_vis", i),
                            center_rect(pos2(r.right() - 18., y), 29., 29.),
                            if visible { icon::EYE } else { icon::EYE_SLASH },
                            "Toggle visibility",
                            false,
                        )
                        .clicked()
                        {
                            doc.settings.material_visible[i] = !visible;
                        }
                        if active {
                            self.detail(ui, &s, mat);
                        }
                    }
                }
            });
    }
}
