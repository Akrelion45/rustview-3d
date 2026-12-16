use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};

fn check_static_flex(path: &str) -> Result<Model> {
    let m = Model::open(Path::new(path), &|_, _| {})?;
    let reference: std::collections::BTreeMap<String, [[f32; 3]; 2]> =
        serde_json::from_str(FLEX_BOUNDS)?;
    let [lo, hi] = reference["Bend_15"];
    assert_eq!(m.scene.triangles(), 2800);
    assert!(m.clips.is_empty() && m.scene.bones() == 0);
    assert!(
        m.bounds.min.abs_diff_eq(lo.into(), 1e-5),
        "{path} {:?}",
        m.bounds
    );
    assert!(
        m.bounds.max.abs_diff_eq(hi.into(), 1e-5),
        "{path} {:?}",
        m.bounds
    );
    assert!(m.scene.warnings.is_empty(), "{:?}", m.scene.warnings);
    Ok(m)
}

#[test]
fn stl_and_ply_match_the_exported_pose() -> Result<()> {
    let stl = check_static_flex("tests/fixtures/static/Flex.stl")?;
    assert_eq!(stl.scene.vertices(), 8400);
    let ply = check_static_flex("tests/fixtures/static/Flex.ply")?;
    assert_eq!(ply.scene.vertices(), 1508);
    assert!(
        ply.scene.sections[0]
            .vertices
            .iter()
            .any(|v| v.color[1] > 0.4 && v.color[0] < 0.1)
    );
    Ok(())
}

#[test]
fn ascii_stl_supplies_facet_normals_and_converts_mm_to_meters() -> Result<()> {
    let data = b"solid plane\nfacet normal 0 0 0\nouter loop\n vertex 0 0 0\n vertex 1000 0 0\n vertex 0 1000 0\nendloop\nendfacet\nendsolid plane\n";
    let m = static_mesh::read(Path::new("x.stl"), data, &|_, _| {})?;
    let v = &m.scene.sections[0].vertices;
    assert_eq!(v[0].normal, Vec3::Y.to_array());
    assert_eq!(v[2].position, Vec3::NEG_Z.to_array());
    Ok(())
}

#[test]
fn stl_reads_all_solids_and_rejects_truncation() -> Result<()> {
    let facet = "facet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\n";
    let data = format!("\u{feff} solid\n{facet}endsolid\nsolid next\n{facet}endsolid next\n");
    let parse = |bytes: &[u8]| static_mesh::read(Path::new("x.stl"), bytes, &|_, _| {});
    assert_eq!(parse(data.as_bytes())?.scene.triangles(), 2);
    assert!(parse(format!("solid test\n{facet}").as_bytes()).is_err());
    let mut binary = vec![0; 134];
    binary[..6].copy_from_slice(b"solid ");
    binary[80] = 1;
    assert!(parse(&binary)?.format.contains("Binary"));
    assert!(parse(&binary[..133]).is_err());
    Ok(())
}

#[test]
fn big_endian_ply_triangulates_concave_vertical_polygon() -> Result<()> {
    let mut bytes = b"ply\nformat binary_big_endian 1.0\nelement vertex 5\nproperty float x\nproperty float y\nproperty float z\nelement face 1\nproperty list uchar int vertex_indices\nend_header\n".to_vec();
    for [y, z] in [[0., 0.], [2., 0.], [2., 2.], [1., 0.5], [0., 2.]] {
        for value in [3_f32, y, z] {
            bytes.extend(value.to_be_bytes());
        }
    }
    bytes.push(5);
    for i in 0i32..5 {
        bytes.extend(i.to_be_bytes());
    }
    let parse = |bytes: &[u8]| static_mesh::read(Path::new("x.ply"), bytes, &|_, _| {});
    let m = parse(&bytes)?;
    let section = &m.scene.sections[0];
    assert_eq!(section.triangles(), 3);
    let position = |i: u32| Vec3::from(section.vertices[i as usize].position);
    let mut area = 0.;
    for t in section.indices.chunks_exact(3) {
        let a = position(t[0]);
        let cross = (position(t[1]) - a).cross(position(t[2]) - a);
        assert!(cross.x > 0., "Winding flipped");
        area += cross.length() / 2.;
    }
    assert_eq!(area, 2.5);
    *bytes.last_mut().unwrap() = 5;
    assert!(parse(&bytes).is_err());
    Ok(())
}

#[test]
fn ply_point_cloud_preserves_colors_without_inventing_faces() -> Result<()> {
    let data = b"ply\nformat ascii 1.0\nelement vertex 3\nproperty float x\nproperty float y\nproperty float z\nproperty uchar red\nproperty uchar green\nproperty uchar blue\nend_header\n0 0 0 255 0 0\n1 0 0 0 255 0\n0 1 0 0 0 255\n";
    let m = static_mesh::read(Path::new("x.ply"), data, &|_, _| {})?;
    assert_eq!(m.scene.points(), 3);
    assert_eq!(m.scene.triangles(), 0);
    assert_eq!(m.scene.sections[0].vertices[1].color, [0., 1., 0., 1.]);
    Ok(())
}

#[test]
fn picking_a_point_prioritizes_pointer_distance_then_depth() -> Result<()> {
    let data = b"ply\nformat ascii 1.0\nelement vertex 3\nproperty float x\nproperty float y\nproperty float z\nend_header\n0.005 0 1\n0 0 -1\n0 0 0\n";
    let m = static_mesh::read(Path::new("x.ply"), data, &|_, _| {})?;
    let pose = m.sample_inner(None, 0.)?;
    for ortho in [false, true] {
        let camera = crate::camera::Camera {
            yaw: 0.,
            pitch: 0.,
            ortho,
            ..Default::default()
        };
        let pick = |pos| camera.pick(pos, &m.scene, &pose, |_| true);
        assert_eq!(pick(glam::Vec2::ZERO), Some((Vec3::ZERO, 0)));
        assert!(pick(glam::Vec2::ONE).is_none());
    }
    Ok(())
}

#[test]
fn obj_loads_wavefront_materials_and_triangulates_quads() -> Result<()> {
    let m = check_static_flex("tests/fixtures/static/Flex.obj")?;
    assert_eq!(m.scene.materials.len(), 4);
    let aqua = m
        .scene
        .materials
        .iter()
        .find(|mat| mat.name == "M_Aqua")
        .unwrap();
    assert!(
        aqua.base
            .abs_diff_eq(Vec4::new(0.026, 0.55, 0.48, 1.), 1e-5),
        "{:?}",
        aqua.base
    );
    assert_eq!(m.scene.meshes[0].uv_sets, 1);
    Ok(())
}

#[test]
fn directory_scan_is_sorted_non_recursive_and_links_meshes_to_materials() -> Result<()> {
    let (report, failed) = scan_dir(Path::new("tests/fixtures"))?;
    assert_eq!(failed, 0);
    assert_eq!(report["summary"]["loaded"], 2);
    assert_eq!(report["models"][0]["file"], "Flex.fbx");
    assert_eq!(report["models"][1]["file"], "Flex.glb");
    for model in report["models"].as_array().unwrap() {
        assert_eq!(model["counts"]["animations"], 2);
        assert_eq!(model["counts"]["missing_images"], 0);
        let primitives = model["primitives"].as_array().unwrap();
        let triangles: u64 = primitives
            .iter()
            .map(|p| p["triangles"].as_u64().unwrap())
            .sum();
        assert_eq!(triangles, 2800);
        for p in primitives {
            assert_eq!(p["mesh"], 0);
            assert!(p["material"].as_u64().unwrap() < 4);
        }
    }
    Ok(())
}

#[test]
fn ascii_fbx_without_material_triangulates_a_quad() -> Result<()> {
    let data = br#"; FBX 7.4.0 project file
FBXHeaderExtension:  {
    FBXHeaderVersion: 1003
    FBXVersion: 7400
}
Objects:  {
    Geometry: 1, "Geometry::Quad", "Mesh" {
        Vertices: *12 { a: 0,0,0,100,0,0,100,100,0,0,100,0 }
        PolygonVertexIndex: *4 { a: 0,1,2,-4 }
    }
    Model: 2, "Model::Quad", "Mesh" { Version: 232 }
}
Connections:  {
    C: "OO",1,2
    C: "OO",2,0
}
"#;
    let m = fbx::read(Path::new("quad.fbx"), data, &|_, _| {})?;
    assert!(m.format.contains("ASCII"));
    assert_eq!(m.scene.vertices(), 4);
    assert_eq!(m.scene.triangles(), 2);
    assert_eq!(m.scene.materials.len(), 1);
    let bounds = m.sample_inner(None, 0.)?.bounds(&m.scene, |_| true);
    assert!(bounds.size().abs_diff_eq(Vec3::new(1., 1., 0.), 1e-5));
    Ok(())
}

const FBX_SLOTS: &str = r#"; FBX 7.4.0 project file
FBXHeaderExtension:  {
    FBXHeaderVersion: 1003
    FBXVersion: 7400
}
Objects:  {
    Geometry: 1, "Geometry::Quad", "Mesh" {
        Vertices: *12 { a: 0,0,0,100,0,0,100,100,0,0,100,0 }
        PolygonVertexIndex: *6 { a: 0,1,-3,0,2,-4 }
        LayerElementUV: 0 {
            MappingInformationType: "ByPolygonVertex"
            ReferenceInformationType: "Direct"
            UV: *12 { a: 0,0,1,0,1,1,0,0,1,1,0,1 }
        }
        LayerElementMaterial: 0 {
            MappingInformationType: "ByPolygon"
            ReferenceInformationType: "IndexToDirect"
            Materials: *2 { a: 0,1 }
        }
    }
    Model: 2, "Model::Coat", "Mesh" { Version: 232 }
    Material: 3, "Material::M_OakCoat_Trim", "" { Version: 102 }
    Material: 4, "Material::MI_OakBelt_Trim", "" { Version: 102 }
}
Connections:  {
    C: "OO",1,2
    C: "OO",2,0
    C: "OO",3,2
    C: "OO",4,2
}
"#;

#[test]
fn fbx_slots_share_local_textures_and_prefer_an_exact_set() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let folder = temp.path().join("Oak");
    let textures = folder.join("Textures");
    std::fs::create_dir_all(&textures)?;
    let path = folder.join("SK_OakCoat.fbx");
    let load = || fbx::read(&path, FBX_SLOTS.as_bytes(), &|_, _| {});
    let png = image::RgbaImage::from_pixel(2, 2, image::Rgba([10, 20, 30, 0]));
    for role in ["BC", "N", "ORM"] {
        png.save(textures.join(format!("T_Oak_Trim_{role}.png")))?;
    }
    let m = load()?;
    assert_eq!(m.scene.loaded_images(), 3);
    assert_eq!(m.scene.materials.len(), 2);
    for mat in &m.scene.materials {
        assert!(matches!(mat.alpha, Alpha::Mask(_)));
        assert_eq!(mat.base, Vec4::ONE);
        assert_eq!((mat.roughness, mat.metallic), (1., 1.));
        assert_eq!(mat.maps[COLOR].unwrap().image, 0);
        assert_eq!(mat.maps[NORMAL].unwrap().image, 1);
        for (id, channel) in [(AO, 0), (ROUGH, 1), (METAL, 2)] {
            let map = mat.maps[id].unwrap();
            assert_eq!((map.image, map.channel), (2, channel));
        }
    }
    png.save(textures.join("T_OakCoat_Trim_BC.png"))?;
    let m = load()?;
    let coat = &m.scene.materials[0];
    assert_eq!(
        m.scene.images[coat.maps[COLOR].unwrap().image].name,
        "T_OakCoat_Trim_BC.png"
    );
    assert!(coat.maps[NORMAL].is_none() && coat.maps[METAL].is_none());
    assert_eq!(m.scene.loaded_images(), 4);
    Ok(())
}

#[test]
fn fbx_does_not_guess_from_unrelated_sets_or_replace_explicit_links() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let folder = temp.path().join("Oak");
    std::fs::create_dir(&folder)?;
    let path = folder.join("SK_OakCoat.fbx");
    let load = |data: &str| fbx::read(&path, data.as_bytes(), &|_, _| {});
    let png = image::RgbaImage::new(1, 1);
    png.save(folder.join("T_Pine_Trim_BC.png"))?;
    png.save(folder.join("T_Oak_Trim_N.png"))?;
    assert!(load(FBX_SLOTS)?.scene.images.is_empty());
    png.save(folder.join("T_OakCoat_Trim_BC.png"))?;
    let linked = FBX_SLOTS
        .replace(
            "Objects:  {",
            r#"Objects:  {
    Texture: 5, "Texture::Authored", "" {
        FileName: "authored.png"
        RelativeFilename: "authored.png"
    }"#,
        )
        .replace(
            "Connections:  {",
            r#"Connections:  {
    C: "OP",5,3,"DiffuseColor""#,
        );
    let m = load(&linked)?;
    assert_eq!(m.scene.images.len(), 1);
    assert_eq!(m.scene.images[0].name, "authored.png");
    assert_eq!(m.scene.loaded_images(), 0);
    assert_eq!(m.scene.warnings.len(), 1);
    Ok(())
}

fn triangle() -> Value {
    // Three padded i8 positions, a sparse morph of vertex 2, and two
    // keyframes. Accessor 2 doubles as the linearly increasing weights.
    let mut data = vec![
        128, 0, 0, 0, 127, 0, 0, 0, 0, 127, 0, 0, 2, 0, 0, 0, 0, 0, 127, 0,
    ];
    data.extend_from_slice(&0f32.to_le_bytes());
    data.extend_from_slice(&1f32.to_le_bytes());
    json!({
        "asset":{"version":"2.0"},
        "extensionsUsed":["KHR_mesh_quantization"],"extensionsRequired":["KHR_mesh_quantization"],
        "buffers":[{"uri":format!("data:application/octet-stream;base64,{}", STANDARD.encode(&data)),"byteLength":data.len()}],
        "bufferViews":[
            {"buffer":0,"byteLength":12,"byteStride":4},
            {"buffer":0,"byteOffset":12,"byteLength":1},
            {"buffer":0,"byteOffset":16,"byteLength":3},
            {"buffer":0,"byteOffset":20,"byteLength":8}
        ],
        "accessors":[
            {"bufferView":0,"type":"VEC3","componentType":5120,"normalized":true,"count":3,"min":[-128,0,0],"max":[127,127,0]},
            {"type":"VEC3","componentType":5120,"normalized":true,"count":3,"min":[0,0,0],"max":[0,0,127],
                "sparse":{"count":1,"indices":{"bufferView":1,"componentType":5121},"values":{"bufferView":2}}},
            {"bufferView":3,"type":"SCALAR","componentType":5126,"count":2,"min":[0],"max":[1]}
        ],
        "meshes":[{"primitives":[{"attributes":{"POSITION":0},"targets":[{"POSITION":1}]}]}],
        "nodes":[{"mesh":0,"scale":[2,2,2]}],"scenes":[{"nodes":[0]}],
        "animations":[{"samplers":[{"input":2,"output":2}],"channels":[{"sampler":0,"target":{"node":0,"path":"weights"}}]}]
    })
}

fn read_json(root: &Value) -> Result<Model> {
    gltf::read(
        Path::new("triangle.gltf"),
        &serde_json::to_vec(root)?,
        &|_, _| {},
    )
}

#[test]
fn shared_buffers_count_source_vertices_but_only_frame_referenced_geometry() -> Result<()> {
    let mut data = Vec::new();
    let positions = [
        [-1_f32, 0., 0.],
        [1., 0., 0.],
        [0., 2., 0.],
        [0., 1., 1.],
        [300., 300., 300.],
    ];
    for v in positions.into_iter().chain([[0., 0., 1.]; 5]) {
        for component in v {
            data.extend(component.to_le_bytes());
        }
    }
    data.extend([0, 1, 2, 3]);
    let root = json!({
        "asset":{"version":"2.0"},
        "buffers":[{"uri":format!("data:application/octet-stream;base64,{}", STANDARD.encode(&data)),"byteLength":data.len()}],
        "bufferViews":[
            {"buffer":0,"byteLength":60}, {"buffer":0,"byteOffset":60,"byteLength":60},
            {"buffer":0,"byteOffset":120,"byteLength":4}
        ],
        "accessors":[
            {"bufferView":0,"type":"VEC3","componentType":5126,"count":5,"min":[-1,0,0],"max":[300,300,300]},
            {"bufferView":1,"type":"VEC3","componentType":5126,"count":5},
            {"bufferView":2,"type":"SCALAR","componentType":5121,"count":3},
            {"bufferView":2,"byteOffset":3,"type":"SCALAR","componentType":5121,"count":1}
        ],
        "meshes":[{"primitives":[
            {"attributes":{"POSITION":0,"NORMAL":1},"indices":2},
            {"attributes":{"POSITION":0},"indices":3,"mode":0}
        ]}],
        "nodes":[{"mesh":0}],"scenes":[{"nodes":[0]}]
    });
    let m = read_json(&root)?;
    let report = m.report();
    assert_eq!(report["meshes"][0]["points"], 1);
    assert_eq!(report["meshes"][0]["triangles"], 1);
    assert_eq!(report["meshes"][0]["vertices"], 10);
    let pose = m.sample_inner(None, 0.)?;
    let scene = &m.scene;
    let bounds = pose.bounds(scene, |_| true);
    assert_eq!(bounds.min, Vec3::new(-1., 0., 0.));
    assert_eq!(bounds.max, Vec3::new(1., 2., 1.));
    assert_eq!(pose.bounds(scene, |part| !part.point_cloud).max.z, 0.);
    let mut camera = crate::camera::Camera::default();
    camera.reset(bounds);
    let mut framing = crate::camera::Framing::new(&camera);
    framing.include(scene, &pose, 1, |_| true);
    framing.apply(&mut camera);
    assert!(camera.distance < 10.);
    Ok(())
}

#[test]
fn gltf_animated_points_stay_points() -> Result<()> {
    let mut root = triangle();
    root["meshes"][0]["primitives"][0]["mode"] = json!(0);
    let m = read_json(&root)?;
    assert_eq!(m.scene.points(), 3);
    assert_eq!(m.scene.triangles(), 0);
    let pose = m.sample(Some(0), 0.5)?;
    assert_eq!(pose.bounds(&m.scene, |_| true).max, Vec3::new(2., 2., 1.));
    Ok(())
}

#[test]
fn sparse_quantized_morph_updates_positions_and_flat_normals() -> Result<()> {
    let m = read_json(&triangle())?;
    assert_eq!(m.scene.meshes[0].shapes, 1);
    let pose = m.sample(Some(0), 0.5)?;
    let bounds = pose.bounds(&m.scene, |_| true);
    assert_eq!(bounds.min, Vec3::new(-2., 0., 0.));
    assert_eq!(bounds.max, Vec3::new(2., 2., 1.));
    let normal = Vec3::from(pose.vertices(&m.scene, 0)[0].normal);
    assert!(normal.abs_diff_eq(Vec3::new(0., -0.5, 1.).normalize(), 1e-5));
    Ok(())
}

#[test]
fn webp_and_missing_image_are_reported_separately() -> Result<()> {
    use image::ImageEncoder;
    let mut bytes = vec![];
    image::codecs::webp::WebPEncoder::new_lossless(&mut bytes).write_image(
        &[20, 40, 60, 127],
        1,
        1,
        image::ExtendedColorType::Rgba8,
    )?;
    let mut root = triangle();
    for key in ["extensionsUsed", "extensionsRequired"] {
        root[key]
            .as_array_mut()
            .unwrap()
            .push(json!("EXT_texture_webp"));
    }
    root["images"] = json!([{"uri":format!("data:image/webp;base64,{}",STANDARD.encode(bytes))},
                            {"uri":"missing-test-image%20Caf%C3%A9-9e349e0.png"}]);
    root["textures"] = json!([{"extensions":{"EXT_texture_webp":{"source":0}}},{"source":1}]);
    root["materials"] = json!([{"pbrMetallicRoughness":{"baseColorTexture":{"index":0}},"normalTexture":{"index":1}}]);
    root["meshes"][0]["primitives"][0]["material"] = json!(0);
    let m = read_json(&root)?;
    assert_eq!(m.scene.materials[0].maps[COLOR].unwrap().image, 0);
    assert_eq!(m.scene.loaded_images(), 1);
    assert!(m.scene.images[0].embedded && m.scene.images[0].transparent);
    assert_eq!(m.scene.warnings.len(), 1);
    assert_eq!(
        m.scene.images[1].name,
        "missing-test-image Café-9e349e0.png"
    );
    assert!(m.scene.warnings[0].contains("missing-test-image Café"));
    Ok(())
}

#[test]
fn malformed_ranges_and_unknown_required_extensions_are_rejected() {
    let mut root = triangle();
    root["accessors"][1]["sparse"]["count"] = json!(2);
    assert!(read_json(&root).is_err());
    let mut root = triangle();
    root["bufferViews"][2]["byteOffset"] = json!(28);
    assert!(read_json(&root).is_err());
    let mut root = triangle();
    root["extensionsRequired"] = json!(["TEST_unsupported"]);
    let err = read_json(&root).err().unwrap();
    assert!(format!("{err:#}").contains("TEST_unsupported"));
}

#[test]
fn animated_glb_matches_blender_at_ten_frames() -> Result<()> {
    check_flex("tests/fixtures/Flex.glb", FLEX_BOUNDS)
}

#[test]
fn gltf_with_external_buffer_and_escaped_path_matches_blender() -> Result<()> {
    check_flex("tests/fixtures/external/Flex.gltf", FLEX_BOUNDS)
}

#[test]
fn gltf_and_glb_share_separate_animations_with_or_without_declared_skin() -> Result<()> {
    use ::gltf::binary::Glb;
    let bytes = std::fs::read("tests/fixtures/Flex.glb")?;
    let glb = Glb::from_slice(&bytes)?;
    let root: Value = serde_json::from_slice(&glb.json)?;
    let embedded = Model::open(Path::new("tests/fixtures/Flex.glb"), &|_, _| {})?;
    for (mesh_ext, clip_ext, skin) in [("glb", "gltf", false), ("gltf", "glb", true)] {
        let temp = tempfile::tempdir()?;
        let dir = temp.path();
        let save = |path: &Path, mut doc: Value| -> Result<()> {
            if extension(path) == "glb" {
                let mut file = glb.clone();
                file.json = serde_json::to_vec(&doc)?.into();
                std::fs::write(path, file.to_vec()?)?;
            } else {
                doc["buffers"][0]["uri"] = json!("shared%20bytes.bin");
                std::fs::write(dir.join("shared bytes.bin"), glb.bin.as_ref().unwrap())?;
                std::fs::write(path, serde_json::to_vec(&doc)?)?;
            }
            Ok(())
        };
        let mesh = dir.join(format!("Figure.{mesh_ext}"));
        let clips = dir.join(format!("01.{clip_ext}"));
        let mut model = root.clone();
        let mut bank = root.clone();
        model["animations"].as_array_mut().unwrap().remove(1);
        bank["animations"].as_array_mut().unwrap().remove(0);
        bank.as_object_mut().unwrap().remove("meshes");
        bank["nodes"][6] = json!({"name":"Unused"});
        if !skin {
            bank.as_object_mut().unwrap().remove("skins");
        }
        bank["nodes"][4]["name"] = json!("other:Link_1");
        save(&mesh, model)?;
        save(&clips, bank.clone())?;
        let linked = Model::open(dir, &|_, _| {})?;
        assert_eq!(linked.path, mesh);
        assert_eq!(linked.clips.len(), 2);
        assert!(linked.clips[0].source_file().is_none());
        assert_eq!(
            linked.clips[1].source_file(),
            Some(filename(&clips).as_str())
        );
        assert_eq!(linked.clips[1].name, "Orbit");
        for i in 0..2 {
            for frame in 0..=60 {
                let seconds = frame as f64 / 30.;
                let sample = linked.sample(Some(i), seconds)?;
                let expected = embedded.sample(Some(i), seconds)?;
                assert_eq!(
                    sample.joints, expected.joints,
                    "Mismatch at clip {i}, frame {frame}"
                );
            }
        }
        let alone = Model::open(&clips, &|_, _| {})?;
        assert!(alone.scene.meshes.is_empty() && alone.scene.bones() >= 6);
        let (report, failed) = scan_dir(dir)?;
        assert_eq!(failed, 0);
        assert_eq!(report["models"][1]["counts"]["linked_animations"], 1);
        bank["nodes"][4]["translation"] = json!([0., 2., 0.]);
        save(&clips, bank)?;
        let changed = Model::open(&mesh, &|_, _| {})?;
        assert_eq!(changed.clips.len(), 1);
    }
    Ok(())
}

#[test]
fn animated_fbx_matches_blender_at_ten_frames() -> Result<()> {
    check_flex("tests/fixtures/Flex.fbx", FLEX_BOUNDS)
}

#[test]
fn separate_fbx_takes_drive_the_original_mesh_and_match_blender() -> Result<()> {
    let path = "tests/fixtures/linked/Display.fbx";
    check_flex(path, FLEX_BOUNDS)?;
    let m = Model::open(Path::new(path), &|_, _| {})?;
    assert_eq!(m.clips[0].name, "Bend");
    assert_eq!(m.clips[1].name, "Orbit");
    assert_eq!(m.clips[0].source_file(), Some("Motion bank.fbx"));
    assert_eq!(m.clip_index("Flex_Rig|Orbit")?, 1);
    assert_eq!(m.clip_index("orbit")?, 1);
    assert_eq!(m.clip_index("1")?, 1);
    let report = m.report();
    assert_eq!(report["counts"]["embedded_animations"], 0);
    assert_eq!(report["counts"]["linked_animations"], 2);
    assert_eq!(report["animations"][1]["original_name"], "Flex_Rig|Orbit");
    assert_eq!(m.scene.meshes.len(), 1);
    assert_eq!(m.scene.materials.len(), 4);
    assert!(Arc::ptr_eq(&m.sample(None, 1.)?, &m.rest));
    let (dir, failed) = scan_dir(Path::new("tests/fixtures/linked"))?;
    assert_eq!(failed, 0);
    assert_eq!(dir["models"][0], report);
    assert_eq!(dir["models"][1]["counts"]["meshes"], 0);
    assert_eq!(dir["models"][1]["counts"]["embedded_animations"], 2);
    assert_eq!(dir["models"][1]["counts"]["linked_animations"], 0);
    Ok(())
}

#[test]
fn animation_discovery_handles_renames_subfolders_and_ambiguous_rigs() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let folders = dir.join("aNimAtions");
    std::fs::create_dir(&folders)?;
    let mesh = dir.join("Creature_Azure.fbx");
    let other = dir.join("M_Copper.fbx");
    let motions = folders.join("Strange name.FBX");
    std::fs::copy("tests/fixtures/linked/Display.fbx", &mesh)?;
    std::fs::copy("tests/fixtures/linked/Motion bank.fbx", &motions)?;
    std::fs::write(dir.join("A_Azure.fbx"), b"broken file")?;
    let open = |p: &Path| Model::open(p, &|_, _| {});
    let first = open(&mesh)?;
    assert_eq!(first.clips.len(), 2);
    assert_eq!(
        first.clips[0].source_file(),
        Some("aNimAtions/Strange name.FBX")
    );
    // Both meshes have exactly the same armature. No filename hints means
    // neither should automatically claim this file.
    std::fs::copy(&mesh, &other)?;
    assert!(open(&mesh)?.clips.is_empty());
    assert!(open(&other)?.clips.is_empty());
    std::fs::rename(&motions, folders.join("flight_Azure_take.fbx"))?;
    assert_eq!(open(&mesh)?.clips.len(), 2);
    assert!(open(&other)?.clips.is_empty());
    let (report, failures) = scan_dir(dir)?;
    assert_eq!(failures, 1); // The broken sibling is reported on its own.
    assert_eq!(report["models"][1]["counts"]["linked_animations"], 2);
    assert_eq!(report["models"][2]["counts"]["linked_animations"], 0);
    // An ordinary animated model is never an animation bank.
    std::fs::copy("tests/fixtures/Flex.fbx", dir.join("X_Copper.fbx"))?;
    assert!(open(&other)?.clips.is_empty());
    Ok(())
}

#[test]
fn repeated_take_names_keep_their_distinct_source_paths() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let folder = temp.path();
    let subdir = folder.join("AcTiOnS");
    std::fs::create_dir(&subdir)?;
    let mesh = folder.join("Body.fbx");
    std::fs::copy("tests/fixtures/linked/Display.fbx", &mesh)?;
    for file in [folder.join("01.fbx"), subdir.join("Motion.臺灣.FbX")] {
        std::fs::copy("tests/fixtures/linked/Motion bank.fbx", file)?;
    }
    let model = Model::open(&mesh, &|_, _| {})?;
    assert_eq!(model.clips.len(), 4);
    for (i, clip) in model.clips.iter().enumerate() {
        assert_eq!(model.clip_index(&clip.name)?, i);
        assert_eq!(clip.original_name(), model.clips[i % 2].original_name());
        let file = if i < 2 {
            "01.fbx"
        } else {
            "AcTiOnS/Motion.臺灣.FbX"
        };
        assert_eq!(clip.source_file(), Some(file));
    }
    Ok(())
}

#[test]
fn folder_opens_mesh_even_when_animation_sorts_first() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let folder = temp.path();
    let bank = folder.join("01.Fbx");
    let mesh = folder.join("02.fbx");
    std::fs::copy("tests/fixtures/linked/Motion bank.fbx", &bank)?;
    let open = |p: &Path| Model::open(p, &|_, _| {});
    assert!(open(folder)?.scene.meshes.is_empty());
    std::fs::copy("tests/fixtures/linked/Display.fbx", &mesh)?;
    let loaded = open(folder)?;
    assert_eq!(loaded.path, mesh);
    assert_eq!(loaded.clips[0].source_file(), Some("01.Fbx"));
    #[cfg(windows)]
    assert_eq!(open(&folder.join("02.FBX"))?.clips.len(), 2);
    assert!(open(&bank)?.scene.meshes.is_empty());
    Ok(())
}

// Local asset QA can supply an independent map of clip names to per-frame
// [minimum, maximum] bounds in viewer coordinates, including the final key.
#[test]
#[ignore = "requires a local model and per-frame Blender measurements"]
fn compare_linked_frames_to_local_reference() -> Result<()> {
    let file = std::env::var("RUSTVIEW_TEST_LINKED_MODEL")?;
    let reference = std::env::var("RUSTVIEW_TEST_LINKED_BOUNDS")?;
    let data: std::collections::BTreeMap<String, Vec<[[f32; 3]; 2]>> =
        serde_json::from_slice(&std::fs::read(reference)?)?;
    let m = Model::open(Path::new(&file), &|_, _| {})?;
    assert_eq!(m.clips.len(), data.len());
    assert!(!m.clips.is_empty() && m.scene.warnings.is_empty());
    let mut total = 0;
    for (i, c) in m.clips.iter().enumerate() {
        assert!(c.link.is_some());
        let samples = &data[&c.name];
        assert_eq!(samples.len(), (c.duration * c.fps).round() as usize + 1);
        let mut worst = 0f32;
        for (frame, &[lo, hi]) in samples.iter().enumerate() {
            let b = m
                .sample(Some(i), frame as f64 / c.fps)?
                .bounds(&m.scene, |_| true);
            assert!(b.valid());
            worst = worst
                .max(b.min.distance(lo.into()))
                .max(b.max.distance(hi.into()));
        }
        println!(
            "{} · {} frames · max error {worst:.8} m",
            c.name,
            samples.len()
        );
        assert!(worst < 0.00001);
        total += samples.len();
    }
    println!("{total} frames checked");
    Ok(())
}

#[test]
fn draco_matches_blender() -> Result<()> {
    check_flex(
        "tests/fixtures/compressed/Flex-Draco.glb",
        include_str!("../../tests/fixtures/compressed/Flex-Draco.bounds.json"),
    )
}

#[test]
fn meshopt_matches_blender() -> Result<()> {
    for kind in ["EXT", "KHR"] {
        check_flex(
            &format!("tests/fixtures/compressed/Flex-Meshopt-{kind}.glb"),
            include_str!("../../tests/fixtures/compressed/Flex-Meshopt.bounds.json"),
        )?;
    }
    Ok(())
}

const FLEX_BOUNDS: &str = include_str!("../../tests/fixtures/Flex.bounds.json");

// Lossy exports have their own Blender re-import references. Both meshopt
// encodings decode to identical positions. Keep the same tolerance for all.
fn check_flex(path: &str, bounds: &str) -> Result<()> {
    let m = Model::open(Path::new(path), &|_, _| {})?;
    let reference: std::collections::BTreeMap<String, [[f32; 3]; 2]> =
        serde_json::from_str(bounds)?;
    assert_eq!(m.clips.len(), 2);
    assert_eq!(m.scene.bones(), 6);
    assert_eq!(m.scene.triangles(), 2800);
    assert_eq!(reference.len(), 10);
    for (i, c) in m.clips.iter().enumerate() {
        assert_eq!(c.duration, 2.);
        for frame in [0, 15, 30, 45, 60] {
            let key = format!("{}_{frame}", c.name.rsplit('|').next().unwrap());
            let [lo, hi] = reference[&key];
            let b = m
                .sample(Some(i), frame as f64 / 30.)?
                .bounds(&m.scene, |_| true);
            let error = b.min.distance(lo.into()).max(b.max.distance(hi.into()));
            println!("{key} max deviation = {error:.8} m");
            assert!(error < 1e-5, "{path}: {key} {b:?} vs {lo:?} {hi:?}");
        }
    }
    Ok(())
}

#[test]
fn each_fbx_clip_deforms_geometry() -> Result<()> {
    let path =
        std::env::var_os("RUSTVIEW_TEST_FBX").unwrap_or_else(|| "tests/fixtures/Flex.fbx".into());
    let model = Model::open(Path::new(&path), &|_, _| {})?;
    let s = &model.scene;
    assert!(!model.clips.is_empty());
    assert!(s.warnings.is_empty(), "{:?}", s.warnings);
    for (i, c) in model.clips.iter().enumerate() {
        let start = model.sample(Some(i), 0.)?;
        let mut motion = 0f32;
        for t in [0.23, 0.5, 0.79, 1.] {
            let frame = model.sample(Some(i), t * c.duration)?;
            for (j, part) in s.sections.iter().enumerate() {
                for (v, w) in frame
                    .vertices(s, j)
                    .iter()
                    .zip(start.vertices(s, j))
                    .step_by(101)
                {
                    let p = frame.position(s, part.mesh, v);
                    assert!(p.is_finite() && p.length() < 50., "{} {:?}", c.name, p);
                    motion = motion.max(p.distance(start.position(s, part.mesh, w)));
                }
            }
        }
        println!("{:25} {:5.2} s, {:.4} m", c.name, c.duration, motion);
        assert!(motion > 1e-5, "no movement in {}", c.name);
    }
    Ok(())
}
