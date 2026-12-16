//! One playing note: a playhead that glides to a target and freezes there,
//! with grains scattered around it.

use crate::sample::Sample;

pub const MAX_GRAINS: usize = 64;
const WINDOW_LEN: usize = 1024;

/// Per-block settings shared by every voice.
pub struct BlockSettings {
    pub sr: f32,
    pub start: f32,
    pub target: f32,
    pub glide_s: f32,
    pub curve: f32,
    pub jitter_span: f32,
    pub jitter_rate: f32,
    pub grain_len: usize,
    pub grain_interval: f32,
    pub grain_norm: f32,
    pub spread: f32,
    pub attack_inc: f32,
    pub decay_coef: f32,
    pub sustain: f32,
    pub release_coef: f32,
    pub svf_g: f32,
    pub svf_k: f32,
}

#[derive(Clone, Copy, Default)]
struct Grain {
    active: bool,
    pos: f64,
    inc: f64,
    age: usize,
    len: usize,
    gl: f32,
    gr: f32,
}

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Idle,
    Attack,
    Decay,
    Release,
}

#[derive(Clone, Copy, Default)]
struct Svf {
    ic1: f32,
    ic2: f32,
}

impl Svf {
    #[inline]
    fn lowpass(&mut self, x: f32, g: f32, k: f32) -> f32 {
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        let a3 = g * a2;
        let v3 = x - self.ic2;
        let v1 = a1 * self.ic1 + a2 * v3;
        let v2 = self.ic2 + a2 * self.ic1 + a3 * v3;
        self.ic1 = 2.0 * v1 - self.ic1;
        self.ic2 = 2.0 * v2 - self.ic2;
        v2
    }
}

pub struct Voice {
    pub note: u8,
    pub age: u64,
    velocity: f32,
    stage: Stage,
    level: f32,
    elapsed: f32,
    until_grain: f32,
    jit_cur: f32,
    jit_target: f32,
    jit_timer: f32,
    rng: u32,
    grains: [Grain; MAX_GRAINS],
    filt: [Svf; 2],
}

impl Voice {
    pub fn new(seed: u32) -> Self {
        Self {
            note: 0,
            age: 0,
            velocity: 0.0,
            stage: Stage::Idle,
            level: 0.0,
            elapsed: 0.0,
            until_grain: 0.0,
            jit_cur: 0.0,
            jit_target: 0.0,
            jit_timer: 0.0,
            rng: seed | 1,
            grains: [Grain::default(); MAX_GRAINS],
            filt: [Svf::default(); 2],
        }
    }

    pub fn is_active(&self) -> bool {
        self.stage != Stage::Idle
    }

    pub fn is_releasing(&self) -> bool {
        self.stage == Stage::Release
    }

    pub fn note_on(&mut self, note: u8, velocity: f32, age: u64) {
        let seed = self.rng;
        *self = Self::new(seed.wrapping_mul(747796405).wrapping_add(note as u32));
        self.note = note;
        self.velocity = velocity;
        self.age = age;
        self.stage = Stage::Attack;
        self.jit_target = self.bipolar();
    }

    pub fn note_off(&mut self) {
        if self.stage != Stage::Idle {
            self.stage = Stage::Release;
        }
    }

    pub fn kill(&mut self) {
        self.stage = Stage::Idle;
        self.grains.iter_mut().for_each(|g| g.active = false);
    }

    #[inline]
    fn next_rand(&mut self) -> f32 {
        // xorshift32
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x >> 8) as f32 / (1u32 << 24) as f32
    }

    #[inline]
    fn bipolar(&mut self) -> f32 {
        self.next_rand() * 2.0 - 1.0
    }

    /// Where the playhead is now, from 0 (start of sound) to 1 (end).
    fn playhead(&self, s: &BlockSettings) -> f32 {
        let t = (self.elapsed / s.glide_s.max(1e-3)).min(1.0);
        // curve > 0: slows down as it arrives (eases in to the stop).
        // curve < 0: speeds up and slams into the stop.
        let e = 2f32.powf(s.curve * 2.0);
        let shaped = if s.curve >= 0.0 { 1.0 - (1.0 - t).powf(e) } else { t.powf(1.0 / e) };
        s.start + (s.target - s.start) * shaped
    }

    fn spawn_grain(&mut self, s: &BlockSettings, src: &Sample) {
        let Some(slot) = self.grains.iter().position(|g| !g.active) else { return };
        let n = src.data.len() as f64;

        let spray = self.bipolar() * 0.35;
        let offset = (self.jit_cur + spray) * s.jitter_span;
        let center = (self.playhead(s) + offset).rem_euclid(1.0) as f64 * n;

        let inc = 2f64.powf((self.note as f64 - 60.0) / 12.0) * (src.sample_rate as f64 / s.sr as f64);
        let span = s.grain_len as f64 * inc;
        let pos = (center - span * 0.5).rem_euclid(n);

        let p = 0.5 + 0.5 * s.spread * self.bipolar();
        let angle = p * std::f32::consts::FRAC_PI_2;
        self.grains[slot] = Grain {
            active: true,
            pos,
            inc,
            age: 0,
            len: s.grain_len.max(2),
            gl: angle.cos() * std::f32::consts::SQRT_2,
            gr: angle.sin() * std::f32::consts::SQRT_2,
        };
    }

    /// Renders one sample frame and adds it into `out`.
    #[inline]
    pub fn render(&mut self, s: &BlockSettings, src: &Sample, window: &[f32; WINDOW_LEN], out: &mut [f32; 2]) {
        if self.stage == Stage::Idle || src.data.len() < 2 {
            return;
        }

        // Envelope.
        match self.stage {
            Stage::Attack => {
                self.level += s.attack_inc;
                if self.level >= 1.0 {
                    self.level = 1.0;
                    self.stage = Stage::Decay;
                }
            }
            Stage::Decay => self.level = s.sustain + (self.level - s.sustain) * s.decay_coef,
            Stage::Release => {
                self.level *= s.release_coef;
                if self.level < 1e-4 {
                    self.kill();
                    return;
                }
            }
            Stage::Idle => {}
        }

        // Jitter: a wandering random offset that keeps the frozen sound alive.
        self.jit_timer -= 1.0;
        if self.jit_timer <= 0.0 {
            self.jit_target = self.bipolar();
            let r = self.next_rand();
            self.jit_timer = s.sr / s.jitter_rate * (0.5 + r);
        }
        let slew = 1.0 - (-std::f32::consts::TAU * s.jitter_rate * 1.5 / s.sr).exp();
        self.jit_cur += (self.jit_target - self.jit_cur) * slew;

        // Spawn grains at slightly irregular intervals (regular spacing buzzes).
        self.until_grain -= 1.0;
        if self.until_grain <= 0.0 {
            self.spawn_grain(s, src);
            let r = self.next_rand();
            self.until_grain += s.grain_interval * (0.8 + 0.4 * r);
        }

        // Play the grains.
        let data = &src.data;
        let n = data.len();
        let (mut l, mut r) = (0.0f32, 0.0f32);
        for g in self.grains.iter_mut().filter(|g| g.active) {
            let i = g.pos as usize;
            let frac = (g.pos - i as f64) as f32;
            let a = data[i % n];
            let b = data[(i + 1) % n];
            let w = window[g.age * WINDOW_LEN / g.len];
            let v = (a + (b - a) * frac) * w;
            l += v * g.gl;
            r += v * g.gr;

            g.pos += g.inc;
            if g.pos >= n as f64 {
                g.pos -= n as f64;
            }
            g.age += 1;
            if g.age >= g.len {
                g.active = false;
            }
        }

        let gain = self.level * self.velocity * s.grain_norm;
        out[0] += self.filt[0].lowpass(l, s.svf_g, s.svf_k) * gain;
        out[1] += self.filt[1].lowpass(r, s.svf_g, s.svf_k) * gain;

        self.elapsed += 1.0 / s.sr;
    }
}

pub fn hann_window() -> [f32; WINDOW_LEN] {
    let mut w = [0.0; WINDOW_LEN];
    for (i, v) in w.iter_mut().enumerate() {
        *v = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / WINDOW_LEN as f32).cos();
    }
    w
}
