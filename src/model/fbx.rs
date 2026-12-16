use super::companions::{Candidate, RigNode};
use super::*;
use glam::Vec2;
use std::collections::{HashMap, HashSet};
use ufbx as fb;

pub(super) struct Motion {
    scene: fb::SceneRoot,
    native_deform: bool,
}

fn vec3(v: fb::Vec3) -> Vec3 {
    Vec3::new(v.x as f32, v.y as f32, v.z as f32)
}
fn vec4(v: fb::Vec4) -> Vec4 {
    Vec4::new(v.x as f32, v.y as f32, v.z as f32, v.w as f32)
}
fn matrix(m: fb::Matrix) -> Mat4 {
    Mat4::from_cols_array(&[
        m.m00 as f32,
        m.m10 as f32,
        m.m20 as f32,
        0.,
        m.m01 as f32,
        m.m11 as f32,
        m.m21 as f32,
        0.,
        m.m02 as f32,
        m.m12 as f32,
        m.m22 as f32,
        0.,
        m.m03 as f32,
        m.m13 as f32,
        m.m23 as f32,
        1.,
    ])
}
fn error(e: fb::Error) -> anyhow::Error {
    anyhow::anyhow!("ufbx – {e:?}")
}

#[test]
fn gpu_palette_matches_native_fbx_skinning() -> Result<()> {
    let path =
        std::env::var_os("RUSTVIEW_TEST_FBX").unwrap_or_else(|| "tests/fixtures/Flex.fbx".into());
    let model = Model::open(Path::new(&path), &|_, _| {})?;
    let super::Motion::Fbx(motion) = &model.motion else {
        unreachable!()
    };
    for i in 0..motion.scene.anim_stacks.len() {
        let stack = &motion.scene.anim_stacks[i];
        let t = 0.47 * model.clips[i].duration;
        let pose = model.sample(Some(i), t)?;
        let reference = fb::evaluate_scene(
            &motion.scene,
            &stack.anim,
            stack.time_begin + t,
            fb::EvaluateOpts {
                evaluate_skinning: true,
                ..Default::default()
            },
        )
        .map_err(error)?;
        for (mesh_id, mesh) in model.scene.meshes.iter().enumerate() {
            let mesh_ref = reference.nodes[mesh.node].mesh.as_ref().unwrap();
            let mut original = Bounds::default();
            for &v in &mesh_ref.skinned_position.values {
                let position = vec3(v);
                original.add(if mesh_ref.skinned_is_local {
                    matrix(reference.nodes[mesh.node].geometry_to_world).transform_point3(position)
                } else {
                    position
                });
            }
            let b = pose.bounds(&model.scene, |s| s.mesh == mesh_id);
            let error = b
                .min
                .distance(original.min)
                .max(b.max.distance(original.max));
            assert!(
                error < 1e-5,
                "{} {}: {error} m",
                stack.element.name,
                mesh.name
            );
        }
    }
    Ok(())
}

impl Motion {
    pub(super) fn rig(&self) -> Vec<RigNode> {
        rig(&self.scene)
    }

    pub(super) fn affects(&self, take: usize, map: &[Option<usize>]) -> bool {
        self.scene.anim_stacks[take].layers.iter().any(|layer| {
            layer.anim_props.iter().any(|p| {
                p.element.type_ == fb::ElementType::Node
                    && map[p.element.typed_id as usize].is_some()
                    && matches!(
                        p.prop_name.as_ref(),
                        "Lcl Translation" | "Lcl Rotation" | "Lcl Scaling"
                    )
            })
        })
    }

    pub(super) fn linked_pose(
        &self,
        scene: &Scene,
        source: &Self,
        take: usize,
        map: &[Option<usize>],
        t: f64,
    ) -> Result<Pose> {
        let stack = &source.scene.anim_stacks[take];
        let time = stack.time_begin + t;
        // Node IDs belong to one file. Evaluate in the source, then let the
        // model's own bind matrices, inheritance rules and deformers do the work.
        let mut overrides = Vec::new();
        for (i, target) in map.iter().enumerate() {
            let Some(id) = *target else { continue };
            let n = &source.scene.nodes[i];
            if !n.is_root {
                overrides.push(fb::TransformOverride {
                    node_id: id as u32,
                    transform: fb::evaluate_transform(&stack.anim, n, time),
                });
            }
        }
        let anim = fb::create_anim(
            &self.scene,
            fb::AnimOpts {
                transform_overrides: overrides.as_slice().into(),
                ..Default::default()
            },
        )
        .map_err(error)?;
        let evaluated = fb::evaluate_scene(
            &self.scene,
            &anim,
            time,
            fb::EvaluateOpts {
                evaluate_skinning: self.native_deform,
                ..Default::default()
            },
        )
        .map_err(error)?;
        self.pose(scene, &evaluated)
    }

    pub fn sample(&self, scene: &Scene, clip: Option<usize>, t: f64) -> Result<Pose> {
        let evaluated;
        let src: &fb::Scene = if let Some(i) = clip {
            let stack = &self.scene.anim_stacks[i];
            evaluated = fb::evaluate_scene(
                &self.scene,
                &stack.anim,
                stack.time_begin + t,
                fb::EvaluateOpts {
                    evaluate_skinning: self.native_deform,
                    ..Default::default()
                },
            )
            .map_err(error)?;
            &evaluated
        } else if self.native_deform {
            let rest = fb::create_anim(&self.scene, Default::default()).map_err(error)?;
            evaluated = fb::evaluate_scene(
                &self.scene,
                &rest,
                0.,
                fb::EvaluateOpts {
                    evaluate_skinning: true,
                    ..Default::default()
                },
            )
            .map_err(error)?;
            &evaluated
        } else {
            &self.scene
        };
        self.pose(scene, src)
    }

    fn pose(&self, scene: &Scene, src: &fb::Scene) -> Result<Pose> {
        let mut pose = Pose {
            world: src
                .nodes
                .iter()
                .map(|n| matrix(n.geometry_to_world))
                .collect(),
            joints: src
                .skin_clusters
                .iter()
                .map(|c| matrix(c.geometry_to_world))
                .collect(),
            deformed: Vec::new(),
        };
        // Preserve the FBX evaluator's blend shapes and dual-quaternion interpolation.
        // Ordinary linear rigs only upload their joint palette.
        if self.native_deform {
            for part in &scene.sections {
                if part.fbx_corners.is_empty() {
                    pose.deformed.push(None);
                    continue;
                }
                let node = scene.meshes[part.mesh].node;
                let mesh = src.nodes[node]
                    .mesh
                    .as_ref()
                    .context("Missing FBX mesh in the evaluated pose")?;
                if !mesh.skinned_is_local {
                    pose.world[node] = Mat4::IDENTITY;
                }
                let mut vertices = part.vertices.clone();
                for (v, &corner) in vertices.iter_mut().zip(&part.fbx_corners) {
                    v.position = vec3(mesh.skinned_position[corner as usize]).to_array();
                    if mesh.skinned_normal.exists {
                        v.normal = vec3(mesh.skinned_normal[corner as usize]).to_array();
                    }
                    v.tangent = [0.; 4];
                }
                pose.deformed.push(Some(vertices));
            }
        }
        Ok(pose)
    }
}

fn texture(t: &fb::Texture) -> Option<Map> {
    let t = if t.has_file {
        t
    } else {
        t.file_textures.first()?.as_ref()
    };
    if !t.has_file {
        return None;
    }
    let mut m = Map::new(t.file_index as usize);
    m.wrap = [t.wrap_u, t.wrap_v].map(|w| {
        if w == fb::WrapMode::Clamp {
            Wrap::Clamp
        } else {
            Wrap::Repeat
        }
    });
    if t.has_uv_transform {
        let a = t.uv_to_texture;
        let flip = Mat3::from_cols(Vec3::X, -Vec3::Y, Vec3::new(0., 1., 1.));
        m.transform =
            flip * Mat3::from_cols(
                Vec3::new(a.m00 as f32, a.m10 as f32, 0.),
                Vec3::new(a.m01 as f32, a.m11 as f32, 0.),
                Vec3::new(a.m03 as f32, a.m13 as f32, 1.),
            ) * flip;
    }
    Some(m)
}
fn map(m: &fb::MaterialMap) -> Option<Map> {
    m.texture.as_deref().and_then(texture)
}
fn factor(m: &fb::MaterialMap, default: f32) -> f32 {
    if m.has_value {
        m.value_vec4.x as f32
    } else {
        default
    }
}
fn color(m: &fb::MaterialMap, default: Vec3) -> Vec3 {
    if m.has_value {
        vec4(m.value_vec4).truncate()
    } else {
        default
    }
}

struct LocalSet {
    base: usize,
    normal: Option<usize>,
    orm: Option<usize>,
}

// Some game exports contain only material slots. Prefer an exact name, then
// allow pieces in a collection folder to share its atlas (OakCoat_Trim -> Oak_Trim).
fn local_set(
    model: &Path,
    material: &str,
    mut add: impl FnMut(PathBuf) -> usize,
) -> Option<LocalSet> {
    let name = material
        .strip_prefix("M_")
        .or_else(|| material.strip_prefix("MI_"))?;
    if name.is_empty() || name.contains(['/', '\\', ':']) {
        return None;
    }
    let base_color = |key: &str| images::local_file(model, &format!("T_{key}_BC.png")).ok();
    let base = base_color(name).or_else(|| {
        let absolute = std::path::absolute(model).ok()?;
        let folder = absolute.parent()?.file_name()?.to_str()?;
        let (piece, slot) = name.rsplit_once('_')?;
        let collection = piece.get(..folder.len())?;
        if slot.is_empty() || !collection.eq_ignore_ascii_case(folder) {
            return None;
        }
        let suffix = piece[folder.len()..].chars().next()?;
        if suffix != '_' && !suffix.is_uppercase() {
            return None;
        }
        base_color(&format!("{collection}_{slot}"))
    })?;
    // Keep companions in the same directory and set as the chosen base color.
    let stem = base.file_stem()?.to_str()?.strip_suffix("_BC")?;
    let normal = base.with_file_name(format!("{stem}_N.png"));
    let orm = base.with_file_name(format!("{stem}_ORM.png"));
    Some(LocalSet {
        base: add(base),
        normal: normal.is_file().then(|| add(normal)),
        orm: orm.is_file().then(|| add(orm)),
    })
}

fn set_orm(maps: &mut [Option<Map>], slot: Map) {
    for (id, channel) in [(AO, 0), (ROUGH, 1), (METAL, 2)] {
        maps[id] = Some(Map { channel, ..slot });
    }
}

fn read_material(m: &fb::Material, images: &[ImageInfo], local: Option<LocalSet>) -> Material {
    let p = &m.pbr;
    let mut maps = [None; CHANNELS.len()];
    maps[COLOR] = map(&p.base_color).or_else(|| map(&m.fbx.diffuse_color));
    maps[NORMAL] = map(&p.normal_map).or_else(|| map(&m.fbx.normal_map));
    maps[ROUGH] = map(&p.roughness);
    maps[METAL] = map(&p.metalness);
    maps[AO] = map(&p.ambient_occlusion);
    maps[EMISSION] = map(&p.emission_color);
    maps[OPACITY] = map(&p.opacity);
    // FBX exporters also attach packed maps through custom properties.
    for entry in &m.textures {
        let Some(slot) = texture(&entry.texture) else {
            continue;
        };
        let prop = entry
            .material_prop
            .to_lowercase()
            .replace(['_', ' ', '.'], "");
        let name = entry.texture.element.name.to_lowercase();
        if prop.contains("occlusionroughnessmetallic") || prop == "orm" || name.ends_with("_orm") {
            set_orm(&mut maps, slot);
        } else if prop.contains("metallicroughness") {
            maps[ROUGH] = Some(Map { channel: 1, ..slot });
            maps[METAL] = Some(Map { channel: 2, ..slot });
        } else if prop.contains("basecolor") || prop == "diffusecolor" {
            maps[COLOR] = Some(slot);
        } else if prop.contains("normalmap") {
            maps[NORMAL] = Some(slot);
        } else if prop == "roughness" {
            maps[ROUGH] = Some(slot);
        } else if matches!(prop.as_str(), "metalness" | "metallic") {
            maps[METAL] = Some(slot);
        } else if prop == "opacity" || prop == "transparentcolor" {
            maps[OPACITY] = Some(slot);
        }
    }
    let mut base = color(&p.base_color, Vec3::ONE) * factor(&p.base_factor, 1.);
    if let Some(set) = local {
        // The unbound FBX preview color is usually gray.
        if images[set.base].width > 0 {
            base = Vec3::ONE;
        }
        maps[COLOR] = Some(Map::new(set.base));
        maps[NORMAL] = set.normal.map(Map::new);
        if let Some(orm) = set.orm {
            set_orm(&mut maps, Map::new(orm));
        }
    }
    let base_tex = maps[COLOR].and_then(|b| images.get(b.image));
    let cutout = base_tex.is_some_and(|im| im.transparent);
    if cutout && maps[OPACITY].is_some_and(|a| Some(a.image) == maps[COLOR].map(|b| b.image)) {
        maps[OPACITY] = None;
    }
    let opacity = factor(&p.opacity, 1.).clamp(0., 1.);
    Material {
        name: label(&m.element.name, "Material", m.element.typed_id as usize),
        base: base.extend(opacity),
        roughness: if maps[ROUGH].is_some() {
            1.
        } else {
            factor(&p.roughness, 0.65)
        },
        metallic: if maps[METAL].is_some() {
            1.
        } else {
            factor(&p.metalness, 0.)
        },
        emissive: color(
            &p.emission_color,
            if maps[EMISSION].is_some() {
                Vec3::ONE
            } else {
                Vec3::ZERO
            },
        ) * factor(&p.emission_factor, 1.),
        alpha: if opacity < 0.999 {
            Alpha::Blend
        } else if cutout || maps[OPACITY].is_some() {
            Alpha::Mask(0.38)
        } else {
            Alpha::Opaque
        },
        unlit: m.features.unlit.enabled,
        double_sided: true,
        maps,
        ..Default::default()
    }
}

fn uv(attr: &fb::VertexVec2, i: usize) -> Vec2 {
    if !attr.exists {
        return Vec2::ZERO;
    }
    let v = attr[i];
    Vec2::new(v.x as f32, 1. - v.y as f32)
}
fn attr_index(indices: &[u32], i: usize) -> u32 {
    indices.get(i).copied().unwrap_or(0)
}

fn read_mesh(src: &fb::Scene, node: &fb::Node, mesh: &fb::Mesh, scene: &mut Scene) -> Result<bool> {
    if mesh.num_triangles == 0 {
        return Ok(false);
    }
    let mesh_id = scene.meshes.len();
    let skin = mesh.skin_deformers.first();
    let native = !mesh.blend_deformers.is_empty()
        || skin.is_some_and(|s| {
            matches!(
                s.skinning_method,
                fb::SkinningMethod::DualQuaternion | fb::SkinningMethod::BlendedDqLinear
            )
        });
    let mut bindings = Vec::new();
    if let Some(skin) = skin.filter(|_| !native) {
        bindings.reserve(mesh.num_vertices);
        for v in &skin.vertices {
            let start = v.weight_begin as usize;
            let weights = skin
                .weights
                .as_ref()
                .get(start..start + v.num_weights as usize)
                .context("Invalid skin weights")?;
            bindings.push(scene.add_weights(weights.iter().filter_map(|w| {
                let cluster = &skin.clusters[w.cluster_index as usize];
                cluster
                    .bone_node
                    .as_ref()
                    .map(|_| (cluster.element.typed_id as usize, w.weight as f32))
            })));
        }
    }
    let uv1 = mesh.uv_sets.get(1).map(|uv| &uv.vertex_uv);
    let mut tmp = Vec::<u32>::new();
    let mut triangles = 0;
    for part in &mesh.material_parts {
        if part.num_triangles == 0 {
            continue;
        }
        let mat_id = node
            .materials
            .get(part.index as usize)
            .or_else(|| mesh.materials.get(part.index as usize))
            .map(|m| m.element.typed_id as usize)
            .unwrap_or(src.materials.len());
        let mut section = Section {
            mesh: mesh_id,
            material: mat_id,
            ..Default::default()
        };
        section.indices.reserve(part.num_triangles * 3);
        let mut lookup = HashMap::with_capacity(mesh.num_vertices.min(part.num_triangles * 3));
        for &face_id in &part.face_indices {
            let face = mesh.faces[face_id as usize];
            if face.num_indices < 3 {
                continue;
            }
            let n = if face.num_indices == 3 {
                tmp.clear();
                tmp.extend(face.index_begin..face.index_begin + 3);
                3
            } else {
                tmp.resize((face.num_indices as usize - 2) * 3, 0);
                3 * fb::triangulate_face(&mut tmp, mesh, face) as usize
            };
            for &corner in &tmp[..n] {
                let i = corner as usize;
                let cp = mesh.vertex_indices[i];
                let key = [
                    cp,
                    attr_index(&mesh.vertex_normal.indices, i),
                    attr_index(&mesh.vertex_uv.indices, i),
                    uv1.map_or(0, |uv| attr_index(&uv.indices, i)),
                    attr_index(&mesh.vertex_color.indices, i),
                    attr_index(&mesh.vertex_tangent.indices, i),
                    attr_index(&mesh.vertex_bitangent.indices, i),
                ];
                let idx = *lookup.entry(key).or_insert_with(|| {
                    let n = if mesh.vertex_normal.exists {
                        vec3(mesh.vertex_normal[i])
                    } else {
                        Vec3::Y
                    };
                    let t = if mesh.vertex_tangent.exists && mesh.vertex_bitangent.exists {
                        let tangent = vec3(mesh.vertex_tangent[i]);
                        let b = vec3(mesh.vertex_bitangent[i]);
                        tangent.extend(-n.cross(tangent).dot(b).signum())
                    } else {
                        Vec4::ZERO
                    };
                    let a = uv(&mesh.vertex_uv, i);
                    let b = uv1.map_or(a, |v| uv(v, i));
                    let idx = section.vertices.len() as u32;
                    section.vertices.push(Vertex {
                        position: vec3(mesh.vertex_position[i]).to_array(),
                        normal: n.to_array(),
                        tangent: t.to_array(),
                        uv: [a.x, a.y, b.x, b.y],
                        color: if mesh.vertex_color.exists {
                            vec4(mesh.vertex_color[i]).to_array()
                        } else {
                            [1.; 4]
                        },
                        skin: bindings.get(cp as usize).copied().unwrap_or([0; 2]),
                    });
                    if native {
                        section.fbx_corners.push(corner);
                    }
                    idx
                });
                section.indices.push(idx);
            }
        }
        if !section.indices.is_empty() {
            triangles += section.indices.len() / 3;
            scene.sections.push(section);
        }
    }
    ensure!(
        triangles > 0,
        "Could not triangulate mesh {}.",
        node.element.name
    );
    scene.meshes.push(Mesh {
        name: label(&node.element.name, "Mesh", mesh_id),
        node: node.element.typed_id as usize,
        vertices: mesh.num_vertices,
        triangles,
        points: 0,
        uv_sets: mesh.uv_sets.len(),
        skinned: skin.is_some(),
        shapes: mesh.blend_deformers.iter().map(|d| d.channels.len()).sum(),
        visible: node.visible,
    });
    Ok(native)
}

// Pass material libraries explicitly so the same local-only texture lookup
// applies to OBJ and FBX. An OBJ may name several libraries on one line.
fn obj_libraries(path: &Path, data: &[u8], scene: &mut Scene) -> (Vec<PathBuf>, Vec<u8>) {
    let mut libraries = Vec::new();
    for line in data.split(|&v| v == b'\n') {
        let Some(tail) = line.trim_ascii_start().strip_prefix(b"mtllib") else {
            continue;
        };
        if !tail.first().is_some_and(u8::is_ascii_whitespace) {
            continue;
        }
        let text = String::from_utf8_lossy(tail);
        let name = text
            .split('#')
            .next()
            .unwrap_or("")
            .trim()
            .trim_matches('"');
        if let Ok(file) = images::local_file(path, name) {
            libraries.push(file);
        } else {
            for part in name.split_whitespace() {
                match images::local_file(path, part.trim_matches('"')) {
                    Ok(file) => libraries.push(file),
                    Err(_) => scene
                        .warnings
                        .push(format!("Missing material library · {part}")),
                }
            }
        }
    }
    if libraries.is_empty() && path.with_extension("mtl").is_file() {
        libraries.push(path.with_extension("mtl"));
    }
    let mut seen = std::collections::HashSet::new();
    libraries.retain(|p| seen.insert(p.clone()));
    let mut materials = Vec::new();
    for lib in &libraries {
        match std::fs::read(lib) {
            Ok(bytes) => {
                materials.extend_from_slice(&bytes);
                materials.push(b'\n');
            }
            Err(e) => scene.warnings.push(format!("{} · {e}", filename(lib))),
        }
    }
    (libraries, materials)
}

fn rig(src: &fb::Scene) -> Vec<RigNode> {
    src.nodes
        .iter()
        .map(|n| {
            RigNode::new(
                &n.element.name,
                n.parent.as_ref().map(|p| p.element.typed_id as usize),
                n.bone.is_some(),
                matrix(n.node_to_parent),
            )
        })
        .collect()
}

fn clips(src: &fb::Scene) -> Vec<Clip> {
    let rate = src.settings.frames_per_second;
    let fps = if rate.is_finite() && rate > 0. {
        rate
    } else {
        30.
    };
    src.anim_stacks
        .iter()
        .enumerate()
        .map(|(i, a)| {
            Clip::new(
                label(&a.element.name, "Animation", i),
                (a.time_end - a.time_begin).max(0.),
                fps,
            )
        })
        .collect()
}

pub(super) fn probe(path: &Path) -> Result<Candidate> {
    // Keep animation curves, but never decode a neighboring mesh or texture.
    let src = fb::load_file(
        path.to_str().context("Non-UTF-8 path")?,
        fb::LoadOpts {
            target_axes: fb::axes_right_handed_y_up(),
            target_unit_meters: 1.,
            file_format: fb::FileFormat::Fbx,
            ignore_geometry: true,
            ignore_embedded: true,
            ..Default::default()
        },
    )
    .map_err(error)?;
    if !src.meshes.is_empty() {
        return Ok(Candidate::Mesh(rig(&src)));
    }
    if src.anim_stacks.is_empty() {
        return Ok(Candidate::Other);
    }
    let clips = clips(&src);
    let rig = rig(&src);
    Ok(Candidate::bank(
        rig,
        clips,
        super::Motion::Fbx(Motion {
            scene: src,
            native_deform: false,
        }),
    ))
}

pub(super) fn read(path: &Path, data: &[u8], progress: Progress<'_>) -> Result<Model> {
    let is_obj = extension(path) == "obj";
    let mut scene = Scene::default();
    let (libraries, materials) = if is_obj {
        obj_libraries(path, data, &mut scene)
    } else {
        Default::default()
    };
    let src = fb::load_memory(
        data,
        fb::LoadOpts {
            target_axes: fb::axes_right_handed_y_up(),
            target_unit_meters: 1.,
            generate_missing_normals: true,
            normalize_normals: true,
            normalize_tangents: true,
            clean_skin_weights: true,
            use_blender_pbr_material: true,
            file_format: if is_obj {
                fb::FileFormat::Obj
            } else {
                fb::FileFormat::Fbx
            },
            obj_mtl_data: materials.as_slice().into(),
            obj_unit_meters: 1.,
            obj_axes: fb::axes_right_handed_y_up(),
            ..Default::default()
        },
    )
    .map_err(error)?;
    let format = if is_obj {
        "OBJ · Wavefront".into()
    } else {
        format!(
            "FBX {} · {}",
            src.metadata.version,
            if src.metadata.ascii {
                "ASCII"
            } else {
                "Binary"
            }
        )
    };
    let creator = src.metadata.creator.to_string();
    for w in &src.metadata.warnings {
        scene.warnings.push(w.description.to_string());
    }
    let mut native_deform = false;
    for n in &src.nodes {
        scene.nodes.push(Node {
            name: label(&n.element.name, "Node", scene.nodes.len()),
            parent: n.parent.as_ref().map(|p| p.element.typed_id as usize),
            bone: n.bone.is_some(),
        });
        if let Some(m) = &n.mesh {
            progress(
                "Preparing meshes",
                0.15 + 0.14 * scene.meshes.len() as f32 / src.meshes.len().max(1) as f32,
            );
            native_deform |= read_mesh(&src, n, m, &mut scene)?;
        }
    }
    let mut inputs: Vec<_> = src
        .texture_files
        .iter()
        .enumerate()
        .map(|(index, f)| {
            let path = if f.relative_filename.is_empty() {
                f.filename.as_ref()
            } else {
                f.relative_filename.as_ref()
            };
            let name = path.rsplit(['\\', '/']).next().unwrap_or("").to_string();
            let source = if f.content.is_empty() {
                images::Source::File(path, &libraries)
            } else {
                images::Source::Fbx(&src, index)
            };
            images::Input { name, source }
        })
        .collect();
    let uv_materials: HashSet<_> = scene
        .sections
        .iter()
        .filter(|s| !is_obj && scene.meshes[s.mesh].uv_sets > 0)
        .map(|s| s.material)
        .collect();
    let mut files = HashMap::new();
    let mut add = |file: PathBuf| {
        *files.entry(file.clone()).or_insert_with(|| {
            let index = inputs.len();
            inputs.push(images::Input {
                name: filename(&file),
                source: images::Source::Local(file),
            });
            index
        })
    };
    let local: Vec<_> = src
        .materials
        .iter()
        .enumerate()
        .map(|(i, m)| {
            if m.textures.is_empty() && uv_materials.contains(&i) {
                local_set(path, &m.element.name, &mut add)
            } else {
                None
            }
        })
        .collect();
    let pixels = images::load(path, inputs, &mut scene, progress);
    scene.materials = src
        .materials
        .iter()
        .zip(local)
        .map(|(m, set)| read_material(m, &scene.images, set))
        .collect();
    if scene
        .sections
        .iter()
        .any(|s| s.material == scene.materials.len())
    {
        scene.materials.push(Material {
            double_sided: true,
            ..Default::default()
        });
    }
    let clips = clips(&src);
    Ok(Model {
        path: path.into(),
        bytes: data.len() as u64,
        format,
        creator,
        scene: Arc::new(scene),
        clips,
        pixels,
        rest: Arc::default(),
        bounds: Bounds::default(),
        motion: super::Motion::Fbx(Motion {
            scene: src,
            native_deform,
        }),
    })
}
