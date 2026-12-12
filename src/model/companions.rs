//! Discover separate animation files without opening other models or guessing by prefix.
//! A bank owns its source scene once. All takes share the verified node mapping.
use super::*;
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Clone)]
pub(super) struct RigNode {
    name: String,
    pub(super) parent: Option<usize>,
    pub(super) bone: bool,
    local: Mat4,
}

impl RigNode {
    pub fn new(name: &str, parent: Option<usize>, bone: bool, local: Mat4) -> Self {
        Self {
            name: name
                .rsplit([':', '|'])
                .next()
                .unwrap_or("")
                .trim()
                .to_lowercase(),
            parent,
            bone,
            local,
        }
    }
}

fn same_rest(a: Mat4, b: Mat4) -> bool {
    a.to_cols_array()
        .into_iter()
        .zip(b.to_cols_array())
        .all(|(x, y)| {
            x.is_finite() && y.is_finite() && (x - y).abs() <= 0.0001 * x.abs().max(y.abs()).max(1.)
        })
}

// Result is indexed by the animation file's node ID. Mesh nodes interleaved
// with bones, arbitrary ordering, and different rig container names are fine.
fn bind(target: &[RigNode], source: &[RigNode]) -> Option<Vec<Option<usize>>> {
    let count = target.iter().filter(|n| n.bone).count();
    let declared = source.iter().filter(|n| n.bone).count();
    if count == 0 || (declared != 0 && declared != count) {
        return None;
    }
    let mut names = HashMap::new();
    for (i, node) in source.iter().enumerate() {
        if (declared == 0 || node.bone) && !node.name.is_empty() {
            names
                .entry(&node.name)
                .and_modify(|v| *v = None)
                .or_insert(Some(i));
        }
    }
    let mut map = vec![None; source.len()];
    let mut inverse = vec![None; target.len()];
    for (i, bone) in target.iter().enumerate().filter(|(_, n)| n.bone) {
        let mut s = (*names.get(&bone.name)?)?;
        let mut t = i;
        loop {
            if let Some(previous) = map[s] {
                if previous != t {
                    return None;
                }
                break;
            }
            if inverse[t].is_some() || !same_rest(target[t].local, source[s].local) {
                return None;
            }
            // Check every ancestor, including animated armature containers.
            // A reparented joint must never claim another joint's mapped ID.
            map[s] = Some(t);
            inverse[t] = Some(s);
            match (source[s].parent, target[t].parent) {
                (Some(a), Some(b)) => {
                    s = a;
                    t = b;
                }
                (None, None) => break,
                _ => return None,
            }
        }
    }
    Some(map)
}

pub(super) struct Bank {
    rig: Vec<RigNode>,
    clips: Vec<Clip>,
    motion: Motion,
}

pub(super) enum Candidate {
    Bank(Arc<Bank>),
    Mesh(Vec<RigNode>),
    Other,
}

impl Candidate {
    pub fn bank(rig: Vec<RigNode>, clips: Vec<Clip>, motion: Motion) -> Self {
        Self::Bank(Arc::new(Bank { rig, clips, motion }))
    }
}

struct Binding {
    bank: Arc<Bank>,
    map: Vec<Option<usize>>,
    file: String,
}

#[derive(Clone)]
pub(super) struct Link {
    binding: Arc<Binding>,
    take: usize,
}

impl Link {
    pub fn file(&self) -> &str {
        &self.binding.file
    }

    pub fn original_name(&self) -> &str {
        &self.binding.bank.clips[self.take].name
    }

    pub fn sample(&self, target: &Model, time: f64) -> Result<Pose> {
        let b = &self.binding;
        match (&target.motion, &b.bank.motion) {
            (Motion::Fbx(model), Motion::Fbx(source)) => {
                model.linked_pose(&target.scene, source, self.take, &b.map, time)
            }
            (Motion::Gltf(model), Motion::Gltf(source)) => {
                Ok(model.linked_pose(&target.scene, source, self.take, &b.map, time))
            }
            _ => bail!("Incompatible animation source."),
        }
    }
}

fn scan_folders(dir: &Path) -> Vec<PathBuf> {
    let mut dirs = vec![dir.to_owned()];
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|t| t.is_dir())
                && matches!(
                    entry.file_name().to_string_lossy().to_lowercase().as_str(),
                    "anim"
                        | "anims"
                        | "animation"
                        | "animations"
                        | "motions"
                        | "motion"
                        | "clips"
                        | "actions"
                        | "takes"
                )
            {
                dirs.push(entry.path());
            }
        }
    }
    dirs
}

fn stem(path: &Path) -> &str {
    path.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
}

fn words(name: &str) -> HashSet<String> {
    name.split(|c: char| !c.is_alphanumeric())
        .map(str::to_lowercase)
        .filter(|s| {
            s.len() > 2
                && !matches!(
                    s.as_str(),
                    "mesh"
                        | "model"
                        | "skeleton"
                        | "rig"
                        | "armature"
                        | "animation"
                        | "animations"
                        | "motion"
                        | "clip"
                        | "anim"
                        | "anims"
                        | "take"
                )
        })
        .collect()
}

fn affinity(owner: &HashSet<String>, clip: &HashSet<String>) -> usize {
    owner.intersection(clip).map(String::len).sum()
}

fn is_idle(name: &str) -> bool {
    name.rsplit(|c: char| !c.is_alphanumeric())
        .next()
        .is_some_and(|s| s.eq_ignore_ascii_case("idle"))
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Format {
    Fbx,
    Gltf,
}

fn format(path: &Path) -> Option<Format> {
    match extension(path).as_str() {
        "fbx" => Some(Format::Fbx),
        "glb" | "gltf" => Some(Format::Gltf),
        _ => None,
    }
}

// A direct open can use a spelling that differs from the directory entry.
// The model must not then compete with itself for its own animations.
fn same_path(a: &Path, b: &Path) -> bool {
    a == b || (cfg!(windows) && a.as_os_str().eq_ignore_ascii_case(b.as_os_str()))
}

// Each open or folder report uses a fresh catalog for a single directory.
#[derive(Default)]
pub(super) struct Catalog {
    files: BTreeMap<PathBuf, Candidate>,
    scanned: HashSet<Format>,
}

impl Catalog {
    pub fn first_model(&mut self, dir: &Path) -> Result<PathBuf> {
        let files = list_models(dir)?;
        if files.len() == 1 {
            return Ok(files[0].clone());
        }
        // An animation-only file commonly sorts before its mesh. Opening the
        // file explicitly still gives access to the standalone skeleton.
        let mut fallback = None;
        for path in &files {
            if format(path).is_none() {
                return Ok(path.clone());
            }
            self.inspect(path.clone());
            match self.files.get(path) {
                Some(Candidate::Mesh(_)) => return Ok(path.clone()),
                Some(Candidate::Bank(_)) if fallback.is_none() => fallback = Some(path.clone()),
                _ => {}
            }
        }
        fallback
            .or_else(|| files.into_iter().next())
            .context("No supported models in this folder.")
    }

    fn inspect(&mut self, path: PathBuf) {
        self.files.entry(path.clone()).or_insert_with(|| {
            // A broken sibling must not prevent a valid model from opening.
            std::panic::catch_unwind(|| match format(&path) {
                Some(Format::Fbx) => fbx::probe(&path),
                Some(Format::Gltf) => gltf::probe(&path),
                None => Ok(Candidate::Other),
            })
            .ok()
            .and_then(Result::ok)
            .unwrap_or(Candidate::Other)
        });
    }

    pub fn attach(&mut self, model: &mut Model, progress: Progress<'_>) {
        if model.scene.bones() == 0 || !model.scene.meshes.iter().any(|m| m.skinned) {
            return;
        }
        let Ok(path) = std::path::absolute(&model.path) else {
            return;
        };
        let Some(dir) = path.parent() else { return };
        let Some(family) = format(&path) else { return };
        let rig = match &model.motion {
            Motion::Fbx(m) => m.rig(),
            Motion::Gltf(m) => m.rig.clone(),
            _ => return,
        };
        progress("Looking for animations", 0.94);
        if self.scanned.insert(family) {
            // Later models in the same folder report need this rig as a
            // possible rival. Reuse it instead of reading this file again.
            self.files
                .entry(path.clone())
                .or_insert_with(|| Candidate::Mesh(rig.clone()));
            for folder in scan_folders(dir) {
                for other in list_models(&folder).unwrap_or_default() {
                    if !same_path(&other, &path) && format(&other) == Some(family) {
                        self.inspect(other);
                    }
                }
            }
        }
        let owner = words(stem(&path));
        let mut added = Vec::new();
        for (file, candidate) in &self.files {
            let Candidate::Bank(bank) = candidate else {
                continue;
            };
            if format(file) != Some(family) {
                continue;
            }
            let Some(map) = bind(&rig, &bank.rig) else {
                continue;
            };
            // Two characters may intentionally use exactly the same rig. Use
            // names only as a tie-breaker after verifying both skeletons.
            let rivals: Vec<_> = self
                .files
                .iter()
                .filter_map(|(other, candidate)| {
                    let Candidate::Mesh(other_rig) = candidate else {
                        return None;
                    };
                    (!same_path(other, &path)
                        && format(other) == Some(family)
                        && bind(other_rig, &bank.rig).is_some())
                    .then(|| words(stem(other)))
                })
                .collect();
            let binding = Arc::new(Binding {
                bank: bank.clone(),
                map,
                file: file
                    .strip_prefix(dir)
                    .unwrap_or(file)
                    .to_string_lossy()
                    .replace('\\', "/"),
            });
            for (take, c) in bank.clips.iter().enumerate() {
                if !c.duration.is_finite() || c.duration <= 0. {
                    continue;
                }
                let touches_rig = match &bank.motion {
                    Motion::Fbx(m) => m.affects(take, &binding.map),
                    Motion::Gltf(m) => m.affects(take, &binding.map),
                    _ => false,
                };
                if !touches_rig {
                    continue;
                }
                let short = c.name.rsplit('|').next().unwrap_or(&c.name).trim();
                let mut hints = words(stem(file));
                hints.extend(words(short));
                let score = affinity(&owner, &hints);
                if (model.scene.bones() == 1 && score == 0)
                    || rivals.iter().any(|r| affinity(r, &hints) >= score)
                {
                    continue;
                }
                let mut clip = c.clone();
                clip.name = if short.is_empty() || short.eq_ignore_ascii_case("Take 001") {
                    stem(file).to_owned()
                } else {
                    short.to_owned()
                };
                clip.link = Some(Link {
                    binding: binding.clone(),
                    take,
                });
                added.push(clip);
            }
        }
        // Keep embedded indices stable, then prefer an idle pose over a random
        // first take when opening a model with a separate animation bank.
        added.sort_by_key(|c| !is_idle(&c.name));
        let mut names = HashSet::new();
        for clip in model.clips.iter().chain(&added) {
            names.insert(clip.name.to_lowercase());
        }
        let mut used: HashSet<_> = model.clips.iter().map(|c| c.name.to_lowercase()).collect();
        for mut clip in added {
            if !used.insert(clip.name.to_lowercase()) {
                let base = format!("{} · {}", clip.name, clip.source_file().unwrap_or_default());
                clip.name = base.clone();
                let mut i = 2;
                while names.contains(&clip.name.to_lowercase())
                    || !used.insert(clip.name.to_lowercase())
                {
                    clip.name = format!("{base} ({i})");
                    i += 1;
                }
            }
            model.clips.push(clip);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(name: &str, parent: Option<usize>) -> RigNode {
        RigNode::new(name, parent, true, Mat4::from_translation(Vec3::Y))
    }

    #[test]
    fn binding_normalizes_names_but_requires_unique_joints_hierarchy_and_rest_pose() {
        let target = [node("root", None), node("L", Some(0)), node("R", Some(0))];
        let mut source = [
            node("actor:r", Some(1)),
            node("actor:ROOT", None),
            node("actor:L", Some(1)),
        ];
        assert_eq!(
            bind(&target, &source),
            Some(vec![Some(2), Some(0), Some(1)])
        );
        source[2].local = Mat4::from_translation(Vec3::Y * 1.3);
        assert!(bind(&target, &source).is_none());
        source[2] = node("L", Some(0));
        assert!(bind(&target, &source).is_none());
        source[2] = node("duplicate:R", Some(1));
        assert!(bind(&target, &source).is_none());
        source[2] = node("unknown", Some(1));
        assert!(bind(&target, &source).is_none());
        assert!(bind(&target, &source[..2]).is_none());
    }
}
