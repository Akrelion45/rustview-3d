use super::*;
use glam::Vec2;
use std::collections::HashMap;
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
    anyhow::anyhow!("FBX – {e:?}")
}

#[test]
fn gpu_palette_matches_native_fbx_skinning() -> Result<()> {
    let path =
        std::env::var_os("RUSTVIEW_TEST_FBX").unwrap_or_else(|| "tests/fixtures/Flex.fbx".into());
    let model = Model::open(Path::new(&path), &|_, _| {})?;
    let super::Motion::Fbx(motion) = &model.motion else {
        unreachable!()
    };
    for i in 0..model.clips.len() {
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
                    .context("FBX-Mesh fehlt in der Pose")?;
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

fn read_material(m: &fb::Material, images: &[ImageInfo]) -> Material {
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
        let Some(mut slot) = texture(&entry.texture) else {
            continue;
        };
        let prop = entry
            .material_prop
            .to_lowercase()
            .replace(['_', ' ', '.'], "");
        let name = entry.texture.element.name.to_lowercase();
        if prop.contains("occlusionroughnessmetallic") || prop == "orm" || name.ends_with("_orm") {
            for (id, component) in [(AO, 0), (ROUGH, 1), (METAL, 2)] {
                slot.channel = component;
                maps[id] = Some(slot);
            }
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
    let base_tex = maps[COLOR].and_then(|b| images.get(b.image));
    let cutout = base_tex.is_some_and(|im| im.transparent);
    if cutout && maps[OPACITY].is_some_and(|a| Some(a.image) == maps[COLOR].map(|b| b.image)) {
        maps[OPACITY] = None;
    }
    let opacity = factor(&p.opacity, 1.).clamp(0., 1.);
    let base = color(&p.base_color, Vec3::ONE) * factor(&p.base_factor, 1.);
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
                .context("Ungültige Knochengewichte")?;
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
        "Mesh {} konnte nicht trianguliert werden.",
        node.element.name
    );
    scene.meshes.push(Mesh {
        name: label(&node.element.name, "Mesh", mesh_id),
        node: node.element.typed_id as usize,
        vertices: mesh.num_vertices,
        triangles,
        uv_sets: mesh.uv_sets.len(),
        skinned: skin.is_some(),
        shapes: mesh.blend_deformers.iter().map(|d| d.channels.len()).sum(),
        visible: node.visible,
    });
    Ok(native)
}

pub(super) fn read(path: &Path, data: &[u8], progress: Progress<'_>) -> Result<Model> {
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
            file_format: fb::FileFormat::Fbx,
            ..Default::default()
        },
    )
    .map_err(error)?;
    let format = format!(
        "FBX {} · {}",
        src.metadata.version,
        if src.metadata.ascii {
            "ASCII"
        } else {
            "Binär"
        }
    );
    let creator = src.metadata.creator.to_string();
    let mut scene = Scene::default();
    for w in &src.metadata.warnings {
        scene.warnings.push(w.description.to_string());
    }
    let mut native_deform = false;
    for n in &src.nodes {
        scene.nodes.push(Node {
            name: label(&n.element.name, "Knoten", scene.nodes.len()),
            parent: n.parent.as_ref().map(|p| p.element.typed_id as usize),
            bone: n.bone.is_some(),
        });
        if let Some(m) = &n.mesh {
            progress(
                "Meshes aufbereiten",
                0.15 + 0.14 * scene.meshes.len() as f32 / src.meshes.len().max(1) as f32,
            );
            native_deform |= read_mesh(&src, n, m, &mut scene)?;
        }
    }
    let inputs = src
        .texture_files
        .iter()
        .map(|f| {
            let path = if f.relative_filename.is_empty() {
                f.filename.as_ref()
            } else {
                f.relative_filename.as_ref()
            };
            let name = path.rsplit(['\\', '/']).next().unwrap_or("").to_string();
            let source = if f.content.is_empty() {
                images::Source::File(path)
            } else {
                images::Source::Bytes(&f.content)
            };
            images::Input { name, source }
        })
        .collect();
    let pixels = images::load(path, inputs, &mut scene, progress);
    scene.materials = src
        .materials
        .iter()
        .map(|m| read_material(m, &scene.images))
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
    let rate = src.settings.frames_per_second;
    let clips = src
        .anim_stacks
        .iter()
        .enumerate()
        .map(|(i, a)| Clip {
            name: label(&a.element.name, "Animation", i),
            duration: (a.time_end - a.time_begin).max(0.),
            fps: if rate.is_finite() && rate > 0. {
                rate
            } else {
                30.
            },
        })
        .collect();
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
