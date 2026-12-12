mod chrome;
mod inspector;
#[cfg(feature = "ui-smoke")]
mod smoke;
mod style;
mod timeline;
mod viewer;

use crate::{
    camera::Camera,
    model::{self, Model, Pose},
    playback::Playback,
    render::{Renderer, Settings, View},
};
use anyhow::{Context, Result, bail, ensure};
use eframe::{egui, egui_glow, glow};
use egui::{Color32, Pos2, Rect, pos2, vec2};
use egui_phosphor::regular as icon;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};
use style::*;

pub struct Options {
    pub path: Option<PathBuf>,
    pub output: Option<PathBuf>,
    pub clip: Option<String>,
    pub time: f64,
    pub size: [f32; 2],
    pub only_model: bool,
    pub wire: bool,
    pub bones: bool,
    pub front: bool,
    pub zoom: f32,
    pub focus: Option<String>,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            path: None,
            output: None,
            clip: None,
            time: 0.,
            size: [1360., 860.],
            only_model: false,
            wire: false,
            bones: false,
            front: false,
            zoom: 1.,
            focus: None,
        }
    }
}
impl Options {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.size.iter().all(|n| n.is_finite() && *n > 0.)
                && self.zoom.is_finite()
                && self.zoom > 0.
                && self.time.is_finite(),
            "Ungültige Bildgröße, Zeit oder Zoomstufe."
        );
        if let Some(path) = &self.output {
            ensure!(
                model::extension(path) == "png",
                "Die Bilddatei benötigt die Endung .png."
            );
        }
        Ok(())
    }
}

pub fn run(options: Options) -> Result<()> {
    let output = Arc::new(Mutex::new(None));
    let out = output.clone();
    let viewport = egui::ViewportBuilder::default()
        .with_title("RustView")
        .with_icon(egui::IconData {
            rgba: crate::logo::rgba(64, true),
            width: 64,
            height: 64,
        })
        .with_inner_size(options.size)
        .with_min_inner_size([840., 540.])
        .with_clamp_size_to_monitor_size(true)
        .with_active(options.output.is_none())
        .with_drag_and_drop(true);
    let native = eframe::NativeOptions {
        viewport,
        multisampling: 4,
        depth_buffer: 24,
        vsync: true,
        renderer: eframe::Renderer::Glow,
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "RustView",
        native,
        Box::new(move |cc| Ok(Box::new(App::new(cc, options, out)?))),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))?;
    if let Some(err) = output.lock().unwrap().take() {
        bail!("{err}")
    }
    Ok(())
}

fn models_in(dir: &Path) -> Vec<PathBuf> {
    let mut list = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| model::supported(p) && p.is_file())
        .collect::<Vec<_>>();
    list.sort_by_cached_key(|p| model::filename(p).to_lowercase());
    list
}

enum Message {
    Progress(usize, String, f32),
    Loaded(usize, Result<Box<Model>>),
}

struct Importer {
    tx: mpsc::Sender<(usize, PathBuf)>,
    rx: mpsc::Receiver<Message>,
    generation: usize,
}
impl Importer {
    fn new(ctx: egui::Context) -> Self {
        let (tx, work) = mpsc::channel::<(usize, PathBuf)>();
        let (messages, rx) = mpsc::channel();
        std::thread::spawn(move || {
            while let Ok(mut job) = work.recv() {
                // Keep one importer alive and prefer the most recent selection.
                for newer in work.try_iter() {
                    job = newer;
                }
                let (id, path) = job;
                let model = Model::open(&path, &|label, progress| {
                    let _ = messages.send(Message::Progress(id, label.into(), progress));
                    ctx.request_repaint();
                });
                if messages
                    .send(Message::Loaded(id, model.map(Box::new)))
                    .is_err()
                {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Self {
            tx,
            rx,
            generation: 0,
        }
    }
}
struct Document {
    model: Box<Model>,
    pose: Arc<Pose>,
    player: Playback,
    sampled: (Option<usize>, f64),
    camera: Camera,
    settings: Settings,
    skeleton: bool,
    rotate: bool,
    fit_on_resize: bool,
    auto_frame: bool,
}
impl Document {
    fn new(model: Box<Model>, options: &Options) -> Result<Self> {
        let mut settings = Settings {
            wire: options.wire,
            ..Default::default()
        };
        settings.reset_visibility(&model.scene);
        let mut player = Playback::default();
        let clip = if let Some(name) = &options.clip {
            if name == "rest" {
                None
            } else {
                Some(
                    model
                        .clips
                        .iter()
                        .position(|c| c.name == *name)
                        .or_else(|| {
                            name.parse::<usize>()
                                .ok()
                                .filter(|&i| i < model.clips.len())
                        })
                        .with_context(|| format!("Animation „{name}“ fehlt"))?,
                )
            }
        } else {
            (!model.clips.is_empty()).then_some(0)
        };
        player.select(&model.clips, clip);
        if options.output.is_some() || options.time > 0. {
            player.playing = false;
            if let Some(i) = clip {
                player.time = options.time.clamp(0., model.clips[i].duration);
            }
        }
        let pose = model.sample(clip, player.time)?;
        let sampled = (clip, player.time);
        let mut camera = Camera::default();
        camera.reset(model.bounds);
        if options.front {
            camera.pitch = 0.;
            camera.yaw = 0.;
        }
        let skeleton = options.bones || model.scene.sections.is_empty();
        Ok(Self {
            model,
            pose,
            player,
            sampled,
            camera,
            settings,
            skeleton,
            rotate: false,
            fit_on_resize: true,
            auto_frame: options.output.is_none() && options.focus.is_none() && options.zoom == 1.,
        })
    }

    fn update_pose(&mut self) -> Result<()> {
        let requested = (self.player.clip, self.player.time);
        if self.sampled != requested {
            let reframe = self.auto_frame && requested.0 != self.sampled.0;
            self.pose = self.model.sample(requested.0, requested.1)?;
            self.sampled = requested;
            if reframe {
                self.fit();
            }
        }
        Ok(())
    }
    fn fit(&mut self) {
        let scene = &self.model.scene;
        let mut frame = crate::camera::Framing::new(&self.camera);
        frame.include(scene, &self.pose, 1, |p| self.settings.visible(p));
        // Include sparse points throughout moving clips once, never chase the pose while playing.
        if self.auto_frame
            && let Some(i) = self.player.clip
        {
            let duration = self.model.clips[i].duration;
            let stride = scene.vertices().div_ceil(12500).max(1);
            for k in 0..=10 {
                if let Ok(pose) = self.model.sample(Some(i), duration * k as f64 / 10.) {
                    frame.include(scene, &pose, stride, |p| self.settings.visible(p));
                }
            }
        }
        frame.apply(&mut self.camera);
    }
}

struct Capture {
    path: PathBuf,
    viewport_only: bool,
    sent: bool,
}

struct App {
    options: Options,
    output_error: Arc<Mutex<Option<String>>>,
    renderer: Arc<Mutex<Renderer>>,
    importer: Importer,
    document: Option<Document>,
    files: Vec<PathBuf>,
    loading: Option<PathBuf>,
    progress: (String, f32),
    error: Option<String>,
    last_frame: Instant,
    capture: Option<Capture>,
    viewport: Rect,
    ready_frames: usize,
    logo: egui::TextureHandle,
    sidebar: bool,
    inspector: inspector::Inspector,
    help: bool,
    cinema: bool,
    toast: Option<(Instant, String)>,
    fps: (Instant, u32, f32),
    #[cfg(feature = "ui-smoke")]
    smoke: Option<smoke::Smoke>,
}
impl App {
    fn new(
        cc: &eframe::CreationContext<'_>,
        options: Options,
        output_error: Arc<Mutex<Option<String>>>,
    ) -> Result<Self> {
        let ctx = &cc.egui_ctx;
        configure(ctx);
        let logo = ctx.load_texture(
            "RustView",
            egui::ColorImage::from_rgba_unmultiplied([128, 128], &crate::logo::rgba(128, false)),
            egui::TextureOptions::LINEAR,
        );
        let renderer = Renderer::new(cc.gl.as_deref().context("OpenGL ist nicht verfügbar.")?)?;
        let mut app = Self {
            options,
            output_error,
            renderer: Arc::new(Mutex::new(renderer)),
            importer: Importer::new(ctx.clone()),
            document: None,
            files: Vec::new(),
            loading: None,
            progress: (String::new(), 0.),
            error: None,
            last_frame: Instant::now(),
            capture: None,
            viewport: Rect::NOTHING,
            ready_frames: 0,
            logo,
            sidebar: true,
            inspector: inspector::Inspector::default(),
            help: false,
            cinema: false,
            toast: None,
            fps: (Instant::now(), 0, 0.),
            #[cfg(feature = "ui-smoke")]
            smoke: std::env::var_os("RUSTVIEW_SMOKE").map(|_| smoke::Smoke::default()),
        };
        if let Some(path) = app.options.path.clone() {
            app.open(path);
        } else {
            let from_exe = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(models_in))
                .unwrap_or_default();
            if let Some(path) = from_exe
                .first()
                .cloned()
                .or_else(|| models_in(Path::new(".")).first().cloned())
            {
                app.open(path);
            } else if app.options.output.is_some() {
                bail!("Kein Modell zum Rendern gefunden.")
            }
        }
        Ok(app)
    }
    fn open(&mut self, path: PathBuf) {
        let mut path = std::path::absolute(&path).unwrap_or(path);
        if path.is_dir() {
            if let Some(file) = models_in(&path).into_iter().next() {
                path = file
            } else {
                self.error =
                    Some("Dieser Ordner enthält keine FBX-, GLB- oder glTF-Dateien.".into());
                return;
            }
        }
        self.importer.generation += 1;
        self.progress = ("Datei öffnen".into(), 0.);
        self.error = None;
        self.loading = Some(path.clone());
        if self
            .importer
            .tx
            .send((self.importer.generation, path))
            .is_err()
        {
            self.loading = None;
            self.error = Some("Import-Prozess beendet. Bitte RustView neu starten.".into());
        }
    }

    fn poll(&mut self, ctx: &egui::Context, gl: &glow::Context) {
        while let Ok(msg) = self.importer.rx.try_recv() {
            match msg {
                Message::Progress(id, label, p) if id == self.importer.generation => {
                    if p >= self.progress.1 {
                        self.progress = (label, p);
                    }
                }
                Message::Loaded(id, result) if id == self.importer.generation => {
                    let path = self.loading.take().unwrap_or_default();
                    let next = result
                        .and_then(|m| Document::new(m, &self.options))
                        .and_then(|mut doc| {
                            self.renderer.lock().unwrap().upload(gl, &mut doc.model)?;
                            Ok(doc)
                        });
                    self.options.clip = None;
                    self.options.time = 0.;
                    match next {
                        Ok(doc) => {
                            self.files = path.parent().map(models_in).unwrap_or_default();
                            ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!(
                                "{}  –  RustView",
                                model::filename(&path)
                            )));
                            self.document = Some(doc);
                            self.inspector = inspector::Inspector::default();
                            self.inspector.scroll = true;
                            self.fps = (Instant::now(), 0, 0.);
                            self.ready_frames = 0;
                            self.last_frame = Instant::now();
                            self.error = None;
                        }
                        Err(e) => self.error = Some(format!("{}\n{e:#}", model::filename(&path))),
                    }
                }
                _ => {}
            }
        }
        if self.loading.is_some() {
            ctx.request_repaint_after(Duration::from_millis(32));
        }
    }

    fn viewport_ui(&mut self, ui: &mut egui::Ui) {
        let rect = ui.max_rect();
        self.viewport = rect;
        let Some(doc) = &mut self.document else {
            return;
        };
        if !rect.is_positive() {
            return;
        }
        let aspect = rect.width() / rect.height();
        // Keep a fitted model below the toolbar on compact windows.
        let previous_fill = doc.camera.fill_height().min(doc.camera.aspect * 0.81);
        doc.camera.y_offset = if self.cinema || self.options.only_model {
            0.
        } else {
            -(65. / rect.height() - 0.0825).clamp(0., 0.35)
        };
        if doc.fit_on_resize {
            doc.camera.aspect = aspect;
            doc.fit();
            if let Some(name) = self.options.focus.take() {
                let s = &doc.model.scene;
                let b = doc.pose.bounds(s, |p| s.meshes[p.mesh].name == name);
                if b.valid() {
                    doc.camera.fit(b);
                } else {
                    self.error = Some(format!("Mesh „{name}“ fehlt"));
                }
            }
            doc.camera.distance /= self.options.zoom;
            self.options.zoom = 1.;
            doc.fit_on_resize = false;
        } else {
            doc.camera.aspect = aspect;
            let fill = doc.camera.fill_height().min(aspect * 0.81);
            doc.camera.distance *= previous_fill / fill;
        }
        if self.loading.is_none() && self.error.is_none() && !self.help {
            viewer::interact(ui, rect, doc);
        }
        if let Err(e) = doc.update_pose() {
            doc.player.playing = false;
            self.error = Some(e.to_string());
        }
        let view = View {
            camera: doc.camera,
            scene: doc.model.scene.clone(),
            pose: doc.pose.clone(),
            settings: doc.settings.clone(),
            bounds: doc.model.bounds,
        };
        let renderer = self.renderer.clone();
        ui.painter().add(egui::PaintCallback {
            rect,
            callback: Arc::new(egui_glow::CallbackFn::new(move |_, painter| {
                renderer.lock().unwrap().paint(painter.gl(), &view);
            })),
        });
        if !self.options.only_model && !self.capture.as_ref().is_some_and(|c| c.viewport_only) {
            viewer::overlay(ui, rect, doc, &self.inspector, &mut self.cinema);
        }
        self.ready_frames += 1;
    }

    fn screenshot(&mut self, ctx: &egui::Context) {
        if self.options.output.is_some() {
            if let Some(err) = self.error.clone() {
                *self.output_error.lock().unwrap() = Some(err);
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            }
            if self.ready_frames >= 3 && self.capture.is_none() {
                self.capture = Some(Capture {
                    path: self.options.output.clone().unwrap(),
                    viewport_only: self.options.only_model,
                    sent: false,
                });
            }
            ctx.request_repaint();
        }
        if let Some(c) = &mut self.capture {
            if !c.sent {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
                c.sent = true;
                ctx.request_repaint();
            } else if let Some(image) = ctx.input(|i| {
                i.events.iter().find_map(|e| {
                    if let egui::Event::Screenshot { image, .. } = e {
                        Some(image.clone())
                    } else {
                        None
                    }
                })
            }) {
                let pixels = if c.viewport_only {
                    Arc::new(image.region(&self.viewport, Some(ctx.pixels_per_point())))
                } else {
                    image
                };
                if let Err(e) = image::save_buffer(
                    &c.path,
                    pixels.as_raw(),
                    pixels.width() as u32,
                    pixels.height() as u32,
                    image::ColorType::Rgba8,
                ) {
                    self.error = Some(e.to_string());
                    *self.output_error.lock().unwrap() = Some(e.to_string());
                }
                if self.options.output.is_none() && self.error.is_none() {
                    self.toast = Some((
                        Instant::now(),
                        format!("Bild gespeichert · {}", model::filename(&c.path)),
                    ));
                }
                self.capture = None;
                if self.options.output.is_some() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
    }
}

impl eframe::App for App {
    #[cfg(feature = "ui-smoke")]
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        if let Some(mut smoke) = self.smoke.take() {
            match smoke.frame(self, ctx, raw) {
                Ok(false) => self.smoke = Some(smoke),
                result => {
                    if let Err(e) = result {
                        *self.output_error.lock().unwrap() =
                            Some(format!("UI-Test · Schritt {}: {e:#}", smoke.stage));
                    }
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.poll(ctx, frame.gl().unwrap());
        self.input(ctx, frame);
        if let Some(err) = self.renderer.lock().unwrap().error.take() {
            self.error = Some(err);
        }
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f64().min(0.1);
        self.last_frame = now;
        self.fps.1 += 1;
        if self.fps.0.elapsed().as_secs_f32() > 0.65 {
            self.fps = (now, 0, self.fps.1 as f32 / (now - self.fps.0).as_secs_f32());
        }
        if let Some(doc) = &mut self.document
            && self.loading.is_none()
            && self.error.is_none()
            && (doc.player.playing || doc.rotate)
        {
            doc.player.advance(&doc.model.clips, dt);
            if doc.rotate {
                doc.camera.yaw += dt as f32 * 0.52;
            }
            ctx.request_repaint();
        }
        if !self.options.only_model && !self.cinema {
            self.header(ctx, frame);
            self.footer(ctx);
            self.inspector(ctx);
            self.timeline(ctx);
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(BG))
            .show(ctx, |ui| {
                if self.document.is_some() {
                    self.viewport_ui(ui);
                } else if self.loading.is_none() {
                    self.empty(ui, frame);
                }
                self.notices(ctx, ui);
            });
        self.dialogs(ctx);
        self.screenshot(ctx);
    }
    fn on_exit(&mut self, gl: Option<&glow::Context>) {
        if let Some(ctx) = gl {
            self.renderer.lock().unwrap().destroy(ctx);
        }
    }
}
