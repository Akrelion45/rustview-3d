use crate::model::Clip;

#[derive(Clone, Debug)]
pub struct Playback {
    pub clip: Option<usize>,
    pub time: f64,
    pub speed: f64,
    pub playing: bool,
    pub repeat: bool,
}

impl Default for Playback {
    fn default() -> Self {
        Self {
            clip: None,
            time: 0.,
            speed: 1.,
            playing: false,
            repeat: true,
        }
    }
}
impl Playback {
    pub fn select(&mut self, clips: &[Clip], clip: Option<usize>) {
        self.clip = clip.filter(|i| *i < clips.len());
        self.time = 0.;
        self.playing = self.clip.is_some_and(|i| clips[i].duration > 0.);
    }
    pub fn toggle(&mut self, clips: &[Clip]) {
        if self.playing {
            self.playing = false;
            return;
        }
        let Some(i) = self.clip else {
            self.select(clips, Some(0));
            return;
        };
        if self.time >= clips[i].duration {
            self.time = 0.;
        }
        self.playing = clips[i].duration > 0.;
    }
    pub fn seek(&mut self, clip: &Clip, t: f64) {
        self.playing = false;
        self.time = t.clamp(0., clip.duration);
    }
    pub fn step(&mut self, clip: &Clip, frames: i32) {
        let frame = (self.time * clip.fps).round() + frames as f64;
        self.seek(clip, frame / clip.fps);
    }
    pub fn advance(&mut self, clips: &[Clip], dt: f64) {
        if !self.playing {
            return;
        }
        let Some(i) = self.clip else { return };
        let end = clips[i].duration;
        self.time += dt.max(0.) * self.speed;
        if self.time >= end {
            if self.repeat && end > 0. {
                self.time = self.time.rem_euclid(end);
            } else {
                self.time = end;
                self.playing = false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn clips() -> [Clip; 1] {
        [Clip {
            name: "Test".into(),
            duration: 1.,
            fps: 30.,
        }]
    }
    #[test]
    fn loop_and_replay() {
        let c = clips();
        let mut p = Playback::default();
        p.select(&c, Some(0));
        p.speed = 2.;
        p.advance(&c, 0.75);
        assert_eq!(p.time, 0.5);
        p.repeat = false;
        p.advance(&c, 0.9);
        assert_eq!(p.time, 1.);
        assert!(!p.playing);
        p.toggle(&c);
        assert!(p.playing);
        assert_eq!(p.time, 0.);
        p.step(&c[0], 1);
        assert!(!p.playing);
        assert_eq!(p.time, 1. / 30.);
        p.step(&c[0], -2);
        assert_eq!(p.time, 0.);
        p.select(&c, None);
        assert!(!p.playing);
        assert!(p.clip.is_none());
    }
    #[test]
    fn static_scene() {
        let mut p = Playback::default();
        p.toggle(&[]);
        p.advance(&[], 1.);
        assert_eq!(p.time, 0.);
        assert!(!p.playing);
    }
}
