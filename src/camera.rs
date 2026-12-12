use crate::model::{Bounds, Pose, Scene, Section};
use glam::{Mat4, Vec2, Vec3};

const FOV: f32 = 35.0_f32.to_radians();

/// Fit the vertices against the four planes of the actual camera frustum.
/// A world-space box leaves large empty corners on oblique views of a prop.
pub struct Framing {
    right: Vec3,
    up: Vec3,
    forward: Vec3,
    slope: Vec2,
    high: Vec2,
    low: Vec2,
    depth: [f32; 2],
    ortho: bool,
}

impl Framing {
    pub fn new(camera: &Camera) -> Self {
        Self {
            right: camera.right(),
            up: camera.up(),
            forward: camera.direction(),
            slope: Vec2::new(camera.aspect * 0.81, camera.fill_height()) * (FOV * 0.5).tan(),
            high: Vec2::splat(f32::NEG_INFINITY),
            low: Vec2::splat(f32::INFINITY),
            depth: [f32::INFINITY, f32::NEG_INFINITY],
            ortho: camera.ortho,
        }
    }

    fn add(&mut self, point: Vec3) {
        if !point.is_finite() {
            return;
        }
        let xy = Vec2::new(point.dot(self.right), point.dot(self.up));
        let z = point.dot(self.forward);
        let shift = if self.ortho {
            Vec2::ZERO
        } else {
            self.slope * z
        };
        self.high = self.high.max(xy + shift);
        self.low = self.low.min(xy - shift);
        self.depth[0] = self.depth[0].min(z);
        self.depth[1] = self.depth[1].max(z);
    }

    pub fn include(
        &mut self,
        scene: &Scene,
        pose: &Pose,
        step: usize,
        visible: impl Fn(&Section) -> bool,
    ) {
        for (i, p) in scene
            .sections
            .iter()
            .enumerate()
            .filter(|(_, p)| visible(p))
        {
            for v in pose.vertices(scene, i).iter().step_by(step.max(1)) {
                self.add(pose.position(scene, p.mesh, v));
            }
        }
        if scene.sections.is_empty() {
            for (i, node) in scene.nodes.iter().enumerate() {
                if node.bone {
                    self.add(pose.world[i].w_axis.truncate());
                }
            }
        }
    }

    pub fn apply(&self, camera: &mut Camera) {
        if !self.high.is_finite() {
            return;
        }
        let z = 0.5 * (self.depth[0] + self.depth[1]);
        let center = (self.high + self.low) * 0.5;
        camera.focus = self.right * center.x + self.up * center.y + self.forward * z;
        let distance = ((self.high - self.low) / (self.slope * 2.)).max_element();
        camera.distance = if self.ortho {
            distance
        } else {
            distance.max(self.depth[1] + 0.01 * camera.scale) - z
        }
        .max(camera.scale * 0.001);
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub focus: Vec3,
    pub distance: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub ortho: bool,
    pub aspect: f32,
    pub scale: f32,
    pub y_offset: f32,
}
impl Default for Camera {
    fn default() -> Self {
        Self {
            focus: Vec3::ZERO,
            distance: 3.,
            yaw: 0.4,
            pitch: 0.25,
            ortho: false,
            aspect: 1.5,
            scale: 1.,
            y_offset: 0.,
        }
    }
}

impl Camera {
    pub fn fill_height(&self) -> f32 {
        0.835 - self.y_offset.abs()
    }

    pub fn reset(&mut self, bounds: Bounds) {
        self.scale = bounds.extent();
        let size = bounds.size();
        (self.yaw, self.pitch) = if size.y > 1.3 * size.x.max(size.z) {
            (0.25, 0.085)
        } else {
            (0.60, 0.39)
        };
        self.fit(bounds);
    }
    pub fn fit(&mut self, bounds: Bounds) {
        if !bounds.valid() {
            return;
        }
        self.focus = bounds.center();
        let extent = bounds.size() * 0.5;
        let mut d = self.scale * 0.01;
        for i in 0..8 {
            let v = Vec3::new(
                if i & 1 != 0 { 1. } else { -1. },
                if i & 2 != 0 { 1. } else { -1. },
                if i & 4 != 0 { 1. } else { -1. },
            ) * extent;
            let half = v
                .dot(self.up())
                .abs()
                .max(v.dot(self.right()).abs() / self.aspect);
            let z = if self.ortho {
                0.
            } else {
                v.dot(self.direction())
            };
            d = d.max(half / ((FOV * 0.5).tan() * self.fill_height()) + z);
        }
        self.distance = d;
    }
    pub fn direction(&self) -> Vec3 {
        Vec3::new(
            self.yaw.sin() * self.pitch.cos(),
            self.pitch.sin(),
            self.yaw.cos() * self.pitch.cos(),
        )
    }
    pub fn right(&self) -> Vec3 {
        Vec3::new(self.yaw.cos(), 0., -self.yaw.sin())
    }
    pub fn up(&self) -> Vec3 {
        self.direction().cross(self.right())
    }
    pub fn eye(&self) -> Vec3 {
        self.focus + self.direction() * self.distance
    }
    fn half(&self) -> f32 {
        self.distance * (FOV * 0.5).tan()
    }
    pub fn vp(&self) -> Mat4 {
        let view = Mat4::look_to_rh(self.eye(), -self.direction(), self.up());
        let near = (self.distance * 0.002).max(self.scale * 0.00001);
        let far = self.distance + self.scale * 100.;
        let proj = if self.ortho {
            let h = self.half();
            let w = h * self.aspect;
            Mat4::orthographic_rh_gl(-w, w, -h, h, -far, far)
        } else {
            Mat4::perspective_rh_gl(FOV, self.aspect, near, far)
        };
        Mat4::from_translation(Vec3::Y * self.y_offset) * proj * view
    }
    pub fn orbit(&mut self, delta: Vec2) {
        self.yaw = (self.yaw - delta.x * 0.008) % std::f32::consts::TAU;
        self.pitch = (self.pitch + delta.y * 0.008)
            .clamp(-std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2);
    }
    pub fn pan(&mut self, delta: Vec2, height: f32) {
        self.focus += (-self.right() * delta.x + self.up() * delta.y) * (2. * self.half() / height);
    }
    fn axis_offset(&self, cursor: Vec2) -> Vec3 {
        (self.right() * cursor.x * self.aspect + self.up() * (cursor.y - self.y_offset))
            * self.half()
    }
    pub fn zoom(&mut self, scroll: f32, cursor: Vec2) {
        let before = self.axis_offset(cursor);
        self.distance =
            (self.distance * (-scroll * 0.0038).exp()).clamp(self.scale * 0.001, self.scale * 150.);
        self.focus += before - self.axis_offset(cursor);
    }
    pub fn pick(
        &self,
        cursor: Vec2,
        scene: &Scene,
        pose: &Pose,
        visible: impl Fn(&Section) -> bool,
    ) -> Option<(Vec3, usize)> {
        let offset = self.axis_offset(cursor);
        let (origin, direction) = if self.ortho {
            (
                self.eye() + offset + self.direction() * self.scale * 50.,
                -self.direction(),
            )
        } else {
            (self.eye(), (self.focus + offset - self.eye()).normalize())
        };
        let mut best = f32::INFINITY;
        let mut hit = None;
        for (i, p) in scene
            .sections
            .iter()
            .enumerate()
            .filter(|(_, part)| !part.point_cloud && visible(part))
        {
            let vertices: Vec<_> = pose
                .vertices(scene, i)
                .iter()
                .map(|v| pose.position(scene, p.mesh, v))
                .collect();
            for tri in p.indices.chunks_exact(3) {
                let a = vertices[tri[0] as usize];
                let e1 = vertices[tri[1] as usize] - a;
                let e2 = vertices[tri[2] as usize] - a;
                let h = direction.cross(e2);
                let det = e1.dot(h);
                if det.abs() < f32::EPSILON * e1.length() * e2.length() {
                    continue;
                }
                let f = det.recip();
                let s = origin - a;
                let u = f * s.dot(h);
                if !(0.0..=1.0).contains(&u) {
                    continue;
                }
                let q = s.cross(e1);
                let v = f * direction.dot(q);
                if v < 0. || u + v > 1. {
                    continue;
                }
                let t = f * e2.dot(q);
                if t > 0. && t < best {
                    best = t;
                    hit = Some((origin + direction * t, i));
                }
            }
        }
        // Prefer the point nearest the pointer, breaking ties by depth.
        // Never pick a point through an opaque surface on the same ray.
        let vp = self.vp();
        let mut closest = (0.02_f32.powi(2), f32::INFINITY);
        for (i, section) in scene
            .sections
            .iter()
            .enumerate()
            .filter(|(_, part)| part.point_cloud && visible(part))
        {
            let verts = pose.vertices(scene, i);
            for &index in &section.indices {
                let point = pose.position(scene, section.mesh, &verts[index as usize]);
                let clip = vp * point.extend(1.);
                if clip.w <= 0. || clip.z.abs() > clip.w {
                    continue;
                }
                let ndc = clip.truncate().truncate() / clip.w;
                let d = ((cursor - ndc) * Vec2::new(self.aspect, 1.)).length_squared();
                let t = (point - origin).dot(direction);
                if t > 0. && t < best && (d, t) < closest {
                    closest = (d, t);
                    hit = Some((point, i));
                }
            }
        }
        hit
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fits_in_wide_and_portrait_windows() {
        for aspect in [0.5, 1.0, 2.4] {
            for ortho in [false, true] {
                let mut c = Camera {
                    aspect,
                    ortho,
                    ..Default::default()
                };
                let b = Bounds {
                    min: Vec3::new(-1., 0.4, -3.),
                    max: Vec3::new(0.1, 2.15, 0.1),
                };
                c.reset(b);
                for x in [b.min.x, b.max.x] {
                    for y in [b.min.y, b.max.y] {
                        for z in [b.min.z, b.max.z] {
                            let p = c.vp().project_point3(Vec3::new(x, y, z));
                            assert!(p.x.abs() <= 0.871 && p.y.abs() <= 0.871 && p.z.abs() <= 1.);
                        }
                    }
                }
            }
        }
    }
}
