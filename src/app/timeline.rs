use super::*;
use crate::model::Clip;
use egui::{Frame, Sense, TopBottomPanel};

impl App {
    pub(super) fn timeline(&mut self, ctx: &egui::Context) {
        let Some(doc) = &mut self.document else {
            return;
        };
        let clips = &doc.model.clips;
        if clips.is_empty() {
            return;
        }
        let p = &mut doc.player;
        let inspector = &mut self.inspector;
        TopBottomPanel::bottom("transport")
            .show_separator_line(false)
            .exact_height(112.)
            .frame(Frame::NONE.fill(PANEL))
            .show(ctx, |ui| {
                let r = ui.max_rect();
                let x = r.left();
                let y = r.top() + 30.;
                let compact = r.width() < 790.;
                let narrow = r.width() < 655.;
                hline(ui, x, r.top(), r.width());
                let center_x = r.center().x + if narrow { 12. } else { 0. };
                let menu_width = if compact {
                    (center_x - x - 123.).max(82.)
                } else {
                    (r.width() * 0.26).min(305.)
                };
                let drop = rect(x + 16., y - 17., menu_width, 34.);
                let resp = hit(ui, "clip_menu", drop);
                box_fill(ui, drop, 7, if resp.hovered() { HOVER } else { RAISED });
                outline(ui, drop, 7, LINE);
                let name = p
                    .clip
                    .map(|i| clips[i].name.as_str())
                    .unwrap_or("Rest pose");
                let linked = p.clip.and_then(|i| clips[i].source_file());
                let icon = if linked.is_some() {
                    icon::LINK_SIMPLE
                } else {
                    icon::FILM_STRIP
                };
                glyph(ui, pos2(drop.left() + 18., y), icon, 17., DIM);
                limited(
                    ui,
                    rect(drop.left() + 35., drop.top(), drop.width() - 58., 34.),
                    name,
                    strong(13.5),
                    TEXT,
                );
                glyph(ui, pos2(drop.right() - 16., y), icon::CARET_DOWN, 13., SOFT);
                list_menu(&resp, menu_width.max(238.), |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(350.)
                        .show(ui, |ui| {
                            if menu_row(
                                ui,
                                "rest",
                                icon::PERSON_ARMS_SPREAD,
                                "Rest pose",
                                p.clip.is_none(),
                            ) {
                                p.select(clips, None);
                            }
                            for (i, c) in clips.iter().enumerate() {
                                let icon = if c.source_file().is_some() {
                                    icon::LINK_SIMPLE
                                } else {
                                    icon::PLAY
                                };
                                if menu_row(ui, i, icon, &c.name, Some(i) == p.clip) {
                                    p.select(clips, Some(i));
                                    inspector.scroll = true;
                                }
                            }
                        });
                });
                if let Some(file) = linked {
                    resp.on_hover_text(format!("{name}\nLinked from {file}"));
                }
                let delta = if narrow { 32. } else { 39. };
                let b = |k: f32| center_rect(pos2(center_x + k * delta, y), 29., 30.);
                let button_at = |k: f32, ic: &str, title: &str| {
                    button(ui, ("transport", k as i32), b(k), ic, title, false).clicked()
                };
                if !narrow
                    && button_at(-2., icon::SKIP_BACK, "Jump to start   Home")
                    && let Some(i) = p.clip
                {
                    p.seek(&clips[i], 0.);
                }
                if button_at(-1., icon::CARET_LEFT, "Previous frame   ←")
                    && let Some(i) = p.clip
                {
                    p.step(&clips[i], -1);
                }
                let play = hit(ui, "play", center_rect(pos2(center_x, y), 39., 39.));
                ui.painter().circle_filled(
                    play.rect.center(),
                    19.,
                    if play.hovered() {
                        Color32::from_rgb(145, 248, 225)
                    } else {
                        TEAL
                    },
                );
                let center = play.rect.center();
                if p.playing {
                    for dx in [-4., 4.] {
                        box_fill(ui, center_rect(center + vec2(dx, 0.), 4.5, 15.), 1, INK);
                    }
                } else {
                    ui.painter().add(egui::Shape::convex_polygon(
                        vec![
                            center + vec2(-5., -8.),
                            center + vec2(8., 0.),
                            center + vec2(-5., 8.),
                        ],
                        INK,
                        egui::Stroke::NONE,
                    ));
                }
                if play
                    .on_hover_text(if p.playing {
                        "Pause   Space"
                    } else {
                        "Play   Space"
                    })
                    .clicked()
                {
                    p.toggle(clips);
                }
                if button_at(1., icon::CARET_RIGHT, "Next frame   →")
                    && let Some(i) = p.clip
                {
                    p.step(&clips[i], 1);
                }
                if !narrow
                    && button_at(2., icon::SKIP_FORWARD, "Jump to end   End")
                    && let Some(i) = p.clip
                {
                    p.seek(&clips[i], clips[i].duration);
                }
                if button(
                    ui,
                    "loop",
                    b(if narrow { 2. } else { 3. }),
                    icon::REPEAT,
                    "Loop   L",
                    p.repeat,
                )
                .clicked()
                {
                    p.repeat = !p.repeat;
                }
                let end = r.right() - 18.;
                let sr = rect(end - 66., y - 15., 66., 30.);
                let speed = hit(ui, "speed", sr);
                box_fill(ui, sr, 6, if speed.hovered() { HOVER } else { RAISED });
                let speed_name = |s: f64| format!("{s}×");
                center_text_speed(ui, sr, &speed_name(p.speed));
                list_menu(&speed, 98., |ui| {
                    for (i, k) in [0.1, 0.25, 0.5, 0.75, 1., 1.25, 1.5, 2., 4.]
                        .into_iter()
                        .enumerate()
                    {
                        if menu_row(ui, i, "", &speed_name(k), p.speed == k) {
                            p.speed = k;
                        }
                    }
                });
                if let Some(i) = p.clip {
                    let c = &clips[i];
                    let available = sr.left() - center_x - if narrow { 89. } else { 140. };
                    if available > 85. {
                        right(
                            ui,
                            pos2(sr.left() - 15., y),
                            &format!("{} / {} s", decimal(p.time, 2), decimal(c.duration, 2)),
                            font(13.5),
                            SOFT,
                        );
                    }
                    scrub(
                        ui,
                        rect(r.left() + 23., r.top() + 58., r.width() - 46., 42.),
                        p,
                        c,
                    );
                } else {
                    center_text_rest(ui, pos2(r.center().x, r.top() + 80.));
                }
            });
    }
}
fn center_text_speed(ui: &egui::Ui, r: Rect, s: &str) {
    center(ui, r.center() - vec2(7., 0.), s, strong(13.5), TEXT);
    glyph(
        ui,
        pos2(r.right() - 13., r.center().y),
        icon::CARET_DOWN,
        12.,
        DIM,
    );
}
fn center_text_rest(ui: &egui::Ui, p: Pos2) {
    center(
        ui,
        p,
        "Rest pose  ·  Select an animation to begin",
        font(13.),
        DIM,
    );
}

fn scrub(ui: &egui::Ui, r: Rect, player: &mut Playback, c: &Clip) {
    let resp = ui
        .interact(
            r.expand2(vec2(7., 0.)),
            ui.id().with("scrub"),
            Sense::click_and_drag(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let at = |x: f32| c.duration * ((x - r.left()) / r.width()).clamp(0., 1.) as f64;
    if (resp.dragged() || resp.clicked() || resp.is_pointer_button_down_on())
        && let Some(p) = resp.interact_pointer_pos()
    {
        player.seek(c, at(p.x));
    }
    let duration = c.duration.max(0.00001);
    let y = r.top() + 9.;
    let progress = (player.time / duration).clamp(0., 1.) as f32;
    let x = r.left() + progress * r.width();
    box_fill(
        ui,
        rect(r.left(), y - 2., r.width(), 4.),
        2,
        Color32::from_rgb(57, 66, 79),
    );
    box_fill(
        ui,
        rect(r.left(), y - 2., progress * r.width(), 4.),
        2,
        TEAL,
    );
    let rough = duration / (r.width() as f64 / 84.).max(1.);
    let base = 10f64.powf(rough.log10().floor());
    let step = [1., 2., 2.5, 5., 10.]
        .into_iter()
        .map(|n| base * n)
        .find(|s| *s >= rough)
        .unwrap_or(base);
    let precision = if step >= 1. && step.fract() < 1e-5 {
        0
    } else if (step * 10.).fract().abs() < 1e-5 {
        1
    } else {
        2
    };
    let divisions = (duration / step * 5.).floor().min(500.) as usize;
    for i in 0..=divisions {
        let t = i as f64 * step / 5.;
        let xx = r.left() + (t / duration) as f32 * r.width();
        let major = i % 5 == 0;
        line(
            ui,
            pos2(xx, y + 6.),
            pos2(xx, y + if major { 14. } else { 10. }),
            if major { DIM } else { HOVER },
        );
        if major && xx < r.right() - 65. {
            let s = decimal(t, precision);
            if i == 0 {
                text(ui, pos2(xx, y + 26.), &s, font(11.5), DIM);
            } else {
                center(ui, pos2(xx, y + 26.), &s, font(11.5), DIM);
            }
        }
    }
    right(
        ui,
        pos2(r.right(), y + 26.),
        &format!("{} s", decimal(c.duration, 2)),
        font(11.5),
        DIM,
    );
    if let Some(p) = resp.hover_pos() {
        let px = p.x.clamp(r.left(), r.right());
        line(ui, pos2(px, y - 6.), pos2(px, y + 10.), SOFT);
        resp.on_hover_text_at_pointer(format!(
            "{} s   ·   Frame {}",
            decimal(at(px), 3),
            (at(px) * c.fps).round() as u64
        ));
    }
    ui.painter().circle_filled(pos2(x, y), 6., BG);
    ui.painter().circle_filled(pos2(x, y), 5., TEAL);
}
