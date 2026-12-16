//! Optional regression test in a real eframe window and OpenGL context.
//! Supplies egui events only to this instance. Never sends input to the desktop.
use super::*;
use egui::{Event, Key, Modifiers, PointerButton, RawInput};

#[derive(Default)]
pub(super) struct Smoke {
    pub stage: u32,
    export_dir: Option<tempfile::TempDir>,
    start: Option<Instant>,
    playback_start: Option<Instant>,
    frames: u32,
    before: f64,
    yaw: f32,
    zoom: f32,
}

fn key(raw: &mut RawInput, key: Key) {
    for pressed in [true, false] {
        raw.events.push(Event::Key {
            key,
            physical_key: Some(key),
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
    }
}
fn pointer(raw: &mut RawInput, x: f32, y: f32, pressed: bool) {
    mouse(raw, x, y, PointerButton::Primary, pressed);
}
fn mouse(raw: &mut RawInput, x: f32, y: f32, button: PointerButton, pressed: bool) {
    let pos = pos2(x, y);
    raw.events.push(Event::PointerMoved(pos));
    raw.events.push(Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: Modifiers::NONE,
    });
}
fn capture(app: &mut App, label: &str) {
    app.toast = None;
    app.capture = Some(Capture {
        path: PathBuf::from(format!("target/check-{label}.png")),
        sent: false,
        viewport_only: false,
    });
}

impl Smoke {
    pub fn destination(&self, request: export::Request) -> Option<PathBuf> {
        let dir = self.export_dir.as_ref()?.path();
        Some(match request {
            export::Request::One(_) => dir.join("selected.png"),
            export::Request::All => dir.to_owned(),
        })
    }

    pub fn frame(
        &mut self,
        app: &mut App,
        ctx: &egui::Context,
        raw: &mut RawInput,
    ) -> Result<bool> {
        ctx.request_repaint();
        raw.events.retain(|e| matches!(e, Event::Screenshot { .. }));
        raw.modifiers = Modifiers::NONE;
        raw.focused = true;
        if self
            .start
            .get_or_insert_with(Instant::now)
            .elapsed()
            .as_secs()
            > 60
        {
            bail!("Timeout")
        }
        if self.stage != 58 {
            ensure!(app.error.is_none(), "{:?}", app.error);
        }
        if app.loading.is_some()
            || app.ready_frames < 4
            || app.capture.is_some()
            || app.exporting.is_some()
        {
            return Ok(false);
        }
        let r = app.viewport;
        let doc = app.document.as_ref().context("No model loaded")?;
        let p = &doc.player;
        let clip_index = doc.model.clips.len().saturating_sub(1).min(4);
        let clip_y = 452. + 35. * clip_index as f32;
        let side = r.right();
        let bottom = r.bottom();
        match self.stage {
            0 => {
                ensure!(
                    p.playing && clip_index > 0 && doc.model.format.starts_with("FBX"),
                    "FBX not active"
                );
                self.before = p.time;
                capture(app, "playing");
            }
            3 => {
                ensure!(p.time != self.before, "Playback stalled");
                let elapsed = self
                    .playback_start
                    .get_or_insert_with(Instant::now)
                    .elapsed();
                if self.frames < 60 {
                    self.frames += 1;
                    return Ok(false);
                }
                eprintln!(
                    "{} · {} Frames · {:.1} FPS",
                    model::filename(&doc.model.path),
                    self.frames,
                    self.frames as f64 / elapsed.as_secs_f64()
                );
                key(raw, Key::Space);
            }
            4 => {
                ensure!(!p.playing, "Space");
                self.before = p.time;
            }
            5 => raw
                .events
                .push(Event::PointerMoved(pos2(r.center().x, bottom + 30.))),
            6 => {
                ensure!(p.time == self.before, "Paused");
                pointer(raw, r.center().x, bottom + 30., true);
            }
            7 => pointer(raw, r.center().x, bottom + 30., false),
            8 => {
                ensure!(p.playing, "Play");
                pointer(raw, side + 111., clip_y, true);
            }
            9 => pointer(raw, side + 111., clip_y, false),
            10 => {
                ensure!(
                    p.clip == Some(clip_index),
                    "Selected clip {:?}, expected {clip_index}",
                    p.clip
                );
                pointer(raw, 150., bottom + 67., true);
            }
            11 => raw
                .events
                .push(Event::PointerMoved(pos2(side / 2., bottom + 67.))),
            12 => pointer(raw, side / 2., bottom + 67., false),
            13 => {
                ensure!(
                    !p.playing
                        && (p.time - doc.model.clips[clip_index].duration / 2.).abs() < 0.002,
                    "Timeline {p:?}"
                );
                self.before = p.time;
                key(raw, Key::ArrowRight);
            }
            14 => {
                ensure!(p.time > self.before, "Single frame");
                key(raw, Key::L);
                key(raw, Key::B);
            }
            15 => {
                ensure!(!p.repeat && doc.skeleton, "Loop or skeleton");
                capture(app, "skeleton");
            }
            16 => pointer(raw, side + 148., 84., true),
            17 => pointer(raw, side + 148., 84., false),
            18 => capture(app, "scene"),
            19 => pointer(raw, side + 238., 84., true),
            20 => pointer(raw, side + 238., 84., false),
            21 => pointer(raw, side + 85., 185., true),
            22 => pointer(raw, side + 85., 185., false),
            23 => {
                ensure!(app.inspector.detail == Some(0), "Material details");
                capture(app, "material");
            }
            24 => {
                self.yaw = doc.camera.yaw;
                pointer(raw, 350., 310., true);
            }
            25 => raw.events.push(Event::PointerMoved(pos2(472., 348.))),
            26 => pointer(raw, 472., 348., false),
            27 => {
                ensure!((doc.camera.yaw - self.yaw).abs() > 0.5, "Orbit");
                self.zoom = doc.camera.distance;
                raw.events.push(Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0., 100.),
                    modifiers: Modifiers::NONE,
                });
            }
            29 => {
                ensure!(doc.camera.distance < self.zoom, "Zoom");
                key(raw, Key::B);
                key(raw, Key::W);
            }
            30 => {
                ensure!(doc.settings.wire && !doc.skeleton, "Wireframe");
                capture(app, "wire");
            }
            31 => key(raw, Key::F11),
            32 => {
                ensure!(app.cinema, "F11");
                key(raw, Key::Escape);
            }
            33 => {
                ensure!(!app.cinema, "Escape");
                key(raw, Key::PageDown);
            }
            34 => {
                ensure!(
                    doc.model.format.starts_with("GLB") && doc.model.scene.triangles() > 0,
                    "Switch to GLB"
                );
                key(raw, if p.clip.is_none() { Key::Space } else { Key::T });
            }
            35 => {
                ensure!(doc.rotate, "Turntable");
                key(raw, Key::T);
                pointer(raw, 56., 90., true);
            }
            36 => pointer(raw, 56., 90., false),
            39 => {
                ensure!(egui::Popup::is_any_open(ctx), "Open menu");
                capture(app, "modes");
            }
            40 => key(raw, Key::Escape),
            41 => {
                let path = Path::new("tests/fixtures/Flex.glb").canonicalize()?;
                raw.dropped_files.push(egui::DroppedFile {
                    path: Some(path),
                    ..Default::default()
                });
            }
            42 => {
                ensure!(
                    doc.model.scene.bones() == 6 && doc.model.clips.len() == 2 && p.playing,
                    "Drop GLB"
                );
                key(raw, Key::ArrowDown);
            }
            45 => {
                ensure!(p.playing && p.clip == Some(1), "Switch GLB clip");
                capture(app, "glb-animation");
            }
            46 => key(raw, Key::F1),
            49 => {
                ensure!(app.help, "Open help");
                capture(app, "help");
            }
            50 => key(raw, Key::Escape),
            51 => {
                ensure!(!app.help, "Close help");
                key(raw, Key::Home);
            }
            52 => {
                ensure!(!p.playing && p.time == 0., "Jump to start");
                key(raw, Key::End);
            }
            53 => {
                ensure!(p.time == doc.model.clips[1].duration, "Jump to end");
                key(raw, Key::Space);
            }
            54 => {
                ensure!(
                    p.playing && p.time < doc.model.clips[1].duration,
                    "Replay from end"
                );
                key(raw, Key::Tab);
                key(raw, Key::O);
            }
            55 => {
                ensure!(!app.sidebar && doc.camera.ortho, "Sidebar or projection");
                key(raw, Key::Tab);
                key(raw, Key::Num1);
            }
            56 => {
                ensure!(
                    app.sidebar && doc.camera.yaw == 0.,
                    "Front view · Sidebar={} · Yaw={} · Focus={:?}",
                    app.sidebar,
                    doc.camera.yaw,
                    ctx.memory(|m| m.focused())
                );
                key(raw, Key::R);
            }
            57 => {
                // Unsupported file from a different folder must preserve the open document.
                raw.dropped_files.push(egui::DroppedFile {
                    path: Some(Path::new("Cargo.toml").canonicalize()?),
                    ..Default::default()
                });
            }
            58 => {
                ensure!(
                    app.error.is_some() && doc.model.path.ends_with("Flex.glb"),
                    "Error dialog"
                );
                key(raw, Key::Escape);
            }
            59 => key(raw, Key::PageUp),
            60 => {
                ensure!(
                    doc.model.path.ends_with("Flex.fbx"),
                    "File list after error"
                );
                key(raw, Key::ArrowDown);
            }
            61 => {
                ensure!(p.clip == Some(1), "Clip before reload");
                key(raw, Key::F5);
            }
            62 => {
                ensure!(p.clip == Some(0) && p.playing, "Reload");
                let path = std::env::var_os("RUSTVIEW_SMOKE_LINKED")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from("tests/fixtures/linked"));
                raw.dropped_files.push(egui::DroppedFile {
                    path: Some(path.canonicalize()?),
                    ..Default::default()
                });
            }
            63 => {
                ensure!(
                    doc.model.scene.triangles() > 0
                        && doc.model.clips.len() >= 2
                        && doc.model.clips[0].source_file().is_some()
                        && p.playing
                        && p.clip == Some(0),
                    "Folder did not open a mesh with linked animations"
                );
                self.before = p.time;
                capture(app, "linked");
            }
            65 => {
                ensure!(p.time != self.before, "Linked animation stalled");
                pointer(raw, side + 111., 452. + 32. + 35., true);
            }
            66 => pointer(raw, side + 111., 452. + 32. + 35., false),
            67 => {
                ensure!(
                    p.playing && p.clip == Some(1),
                    "Select second linked animation"
                );
                key(raw, Key::Space);
            }
            68 => {
                ensure!(!p.playing, "Pause linked animation");
                self.before = p.time;
                key(raw, Key::ArrowRight);
            }
            69 => {
                ensure!(p.time > self.before, "Step linked animation");
                key(raw, Key::F5);
            }
            70 => {
                ensure!(
                    p.playing
                        && p.clip == Some(0)
                        && doc.model.clips.iter().any(|c| c.source_file().is_some()),
                    "Rediscover linked animations on reload"
                );
                if let Some(path) = std::env::var_os("RUSTVIEW_SMOKE_TEXTURES") {
                    self.export_dir = Some(tempfile::tempdir()?);
                    app.open(path.into());
                } else {
                    eprintln!("UI test passed · {} steps", self.stage + 1);
                    return Ok(true);
                }
            }
            71 => pointer(raw, side + 238., 84., true),
            72 => pointer(raw, side + 238., 84., false),
            73 => pointer(raw, side + 85., 185., true),
            74 => pointer(raw, side + 85., 185., false),
            // egui hit testing uses the previous frame's rows after expanding.
            76 | 77 => mouse(
                raw,
                side + 36.,
                300.,
                PointerButton::Secondary,
                self.stage == 76,
            ),
            78 | 85 => self.playback_start = Some(Instant::now()),
            79 | 87 => {
                ensure!(egui::Popup::is_any_open(ctx), "Texture menu did not open");
                if self.playback_start.unwrap().elapsed() < Duration::from_millis(220) {
                    return Ok(false);
                }
                capture(
                    app,
                    if self.stage == 79 {
                        "texture-menu"
                    } else {
                        "swatch-menu"
                    },
                );
            }
            80 | 81 => pointer(raw, side + 110., 354., self.stage == 80),
            82 => {
                let slot = doc.model.scene.materials[0].maps[model::NORMAL]
                    .context("Expected normal map")?;
                let original = doc.model.scene.images[slot.image]
                    .original
                    .as_ref()
                    .unwrap();
                let file = self
                    .export_dir
                    .as_ref()
                    .unwrap()
                    .path()
                    .join("selected.png");
                ensure!(
                    std::fs::read(file)? == original.bytes(),
                    "Single export mismatch"
                );
            }
            83 | 84 => mouse(
                raw,
                side + 36.,
                185.,
                PointerButton::Secondary,
                self.stage == 83,
            ),
            88 | 89 => pointer(raw, side + 110., 271., self.stage == 88),
            90 => {
                let dir = self.export_dir.as_ref().unwrap().path();
                let count = doc.model.scene.loaded_images();
                ensure!(
                    std::fs::read_dir(dir)?.count() == count + 1,
                    "Export all count"
                );
                for (i, info) in doc.model.scene.images.iter().enumerate() {
                    if let Some(original) = &info.original {
                        let name = export::export_name(&info.name, i, original.format);
                        ensure!(
                            std::fs::read(dir.join(&name))? == original.bytes(),
                            "Mismatch: {name}"
                        );
                    }
                }
                eprintln!(
                    "UI test passed · {} steps · {count} original textures verified",
                    self.stage + 1
                );
                return Ok(true);
            }
            _ => {}
        }
        self.stage += 1;
        Ok(false)
    }
}
