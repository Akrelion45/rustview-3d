//! Optional regression test in a real eframe window and OpenGL context.
//! Supplies egui events only to this instance. Never sends input to the desktop.
use super::*;
use egui::{Event, Key, Modifiers, PointerButton, RawInput};

#[derive(Default)]
pub(super) struct Smoke {
    pub stage: u32,
    start: Option<Instant>,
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
    let pos = pos2(x, y);
    raw.events.push(Event::PointerMoved(pos));
    raw.events.push(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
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
            bail!("Zeitüberschreitung")
        }
        ensure!(app.error.is_none(), "{:?}", app.error);
        if app.loading.is_some() || app.ready_frames < 4 || app.capture.is_some() {
            return Ok(false);
        }
        let r = app.viewport;
        let doc = app.document.as_ref().context("Kein Modell geladen")?;
        let p = &doc.player;
        let clip_index = doc.model.clips.len().saturating_sub(1).min(4);
        let clip_y = 452. + 35. * clip_index as f32;
        let side = r.right();
        let bottom = r.bottom();
        eprintln!(
            "{} · {:?} · {:.3} s · {:?} · {:?}",
            self.stage,
            p.clip,
            p.time,
            r,
            ctx.pointer_latest_pos()
        );
        match self.stage {
            0 => {
                ensure!(
                    p.playing && clip_index > 0 && doc.model.format.starts_with("FBX"),
                    "FBX nicht aktiv"
                );
                self.before = p.time;
                capture(app, "playing");
            }
            3 => {
                ensure!(p.time != self.before, "Wiedergabe steht");
                key(raw, Key::Space);
            }
            4 => {
                ensure!(!p.playing, "Leertaste");
                self.before = p.time;
            }
            5 => raw
                .events
                .push(Event::PointerMoved(pos2(r.center().x, bottom + 30.))),
            6 => {
                ensure!(p.time == self.before, "Pause");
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
                    "Clip in Liste {:?} statt {clip_index}",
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
                    "Zeitleiste {p:?}"
                );
                self.before = p.time;
                key(raw, Key::ArrowRight);
            }
            14 => {
                ensure!(p.time > self.before, "Einzelbild");
                key(raw, Key::L);
                key(raw, Key::B);
            }
            15 => {
                ensure!(!p.repeat && doc.skeleton, "Schleife oder Skelett");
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
                ensure!(app.inspector.detail == Some(0), "Materialdetails");
                capture(app, "material");
            }
            24 => {
                self.yaw = doc.camera.yaw;
                pointer(raw, 350., 310., true);
            }
            25 => raw.events.push(Event::PointerMoved(pos2(472., 348.))),
            26 => pointer(raw, 472., 348., false),
            27 => {
                ensure!((doc.camera.yaw - self.yaw).abs() > 0.5, "Drehen");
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
                ensure!(doc.settings.wire && !doc.skeleton, "Drahtgitter");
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
                    "Dateiwechsel zu GLB"
                );
                key(raw, if p.clip.is_none() { Key::Space } else { Key::T });
            }
            35 => {
                ensure!(doc.rotate, "Drehteller");
                key(raw, Key::T);
                pointer(raw, 56., 90., true);
            }
            36 => pointer(raw, 56., 90., false),
            39 => {
                ensure!(egui::Popup::is_any_open(ctx), "Menü öffnen");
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
                    "GLB Drop"
                );
                key(raw, Key::ArrowDown);
            }
            45 => {
                ensure!(p.playing && p.clip == Some(1), "GLB Clipwechsel");
                capture(app, "glb-animation");
            }
            46 => key(raw, Key::F1),
            49 => {
                ensure!(app.help, "Hilfe öffnen");
                capture(app, "help");
            }
            50 => key(raw, Key::Escape),
            51 => {
                ensure!(!app.help, "Hilfe schließen");
                return Ok(true);
            }
            _ => {}
        }
        self.stage += 1;
        Ok(false)
    }
}
