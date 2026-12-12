//! Import STL triangle soups and PLY meshes or point clouds in viewer space.
use super::*;
use ply_rs_bw::{
    parser::{Parser, Reader},
    ply::{Encoding, Property, PropertyAccess, PropertyAccessResult},
};
use std::io::Cursor;

pub(super) fn read(path: &Path, data: &[u8], progress: Progress<'_>) -> Result<Model> {
    progress("Reading geometry", 0.15);
    let (format, part, uv_sets) = match extension(path).as_str() {
        "stl" => stl(data).context("Could not read STL")?,
        "ply" => ply(data).context("Could not read PLY")?,
        _ => unreachable!(),
    };
    let name = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let mut scene = Scene::default();
    let alpha = if part.vertices.iter().any(|v| v.color[3] < 1.) {
        Alpha::Blend
    } else {
        Alpha::Opaque
    };
    scene.materials.push(Material {
        // A neutral preview material keeps the facets of an uncolored STL readable.
        base: if extension(path) == "stl" {
            Vec4::new(0.38, 0.43, 0.5, 1.)
        } else {
            Vec4::ONE
        },
        double_sided: true,
        alpha,
        unlit: part.point_cloud,
        ..Default::default()
    });
    scene.nodes.push(Node {
        name: name.clone(),
        parent: None,
        bone: false,
    });
    scene.meshes.push(Mesh {
        name,
        node: 0,
        vertices: part.vertices.len(),
        triangles: part.triangles(),
        points: part.points(),
        uv_sets,
        skinned: false,
        shapes: 0,
        visible: true,
    });
    scene.sections.push(part);
    Ok(Model {
        path: path.into(),
        bytes: data.len() as u64,
        format: format.into(),
        creator: String::new(),
        scene: Arc::new(scene),
        clips: vec![],
        pixels: vec![],
        rest: Arc::default(),
        bounds: Bounds::default(),
        motion: Motion::Static,
    })
}

fn stl(data: &[u8]) -> Result<(&'static str, Section, usize)> {
    // A binary STL can also start with "solid". Its count and size take precedence.
    let binary_size = data.get(80..84).map(|b| {
        let count = u32::from_le_bytes(b.try_into().unwrap()) as u64;
        84 + 50 * count
    });
    let ascii = data
        .strip_prefix(b"\xef\xbb\xbf")
        .unwrap_or(data)
        .trim_ascii_start();
    let normalized;
    let binary = binary_size == Some(data.len() as u64)
        || !ascii.starts_with(b"solid")
        || ascii.contains(&0);
    let data = if binary {
        ensure!(
            binary_size == Some(data.len() as u64),
            "Invalid binary STL size or triangle count."
        );
        data
    } else {
        // stl_io reads a single named solid. Keep unnamed and subsequent solids
        // in one mesh instead of silently stopping at the first endsolid.
        let mut open = false;
        let mut body = Vec::with_capacity(ascii.len());
        body.extend_from_slice(b"solid mesh\n");
        for line in ascii.split(|&b| b == b'\n') {
            let line = line.trim_ascii();
            let keyword = line
                .split(u8::is_ascii_whitespace)
                .next()
                .unwrap_or_default();
            match keyword {
                b"solid" if !open => open = true,
                b"endsolid" if open => open = false,
                b"" => (),
                b"solid" | b"endsolid" => bail!("Unexpected STL solid boundary."),
                _ => {
                    ensure!(open, "STL facet outside solid.");
                    body.extend_from_slice(line);
                    body.push(b'\n');
                }
            }
        }
        ensure!(!open, "Missing endsolid.");
        body.extend_from_slice(b"endsolid mesh\n");
        normalized = body;
        &normalized
    };
    let mut cursor = Cursor::new(data);
    let mut vertices = Vec::new();
    let convert = |[x, y, z]: [f32; 3]| Vec3::new(x, z, -y);
    for triangle in stl_io::create_stl_reader(&mut cursor)? {
        let face = triangle?;
        // STL has no unit metadata. Use millimeters and Z-up, as on a print bed.
        let points = face.vertices.map(|v| convert(v.0) * 0.001);
        let mut normal = convert(face.normal.0).normalize_or_zero();
        if normal == Vec3::ZERO {
            normal = (points[1] - points[0])
                .cross(points[2] - points[0])
                .normalize_or_zero();
        }
        vertices.extend(points.map(|v| Vertex {
            position: v.to_array(),
            normal: normal.to_array(),
            color: [1.; 4],
            ..Vertex::zeroed()
        }));
    }
    ensure!(!vertices.is_empty(), "No STL triangles found.");
    let indices = (0..u32::try_from(vertices.len())?).collect();
    let format = if binary {
        "STL · Binary · mm"
    } else {
        "STL · ASCII · mm"
    };
    Ok((
        format,
        Section {
            vertices,
            indices,
            ..Default::default()
        },
        0,
    ))
}

impl PropertyAccess for Vertex {
    fn new() -> Self {
        Self {
            color: [1.; 4],
            position: [f32::NAN; 3],
            ..Self::zeroed()
        }
    }
    fn set_property(&mut self, key: &str, p: Property) -> PropertyAccessResult {
        use Property::*;
        let (x, range) = match p {
            Float(v) => (v, 1.),
            Double(v) => (v as f32, 1.),
            UChar(v) => (v as f32, 255.),
            UShort(v) => (v as f32, 65535.),
            Char(v) => (v as f32, 127.),
            Short(v) => (v as f32, 32767.),
            Int(v) => (v as f32, 255.),
            UInt(v) => (v as f32, 255.),
            _ => return PropertyAccessResult::Ignored,
        };
        let channel = || (x / range).clamp(0., 1.);
        match key {
            "x" => self.position[0] = x,
            "y" => self.position[1] = x,
            "z" => self.position[2] = x,
            "nx" => self.normal[0] = x,
            "ny" => self.normal[1] = x,
            "nz" => self.normal[2] = x,
            "s" | "u" | "texture_u" => self.uv[0] = x,
            "t" | "v" | "texture_v" => self.uv[1] = 1. - x,
            "red" | "r" | "diffuse_red" => self.color[0] = channel().powf(2.2),
            "green" | "g" | "diffuse_green" => self.color[1] = channel().powf(2.2),
            "blue" | "b" | "diffuse_blue" => self.color[2] = channel().powf(2.2),
            "alpha" | "a" => self.color[3] = channel(),
            _ => return PropertyAccessResult::Ignored,
        }
        PropertyAccessResult::Set
    }
}

struct Face(Vec<u32>);
impl PropertyAccess for Face {
    fn new() -> Self {
        Self(Vec::new())
    }
    fn set_property(&mut self, key: &str, p: Property) -> PropertyAccessResult {
        use Property::*;
        if !matches!(key, "vertex_indices" | "vertex_index") {
            return PropertyAccessResult::Ignored;
        }
        self.0 = match p {
            ListUInt(v) => v,
            ListInt(v) => v.into_iter().map(|x| x as u32).collect(),
            ListUChar(v) => v.into_iter().map(u32::from).collect(),
            ListUShort(v) => v.into_iter().map(u32::from).collect(),
            ListShort(v) => v.into_iter().map(|x| x as u32).collect(),
            ListChar(v) => v.into_iter().map(|x| x as u32).collect(),
            _ => return PropertyAccessResult::UnsupportedType,
        };
        PropertyAccessResult::Set
    }
}

struct Skip;
impl PropertyAccess for Skip {
    fn new() -> Self {
        Self
    }
}

fn ply(data: &[u8]) -> Result<(&'static str, Section, usize)> {
    let parser = Parser::<Vertex>::new();
    let mut reader = Reader::new(Cursor::new(data));
    let header = parser.read_header(&mut reader)?;
    let format = match header.encoding {
        Encoding::Ascii => "PLY · ASCII",
        Encoding::BinaryLittleEndian => "PLY · Binary LE",
        Encoding::BinaryBigEndian => "PLY · Binary BE",
    };
    let mut vertices = Vec::new();
    let mut faces = Vec::new();
    let mut uv_sets = 0;
    for (name, def) in &header.elements {
        ensure!(def.count <= data.len(), "Invalid PLY element count.");
        match name.as_str() {
            "vertex" => {
                vertices = parser.read_payload_for_element(&mut reader, def, &header)?;
                uv_sets = usize::from(
                    ["s", "u", "texture_u"]
                        .iter()
                        .any(|k| def.properties.contains_key(*k)),
                );
            }
            "face" => {
                faces = Parser::<Face>::new().read_payload_for_element(&mut reader, def, &header)?
            }
            _ => {
                Parser::<Skip>::new().read_payload_for_element(&mut reader, def, &header)?;
            }
        }
    }
    ensure!(!vertices.is_empty(), "Missing PLY vertices.");
    ensure!(
        vertices.iter().all(|v| Vec3::from(v.position).is_finite()),
        "PLY requires finite x, y and z coordinates."
    );
    let point_cloud = faces.is_empty();
    let indices = if point_cloud {
        (0..u32::try_from(vertices.len())?).collect()
    } else {
        triangulate(&vertices, faces)?
    };
    Ok((
        format,
        Section {
            vertices,
            indices,
            point_cloud,
            ..Default::default()
        },
        uv_sets,
    ))
}

fn triangulate(vertices: &[Vertex], faces: Vec<Face>) -> Result<Vec<u32>> {
    let mut earcut = earcut::Earcut::<f64>::new();
    let mut ring = Vec::new();
    let mut projected = Vec::new();
    let mut triangles = Vec::<usize>::new();
    let mut indices = Vec::with_capacity(faces.len() * 3);
    for Face(face) in faces {
        ensure!(
            face.len() >= 3 && face.iter().all(|&i| (i as usize) < vertices.len()),
            "Invalid PLY face indices."
        );
        if face.len() == 3 {
            indices.extend_from_slice(&face);
            continue;
        }
        // Project each polygon onto its own plane. A fan would fill holes
        // across concave corners and would fail for faces parallel to YZ.
        ring.clear();
        ring.extend(
            face.iter()
                .map(|&i| vertices[i as usize].position.map(f64::from)),
        );
        ensure!(
            earcut::utils3d::project3d_to_2d(&ring, ring.len(), &mut projected),
            "Degenerate PLY polygon."
        );
        earcut.earcut_slice(&projected, &[], &mut triangles);
        ensure!(!triangles.is_empty(), "Could not triangulate PLY polygon.");
        indices.extend(triangles.iter().map(|&i| face[i]));
    }
    Ok(indices)
}
