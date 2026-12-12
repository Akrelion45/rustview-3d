use super::*;
use egui::{Frame, Key, Sense, TopBottomPanel};

impl App {
    fn path(&self) -> Option<&Path> {
        self.loading
            .as_deref()
            .or_else(|| self.document.as_ref().map(|d| d.model.path.as_path()))
    }
    fn file_index(&self) -> Option<usize> {
        let path = self.path()?;
        self.files.iter().position(|p| p == path)
    }
    fn neighbor(&mut self, step: isize) {
        if let Some(i) = self.file_index()
            && self.files.len() > 1
        {
            let next = (i as isize + step).rem_euclid(self.files.len() as isize) as usize;
            self.open(self.files[next].clone());
        }
    }

    pub(super) fn browse(&mut self, frame: &eframe::Frame, folder: bool) {
        let mut dialog = rfd::FileDialog::new().set_parent(frame);
        if let Some(dir) = self.path().and_then(Path::parent) {
            dialog = dialog.set_directory(dir);
        }
        let result = if folder {
            dialog.set_title("Open model folder").pick_folder()
        } else {
            dialog
                .set_title("Open 3D model")
                .add_filter("3D models", model::EXTENSIONS)
                .add_filter("FBX", &["fbx"])
                .add_filter("glTF", &["glb", "gltf"])
                .add_filter("Wavefront OBJ", &["obj"])
                .add_filter("STL", &["stl"])
                .add_filter("PLY", &["ply"])
                .pick_file()
        };
        if let Some(path) = result {
            self.open(path);
        }
        self.last_frame = Instant::now();
    }

    pub(super) fn save(&mut self, frame: &eframe::Frame, report: bool) {
        let Some(doc) = &self.document else { return };
        let model = &doc.model;
        let name = model.path.file_stem().unwrap_or_default().to_string_lossy();
        let ext = if report { "json" } else { "png" };
        let filename = if report {
            format!("{name}.scan.json")
        } else {
            format!("{name}.png")
        };
        let dialog = rfd::FileDialog::new()
            .set_parent(frame)
            .set_directory(model.path.parent().unwrap_or_else(|| Path::new(".")))
            .set_file_name(filename)
            .set_title(if report { "Save scan" } else { "Save view" })
            .add_filter(if report { "JSON report" } else { "PNG image" }, &[ext]);
        let Some(path) = dialog.save_file() else {
            return;
        };
        if model::extension(&path) != ext {
            self.error = Some(format!("Choose a file name ending in .{ext}."));
            return;
        }
        if report {
            let result = serde_json::to_string_pretty(&model.report())
                .map_err(anyhow::Error::from)
                .and_then(|json| Ok(std::fs::write(&path, json)?));
            match result {
                Ok(()) => {
                    self.toast = Some((
                        Instant::now(),
                        format!("Scan saved · {}", model::filename(&path)),
                    ))
                }
                Err(e) => self.error = Some(e.to_string()),
            }
        } else {
            self.capture = Some(Capture {
                path,
                viewport_only: true,
                sent: false,
            });
        }
        self.last_frame = Instant::now();
    }

    pub(super) fn input(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        if let Some(path) = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .find(|p| model::supported(p) || p.is_dir())
                .or_else(|| i.raw.dropped_files.first().and_then(|f| f.path.clone()))
        }) {
            self.open(path);
        }
        let pressed = |k| ctx.input(|i| i.key_pressed(k));
        if pressed(Key::Escape) {
            if egui::Popup::is_any_open(ctx) {
                egui::Popup::close_all(ctx);
            } else if self.error.is_some() {
                self.error = None;
            } else if self.help {
                self.help = false;
            } else if ctx.wants_keyboard_input() {
                ctx.memory_mut(|m| m.stop_text_input());
            } else if self.cinema {
                self.cinema = false;
            } else if let Some(doc) = &mut self.document {
                doc.settings.highlight = None;
            }
        }
        if pressed(Key::F1) {
            self.help = !self.help;
        }
        if self.help || self.error.is_some() {
            return;
        }
        let (cmd, shift) = ctx.input(|i| (i.modifiers.command, i.modifiers.shift));
        if cmd && pressed(Key::O) {
            self.browse(frame, shift);
            return;
        }
        if ctx.wants_keyboard_input() || egui::Popup::is_any_open(ctx) {
            return;
        }
        if pressed(Key::PageUp) {
            self.neighbor(-1)
        }
        if pressed(Key::PageDown) {
            self.neighbor(1)
        }
        if pressed(Key::F5)
            && let Some(p) = self.path()
        {
            self.open(p.into());
        }
        if pressed(Key::Tab) {
            // Tab is the viewport shortcut here. Do not also focus the first
            // button and consume every subsequent shortcut until Escape.
            ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
            self.sidebar = !self.sidebar;
        }
        if self.document.is_none() || self.loading.is_some() {
            return;
        }
        if pressed(Key::F11) {
            self.cinema = !self.cinema;
        }
        if cmd && pressed(Key::S) {
            self.save(frame, shift);
            return;
        }
        if cmd {
            return;
        }
        let doc = self.document.as_mut().unwrap();
        let p = &mut doc.player;
        let clips = &doc.model.clips;
        if pressed(Key::Space) {
            if clips.is_empty() {
                doc.rotate = !doc.rotate;
            } else {
                p.toggle(clips);
            }
        }
        if let Some(i) = p.clip {
            let c = &clips[i];
            if pressed(Key::ArrowLeft) {
                p.step(c, -1)
            }
            if pressed(Key::ArrowRight) {
                p.step(c, 1)
            }
            if pressed(Key::Home) {
                p.seek(c, 0.)
            }
            if pressed(Key::End) {
                p.seek(c, c.duration)
            }
            if pressed(Key::ArrowUp) {
                p.select(clips, Some((i + clips.len() - 1) % clips.len()));
                self.inspector.scroll = true;
            }
            if pressed(Key::ArrowDown) {
                p.select(clips, Some((i + 1) % clips.len()));
                self.inspector.scroll = true;
            }
        }
        if pressed(Key::L) {
            p.repeat = !p.repeat;
        }
        if pressed(Key::F) {
            doc.fit();
        }
        if pressed(Key::R) {
            doc.auto_frame = true;
            doc.camera.reset(doc.model.bounds);
            doc.fit();
        }
        if pressed(Key::G) {
            doc.settings.grid = !doc.settings.grid;
        }
        if pressed(Key::W) {
            doc.settings.wire = !doc.settings.wire;
        }
        if pressed(Key::B) && doc.model.scene.bones() > 0 {
            doc.skeleton = !doc.skeleton;
        }
        if pressed(Key::O) {
            doc.camera.ortho = !doc.camera.ortho;
        }
        if pressed(Key::T) {
            doc.rotate = !doc.rotate;
        }
        if pressed(Key::Num1) {
            doc.camera.pitch = 0.;
            doc.camera.yaw = 0.;
            doc.fit();
        }
        if pressed(Key::Num3) {
            doc.camera.pitch = 0.;
            doc.camera.yaw = std::f32::consts::FRAC_PI_2;
            doc.fit();
        }
        if pressed(Key::Num7) {
            doc.camera.pitch = std::f32::consts::FRAC_PI_2;
            doc.camera.yaw = 0.;
            doc.fit();
        }
    }

    pub(super) fn header(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        TopBottomPanel::top("header")
            .show_separator_line(false)
            .exact_height(60.)
            .frame(Frame::NONE.fill(PANEL))
            .show(ctx, |ui| {
                let r = ui.max_rect();
                let y = r.center().y;
                let x = r.left();
                ui.painter().image(
                    self.logo.id(),
                    center_rect(pos2(x + 31., y), 31., 31.),
                    rect(0., 0., 1., 1.),
                    Color32::WHITE,
                );
                text(ui, pos2(x + 55., y - 1.), "RustView", strong(21.), TEXT);
                vline(ui, x + 164., y, 27.);
                let open = action(
                    ui,
                    "open",
                    rect(x + 183., y - 17., 111., 34.),
                    icon::FOLDER_OPEN,
                    "Open",
                );
                if open.on_hover_text("Open model   Ctrl+O").clicked() {
                    self.browse(frame, false);
                }
                if button(
                    ui,
                    "folder",
                    rect(x + 301., y - 16., 32., 32.),
                    icon::FOLDERS,
                    "Open folder   Ctrl+Shift+O",
                    false,
                )
                .clicked()
                {
                    self.browse(frame, true);
                }
                vline(ui, x + 348., y, 24.);
                if self.files.len() > 1 {
                    if button(
                        ui,
                        "prev_file",
                        rect(x + 358., y - 15., 27., 30.),
                        icon::CARET_LEFT,
                        "Previous file   Page Up",
                        false,
                    )
                    .clicked()
                    {
                        self.neighbor(-1);
                    }
                    if button(
                        ui,
                        "next_file",
                        rect(x + 386., y - 15., 27., 30.),
                        icon::CARET_RIGHT,
                        "Next file   Page Down",
                        false,
                    )
                    .clicked()
                    {
                        self.neighbor(1);
                    }
                }
                let right_start = r.right() - 220.;
                let left = x + if self.files.len() > 1 { 422. } else { 363. };
                if let Some(path) = self.path() {
                    let name = model::filename(path);
                    let width = ui
                        .painter()
                        .layout_no_wrap(name.clone(), strong(15.), TEXT)
                        .size()
                        .x;
                    let file = rect(
                        left,
                        y - 17.,
                        (width + 64.).min(right_start - left - 12.),
                        34.,
                    );
                    let resp = hit(ui, "file_list", file);
                    if resp.hovered() {
                        box_fill(ui, file, 6, RAISED);
                    }
                    glyph(ui, pos2(left + 16., y), icon::CUBE, 18., DIM);
                    limited(
                        ui,
                        rect(left + 32., file.top(), file.width() - 57., 34.),
                        &name,
                        strong(15.),
                        TEXT,
                    );
                    glyph(ui, pos2(file.right() - 13., y), icon::CARET_DOWN, 13., DIM);
                    let tip = path.display().to_string();
                    let index = self.file_index();
                    let mut next = None;
                    list_menu(&resp, 320., |ui| {
                        egui::ScrollArea::vertical()
                            .max_height(380.)
                            .show(ui, |ui| {
                                for (i, p) in self.files.iter().enumerate() {
                                    if menu_row(
                                        ui,
                                        i,
                                        icon::CUBE,
                                        &model::filename(p),
                                        Some(i) == index,
                                    ) {
                                        next = Some(p.clone());
                                    }
                                }
                            });
                    });
                    resp.on_hover_text(tip);
                    if let Some(p) = next {
                        self.open(p);
                    }
                    if let Some(i) = index
                        && file.right() + 70. < right_start
                    {
                        text(
                            ui,
                            pos2(file.right() + 10., y),
                            &format!("{} / {}", i + 1, self.files.len()),
                            font(12.5),
                            DIM,
                        );
                    }
                } else {
                    text(ui, pos2(left + 4., y), "No file", font(14.), DIM);
                }
                let x = right_start;
                let b = |i: f32| rect(x + i * 38., y - 16., 32., 32.);
                if self.document.is_some() {
                    if button(
                        ui,
                        "reload",
                        b(0.),
                        icon::ARROWS_CLOCKWISE,
                        "Reload   F5",
                        false,
                    )
                    .clicked()
                        && let Some(p) = self.path()
                    {
                        self.open(p.to_path_buf());
                    }
                    if button(
                        ui,
                        "shot",
                        b(1.),
                        icon::CAMERA,
                        "Save view as PNG   Ctrl+S",
                        false,
                    )
                    .clicked()
                    {
                        self.save(frame, false);
                    }
                    if button(
                        ui,
                        "report",
                        b(2.),
                        icon::FILE_ARROW_DOWN,
                        "Save scan as JSON   Ctrl+Shift+S",
                        false,
                    )
                    .clicked()
                    {
                        self.save(frame, true);
                    }
                }
                vline(ui, x + 124., y, 24.);
                if button(
                    ui,
                    "help",
                    b(3.55),
                    icon::QUESTION,
                    "Controls   F1",
                    self.help,
                )
                .clicked()
                {
                    self.help = !self.help;
                }
                if button(
                    ui,
                    "sidebar",
                    b(4.55),
                    icon::SIDEBAR_SIMPLE,
                    "Sidebar   Tab",
                    self.sidebar,
                )
                .clicked()
                {
                    self.sidebar = !self.sidebar;
                }
                hline(ui, r.left(), r.bottom() - 1., r.width());
            });
    }

    pub(super) fn footer(&mut self, ctx: &egui::Context) {
        TopBottomPanel::bottom("footer")
            .show_separator_line(false)
            .exact_height(30.)
            .frame(Frame::NONE.fill(BG))
            .show(ctx, |ui| {
                let r = ui.max_rect();
                let y = r.center().y;
                hline(ui, r.left(), r.top(), r.width());
                if let Some(doc) = &self.document {
                    let m = &doc.model;
                    let warnings = m.scene.warnings.len();
                    let info = format!("{}   ·   {}", m.format, bytes(m.bytes));
                    let c = if warnings > 0 { GOLD } else { TEAL };
                    glyph(
                        ui,
                        pos2(r.left() + 21., y),
                        if warnings > 0 {
                            icon::WARNING
                        } else {
                            icon::CHECK_CIRCLE
                        },
                        15.,
                        c,
                    );
                    text(ui, pos2(r.left() + 37., y), &info, font(12.5), SOFT);
                    let indicator = hit(ui, "indicator", rect(r.left() + 7., r.top(), 248., 30.));
                    if warnings > 0 {
                        indicator.on_hover_text(m.scene.warnings.join("\n"));
                    } else {
                        indicator.on_hover_text(format!(
                            "{} textures loaded\n{}",
                            m.scene.loaded_images(),
                            m.creator
                        ));
                    }
                    let stats = geometry_summary(m.scene.triangles(), m.scene.points());
                    let stats_width = ui
                        .painter()
                        .layout_no_wrap(stats.clone(), font(12.5), DIM)
                        .size()
                        .x;
                    if r.width() > 1000_f32.max((stats_width + 310.) * 2.) {
                        for (dx, ic, s) in [
                            (-190., icon::MOUSE_LEFT_CLICK, "Orbit"),
                            (-91., icon::MOUSE_RIGHT_CLICK, "Pan"),
                            (40., icon::MOUSE_SCROLL, "Zoom"),
                            (148., icon::SCAN, "F  Fit"),
                        ] {
                            let x = r.center().x + dx - 20.;
                            glyph(ui, pos2(x, y), ic, 15., DIM);
                            text(ui, pos2(x + 14., y), s, font(12.5), DIM);
                        }
                    }
                    let playing = doc.player.playing || doc.rotate;
                    let state = if playing && self.fps.2 > 0. {
                        format!("{:.0} FPS", self.fps.2)
                    } else if playing {
                        "Playing".into()
                    } else if m.clips.is_empty() {
                        "Static".into()
                    } else {
                        "Paused".into()
                    };
                    right(ui, pos2(r.right() - 98., y), &stats, font(12.5), DIM);
                    vline(ui, r.right() - 84., y, 14.);
                    right(ui, pos2(r.right() - 16., y), &state, font(12.5), SOFT);
                    ui.interact(
                        rect(r.right() - 210., r.top(), 210., 30.),
                        ui.id().with("gpu"),
                        Sense::hover(),
                    )
                    .on_hover_text(&self.renderer.lock().unwrap().gpu);
                } else {
                    text(
                        ui,
                        pos2(r.left() + 16., y),
                        model::FORMAT_LABEL,
                        font(12.5),
                        DIM,
                    );
                }
            });
    }
}
