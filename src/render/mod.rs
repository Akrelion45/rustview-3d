mod gpu;

use crate::{camera::Camera, model::*};
use anyhow::{Result, ensure};
use eframe::glow::{self as gl, HasContext};
use glam::{Mat3, Mat4, Vec3};
use gpu::{Geometry, Program, ShadowBuffer, Uniforms};
use std::sync::Arc;

const SHADOW_SIZE: i32 = 1536;
const CONTACT_SIZE: i32 = 512;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Material,
    Clay,
    Base,
    Normals,
}

#[derive(Clone)]
pub struct Settings {
    pub mode: Mode,
    pub wire: bool,
    pub grid: bool,
    pub shadow: bool,
    pub theme: i32,
    pub exposure: f32,
    pub lighting: f32,
    pub point_size: f32,
    pub flip_green: bool,
    pub two_sided: bool,
    pub mesh_visible: Vec<bool>,
    pub material_visible: Vec<bool>,
    pub highlight: Option<usize>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: Mode::Material,
            wire: false,
            grid: true,
            shadow: true,
            theme: 0,
            exposure: 0.,
            lighting: -35.,
            point_size: 4.,
            flip_green: false,
            two_sided: false,
            mesh_visible: vec![],
            material_visible: vec![],
            highlight: None,
        }
    }
}
impl Settings {
    pub fn reset_visibility(&mut self, scene: &Scene) {
        self.mesh_visible = scene.meshes.iter().map(|m| m.visible).collect();
        if self.mesh_visible.iter().all(|v| !*v) {
            self.mesh_visible.fill(true)
        }
        self.material_visible = vec![true; scene.materials.len()];
        self.highlight = None;
    }
    pub fn visible(&self, p: &Section) -> bool {
        self.mesh_visible[p.mesh] && self.material_visible[p.material]
    }
}

pub struct View {
    pub camera: Camera,
    pub scene: Arc<Scene>,
    pub pose: Arc<Pose>,
    pub bounds: Bounds,
    pub settings: Settings,
}

pub struct Renderer {
    model: Program,
    studio: Program,
    shadow: Program,
    shadow_buffer: ShadowBuffer,
    contact_buffer: ShadowBuffer,
    triangle: gl::VertexArray,
    geometry: Option<Geometry>,
    pub error: Option<String>,
    pub gpu: String,
}

struct Passes {
    light_vp: Mat4,
    contact_vp: Mat4,
    light: Vec3,
    ground: f32,
    scale: f32,
}
impl Passes {
    fn new(v: &View) -> Self {
        let scale = v.bounds.extent();
        let center = v.bounds.center();
        let angle = v.settings.lighting.to_radians();
        let light = Vec3::new(angle.sin(), 1.15, angle.cos()).normalize();
        let r = scale * 1.05;
        let proj = Mat4::orthographic_rh_gl(-r, r, -r, r, scale * 0.05, scale * 5.);
        let light_vp = proj * Mat4::look_at_rh(center + light * (scale * 2.5), center, Vec3::Y);
        let contact_vp = proj * Mat4::look_at_rh(center + Vec3::Y * (scale * 2.5), center, Vec3::Z);
        Self {
            light_vp,
            contact_vp,
            light,
            ground: v.bounds.min.y,
            scale,
        }
    }
}

impl Renderer {
    pub fn new(ctx: &gl::Context) -> Result<Self> {
        let vertex = include_str!("model.vert");
        let frag = |body: &str| {
            format!(
                "#version 330 core\n{}\n{body}",
                include_str!("material.glsl")
            )
        };
        let model = Program::compile(ctx, vertex, &frag(include_str!("model.frag")))?;
        let shadow = Program::compile(ctx, vertex, &frag(include_str!("shadow.frag")))?;
        let studio = Program::compile(
            ctx,
            include_str!("studio.vert"),
            include_str!("studio.frag"),
        )?;
        let triangle = unsafe { ctx.create_vertex_array() }.map_err(anyhow::Error::msg)?;
        let shadow_buffer = ShadowBuffer::new(ctx, SHADOW_SIZE, true)?;
        let contact_buffer = ShadowBuffer::new(ctx, CONTACT_SIZE, false)?;
        let gpu = unsafe { ctx.get_parameter_string(gl::RENDERER) };
        Ok(Self {
            model,
            studio,
            shadow,
            triangle,
            shadow_buffer,
            contact_buffer,
            geometry: None,
            error: None,
            gpu,
        })
    }

    pub fn upload(&mut self, ctx: &gl::Context, model: &mut Model) -> Result<()> {
        let geo = Geometry::upload(ctx, model)?;
        if let Some(mut old) = self.geometry.replace(geo) {
            old.destroy(ctx);
        }
        self.error = None;
        Ok(())
    }

    pub fn destroy(&mut self, ctx: &gl::Context) {
        if let Some(mut old) = self.geometry.take() {
            old.destroy(ctx);
        }
        self.shadow_buffer.destroy(ctx);
        self.contact_buffer.destroy(ctx);
        unsafe {
            ctx.delete_vertex_array(self.triangle);
            for p in [&self.model, &self.studio, &self.shadow] {
                ctx.delete_program(p.id);
            }
        }
    }

    pub fn paint(&mut self, ctx: &gl::Context, view: &View) {
        let Some(geo) = &mut self.geometry else {
            return;
        };
        if geo.parts.len() != view.scene.sections.len() {
            return;
        }
        let mut viewport = [0; 4];
        let fbo = unsafe {
            ctx.get_parameter_i32_slice(gl::VIEWPORT, &mut viewport);
            ctx.get_parameter_framebuffer(gl::FRAMEBUFFER_BINDING)
        };
        let pass = Passes::new(view);
        unsafe {
            ctx.disable(gl::SCISSOR_TEST);
            ctx.disable(gl::BLEND);
            ctx.disable(gl::CULL_FACE);
            ctx.depth_mask(true);
            ctx.depth_func(gl::LEQUAL);
            ctx.active_texture(gl::TEXTURE0);
        }
        geo.pose(ctx, &view.pose);
        if view.settings.shadow {
            self.shadows(ctx, view, &pass);
        }
        unsafe {
            ctx.bind_framebuffer(gl::FRAMEBUFFER, fbo);
            ctx.viewport(viewport[0], viewport[1], viewport[2], viewport[3]);
            ctx.enable(gl::SCISSOR_TEST);
            ctx.disable(gl::DEPTH_TEST);
            ctx.disable(gl::CULL_FACE);
            ctx.disable(gl::BLEND);
            ctx.blend_equation(gl::FUNC_ADD);
            ctx.clear_depth_f32(1.);
            ctx.clear(gl::DEPTH_BUFFER_BIT);
        }
        self.background(ctx, view, &pass);
        self.objects(ctx, view, &pass);
        unsafe {
            ctx.bind_vertex_array(None);
            ctx.front_face(gl::CCW);
            ctx.depth_mask(true);
            ctx.disable(gl::DEPTH_TEST);
            ctx.disable(gl::CULL_FACE);
            ctx.disable(gl::SAMPLE_ALPHA_TO_COVERAGE);
            ctx.use_program(None);
            for i in 0..=10 {
                ctx.active_texture(gl::TEXTURE0 + i);
                ctx.bind_texture(gl::TEXTURE_2D, None);
                ctx.bind_sampler(i, None);
            }
            ctx.active_texture(gl::TEXTURE0);
            let error = ctx.get_error();
            if error != gl::NO_ERROR && self.error.is_none() {
                self.error = Some(format!("OpenGL error 0x{error:x}"));
            }
        }
    }

    fn shadows(&self, ctx: &gl::Context, v: &View, p: &Passes) {
        let geo = self.geometry.as_ref().unwrap();
        let u = self.shadow.use_program(ctx);
        u.texture("u_weights", 7, Some(geo.weights));
        u.texture("u_joints", 8, Some(geo.joints));
        u.f("u_ground", p.ground);
        u.f("u_scale", p.scale);
        for contact in [false, true] {
            unsafe {
                if contact {
                    ctx.bind_framebuffer(gl::FRAMEBUFFER, Some(self.contact_buffer.fbo));
                    ctx.viewport(0, 0, CONTACT_SIZE, CONTACT_SIZE);
                    ctx.clear_color(0., 0., 0., 0.);
                    ctx.clear(gl::COLOR_BUFFER_BIT);
                    ctx.disable(gl::DEPTH_TEST);
                    ctx.enable(gl::BLEND);
                    ctx.blend_equation(gl::MAX);
                    u.mat("u_vp", p.contact_vp);
                } else {
                    ctx.bind_framebuffer(gl::FRAMEBUFFER, Some(self.shadow_buffer.fbo));
                    ctx.viewport(0, 0, SHADOW_SIZE, SHADOW_SIZE);
                    ctx.clear(gl::DEPTH_BUFFER_BIT);
                    ctx.enable(gl::DEPTH_TEST);
                    u.mat("u_vp", p.light_vp);
                }
            }
            u.i("u_contact", contact as i32);
            for (i, s) in v
                .scene
                .sections
                .iter()
                .enumerate()
                .filter(|(_, s)| v.settings.visible(s))
            {
                if s.point_cloud || v.scene.materials[s.material].alpha == Alpha::Blend {
                    continue;
                }
                draw(&u, v, geo, i, true);
            }
        }
        unsafe {
            ctx.active_texture(gl::TEXTURE0 + 10);
            ctx.bind_texture(gl::TEXTURE_2D, Some(self.contact_buffer.texture));
            ctx.generate_mipmap(gl::TEXTURE_2D);
        }
    }

    fn background(&self, ctx: &gl::Context, v: &View, p: &Passes) {
        let u = self.studio.use_program(ctx);
        u.mat("u_inv_vp", v.camera.vp().inverse());
        u.mat("u_light_vp", p.light_vp);
        u.mat("u_contact_vp", p.contact_vp);
        u.v3("u_center", v.bounds.center());
        u.f("u_ground", p.ground);
        u.f("u_scale", p.scale);
        let base = 10f32.powf((p.scale / 8.).log10().floor());
        let step = match p.scale / 8. / base {
            k if k < 1.6 => base,
            k if k < 3.6 => base * 2.,
            k if k < 7.5 => base * 5.,
            _ => base * 10.,
        };
        u.f("u_step", step);
        u.i("u_grid", v.settings.grid as i32);
        u.i("u_theme", v.settings.theme);
        u.i("u_shadows", v.settings.shadow as i32);
        u.texture("u_shadow", 9, Some(self.shadow_buffer.texture));
        u.texture("u_contact", 10, Some(self.contact_buffer.texture));
        unsafe {
            ctx.bind_vertex_array(Some(self.triangle));
            ctx.draw_arrays(gl::TRIANGLES, 0, 3);
        }
    }

    fn objects(&self, ctx: &gl::Context, v: &View, p: &Passes) {
        let geo = self.geometry.as_ref().unwrap();
        let u = self.model.use_program(ctx);
        u.mat("u_vp", v.camera.vp());
        u.mat("u_light_vp", p.light_vp);
        u.v3("u_light", p.light);
        u.f("u_scale", p.scale);
        u.v3("u_eye", v.camera.eye());
        u.v3("u_dir", v.camera.direction());
        u.i("u_ortho", v.camera.ortho as i32);
        u.i("u_mode", v.settings.mode as i32);
        u.i("u_shadows", v.settings.shadow as i32);
        u.i("u_flip", v.settings.flip_green as i32);
        u.f("u_exposure", v.settings.exposure.exp2());
        u.texture("u_weights", 7, Some(geo.weights));
        u.texture("u_joints", 8, Some(geo.joints));
        u.texture("u_shadow", 9, Some(self.shadow_buffer.texture));
        unsafe {
            ctx.enable(gl::DEPTH_TEST);
            ctx.cull_face(gl::BACK);
            ctx.enable(gl::SAMPLE_ALPHA_TO_COVERAGE);
        }
        let mut transparent = Vec::new();
        for (i, s) in v
            .scene
            .sections
            .iter()
            .enumerate()
            .filter(|(_, s)| v.settings.visible(s))
        {
            if v.scene.materials[s.material].alpha == Alpha::Blend {
                let node = v.scene.meshes[s.mesh].node;
                let center = v.pose.world[node].transform_point3(geo.parts[i].center);
                transparent.push((i, center.distance_squared(v.camera.eye())));
            } else {
                draw(&u, v, geo, i, false);
            }
        }
        unsafe {
            ctx.disable(gl::SAMPLE_ALPHA_TO_COVERAGE);
            ctx.enable(gl::BLEND);
            ctx.blend_func_separate(
                gl::SRC_ALPHA,
                gl::ONE_MINUS_SRC_ALPHA,
                gl::ONE,
                gl::ONE_MINUS_SRC_ALPHA,
            );
            ctx.depth_mask(false);
        }
        transparent.sort_unstable_by(|a, b| b.1.total_cmp(&a.1));
        for (i, _) in transparent {
            draw(&u, v, geo, i, false);
        }
        if v.settings.wire {
            u.i("u_mode", 4);
            unsafe {
                ctx.enable(gl::POLYGON_OFFSET_LINE);
                ctx.polygon_offset(-1., -1.);
                ctx.polygon_mode(gl::FRONT_AND_BACK, gl::LINE);
            }
            for (i, _) in v
                .scene
                .sections
                .iter()
                .enumerate()
                .filter(|(_, s)| !s.point_cloud && v.settings.visible(s))
            {
                draw(&u, v, geo, i, false);
            }
            unsafe {
                ctx.polygon_mode(gl::FRONT_AND_BACK, gl::FILL);
                ctx.disable(gl::POLYGON_OFFSET_LINE);
            }
        }
    }
}

fn draw(u: &Uniforms<'_>, v: &View, geo: &Geometry, index: usize, shadow: bool) {
    let section = &v.scene.sections[index];
    let part = &geo.parts[index];
    let model = v.pose.world[v.scene.meshes[section.mesh].node];
    let m = &v.scene.materials[section.material];
    let ctx = u.ctx;
    u.mat("u_world", model);
    u.f(
        "u_point_size",
        if section.point_cloud {
            v.settings.point_size
        } else {
            0.
        },
    );
    u.v4("u_base", m.base);
    u.f(
        "u_cutoff",
        match m.alpha {
            Alpha::Mask(x) => x,
            Alpha::Blend => -1.,
            Alpha::Opaque => 0.,
        },
    );
    u.i(
        "u_opacity_channel",
        m.maps[OPACITY].map_or(0, |t| t.channel),
    );
    if !shadow {
        u.v3("u_emission", m.emissive);
        u.i("u_unlit", m.unlit as i32);
        u.f("u_metal", m.metallic);
        u.f("u_rough", m.roughness);
        u.f("u_ao_strength", m.occlusion);
        u.f("u_normal_scale", m.normal_scale);
        u.i("u_metal_channel", m.maps[METAL].map_or(0, |t| t.channel));
        u.i("u_rough_channel", m.maps[ROUGH].map_or(0, |t| t.channel));
        u.f(
            "u_highlight",
            if v.settings.highlight == Some(section.material) {
                1.
            } else {
                0.
            },
        );
        unsafe {
            ctx.front_face(if model.determinant() < 0. {
                gl::CW
            } else {
                gl::CCW
            });
            if m.double_sided || v.settings.two_sided {
                ctx.disable(gl::CULL_FACE)
            } else {
                ctx.enable(gl::CULL_FACE)
            }
        }
    }
    const NAMES: [&str; 7] = [
        "u_color",
        "u_normal",
        "u_roughness",
        "u_metallic",
        "u_ao",
        "u_emissive",
        "u_opacity",
    ];
    let mut mask = 0;
    let mut second = 0;
    let mut transforms = [Mat3::IDENTITY.to_cols_array(); 7];
    for (i, s) in m.maps.iter().enumerate() {
        if shadow && !matches!(i, COLOR | OPACITY) {
            continue;
        }
        let Some(s) = s else { continue };
        if let Some(t) = geo.textures[s.image] {
            mask |= 1 << i;
            if s.uv_set == 1 {
                second |= 1 << i;
            }
            transforms[i] = s.transform.to_cols_array();
            u.texture(NAMES[i], i as u32, Some(t));
            unsafe {
                ctx.bind_sampler(i as u32, Some(geo.samplers[gpu::sampler_id(s)]));
            }
        }
    }
    u.i("u_maps", mask);
    u.i("u_second", second);
    u.mat3_array("u_transform", &transforms);
    unsafe {
        ctx.bind_vertex_array(Some(part.vao));
        if section.point_cloud {
            ctx.enable(gl::PROGRAM_POINT_SIZE);
            ctx.draw_elements(gl::POINTS, part.count, gl::UNSIGNED_INT, 0);
            ctx.disable(gl::PROGRAM_POINT_SIZE);
        } else {
            ctx.draw_elements(gl::TRIANGLES, part.count, gl::UNSIGNED_INT, 0);
        }
    }
}
