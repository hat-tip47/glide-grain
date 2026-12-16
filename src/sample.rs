//! Source audio: loading WAV files and generating the built-in sound.

use parking_lot::Mutex;
use std::path::Path;
use std::sync::Arc;

/// A mono audio buffer the grains read from.
pub struct Sample {
    pub data: Vec<f32>,
    pub sample_rate: f32,
    pub name: String,
    /// Empty for the built-in sound.
    pub path: String,
}

impl Sample {
    pub fn empty() -> Self {
        Self { data: Vec::new(), sample_rate: 44100.0, name: String::new(), path: String::new() }
    }

    /// Load a WAV file and mix it down to mono.
    pub fn load(path: &Path) -> Result<Self, String> {
        let mut reader = hound::WavReader::open(path).map_err(|e| e.to_string())?;
        let spec = reader.spec();
        let channels = spec.channels.max(1) as usize;
        // Cap at 10 minutes so a huge file can't eat all memory.
        let max_frames = spec.sample_rate as usize * 600;

        let interleaved: Vec<f32> = match spec.sample_format {
            hound::SampleFormat::Float => reader
                .samples::<f32>()
                .take(max_frames * channels)
                .collect::<Result<_, _>>()
                .map_err(|e| e.to_string())?,
            hound::SampleFormat::Int => {
                let scale = 1.0 / (1u64 << (spec.bits_per_sample.saturating_sub(1))) as f32;
                reader
                    .samples::<i32>()
                    .take(max_frames * channels)
                    .map(|s| s.map(|v| v as f32 * scale))
                    .collect::<Result<_, _>>()
                    .map_err(|e| e.to_string())?
            }
        };

        let data: Vec<f32> = interleaved
            .chunks(channels)
            .map(|frame| frame.iter().sum::<f32>() / channels as f32)
            .collect();
        if data.len() < 64 {
            return Err("file is too short".into());
        }

        Ok(Self {
            data,
            sample_rate: spec.sample_rate as f32,
            name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            path: path.to_string_lossy().into_owned(),
        })
    }

    /// A 4-second sound whose tone changes a lot from start to end, so that
    /// scanning through it gives very different results at each position:
    /// dark and soft at the start, bright and vocal in the middle, metallic
    /// and bell-like at the end.
    pub fn builtin() -> Self {
        let sr = 44100.0f32;
        let len = (sr * 4.0) as usize;
        let base = 110.0f32;
        let partials = 48;
        let mut phases = vec![0.0f32; partials];
        let mut data = vec![0.0f32; len];
        let two_pi = std::f32::consts::TAU;

        for (i, out) in data.iter_mut().enumerate() {
            let u = i as f32 / len as f32;
            // Brightness peaks in the middle of the sound.
            let tilt = 2.6 - 1.9 * (std::f32::consts::PI * u).sin();
            // A vowel-like resonance sweeping upward.
            let formant = 300.0 + 2400.0 * u;
            // Partials drift out of tune toward the end, giving a bell tone.
            let inharm = 0.0012 * u * u;
            let mut s = 0.0;
            for k in 1..=partials {
                let kf = k as f32;
                let freq = base * kf * (1.0 + inharm * kf * kf);
                if freq > sr * 0.45 {
                    break;
                }
                let d = (freq - formant) / 350.0;
                let amp = kf.powf(-tilt) * (1.0 + 4.0 * (-d * d).exp());
                phases[k - 1] = (phases[k - 1] + freq / sr) % 1.0;
                s += amp * (two_pi * phases[k - 1]).sin();
            }
            *out = s;
        }

        let peak = data.iter().fold(0.0f32, |m, v| m.max(v.abs())).max(1e-6);
        // Short fades so the ends don't click.
        let fade = (sr * 0.01) as usize;
        for i in 0..fade {
            let g = i as f32 / fade as f32;
            data[i] *= g;
            data[len - 1 - i] *= g;
        }
        data.iter_mut().for_each(|v| *v *= 0.8 / peak);

        Self { data, sample_rate: sr, name: "Built-in sound".into(), path: String::new() }
    }
}

/// Hands a newly loaded sample from the loading thread to the audio thread
/// without the audio thread ever waiting or freeing memory.
#[derive(Default)]
pub struct SampleSlot {
    inner: Mutex<SlotInner>,
}

#[derive(Default)]
struct SlotInner {
    sample: Option<Arc<Sample>>,
    fresh: bool,
}

impl SampleSlot {
    /// Called from a background thread. Any old sample left in the slot is
    /// freed here, off the audio thread.
    pub fn publish(&self, sample: Sample) {
        let mut inner = self.inner.lock();
        inner.sample = Some(Arc::new(sample));
        inner.fresh = true;
    }

    /// Called from the audio thread: swaps in a fresh sample if there is one.
    /// The old one is parked in the slot to be freed later by `publish`.
    pub fn take_into(&self, current: &mut Arc<Sample>) {
        if let Some(mut inner) = self.inner.try_lock() {
            if inner.fresh {
                if let Some(new) = inner.sample.as_mut() {
                    std::mem::swap(new, current);
                }
                inner.fresh = false;
            }
        }
    }
}
