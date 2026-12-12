use super::*;

#[test]
fn animated_glb_matches_blender_at_ten_frames() -> Result<()> {
    check_flex("tests/fixtures/Flex.glb", FLEX_BOUNDS)
}

#[test]
fn animated_fbx_matches_blender_at_ten_frames() -> Result<()> {
    check_flex("tests/fixtures/Flex.fbx", FLEX_BOUNDS)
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
        assert!(motion > 1e-5, "keine Bewegung in {}", c.name);
    }
    Ok(())
}
