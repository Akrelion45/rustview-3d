mod buffers;
mod motion;
pub(super) use motion::Motion;

use super::companions::{Candidate, RigNode};
use super::*;
use ::gltf as g;
use g::accessor::{DataType, Item, Iter};
use g::mesh::{Mode, Semantic};
use glam::Vec2;

fn texture(t: g::Texture<'_>, uv_set: u32) -> Map {
    use g::texture::{MagFilter, WrappingMode};
    let mut m = Map::new(t.source().index());
    let sampler = t.sampler();
    m.nearest = matches!(sampler.mag_filter(), Some(MagFilter::Nearest));
    m.wrap = [sampler.wrap_s(), sampler.wrap_t()].map(|w| match w {
        WrappingMode::MirroredRepeat => Wrap::Mirror,
        WrappingMode::ClampToEdge => Wrap::Clamp,
        WrappingMode::Repeat => Wrap::Repeat,
    });
    m.uv_set = uv_set;
    m
}
fn map(t: g::texture::Info<'_>) -> Map {
    let mut m = texture(t.texture(), t.tex_coord());
    if let Some(tr) = t.texture_transform() {
        m.transform = Mat3::from_scale_angle_translation(
            tr.scale().into(),
            tr.rotation(),
            tr.offset().into(),
        );
        m.uv_set = tr.tex_coord().unwrap_or(m.uv_set);
    }
    m
}
fn extra_map(texture_ref: g::Texture<'_>, uv: u32, transform: Option<&Value>) -> Map {
    let mut m = texture(texture_ref, uv);
    if let Some(t) = transform {
        let v2 = |k: &str, default: f32| {
            Vec2::new(
                t[k][0].as_f64().map_or(default, |x| x as f32),
                t[k][1].as_f64().map_or(default, |x| x as f32),
            )
        };
        m.transform = Mat3::from_scale_angle_translation(
            v2("scale", 1.),
            t["rotation"].as_f64().unwrap_or(0.) as f32,
            v2("offset", 0.),
        );
        m.uv_set = t["texCoord"].as_u64().map_or(uv, |v| v as u32);
    }
    m
}

fn read_material(m: g::Material<'_>) -> Material {
    use g::material::AlphaMode;
    let p = m.pbr_metallic_roughness();
    let mut maps = [None; CHANNELS.len()];
    let mut base = p.base_color_factor().into();
    let mut metallic = p.metallic_factor();
    let mut roughness = p.roughness_factor();
    maps[COLOR] = p.base_color_texture().map(map);
    if let Some(spec) = m.pbr_specular_glossiness() {
        base = spec.diffuse_factor().into();
        maps[COLOR] = spec.diffuse_texture().map(map);
        roughness = 1. - spec.glossiness_factor();
        metallic = 0.;
    }
    if let Some(orm) = p.metallic_roughness_texture().map(map) {
        maps[ROUGH] = Some(Map { channel: 1, ..orm });
        maps[METAL] = Some(Map { channel: 2, ..orm });
    }
    maps[NORMAL] = m.normal_texture().map(|t| {
        extra_map(
            t.texture(),
            t.tex_coord(),
            t.extension_value("KHR_texture_transform"),
        )
    });
    maps[AO] = m.occlusion_texture().map(|t| {
        extra_map(
            t.texture(),
            t.tex_coord(),
            t.extension_value("KHR_texture_transform"),
        )
    });
    maps[EMISSION] = m.emissive_texture().map(map);
    Material {
        name: label(m.name().unwrap_or(""), "Material", m.index().unwrap_or(0)),
        base,
        metallic,
        roughness,
        normal_scale: m.normal_texture().map_or(1., |t| t.scale()),
        occlusion: m.occlusion_texture().map_or(1., |t| t.strength()),
        emissive: Vec3::from(m.emissive_factor()) * m.emissive_strength().unwrap_or(1.),
        alpha: match m.alpha_mode() {
            AlphaMode::Blend => Alpha::Blend,
            AlphaMode::Mask => Alpha::Mask(m.alpha_cutoff().unwrap_or(0.5)),
            AlphaMode::Opaque => Alpha::Opaque,
        },
        double_sided: m.double_sided(),
        unlit: m.unlit(),
        maps,
    }
}

fn triangulate(mode: Mode, indices: Vec<u32>) -> Result<Vec<u32>> {
    ensure!(indices.len() >= 3, "Too few indices.");
    if mode == Mode::Triangles {
        ensure!(indices.len().is_multiple_of(3), "Incomplete triangles.");
        return Ok(indices);
    }
    let mut out = Vec::with_capacity((indices.len() - 2) * 3);
    for i in 2..indices.len() {
        let c = indices[i];
        let b = indices[i - 1];
        let a = if mode == Mode::TriangleFan {
            indices[0]
        } else {
            indices[i - 2]
        };
        if a == b || b == c || c == a {
            continue;
        }
        if mode == Mode::TriangleStrip && i % 2 != 0 {
            out.extend([b, a, c])
        } else {
            out.extend([a, b, c])
        }
    }
    Ok(out)
}

// KHR_mesh_quantization also permits integer positions, signed UVs and
// normalized normals, tangents and morph deltas. Keep gltf-rs responsible
// for sparse accessors and interleaving, converting only the actual values.
fn vectors<'a, const N: usize>(
    accessor: g::Accessor<'_>,
    buffers: &'a [Vec<u8>],
) -> Result<Box<dyn ExactSizeIterator<Item = [f32; N]> + 'a>>
where
    [f32; N]: Item,
    [i8; N]: Item,
    [u8; N]: Item,
    [i16; N]: Item,
    [u16; N]: Item,
{
    ensure!(
        accessor.dimensions().multiplicity() == N,
        "Incorrect vector size."
    );
    let data = |b: g::Buffer<'_>| buffers.get(b.index()).map(Vec::as_slice);
    let norm = accessor.normalized();
    macro_rules! integer {
        ($ty:ty) => {{
            let values = Iter::<[$ty; N]>::new(accessor, data).context("Invalid integer data")?;
            Box::new(values.map(move |v| {
                v.map(|x| {
                    if norm {
                        (x as f32 / <$ty>::MAX as f32).max(-1.)
                    } else {
                        x as f32
                    }
                })
            }))
        }};
    }
    Ok(match accessor.data_type() {
        DataType::F32 => {
            Box::new(Iter::<[f32; N]>::new(accessor, data).context("Invalid vector data")?)
        }
        DataType::I8 => integer!(i8),
        DataType::U8 => integer!(u8),
        DataType::I16 => integer!(i16),
        DataType::U16 => integer!(u16),
        _ => bail!("Unsupported vertex attribute type."),
    })
}

fn flat_normals(vertices: &mut [Vertex]) {
    for tri in vertices.chunks_exact_mut(3) {
        let a = Vec3::from(tri[0].position);
        let normal = (Vec3::from(tri[1].position) - a)
            .cross(Vec3::from(tri[2].position) - a)
            .normalize_or_zero();
        for v in tri {
            v.normal = normal.to_array();
        }
    }
}

fn read_mesh(
    n: &g::Node<'_>,
    mesh: g::Mesh<'_>,
    buffers: &[Vec<u8>],
    scene: &mut Scene,
    motion: &Motion,
) -> Result<()> {
    let mesh_id = scene.meshes.len();
    let mut meta = Mesh {
        name: label(
            mesh.name().or_else(|| n.name()).unwrap_or(""),
            "Mesh",
            mesh_id,
        ),
        node: n.index(),
        vertices: 0,
        triangles: 0,
        points: 0,
        skinned: n.skin().is_some(),
        uv_sets: 0,
        shapes: 0,
        visible: true,
    };
    for p in mesh.primitives() {
        if !matches!(
            p.mode(),
            Mode::Triangles | Mode::TriangleFan | Mode::TriangleStrip | Mode::Points
        ) {
            scene
                .warnings
                .push(format!("{} · Skipped line primitives", meta.name));
            continue;
        }
        let reader = p.reader(|b| buffers.get(b.index()).map(Vec::as_slice));
        let positions = vectors::<3>(
            p.get(&Semantic::Positions)
                .context("Missing POSITION attribute.")?,
            buffers,
        )?;
        let mut vertices: Vec<_> = positions
            .map(|v| Vertex {
                position: v,
                color: [1.; 4],
                ..Vertex::zeroed()
            })
            .collect();
        let indices = if p.indices().is_some() {
            reader
                .read_indices()
                .context("Missing indices")?
                .into_u32()
                .collect()
        } else {
            (0..vertices.len() as u32).collect()
        };
        let point_cloud = p.mode() == Mode::Points;
        let mut indices = if point_cloud {
            indices
        } else {
            triangulate(p.mode(), indices)?
        };
        ensure!(
            indices.iter().all(|&i| (i as usize) < vertices.len()),
            "Mesh {} contains invalid indices.",
            meta.name
        );
        let normals = p.get(&Semantic::Normals);
        let has_normals = normals.is_some();
        if let Some(accessor) = normals {
            let normals = vectors::<3>(accessor, buffers)?;
            ensure!(normals.len() == vertices.len(), "Incomplete normals.");
            for (v, a) in vertices.iter_mut().zip(normals) {
                v.normal = a;
            }
        }
        if let Some(accessor) = p.get(&Semantic::Tangents) {
            let tangents = vectors::<4>(accessor, buffers)?;
            ensure!(tangents.len() == vertices.len(), "Incomplete tangents.");
            for (v, a) in vertices.iter_mut().zip(tangents) {
                v.tangent = a;
            }
        }
        if let Some(colors) = reader.read_colors(0) {
            for (v, a) in vertices.iter_mut().zip(colors.into_rgba_f32()) {
                v.color = a;
            }
        }
        for set in 0..2 {
            if let Some(accessor) = p.get(&Semantic::TexCoords(set)) {
                let coords = vectors::<2>(accessor, buffers)?;
                ensure!(coords.len() == vertices.len(), "Incomplete UVs.");
                meta.uv_sets = meta.uv_sets.max(set as usize + 1);
                for (v, a) in vertices.iter_mut().zip(coords) {
                    let i = 2 * set as usize;
                    v.uv[i..i + 2].copy_from_slice(&a);
                }
            }
        }
        if let Some(skin) = n.skin() {
            let joints = &motion.skins[skin.index()];
            let mut sets = Vec::new();
            for set in 0.. {
                let Some(ids) = reader.read_joints(set) else {
                    break;
                };
                let weights = reader.read_weights(set).context("Missing joint weights")?;
                let data = ids.into_u16().zip(weights.into_f32()).collect::<Vec<_>>();
                ensure!(data.len() == vertices.len(), "Incomplete skin data.");
                sets.push(data);
            }
            ensure!(!sets.is_empty(), "Missing JOINTS_0 on a skinned mesh.");
            for (k, v) in vertices.iter_mut().enumerate() {
                let mut weights = Vec::with_capacity(sets.len() * 4);
                for s in &sets {
                    for (id, w) in s[k].0.into_iter().zip(s[k].1) {
                        if w > 0. {
                            ensure!((id as usize) < joints.len(), "Invalid joint reference.");
                            weights.push((joints.start + id as usize, w));
                        }
                    }
                }
                v.skin = scene.add_weights(weights);
            }
        }
        let mut shapes = Vec::new();
        for target in p.morph_targets() {
            let deltas = |accessor: Option<g::Accessor<'_>>| -> Result<Vec<Vec3>> {
                if let Some(a) = accessor {
                    Ok(vectors::<3>(a, buffers)?.map(Vec3::from).collect())
                } else {
                    Ok(Vec::new())
                }
            };
            let shape = Shape {
                positions: deltas(target.positions())?,
                normals: deltas(target.normals())?,
                tangents: deltas(target.tangents())?,
            };
            for a in [&shape.positions, &shape.normals, &shape.tangents] {
                ensure!(
                    a.is_empty() || a.len() == vertices.len(),
                    "Incomplete morph target."
                );
            }
            shapes.push(shape);
        }
        meta.shapes = meta.shapes.max(shapes.len());
        meta.vertices += vertices.len();
        if point_cloud {
            meta.points += indices.len();
        } else {
            meta.triangles += indices.len() / 3;
        }
        // glTF specifies flat shading when no vertex normals are given.
        if !has_normals && !point_cloud {
            vertices = indices.iter().map(|&i| vertices[i as usize]).collect();
            flat_normals(&mut vertices);
            for shape in &mut shapes {
                for a in [
                    &mut shape.positions,
                    &mut shape.normals,
                    &mut shape.tangents,
                ] {
                    if !a.is_empty() {
                        *a = indices.iter().map(|&i| a[i as usize]).collect();
                    }
                }
            }
            indices = (0..vertices.len() as u32).collect();
        }
        let material = p.material().index().unwrap_or(scene.materials.len());
        if !indices.is_empty() {
            scene.sections.push(Section {
                mesh: mesh_id,
                material,
                point_cloud,
                flat_normals: !has_normals && !point_cloud,
                vertices,
                indices,
                shapes,
                ..Default::default()
            });
        }
    }
    if scene.sections.last().is_some_and(|s| s.mesh == mesh_id) {
        scene.meshes.push(meta)
    }
    Ok(())
}

fn rig(doc: &g::Document) -> Result<Vec<RigNode>> {
    let mut nodes: Vec<_> = doc
        .nodes()
        .map(|n| {
            RigNode::new(
                n.name().unwrap_or(""),
                None,
                false,
                Mat4::from_cols_array_2d(&n.transform().matrix()),
            )
        })
        .collect();
    for (i, n) in doc.as_json().nodes.iter().enumerate() {
        for child in n.children.iter().flatten() {
            let node = nodes
                .get_mut(child.value())
                .context("Invalid child node.")?;
            ensure!(
                node.parent.replace(i).is_none(),
                "Node has more than one parent."
            );
        }
    }
    for skin in &doc.as_json().skins {
        for joint in &skin.joints {
            nodes
                .get_mut(joint.value())
                .context("Invalid joint node.")?
                .bone = true;
        }
    }
    Ok(nodes)
}

pub(super) fn probe(path: &Path) -> Result<Candidate> {
    use std::io::{BufRead, BufReader, Read};
    // Read the JSON chunk first, without pulling the binary payload or
    // external buffers of unrelated models into memory.
    let mut reader = BufReader::new(std::fs::File::open(path)?);
    let root: g::json::Root = if reader.fill_buf()?.starts_with(b"glTF") {
        let mut header = [0u8; 20];
        reader.read_exact(&mut header)?;
        ensure!(
            header[4..8] == 2u32.to_le_bytes() && &header[16..20] == b"JSON",
            "Invalid GLB header."
        );
        let len = u32::from_le_bytes(header[12..16].try_into().unwrap());
        serde_json::from_reader(reader.take(u64::from(len)))?
    } else {
        serde_json::from_reader(reader)?
    };
    if !root.meshes.is_empty() {
        let doc = g::Document::from_json_without_validation(root);
        return Ok(Candidate::Mesh(rig(&doc)?));
    }
    if root.animations.is_empty() {
        return Ok(Candidate::Other);
    }
    drop(root);
    let (doc, buffers) = buffers::read(path, &std::fs::read(path)?)?;
    validate(&doc, &buffers)?;
    let (mut motion, clips) = Motion::read(&doc, &buffers, &mut Scene::default())?;
    Ok(Candidate::bank(
        std::mem::take(&mut motion.rig),
        clips,
        super::Motion::Gltf(motion),
    ))
}

fn validate(doc: &g::Document, buffers: &[Vec<u8>]) -> Result<()> {
    for view in doc.views() {
        ensure!(
            view.offset().saturating_add(view.length()) <= buffers[view.buffer().index()].len(),
            "Buffer view {} lies outside the file.",
            view.index()
        );
    }
    for accessor in doc.accessors() {
        ensure!(accessor.count() > 0, "Empty accessor.");
        if let Some(sparse) = accessor.sparse() {
            let count = sparse.count();
            let indices = sparse.indices();
            let values = sparse.values();
            let width = indices.index_type().size();
            let fits = |offset: usize, size: usize, view: g::buffer::View<'_>| {
                view.stride().is_none()
                    && offset.saturating_add(count.saturating_mul(size)) <= view.length()
            };
            ensure!(
                count > 0
                    && count <= accessor.count()
                    && accessor.count().saturating_mul(accessor.size()) <= 2 * 1024 * 1024 * 1024
                    && fits(indices.offset(), width, indices.view())
                    && fits(values.offset(), accessor.size(), values.view()),
                "Incomplete sparse accessor {}.",
                accessor.index()
            );
            let v = indices.view();
            let begin = v.offset() + indices.offset();
            let mut last = None;
            for entry in
                buffers[v.buffer().index()][begin..begin + count * width].chunks_exact(width)
            {
                let mut raw = [0; 4];
                raw[..width].copy_from_slice(entry);
                let idx = u32::from_le_bytes(raw) as usize;
                ensure!(
                    idx < accessor.count() && last.is_none_or(|i| i < idx),
                    "Invalid sparse index in accessor {}.",
                    accessor.index()
                );
                last = Some(idx);
            }
        }
        if let Some(v) = accessor.view() {
            let stride = v.stride().unwrap_or(accessor.size());
            ensure!(
                stride >= accessor.size()
                    && accessor
                        .offset()
                        .saturating_add(stride.saturating_mul(accessor.count() - 1))
                        .saturating_add(accessor.size())
                        <= v.length(),
                "Invalid accessor {}.",
                accessor.index()
            );
        }
    }
    Ok(())
}

pub(super) fn read(path: &Path, data: &[u8], progress: Progress<'_>) -> Result<Model> {
    let (doc, buffers) = buffers::read(path, data).context("Invalid or unsupported glTF file")?;
    let creator = doc.as_json().asset.generator.clone().unwrap_or_default();
    let format = format!(
        "{} · glTF {}",
        extension(path).to_uppercase(),
        doc.as_json().asset.version
    );
    validate(&doc, &buffers)?;
    progress("Reading animations", 0.14);
    let mut scene = Scene::default();
    let (motion, clips) = Motion::read(&doc, &buffers, &mut scene)?;
    if doc.meshes().len() == 0 && doc.skins().len() == 0 && !clips.is_empty() {
        // Mesh-free glTF animation exports can omit the skin declaration.
        motion.mark_animated_nodes(&mut scene);
    }
    scene.materials = doc.materials().map(read_material).collect();
    if scene
        .materials
        .iter()
        .any(|m| m.maps.iter().flatten().any(|s| s.uv_set > 1))
    {
        scene
            .warnings
            .push("Only the first two UV sets are displayed.".into());
    }
    let mut active = vec![true; doc.nodes().len()];
    if let Some(selected) = doc.default_scene().or_else(|| doc.scenes().next()) {
        active.fill(false);
        let mut stack = selected.nodes().collect::<Vec<_>>();
        while let Some(node) = stack.pop() {
            if !active[node.index()] {
                active[node.index()] = true;
                stack.extend(node.children());
            }
        }
        if doc.scenes().len() > 1 {
            scene.warnings.push("Showing the default scene.".into());
        }
    }
    progress("Preparing meshes", 0.24);
    for n in doc.nodes().filter(|n| active[n.index()]) {
        if let Some(mesh) = n.mesh() {
            read_mesh(&n, mesh, &buffers, &mut scene, &motion)?;
        }
    }
    if scene
        .sections
        .iter()
        .any(|s| s.material == scene.materials.len())
    {
        scene.materials.push(Material {
            metallic: 1.,
            roughness: 1.,
            ..Default::default()
        });
    }
    let inputs = doc
        .images()
        .map(|im| {
            let mut name = im.name().unwrap_or("").to_string();
            let source = match im.source() {
                g::image::Source::View { view, .. } => {
                    let bytes = &buffers[view.buffer().index()]
                        [view.offset()..view.offset() + view.length()];
                    images::Source::Bytes(bytes)
                }
                g::image::Source::Uri { uri, .. } => {
                    if name.is_empty() && !uri.starts_with("data:") {
                        let filename = uri.rsplit(['/', '\\']).next().unwrap_or("");
                        name = percent_encoding::percent_decode_str(filename)
                            .decode_utf8_lossy()
                            .into_owned();
                    }
                    images::Source::Uri(uri)
                }
            };
            images::Input {
                name: label(&name, "Texture", im.index()),
                source,
            }
        })
        .collect();
    let pixels = images::load(path, inputs, &mut scene, progress);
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
        motion: super::Motion::Gltf(motion),
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strip_and_fan() {
        assert_eq!(
            triangulate(Mode::TriangleStrip, vec![0, 1, 2, 3]).unwrap(),
            [0, 1, 2, 2, 1, 3]
        );
        assert_eq!(
            triangulate(Mode::TriangleFan, vec![0, 1, 2, 3]).unwrap(),
            [0, 1, 2, 0, 2, 3]
        );
        assert!(triangulate(Mode::Triangles, vec![1, 2, 3, 4]).is_err());
    }
}
