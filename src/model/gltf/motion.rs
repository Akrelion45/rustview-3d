use super::*;
use ::gltf::animation::{Interpolation, Property, util::ReadOutputs};
use glam::Quat;

#[derive(Clone)]
struct Transform {
    matrix: Option<Mat4>,
    translation: Vec3,
    rotation: Quat,
    scale: Vec3,
    weights: Vec<f32>,
}

fn normalized(v: Quat) -> Quat {
    if v.length_squared() < 1e-14 {
        Quat::IDENTITY
    } else {
        v.normalize()
    }
}

impl Transform {
    fn new(n: &g::Node<'_>) -> Self {
        let weights = n
            .weights()
            .or_else(|| n.mesh().and_then(|m| m.weights()))
            .map(|w| w.to_vec())
            .unwrap_or_default();
        match n.transform() {
            g::scene::Transform::Matrix { matrix } => Self {
                matrix: Some(Mat4::from_cols_array_2d(&matrix)),
                translation: Vec3::ZERO,
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
                weights,
            },
            g::scene::Transform::Decomposed {
                translation,
                rotation,
                scale,
            } => Self {
                matrix: None,
                translation: translation.into(),
                rotation: normalized(Quat::from_array(rotation)),
                scale: scale.into(),
                weights,
            },
        }
    }

    fn local(&self) -> Mat4 {
        self.matrix.unwrap_or_else(|| {
            Mat4::from_scale_rotation_translation(self.scale, self.rotation, self.translation)
        })
    }
}

struct Channel {
    node: usize,
    property: Property,
    method: Interpolation,
    times: Vec<f32>,
    width: usize,
    data: Vec<f32>,
}
impl Channel {
    fn read(ch: g::animation::Channel<'_>, buffers: &[Vec<u8>]) -> Result<Self> {
        let reader = ch.reader(|b| buffers.get(b.index()).map(Vec::as_slice));
        let times: Vec<_> = reader
            .read_inputs()
            .context("Missing keyframe times")?
            .collect();
        ensure!(
            !times.is_empty()
                && times.iter().all(|t| t.is_finite() && *t >= 0.)
                && times.windows(2).all(|t| t[0] < t[1]),
            "Invalid animation times."
        );
        let method = ch.sampler().interpolation();
        let samples = times.len()
            * if method == Interpolation::CubicSpline {
                3
            } else {
                1
            };
        let (width, data): (usize, Vec<f32>) =
            match reader.read_outputs().context("Missing animation values")? {
                ReadOutputs::Translations(v) | ReadOutputs::Scales(v) => (3, v.flatten().collect()),
                ReadOutputs::Rotations(v) => (4, v.into_f32().flatten().collect()),
                ReadOutputs::MorphTargetWeights(v) => {
                    let data: Vec<_> = v.into_f32().collect();
                    (data.len() / samples, data)
                }
            };
        ensure!(
            width > 0 && data.len() == samples * width && data.iter().all(|v| v.is_finite()),
            "Invalid keyframe count or values."
        );
        Ok(Self {
            node: ch.target().node().index(),
            property: ch.target().property(),
            method,
            times,
            width,
            data,
        })
    }

    fn value(&self, index: usize) -> &[f32] {
        &self.data[index * self.width..(index + 1) * self.width]
    }
    fn apply(&self, time: f32, target: &mut Transform) {
        let i = self.times.partition_point(|&v| v <= time).saturating_sub(1);
        let j = (i + 1).min(self.times.len() - 1);
        let dt = self.times[j] - self.times[i];
        let t = if dt > 0. {
            ((time - self.times[i]) / dt).clamp(0., 1.)
        } else {
            0.
        };
        let cubic = self.method == Interpolation::CubicSpline;
        let a = self.value(if cubic { 3 * i + 1 } else { i });
        let b = self.value(if cubic { 3 * j + 1 } else { j });
        let calc = |k: usize| match self.method {
            Interpolation::Step => a[k],
            Interpolation::Linear => a[k] + (b[k] - a[k]) * t,
            Interpolation::CubicSpline => {
                let t2 = t * t;
                let t3 = t2 * t;
                // Hermite tangents in the file are derivatives per second.
                a[k] * (2. * t3 - 3. * t2 + 1.)
                    + self.value(3 * i + 2)[k] * dt * (t3 - 2. * t2 + t)
                    + b[k] * (3. * t2 - 2. * t3)
                    + self.value(3 * j)[k] * dt * (t3 - t2)
            }
        };
        match self.property {
            Property::Translation => target.translation = Vec3::new(calc(0), calc(1), calc(2)),
            Property::Scale => target.scale = Vec3::new(calc(0), calc(1), calc(2)),
            Property::Rotation => {
                target.rotation = if self.method == Interpolation::Linear {
                    normalized(Quat::from_slice(a)).slerp(normalized(Quat::from_slice(b)), t)
                } else {
                    normalized(Quat::from_xyzw(calc(0), calc(1), calc(2), calc(3)))
                };
            }
            Property::MorphTargetWeights => {
                target.weights.resize(self.width, 0.);
                for (i, w) in target.weights.iter_mut().enumerate() {
                    *w = calc(i);
                }
            }
        }
    }
}

pub(in crate::model) struct Motion {
    pub(in crate::model) rig: Vec<RigNode>,
    rest: Vec<Transform>,
    order: Vec<usize>,
    joints: Vec<(usize, Mat4)>,
    channels: Vec<Vec<Channel>>,
    pub(super) skins: Vec<std::ops::Range<usize>>,
}
impl Motion {
    pub(super) fn read(
        doc: &g::Document,
        buffers: &[Vec<u8>],
        scene: &mut Scene,
    ) -> Result<(Self, Vec<Clip>)> {
        let rig = super::rig(doc)?;
        let rest = doc.nodes().map(|n| Transform::new(&n)).collect();
        scene.nodes = doc
            .nodes()
            .map(|n| Node {
                name: label(n.name().unwrap_or(""), "Node", n.index()),
                parent: rig[n.index()].parent,
                bone: rig[n.index()].bone,
            })
            .collect();
        let mut order = scene
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.parent.is_none())
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        let mut cursor = 0;
        while cursor < order.len() {
            let node = doc.nodes().nth(order[cursor]).context("Missing node")?;
            order.extend(node.children().map(|n| n.index()));
            cursor += 1;
        }
        ensure!(
            order.len() == scene.nodes.len(),
            "Cycle in the scene graph."
        );
        let mut joints = Vec::new();
        let mut skins = Vec::new();
        for skin in doc.skins() {
            let start = joints.len();
            let bind = skin
                .reader(|b| buffers.get(b.index()).map(Vec::as_slice))
                .read_inverse_bind_matrices()
                .map(|r| r.map(|m| Mat4::from_cols_array_2d(&m)).collect::<Vec<_>>());
            if skin.inverse_bind_matrices().is_some() {
                ensure!(
                    bind.as_ref()
                        .is_some_and(|b| b.len() >= skin.joints().len()),
                    "Invalid inverse bind matrices."
                );
            }
            for (k, node) in skin.joints().enumerate() {
                joints.push((node.index(), bind.as_ref().map_or(Mat4::IDENTITY, |b| b[k])));
            }
            skins.push(start..joints.len());
        }
        let mut channels = Vec::new();
        let mut clips = Vec::new();
        for a in doc.animations() {
            let list = a
                .channels()
                .map(|c| Channel::read(c, buffers))
                .collect::<Result<Vec<_>>>()?;
            let duration = list
                .iter()
                .filter_map(|ch| ch.times.last().copied())
                .fold(0., f32::max);
            clips.push(Clip::new(
                label(a.name().unwrap_or(""), "Animation", a.index()),
                duration.into(),
                30.,
            ));
            channels.push(list);
        }
        Ok((
            Self {
                rig,
                rest,
                order,
                joints,
                channels,
                skins,
            },
            clips,
        ))
    }

    pub(super) fn mark_animated_nodes(&self, scene: &mut Scene) {
        for ch in self.channels.iter().flatten() {
            let mut next = Some(ch.node);
            while let Some(i) = next {
                if scene.nodes[i].bone {
                    break;
                }
                scene.nodes[i].bone = true;
                next = scene.nodes[i].parent;
            }
        }
    }

    pub(in crate::model) fn affects(&self, take: usize, map: &[Option<usize>]) -> bool {
        self.channels[take].iter().any(|channel| {
            channel.property != Property::MorphTargetWeights && map[channel.node].is_some()
        })
    }

    pub(in crate::model) fn linked_pose(
        &self,
        scene: &Scene,
        source: &Self,
        take: usize,
        map: &[Option<usize>],
        time: f64,
    ) -> Pose {
        let mut local = self.rest.clone();
        for channel in &source.channels[take] {
            if channel.property == Property::MorphTargetWeights {
                continue;
            }
            if let Some(i) = map[channel.node] {
                let target = &mut local[i];
                // The static asset can store a matrix where the equivalent
                // animated node in the other file uses separate TRS fields.
                if target.matrix.is_some() {
                    *target = source.rest[channel.node].clone();
                }
                channel.apply(time as f32, target);
            }
        }
        self.pose(scene, &local)
    }

    pub(in crate::model) fn sample(&self, scene: &Scene, clip: Option<usize>, time: f64) -> Pose {
        let mut local = self.rest.clone();
        if let Some(i) = clip {
            for channel in &self.channels[i] {
                channel.apply(time as f32, &mut local[channel.node]);
            }
        }
        self.pose(scene, &local)
    }

    fn pose(&self, scene: &Scene, local: &[Transform]) -> Pose {
        let mut world = vec![Mat4::IDENTITY; local.len()];
        for &i in &self.order {
            let parent = scene.nodes[i].parent.map_or(Mat4::IDENTITY, |p| world[p]);
            world[i] = parent * local[i].local();
        }
        let joints = self
            .joints
            .iter()
            .map(|&(i, bind)| world[i] * bind)
            .collect();
        let deformed = scene
            .sections
            .iter()
            .map(|part| {
                if part.shapes.is_empty() {
                    return None;
                }
                let weights = &local[scene.meshes[part.mesh].node].weights;
                let mut verts = part.vertices.clone();
                for (shape, &w) in part.shapes.iter().zip(weights).filter(|(_, w)| **w != 0.) {
                    for (v, d) in verts.iter_mut().zip(&shape.positions) {
                        v.position = (Vec3::from(v.position) + w * *d).to_array();
                    }
                    for (v, d) in verts.iter_mut().zip(&shape.normals) {
                        v.normal = (Vec3::from(v.normal) + w * *d).to_array();
                    }
                    for (v, d) in verts.iter_mut().zip(&shape.tangents) {
                        let t = Vec4::from(v.tangent);
                        v.tangent = (t.truncate() + w * *d).extend(t.w).to_array();
                    }
                }
                if part.flat_normals {
                    super::flat_normals(&mut verts);
                }
                Some(verts)
            })
            .collect();
        Pose {
            world,
            joints,
            deformed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn base() -> Transform {
        Transform {
            translation: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
            matrix: None,
            weights: vec![],
        }
    }
    #[test]
    fn step_clamps_and_keys_are_inclusive() {
        let ch = Channel {
            node: 0,
            property: Property::MorphTargetWeights,
            method: Interpolation::Step,
            times: vec![0.4, 1.],
            width: 2,
            data: vec![0., 1., 1., 0.],
        };
        for (t, w) in [(0., 0.), (0.9, 0.), (1., 1.), (2., 1.)] {
            let mut out = base();
            ch.apply(t, &mut out);
            assert_eq!(out.weights[0], w);
        }
    }
    #[test]
    fn cubic_tangents_are_scaled_by_interval() {
        let ch = Channel {
            node: 0,
            property: Property::MorphTargetWeights,
            method: Interpolation::CubicSpline,
            times: vec![0., 2.],
            width: 1,
            data: vec![0., 0., 1., 0., 1., 0.],
        };
        let mut out = base();
        ch.apply(1., &mut out);
        assert!((out.weights[0] - 0.75).abs() < 0.0001);
    }
    #[test]
    fn rotations_take_short_path() {
        let ch = Channel {
            node: 0,
            property: Property::Rotation,
            method: Interpolation::Linear,
            times: vec![0., 1.],
            width: 4,
            data: vec![0., 0., 0., 1., 0., 0., 0., -1.],
        };
        let mut out = base();
        ch.apply(0.5, &mut out);
        assert!((out.rotation.w.abs() - 1.).abs() < 0.0001);
    }
}
