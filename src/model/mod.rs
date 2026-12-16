mod companions;
mod fbx;
mod gltf;
mod images;
mod static_mesh;
#[cfg(test)]
mod tests;

use anyhow::{Context, Result, bail, ensure};
use bytemuck::{Pod, Zeroable};
use glam::{Mat3, Mat4, Vec3, Vec4};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const CHANNELS: [&str; 7] = [
    "Base color",
    "Normals",
    "Roughness",
    "Metalness",
    "Occlusion",
    "Emissive",
    "Opacity",
];
pub const COLOR: usize = 0;
pub const NORMAL: usize = 1;
pub const ROUGH: usize = 2;
pub const METAL: usize = 3;
pub const AO: usize = 4;
pub const EMISSION: usize = 5;
pub const OPACITY: usize = 6;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Wrap {
    #[default]
    Repeat,
    Clamp,
    Mirror,
}

#[derive(Clone, Copy)]
pub struct Map {
    pub image: usize,
    pub uv_set: u32,
    pub transform: Mat3,
    pub wrap: [Wrap; 2],
    pub nearest: bool,
    pub channel: i32,
}
impl Map {
    fn new(image: usize) -> Self {
        Self {
            image,
            uv_set: 0,
            transform: Mat3::IDENTITY,
            wrap: [Wrap::Repeat; 2],
            nearest: false,
            channel: 0,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Alpha {
    Opaque,
    Mask(f32),
    Blend,
}

pub struct Material {
    pub name: String,
    pub base: Vec4,
    pub emissive: Vec3,
    pub metallic: f32,
    pub roughness: f32,
    pub normal_scale: f32,
    pub occlusion: f32,
    pub alpha: Alpha,
    pub unlit: bool,
    pub double_sided: bool,
    pub maps: [Option<Map>; CHANNELS.len()],
}

impl Default for Material {
    fn default() -> Self {
        Self {
            name: "Default".into(),
            base: Vec4::ONE,
            emissive: Vec3::ZERO,
            metallic: 0.,
            roughness: 0.65,
            normal_scale: 1.,
            occlusion: 1.,
            alpha: Alpha::Opaque,
            unlit: false,
            double_sided: false,
            maps: [None; CHANNELS.len()],
        }
    }
}

pub struct ImageInfo {
    pub name: String,
    pub original: Option<images::Original>,
    pub width: u32,
    pub height: u32,
    pub embedded: bool,
    pub transparent: bool,
    pub preview: image::RgbaImage,
}

pub struct Node {
    pub name: String,
    pub parent: Option<usize>,
    pub bone: bool,
}
pub struct Mesh {
    pub name: String,
    pub node: usize,
    pub vertices: usize,
    pub triangles: usize,
    pub points: usize,
    pub uv_sets: usize,
    pub skinned: bool,
    pub shapes: usize,
    pub visible: bool,
}

#[derive(Clone, Copy, Pod, Zeroable, Debug)]
#[repr(C)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 4],
    pub color: [f32; 4],
    pub tangent: [f32; 4],
    // Offset and length in the scene-wide list of joint / weight pairs.
    pub skin: [u32; 2],
}

#[derive(Default)]
pub struct Shape {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub tangents: Vec<Vec3>,
}

#[derive(Default)]
pub struct Section {
    pub mesh: usize,
    pub material: usize,
    pub point_cloud: bool,
    pub flat_normals: bool,
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub shapes: Vec<Shape>,
    pub fbx_corners: Vec<u32>,
}
impl Section {
    pub fn points(&self) -> usize {
        if self.point_cloud {
            self.indices.len()
        } else {
            0
        }
    }

    pub fn triangles(&self) -> usize {
        if self.point_cloud {
            0
        } else {
            self.indices.len() / 3
        }
    }
}

#[derive(Default)]
pub struct Scene {
    pub nodes: Vec<Node>,
    pub meshes: Vec<Mesh>,
    pub sections: Vec<Section>,
    pub materials: Vec<Material>,
    pub images: Vec<ImageInfo>,
    pub influences: Vec<[f32; 2]>,
    pub warnings: Vec<String>,
}

impl Scene {
    pub fn bones(&self) -> usize {
        self.nodes.iter().filter(|n| n.bone).count()
    }
    pub fn vertices(&self) -> usize {
        self.meshes.iter().map(|m| m.vertices).sum()
    }
    pub fn triangles(&self) -> usize {
        self.meshes.iter().map(|m| m.triangles).sum()
    }
    pub fn points(&self) -> usize {
        self.meshes.iter().map(|m| m.points).sum()
    }
    pub fn loaded_images(&self) -> usize {
        self.images.iter().filter(|im| im.width > 0).count()
    }

    fn add_weights(&mut self, weights: impl IntoIterator<Item = (usize, f32)>) -> [u32; 2] {
        let start = self.influences.len();
        let mut sum = 0.;
        for (i, w) in weights {
            if w > 0. && w.is_finite() {
                self.influences.push([i as f32, w]);
                sum += w;
            }
        }
        if sum > 0. {
            for w in &mut self.influences[start..] {
                w[1] /= sum;
            }
        }
        [start as u32, (self.influences.len() - start) as u32]
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub min: Vec3,
    pub max: Vec3,
}
impl Default for Bounds {
    fn default() -> Self {
        Self {
            min: Vec3::splat(f32::INFINITY),
            max: Vec3::splat(f32::NEG_INFINITY),
        }
    }
}
impl Bounds {
    pub fn add(&mut self, p: Vec3) {
        if p.is_finite() {
            self.min = self.min.min(p);
            self.max = self.max.max(p);
        }
    }
    pub fn valid(self) -> bool {
        self.min.is_finite() && self.max.is_finite()
    }
    pub fn center(self) -> Vec3 {
        (self.max + self.min) * 0.5
    }
    pub fn size(self) -> Vec3 {
        self.max - self.min
    }
    pub fn extent(self) -> f32 {
        self.size().max_element().max(0.00001)
    }
}

#[derive(Default)]
pub struct Pose {
    pub world: Vec<Mat4>,
    pub joints: Vec<Mat4>,
    pub deformed: Vec<Option<Vec<Vertex>>>,
}
impl Pose {
    pub fn vertices<'a>(&'a self, scene: &'a Scene, section: usize) -> &'a [Vertex] {
        self.deformed
            .get(section)
            .and_then(|v| v.as_deref())
            .unwrap_or(&scene.sections[section].vertices)
    }

    pub fn position(&self, scene: &Scene, mesh: usize, v: &Vertex) -> Vec3 {
        let p = Vec3::from(v.position);
        let [offset, count] = v.skin.map(|i| i as usize);
        if count == 0 {
            return self.world[scene.meshes[mesh].node].transform_point3(p);
        }
        let mut sum = Vec3::ZERO;
        for &[joint, w] in &scene.influences[offset..offset + count] {
            sum += self.joints[joint as usize].transform_point3(p) * w;
        }
        sum
    }

    // A glTF primitive can use just part of a shared vertex buffer. Count
    // the declared vertices in reports, but only measure drawn positions.
    pub fn drawn_positions<'a>(
        &'a self,
        scene: &'a Scene,
        index: usize,
        step: usize,
    ) -> impl Iterator<Item = Vec3> + 'a {
        let part = &scene.sections[index];
        let vertices = self.vertices(scene, index);
        part.indices
            .iter()
            .step_by(step.max(1))
            .map(move |&i| self.position(scene, part.mesh, &vertices[i as usize]))
    }

    pub fn bounds(&self, scene: &Scene, visible: impl Fn(&Section) -> bool) -> Bounds {
        let mut b = Bounds::default();
        for (i, _) in scene
            .sections
            .iter()
            .enumerate()
            .filter(|(_, s)| visible(s))
        {
            for p in self.drawn_positions(scene, i, 1) {
                b.add(p);
            }
        }
        if !b.valid() && scene.sections.is_empty() {
            for (i, _) in scene.nodes.iter().enumerate().filter(|(_, n)| n.bone) {
                b.add(self.world[i].w_axis.truncate());
            }
        }
        b
    }
}

#[derive(Clone)]
pub struct Clip {
    pub name: String,
    pub duration: f64,
    pub fps: f64,
    link: Option<companions::Link>,
}

impl Clip {
    pub fn new(name: String, duration: f64, fps: f64) -> Self {
        Self {
            name,
            duration,
            fps,
            link: None,
        }
    }

    pub fn source_file(&self) -> Option<&str> {
        self.link.as_ref().map(companions::Link::file)
    }

    pub fn original_name(&self) -> &str {
        self.link
            .as_ref()
            .map_or(&self.name, companions::Link::original_name)
    }
}

enum Motion {
    Static,
    Fbx(fbx::Motion),
    Gltf(gltf::Motion),
}

pub struct Model {
    pub path: PathBuf,
    pub bytes: u64,
    pub format: String,
    pub creator: String,
    pub scene: Arc<Scene>,
    pub clips: Vec<Clip>,
    pub pixels: Vec<Option<image::RgbaImage>>,
    pub rest: Arc<Pose>,
    pub bounds: Bounds,
    motion: Motion,
}

type Progress<'a> = &'a (dyn Fn(&str, f32) + Sync);
pub const EXTENSIONS: &[&str] = &["fbx", "glb", "gltf", "obj", "stl", "ply"];
pub const FORMAT_LABEL: &str = "FBX   ·   GLB   ·   glTF   ·   OBJ   ·   STL   ·   PLY";
pub fn supported(path: &Path) -> bool {
    EXTENSIONS.contains(&extension(path).as_str())
}
pub fn extension(path: &Path) -> String {
    path.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase()
}
pub fn filename(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

pub fn list_models(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    for entry in std::fs::read_dir(dir)
        .with_context(|| format!("Could not read folder {}", dir.display()))?
    {
        let path = entry?.path();
        if supported(&path) && path.is_file() {
            paths.push(path);
        }
    }
    paths.sort_by_cached_key(|path| filename(path).to_lowercase());
    Ok(paths)
}

pub fn scan_dir(dir: &Path) -> Result<(Value, usize)> {
    let files = list_models(dir)?;
    ensure!(!files.is_empty(), "No supported models in the folder.");
    let mut failures = 0;
    let mut warnings = 0;
    let mut reports = Vec::with_capacity(files.len());
    let mut catalog = companions::Catalog::default();
    // Drop the decoded textures of each model before opening the next one.
    for path in files {
        let entry = match Model::open_with(&path, &|_, _| {}, &mut catalog) {
            Ok(model) => {
                warnings += model.scene.warnings.len();
                model.report()
            }
            Err(error) => {
                failures += 1;
                json!({"file":filename(&path),"error":format!("{error:#}")})
            }
        };
        reports.push(entry);
    }
    Ok((
        json!({
            "summary": {"files":reports.len(), "loaded":reports.len()-failures,
                        "failed":failures, "warnings":warnings},
            "models":reports
        }),
        failures,
    ))
}

fn label(name: &str, fallback: &str, index: usize) -> String {
    if name.trim().is_empty() {
        format!("{fallback} {}", index + 1)
    } else {
        name.to_string()
    }
}

impl Model {
    pub fn open(path: &Path, progress: Progress<'_>) -> Result<Self> {
        let mut catalog = companions::Catalog::default();
        if path.is_dir() {
            progress("Finding a model", 0.01);
            let first = catalog.first_model(&std::path::absolute(path)?)?;
            Self::open_with(&first, progress, &mut catalog)
        } else {
            Self::open_with(path, progress, &mut catalog)
        }
    }

    fn open_with(
        path: &Path,
        progress: Progress<'_>,
        catalog: &mut companions::Catalog,
    ) -> Result<Self> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            progress("Reading file", 0.02);
            ensure!(supported(path), "Unsupported model format.");
            let data = std::fs::read(path)
                .with_context(|| format!("Could not read {}", path.display()))?;
            ensure!(!data.is_empty(), "The file is empty.");
            progress("Inspecting scene", 0.08);
            let mut model = match extension(path).as_str() {
                "fbx" | "obj" => fbx::read(path, &data, progress)?,
                "glb" | "gltf" => gltf::read(path, &data, progress)?,
                "stl" | "ply" => static_mesh::read(path, &data, progress)?,
                _ => bail!("Unknown format"),
            };
            drop(data);
            progress("Checking geometry", 0.92);
            let scene = &model.scene;
            ensure!(
                !scene.sections.is_empty() || scene.bones() > 0,
                "No geometry or bones to display."
            );
            for section in &scene.sections {
                ensure!(
                    section
                        .indices
                        .iter()
                        .all(|&i| (i as usize) < section.vertices.len()),
                    "Invalid vertex index."
                );
                ensure!(
                    section
                        .vertices
                        .iter()
                        .all(|v| Vec3::from(v.position).is_finite()),
                    "Invalid vertex coordinates."
                );
            }
            ensure!(
                scene.materials.iter().all(|m| m
                    .maps
                    .iter()
                    .flatten()
                    .all(|s| s.image < scene.images.len())),
                "Invalid texture reference."
            );
            model.rest = Arc::new(model.sample_inner(None, 0.)?);
            model.bounds = model.rest.bounds(scene, |_| true);
            ensure!(model.bounds.valid(), "Could not determine model bounds.");
            catalog.attach(&mut model, progress);
            progress("Preparing graphics", 0.97);
            Ok(model)
        }))
        .map_err(|_| anyhow::anyhow!("Invalid or unsupported model data."))?
    }

    pub fn clip_index(&self, query: &str) -> Result<usize> {
        if let Some(i) = self.clips.iter().position(|c| c.name == query).or_else(|| {
            query
                .parse::<usize>()
                .ok()
                .filter(|&i| i < self.clips.len())
        }) {
            return Ok(i);
        }
        let key = query.to_lowercase();
        let mut found = self.clips.iter().enumerate().filter(|(_, c)| {
            let name = c.original_name().to_lowercase();
            name.strip_suffix(&key).is_some_and(|prefix| {
                prefix.is_empty() || prefix.ends_with(|ch: char| !ch.is_alphanumeric())
            })
        });
        let (i, _) = found
            .next()
            .with_context(|| format!("Animation “{query}” not found"))?;
        ensure!(
            found.next().is_none(),
            "Ambiguous animation “{query}”. Use a full name or index."
        );
        Ok(i)
    }

    pub fn sample(&self, clip: Option<usize>, time: f64) -> Result<Arc<Pose>> {
        let Some(i) = clip else {
            return Ok(self.rest.clone());
        };
        let duration = self.clips.get(i).context("Invalid animation")?.duration;
        Ok(Arc::new(self.sample_inner(clip, time.clamp(0., duration))?))
    }

    fn sample_inner(&self, clip: Option<usize>, time: f64) -> Result<Pose> {
        if let Some(link) = clip.and_then(|i| self.clips[i].link.as_ref()) {
            return link.sample(self, time);
        }
        match &self.motion {
            Motion::Static => Ok(Pose {
                world: vec![Mat4::IDENTITY; self.scene.nodes.len()],
                ..Default::default()
            }),
            Motion::Fbx(m) => m.sample(&self.scene, clip, time),
            Motion::Gltf(m) => Ok(m.sample(&self.scene, clip, time)),
        }
    }

    pub fn report(&self) -> Value {
        let s = &self.scene;
        let linked = self.clips.iter().filter(|c| c.link.is_some()).count();
        let materials = s.materials.iter().map(|m| {
            let (alpha,threshold) = match m.alpha {
                Alpha::Opaque => ("OPAQUE",None),
                Alpha::Mask(value) => ("MASK",Some(value)),
                Alpha::Blend => ("BLEND",None),
            };
            let maps = m.maps.iter().enumerate().filter_map(|(i,map)| {
                map.map(|v| (CHANNELS[i].to_owned(),json!(v.image)))
            }).collect::<serde_json::Map<_,_>>();
            let slots = m.maps.iter().enumerate().filter_map(|(i,map)| {
                map.map(|v|json!({
                    "usage":CHANNELS[i], "image":v.image, "uv_set":v.uv_set,
                    "channel":match i {
                        COLOR => "rgba",
                        NORMAL | EMISSION => "rgb",
                        _ => ["r","g","b","a"].get(v.channel as usize).copied().unwrap_or("r")
                    }
                }))
            }).collect::<Vec<_>>();
            json!({"name":m.name, "base_color":m.base.to_array(), "emissive":m.emissive.to_array(),
                "roughness":m.roughness, "metallic":m.metallic, "alpha_mode":alpha, "alpha_cutoff":threshold,
                "double_sided":m.double_sided,"unlit":m.unlit,"maps":maps,"texture_slots":slots})
        }).collect::<Vec<_>>();
        json!({
            "file": filename(&self.path), "bytes": self.bytes,
            "format":self.format, "generator":self.creator,
            "bounds_rest_m": {"min":self.bounds.min.to_array(),"max":self.bounds.max.to_array(),"size":self.bounds.size().to_array()},
            "counts":{"meshes":s.meshes.len(),"vertices":s.vertices(),"triangles":s.triangles(),
                "primitives":s.sections.len(),"materials":s.materials.len(),"images":s.images.len(),
                "loaded_images":s.loaded_images(), "missing_images":s.images.len()-s.loaded_images(),
                "nodes":s.nodes.len(),"bones":s.bones(),"animations":self.clips.len(),"points":s.points(),
                "embedded_animations": self.clips.len()-linked, "linked_animations": linked},
            "meshes": s.meshes.iter().map(|m|json!({"name":m.name,"node":m.node,"vertices":m.vertices,
                "triangles":m.triangles,"points":m.points,"uv_sets":m.uv_sets,"skin":m.skinned,"morph_targets":m.shapes,"visible":m.visible})).collect::<Vec<_>>(),
            "primitives":s.sections.iter().map(|part|json!({"mesh":part.mesh,"material":part.material,
                "triangles":part.triangles(),"points":part.points()})).collect::<Vec<_>>(),
            "nodes": s.nodes.iter().map(|n|json!({"name":n.name,"bone":n.bone,"parent":n.parent})).collect::<Vec<_>>(),
            "animations":self.clips.iter().map(|c|json!({"name":c.name,"seconds":c.duration,"step_fps":c.fps,
                "source_file":c.source_file().map(str::to_owned).unwrap_or_else(|| filename(&self.path)),
                "linked":c.link.is_some(),"original_name":c.original_name()})).collect::<Vec<_>>(),
            "materials":materials,
            "images":s.images.iter().map(|im|json!({"name":im.name,"embedded":im.embedded,"loaded":im.width>0,"width":im.width,"height":im.height,"has_alpha":im.transparent})).collect::<Vec<_>>(),
            "warnings":s.warnings,
        })
    }
}
