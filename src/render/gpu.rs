//! All GL objects below are created and destroyed on eframe's render thread.
//! The CPU scene contains no GL handles and may be prepared in the background.

use super::*;
use anyhow::{anyhow, bail};
use bytemuck::cast_slice;
use gl::PixelUnpackData::Slice;
use std::collections::HashMap;
use std::mem::{offset_of, size_of};

pub(super) struct Program {
    pub id: gl::Program,
    locations: HashMap<String, gl::UniformLocation>,
}

impl Program {
    pub fn compile(ctx: &gl::Context, vertex: &str, fragment: &str) -> Result<Self> {
        unsafe {
            let program = ctx.create_program().map_err(anyhow::Error::msg)?;
            for (stage, source) in [(gl::VERTEX_SHADER, vertex), (gl::FRAGMENT_SHADER, fragment)] {
                let shader = ctx.create_shader(stage).map_err(anyhow::Error::msg)?;
                ctx.shader_source(shader, source);
                ctx.compile_shader(shader);
                if !ctx.get_shader_compile_status(shader) {
                    let msg = ctx.get_shader_info_log(shader);
                    ctx.delete_shader(shader);
                    ctx.delete_program(program);
                    bail!("Shader: {msg}");
                }
                ctx.attach_shader(program, shader);
                ctx.delete_shader(shader);
            }
            ctx.link_program(program);
            if !ctx.get_program_link_status(program) {
                let msg = ctx.get_program_info_log(program);
                ctx.delete_program(program);
                bail!("Shader-Link: {msg}");
            }
            let mut locations = HashMap::new();
            for i in 0..ctx.get_active_uniforms(program) {
                if let Some(u) = ctx.get_active_uniform(program, i)
                    && let Some(location) = ctx.get_uniform_location(program, &u.name)
                {
                    locations.insert(u.name.trim_end_matches("[0]").to_owned(), location);
                }
            }
            Ok(Self {
                id: program,
                locations,
            })
        }
    }

    pub fn use_program<'a>(&'a self, ctx: &'a gl::Context) -> Uniforms<'a> {
        unsafe {
            ctx.use_program(Some(self.id));
        }
        Uniforms { ctx, p: self }
    }
}
pub(super) struct Uniforms<'a> {
    pub ctx: &'a gl::Context,
    pub p: &'a Program,
}
impl Uniforms<'_> {
    pub fn i(&self, k: &str, v: i32) {
        unsafe { self.ctx.uniform_1_i32(self.p.locations.get(k), v) }
    }
    pub fn f(&self, k: &str, v: f32) {
        unsafe { self.ctx.uniform_1_f32(self.p.locations.get(k), v) }
    }
    pub fn v3(&self, k: &str, v: Vec3) {
        unsafe {
            self.ctx
                .uniform_3_f32(self.p.locations.get(k), v.x, v.y, v.z)
        }
    }
    pub fn v4(&self, k: &str, v: glam::Vec4) {
        unsafe {
            self.ctx
                .uniform_4_f32(self.p.locations.get(k), v.x, v.y, v.z, v.w)
        }
    }
    pub fn mat(&self, k: &str, v: Mat4) {
        unsafe {
            self.ctx
                .uniform_matrix_4_f32_slice(self.p.locations.get(k), false, &v.to_cols_array())
        }
    }
    pub fn mat3_array(&self, k: &str, v: &[[f32; 9]]) {
        unsafe {
            self.ctx
                .uniform_matrix_3_f32_slice(self.p.locations.get(k), false, cast_slice(v))
        }
    }
    pub fn texture(&self, k: &str, slot: u32, t: Option<gl::Texture>) {
        unsafe {
            self.ctx.active_texture(gl::TEXTURE0 + slot);
            self.ctx.bind_texture(gl::TEXTURE_2D, t);
            self.i(k, slot as i32);
        }
    }
}

pub(super) struct ShadowBuffer {
    pub fbo: gl::Framebuffer,
    pub texture: gl::Texture,
}

fn tex_param(ctx: &gl::Context, key: u32, value: u32) {
    unsafe {
        ctx.tex_parameter_i32(gl::TEXTURE_2D, key, value as i32);
    }
}
fn tex(ctx: &gl::Context) -> Result<gl::Texture> {
    unsafe {
        let t = ctx.create_texture().map_err(anyhow::Error::msg)?;
        ctx.bind_texture(gl::TEXTURE_2D, Some(t));
        tex_param(ctx, gl::TEXTURE_WRAP_S, gl::CLAMP_TO_EDGE);
        tex_param(ctx, gl::TEXTURE_WRAP_T, gl::CLAMP_TO_EDGE);
        tex_param(ctx, gl::TEXTURE_MIN_FILTER, gl::NEAREST);
        tex_param(ctx, gl::TEXTURE_MAG_FILTER, gl::NEAREST);
        Ok(t)
    }
}
impl ShadowBuffer {
    pub fn new(ctx: &gl::Context, size: i32, depth: bool) -> Result<Self> {
        unsafe {
            let original = ctx.get_parameter_framebuffer(gl::FRAMEBUFFER_BINDING);
            let fbo = ctx.create_framebuffer().map_err(anyhow::Error::msg)?;
            let texture = tex(ctx)?;
            ctx.bind_framebuffer(gl::FRAMEBUFFER, Some(fbo));
            tex_param(ctx, gl::TEXTURE_MAG_FILTER, gl::LINEAR);
            if depth {
                ctx.tex_image_2d(
                    gl::TEXTURE_2D,
                    0,
                    gl::DEPTH_COMPONENT24 as i32,
                    size,
                    size,
                    0,
                    gl::DEPTH_COMPONENT,
                    gl::UNSIGNED_INT,
                    Slice(None),
                );
                tex_param(ctx, gl::TEXTURE_MIN_FILTER, gl::LINEAR);
                tex_param(ctx, gl::TEXTURE_COMPARE_MODE, gl::COMPARE_REF_TO_TEXTURE);
                tex_param(ctx, gl::TEXTURE_COMPARE_FUNC, gl::LEQUAL);
                ctx.framebuffer_texture_2d(
                    gl::FRAMEBUFFER,
                    gl::DEPTH_ATTACHMENT,
                    gl::TEXTURE_2D,
                    Some(texture),
                    0,
                );
                ctx.draw_buffer(gl::NONE);
                ctx.read_buffer(gl::NONE);
            } else {
                ctx.tex_image_2d(
                    gl::TEXTURE_2D,
                    0,
                    gl::R8 as i32,
                    size,
                    size,
                    0,
                    gl::RED,
                    gl::UNSIGNED_BYTE,
                    Slice(None),
                );
                tex_param(ctx, gl::TEXTURE_MIN_FILTER, gl::LINEAR_MIPMAP_LINEAR);
                ctx.generate_mipmap(gl::TEXTURE_2D);
                ctx.framebuffer_texture_2d(
                    gl::FRAMEBUFFER,
                    gl::COLOR_ATTACHMENT0,
                    gl::TEXTURE_2D,
                    Some(texture),
                    0,
                );
            }
            let complete =
                ctx.check_framebuffer_status(gl::FRAMEBUFFER) == gl::FRAMEBUFFER_COMPLETE;
            ctx.bind_framebuffer(gl::FRAMEBUFFER, original);
            ctx.bind_texture(gl::TEXTURE_2D, None);
            ensure!(
                complete,
                "Schattenpuffer wird von dieser Grafikkarte nicht unterstützt."
            );
            Ok(Self { fbo, texture })
        }
    }
    pub fn destroy(&self, ctx: &gl::Context) {
        unsafe {
            ctx.delete_framebuffer(self.fbo);
            ctx.delete_texture(self.texture);
        }
    }
}

pub(super) struct Part {
    pub vao: gl::VertexArray,
    pub vbo: gl::Buffer,
    ibo: gl::Buffer,
    pub count: i32,
    pub center: Vec3,
}

impl Part {
    fn new(ctx: &gl::Context, part: &Section) -> Result<Self> {
        unsafe {
            let vao = ctx.create_vertex_array().map_err(anyhow::Error::msg)?;
            ctx.bind_vertex_array(Some(vao));
            let vbo = ctx.create_buffer().map_err(anyhow::Error::msg)?;
            let ibo = ctx.create_buffer().map_err(anyhow::Error::msg)?;
            ctx.bind_buffer(gl::ARRAY_BUFFER, Some(vbo));
            ctx.buffer_data_u8_slice(
                gl::ARRAY_BUFFER,
                cast_slice(&part.vertices),
                gl::STATIC_DRAW,
            );
            ctx.bind_buffer(gl::ELEMENT_ARRAY_BUFFER, Some(ibo));
            ctx.buffer_data_u8_slice(
                gl::ELEMENT_ARRAY_BUFFER,
                cast_slice(&part.indices),
                gl::STATIC_DRAW,
            );
            let stride = size_of::<Vertex>() as i32;
            for (i, (size, offset)) in [
                (3, offset_of!(Vertex, position)),
                (3, offset_of!(Vertex, normal)),
                (4, offset_of!(Vertex, uv)),
                (4, offset_of!(Vertex, color)),
                (4, offset_of!(Vertex, tangent)),
            ]
            .into_iter()
            .enumerate()
            {
                ctx.vertex_attrib_pointer_f32(
                    i as u32,
                    size,
                    gl::FLOAT,
                    false,
                    stride,
                    offset as i32,
                );
                ctx.enable_vertex_attrib_array(i as u32);
            }
            ctx.vertex_attrib_pointer_i32(
                5,
                2,
                gl::UNSIGNED_INT,
                stride,
                offset_of!(Vertex, skin) as i32,
            );
            ctx.enable_vertex_attrib_array(5);
            ctx.bind_vertex_array(None);
            ctx.bind_buffer(gl::ARRAY_BUFFER, None);
            let mut b = Bounds::default();
            for v in &part.vertices {
                b.add(v.position.into());
            }
            Ok(Self {
                vao,
                vbo,
                ibo,
                count: part.indices.len() as i32,
                center: b.center(),
            })
        }
    }
}

fn table(ctx: &gl::Context, texture: gl::Texture, components: usize, data: &[f32]) {
    const WIDTH: usize = 1024;
    let height = data.len().div_ceil(WIDTH * components).max(1);
    let mut filled = Vec::new();
    let data = if data.len() == height * WIDTH * components {
        data
    } else {
        filled.reserve(height * WIDTH * components);
        filled.extend_from_slice(data);
        filled.resize(height * WIDTH * components, 0.);
        filled.as_slice()
    };
    let (internal, format) = if components == 4 {
        (gl::RGBA32F, gl::RGBA)
    } else {
        (gl::RG32F, gl::RG)
    };
    unsafe {
        ctx.bind_texture(gl::TEXTURE_2D, Some(texture));
        ctx.tex_image_2d(
            gl::TEXTURE_2D,
            0,
            internal as i32,
            WIDTH as i32,
            height as i32,
            0,
            format,
            gl::FLOAT,
            Slice(Some(cast_slice(data))),
        );
    }
}

pub(super) struct Geometry {
    pub parts: Vec<Part>,
    pub textures: Vec<Option<gl::Texture>>,
    pub samplers: Vec<gl::Sampler>,
    pub weights: gl::Texture,
    pub joints: gl::Texture,
    pub last_pose: Option<Arc<Pose>>,
}

fn wrap(w: Wrap) -> u32 {
    match w {
        Wrap::Repeat => gl::REPEAT,
        Wrap::Mirror => gl::MIRRORED_REPEAT,
        Wrap::Clamp => gl::CLAMP_TO_EDGE,
    }
}
pub(super) fn sampler_id(m: &Map) -> usize {
    m.wrap[0] as usize * 6 + m.wrap[1] as usize * 2 + m.nearest as usize
}
impl Geometry {
    pub fn upload(ctx: &gl::Context, model: &mut Model) -> Result<Self> {
        unsafe {
            ctx.active_texture(gl::TEXTURE0);
            let mut geo = Self {
                parts: vec![],
                samplers: vec![],
                textures: vec![],
                weights: tex(ctx)?,
                joints: tex(ctx)?,
                last_pose: None,
            };
            let result = geo.load(ctx, model);
            ctx.bind_texture(gl::TEXTURE_2D, None);
            ctx.bind_vertex_array(None);
            ctx.bind_buffer(gl::ARRAY_BUFFER, None);
            if let Err(e) = result {
                geo.destroy(ctx);
                return Err(e);
            }
            Ok(geo)
        }
    }
    fn load(&mut self, ctx: &gl::Context, model: &mut Model) -> Result<()> {
        let scene = &model.scene;
        let max_side = unsafe { ctx.get_parameter_i32(gl::MAX_TEXTURE_SIZE) } as usize;
        ensure!(
            scene.influences.len() <= 1024 * max_side && model.rest.joints.len() <= 256 * max_side,
            "Das Skelett überschreitet die Kapazität der Grafikkarte."
        );
        table(ctx, self.weights, 2, cast_slice(&scene.influences));
        let ext = ctx.supported_extensions();
        let anisotropic = ext.contains("GL_EXT_texture_filter_anisotropic")
            || ext.contains("GL_ARB_texture_filter_anisotropic");
        for x in [Wrap::Repeat, Wrap::Clamp, Wrap::Mirror] {
            for y in [Wrap::Repeat, Wrap::Clamp, Wrap::Mirror] {
                for nearest in [false, true] {
                    unsafe {
                        let s = ctx.create_sampler().map_err(anyhow::Error::msg)?;
                        self.samplers.push(s);
                        ctx.sampler_parameter_i32(s, gl::TEXTURE_WRAP_S, wrap(x) as i32);
                        ctx.sampler_parameter_i32(s, gl::TEXTURE_WRAP_T, wrap(y) as i32);
                        ctx.sampler_parameter_i32(
                            s,
                            gl::TEXTURE_MAG_FILTER,
                            if nearest { gl::NEAREST } else { gl::LINEAR } as i32,
                        );
                        ctx.sampler_parameter_i32(
                            s,
                            gl::TEXTURE_MIN_FILTER,
                            if nearest {
                                gl::NEAREST_MIPMAP_NEAREST
                            } else {
                                gl::LINEAR_MIPMAP_LINEAR
                            } as i32,
                        );
                        if anisotropic && !nearest {
                            let limit = ctx.get_parameter_f32(gl::MAX_TEXTURE_MAX_ANISOTROPY_EXT);
                            ctx.sampler_parameter_f32(
                                s,
                                gl::TEXTURE_MAX_ANISOTROPY_EXT,
                                limit.min(8.),
                            );
                        }
                    }
                }
            }
        }
        for pixels in model.pixels.drain(..) {
            let Some(image) = pixels else {
                self.textures.push(None);
                continue;
            };
            let (w, h) = image.dimensions();
            ensure!(
                w as usize <= max_side && h as usize <= max_side,
                "Textur ({w} × {h}) überschreitet das GPU-Limit von {max_side} Pixeln."
            );
            let t = tex(ctx)?;
            self.textures.push(Some(t));
            unsafe {
                ctx.tex_image_2d(
                    gl::TEXTURE_2D,
                    0,
                    gl::RGBA8 as i32,
                    w as i32,
                    h as i32,
                    0,
                    gl::RGBA,
                    gl::UNSIGNED_BYTE,
                    Slice(Some(image.as_raw())),
                );
                ctx.generate_mipmap(gl::TEXTURE_2D);
            }
        }
        for part in &scene.sections {
            self.parts.push(Part::new(ctx, part)?);
        }
        let error = unsafe { ctx.get_error() };
        if error != gl::NO_ERROR {
            return Err(anyhow!("OpenGL-Fehler beim Laden: 0x{error:x}"));
        }
        Ok(())
    }

    pub fn pose(&mut self, ctx: &gl::Context, pose: &Arc<Pose>) {
        if self
            .last_pose
            .as_ref()
            .is_some_and(|p| Arc::ptr_eq(p, pose))
        {
            return;
        }
        table(ctx, self.joints, 4, cast_slice(&pose.joints));
        unsafe {
            for (p, verts) in self.parts.iter().zip(&pose.deformed) {
                if let Some(vertices) = verts {
                    ctx.bind_buffer(gl::ARRAY_BUFFER, Some(p.vbo));
                    ctx.buffer_data_u8_slice(
                        gl::ARRAY_BUFFER,
                        cast_slice(vertices),
                        gl::STREAM_DRAW,
                    );
                }
            }
            ctx.bind_buffer(gl::ARRAY_BUFFER, None);
        }
        self.last_pose = Some(pose.clone());
    }

    pub fn destroy(&mut self, ctx: &gl::Context) {
        unsafe {
            for p in self.parts.drain(..) {
                ctx.delete_vertex_array(p.vao);
                ctx.delete_buffer(p.vbo);
                ctx.delete_buffer(p.ibo);
            }
            for t in self.textures.drain(..).flatten() {
                ctx.delete_texture(t);
            }
            for s in self.samplers.drain(..) {
                ctx.delete_sampler(s);
            }
            ctx.delete_texture(self.weights);
            ctx.delete_texture(self.joints);
        }
    }
}
