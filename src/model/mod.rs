mod fbx;
mod gltf;
mod images;
#[cfg(test)]
mod tests;

use anyhow::{Context, Result, bail, ensure};
use bytemuck::{Pod, Zeroable};
use glam::{Mat3, Mat4, Vec3, Vec4};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const CHANNELS: [&str; 7] = [
    "Basisfarbe",
    "Normalen",
    "Rauheit",
    "Metall",
    "Okklusion",
    "Emission",
    "Deckkraft",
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
            name: "Standard".into(),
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
    pub flat_normals: bool,
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub shapes: Vec<Shape>,
    pub fbx_corners: Vec<u32>,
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

    pub fn bounds(&self, scene: &Scene, visible: impl Fn(&Section) -> bool) -> Bounds {
        let mut b = Bounds::default();
        for (i, section) in scene
            .sections
            .iter()
            .enumerate()
            .filter(|(_, s)| visible(s))
        {
            for v in self.vertices(scene, i) {
                b.add(self.position(scene, section.mesh, v));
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
}

enum Motion {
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
pub fn supported(path: &Path) -> bool {
    matches!(extension(path).as_str(), "fbx" | "glb" | "gltf")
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
        .with_context(|| format!("Ordner {} ist nicht lesbar", dir.display()))?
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
    ensure!(
        !files.is_empty(),
        "Keine FBX-, GLB- oder glTF-Dateien im Ordner."
    );
    let mut failures = 0;
    let mut warnings = 0;
    let mut reports = Vec::with_capacity(files.len());
    // Drop the decoded textures of each model before opening the next one.
    for path in files {
        let entry = match Model::open(&path, &|_, _| {}) {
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
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            progress("Datei lesen", 0.02);
            ensure!(supported(path), "Unterstützt werden FBX, GLB und glTF.");
            let data = std::fs::read(path)
                .with_context(|| format!("{} lässt sich nicht lesen", path.display()))?;
            ensure!(!data.is_empty(), "Die Datei ist leer.");
            progress("Szene analysieren", 0.08);
            let mut model = match extension(path).as_str() {
                "fbx" => fbx::read(path, &data, progress)?,
                "glb" | "gltf" => gltf::read(path, &data, progress)?,
                _ => bail!("Unbekanntes Format"),
            };
            drop(data);
            progress("Geometrie prüfen", 0.92);
            let scene = &model.scene;
            ensure!(
                !scene.sections.is_empty() || scene.bones() > 0,
                "Die Datei enthält keine darstellbaren Dreiecke oder Knochen."
            );
            for section in &scene.sections {
                ensure!(
                    section
                        .indices
                        .iter()
                        .all(|&i| (i as usize) < section.vertices.len()),
                    "Ungültiger Dreiecksindex."
                );
                ensure!(
                    section
                        .vertices
                        .iter()
                        .all(|v| Vec3::from(v.position).is_finite()),
                    "Ungültige Koordinaten."
                );
            }
            ensure!(
                scene.materials.iter().all(|m| m
                    .maps
                    .iter()
                    .flatten()
                    .all(|s| s.image < scene.images.len())),
                "Ungültiger Texturverweis."
            );
            model.rest = Arc::new(model.sample_inner(None, 0.)?);
            model.bounds = model.rest.bounds(scene, |_| true);
            ensure!(
                model.bounds.valid(),
                "Keine gültigen Modellgrenzen gefunden."
            );
            progress("Grafik vorbereiten", 0.97);
            Ok(model)
        }))
        .map_err(|_| anyhow::anyhow!("Ungültige oder nicht unterstützte Modelldaten."))?
    }

    pub fn sample(&self, clip: Option<usize>, time: f64) -> Result<Arc<Pose>> {
        let Some(i) = clip else {
            return Ok(self.rest.clone());
        };
        let duration = self.clips.get(i).context("Ungültige Animation")?.duration;
        Ok(Arc::new(self.sample_inner(clip, time.clamp(0., duration))?))
    }

    fn sample_inner(&self, clip: Option<usize>, time: f64) -> Result<Pose> {
        match &self.motion {
            Motion::Fbx(m) => m.sample(&self.scene, clip, time),
            Motion::Gltf(m) => Ok(m.sample(&self.scene, clip, time)),
        }
    }

    pub fn report(&self) -> Value {
        let s = &self.scene;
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
                "nodes":s.nodes.len(),"bones":s.bones(),"animations":self.clips.len()},
            "meshes": s.meshes.iter().map(|m|json!({"name":m.name,"node":m.node,"vertices":m.vertices,
                "triangles":m.triangles,"uv_sets":m.uv_sets,"skin":m.skinned,"morph_targets":m.shapes,"visible":m.visible})).collect::<Vec<_>>(),
            "primitives":s.sections.iter().map(|part|json!({"mesh":part.mesh,"material":part.material,
                "triangles":part.indices.len()/3})).collect::<Vec<_>>(),
            "nodes": s.nodes.iter().map(|n|json!({"name":n.name,"bone":n.bone,"parent":n.parent})).collect::<Vec<_>>(),
            "animations":self.clips.iter().map(|c|json!({"name":c.name,"seconds":c.duration,"step_fps":c.fps})).collect::<Vec<_>>(),
            "materials":materials,
            "images":s.images.iter().map(|im|json!({"name":im.name,"embedded":im.embedded,"loaded":im.width>0,"width":im.width,"height":im.height,"has_alpha":im.transparent})).collect::<Vec<_>>(),
            "warnings":s.warnings,
        })
    }
}
