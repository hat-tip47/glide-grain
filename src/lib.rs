//! Glide Grain: a granular instrument whose playhead glides through a sound,
//! stops at a target point, and jitters there.

use nih_plug::prelude::*;
use std::num::NonZeroU32;
use std::sync::Arc;

#[cfg(target_os = "linux")]
mod compat;
mod editor;
mod params;
mod sample;
mod voice;

use params::GgParams;
use sample::{Sample, SampleSlot};
use voice::{BlockSettings, Voice};

const NUM_VOICES: usize = 16;

pub struct GlideGrain {
    params: Arc<GgParams>,
    slot: Arc<SampleSlot>,
    sample_name: Arc<parking_lot::RwLock<String>>,
    current: Arc<Sample>,
    voices: Vec<Voice>,
    window: [f32; 1024],
    sr: f32,
    note_counter: u64,
    /// Pitch of the last note played, where the next synth glide starts from.
    last_note: Option<f32>,
}

impl Default for GlideGrain {
    fn default() -> Self {
        Self {
            params: Arc::new(GgParams::default()),
            slot: Arc::new(SampleSlot::default()),
            sample_name: Arc::new(parking_lot::RwLock::new(String::new())),
            current: Arc::new(Sample::empty()),
            voices: (0..NUM_VOICES).map(|i| Voice::new(0x9E37_79B9u32.wrapping_mul(i as u32 + 1))).collect(),
            window: voice::hann_window(),
            sr: 44100.0,
            note_counter: 0,
            last_note: None,
        }
    }
}

impl GlideGrain {
    fn note_on(&mut self, note: u8, velocity: f32) {
        self.note_counter += 1;
        let idx = self
            .voices
            .iter()
            .position(|v| !v.is_active())
            .or_else(|| {
                // Steal the oldest releasing voice, then the oldest of all.
                self.voices
                    .iter()
                    .enumerate()
                    .filter(|(_, v)| v.is_releasing())
                    .min_by_key(|(_, v)| v.age)
                    .map(|(i, _)| i)
            })
            .unwrap_or_else(|| {
                self.voices.iter().enumerate().min_by_key(|(_, v)| v.age).map(|(i, _)| i).unwrap_or(0)
            });
        let from = self.last_note.unwrap_or(note as f32);
        self.voices[idx].note_on(note, velocity, self.note_counter, from);
        self.last_note = Some(note as f32);
    }

    fn block_settings(&self) -> BlockSettings {
        let p = &self.params;
        let sr = self.sr;
        let grain_len = ((p.grain_size.value() * 0.001 * sr) as usize).max(2);
        let density = p.density.value();
        let overlap = density * grain_len as f32 / sr;
        let fc = p.cutoff.value().min(sr * 0.45);
        let coef = |ms: f32| (-5.0 / (ms * 0.001 * sr).max(1.0)).exp();
        let jitter = p.jitter.value();

        BlockSettings {
            sr,
            start: p.start.value(),
            target: p.target.value(),
            glide_s: p.glide.value() * 0.001,
            curve: p.curve.value(),
            jitter_span: jitter * jitter * 0.15,
            jitter_rate: p.jitter_rate.value(),
            grain_len,
            grain_interval: sr / density,
            grain_norm: 0.7 / overlap.max(1.0).sqrt(),
            spread: p.spread.value(),
            attack_inc: 1.0 / (p.attack.value() * 0.001 * sr).max(1.0),
            decay_coef: coef(p.decay.value()),
            sustain: p.sustain.value(),
            release_coef: coef(p.release.value()),
            svf_g: (std::f32::consts::PI * fc / sr).tan(),
            svf_k: 2.0 - 1.96 * p.resonance.value(),
            synth_level: p.synth_level.value() * 0.3,
            grain_level: p.grain_level.value(),
            synth_wave: p.synth_wave.value(),
            synth_octave: p.synth_octave.value() as f32,
            synth_detune: p.synth_detune.value(),
            synth_glide_s: p.synth_glide.value() * 0.001,
            root: p.root.value() as f32,
        }
    }
}

impl Plugin for GlideGrain {
    const NAME: &'static str = "Glide Grain";
    const VENDOR: &'static str = "Personal";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_input_channels: None,
        main_output_channels: NonZeroU32::new(2),
        ..AudioIOLayout::const_default()
    }];

    const MIDI_INPUT: MidiConfig = MidiConfig::Basic;
    const SAMPLE_ACCURATE_AUTOMATION: bool = false;

    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        editor::create(self.params.clone(), self.slot.clone(), self.sample_name.clone())
    }

    fn initialize(
        &mut self,
        _audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        _context: &mut impl InitContext<Self>,
    ) -> bool {
        self.sr = buffer_config.sample_rate;

        // Reload the sample saved with the project, or fall back to the built-in sound.
        let saved = self.params.sample_path.read().map(|p| p.clone()).unwrap_or_default();
        if self.current.data.is_empty() || self.current.path != saved {
            let sample = if saved.is_empty() {
                Sample::builtin()
            } else {
                Sample::load(std::path::Path::new(&saved)).unwrap_or_else(|e| {
                    nih_log!("could not reload {saved}: {e}");
                    let mut s = Sample::builtin();
                    s.name = format!("Built-in (couldn't find {})", saved.rsplit('/').next().unwrap_or(""));
                    s
                })
            };
            *self.sample_name.write() = sample.name.clone();
            self.current = Arc::new(sample);
        }
        true
    }

    fn reset(&mut self) {
        self.voices.iter_mut().for_each(Voice::kill);
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        self.slot.take_into(&mut self.current);
        let settings = self.block_settings();

        let mut next_event = context.next_event();
        for (i, mut frame_out) in buffer.iter_samples().enumerate() {
            while let Some(event) = next_event {
                if event.timing() > i as u32 {
                    break;
                }
                match event {
                    NoteEvent::NoteOn { note, velocity, .. } => self.note_on(note, velocity),
                    NoteEvent::NoteOff { note, .. } => self
                        .voices
                        .iter_mut()
                        .filter(|v| v.note == note && v.is_active() && !v.is_releasing())
                        .for_each(Voice::note_off),
                    NoteEvent::Choke { note, .. } => {
                        self.voices.iter_mut().filter(|v| v.note == note).for_each(Voice::kill)
                    }
                    _ => {}
                }
                next_event = context.next_event();
            }

            let mut frame = [0.0f32; 2];
            for v in self.voices.iter_mut().filter(|v| v.is_active()) {
                v.render(&settings, &self.current, &self.window, &mut frame);
            }

            let gain = self.params.gain.smoothed.next();
            for (ch, sample) in frame_out.iter_mut().enumerate() {
                *sample = frame[ch.min(1)] * gain;
            }
        }

        ProcessStatus::Normal
    }
}

impl ClapPlugin for GlideGrain {
    const CLAP_ID: &'static str = "personal.glide-grain";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("Granular instrument: glide through a sound, freeze, and jitter");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] =
        &[ClapFeature::Instrument, ClapFeature::Synthesizer, ClapFeature::Sampler, ClapFeature::Stereo];
}

impl Vst3Plugin for GlideGrain {
    const VST3_CLASS_ID: [u8; 16] = *b"GlideGrainPersnl";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Instrument, Vst3SubCategory::Synth, Vst3SubCategory::Sampler];
}

nih_export_clap!(GlideGrain);
nih_export_vst3!(GlideGrain);

#[cfg(test)]
mod tests {
    use super::*;

    /// Plays a 3-note chord for 6 s (then releases) through the real voice
    /// engine and checks the output is audible, finite and not clipping.
    #[test]
    fn renders_chord() {
        let mut gg = GlideGrain::default();
        gg.sr = 48000.0;
        gg.current = Arc::new(Sample::builtin());
        for n in [45u8, 57, 60, 64] {
            gg.note_on(n, 0.8);
        }
        let s = gg.block_settings();
        let total = (gg.sr * 9.0) as usize;
        let mut out = Vec::with_capacity(total * 2);
        for i in 0..total {
            if i == (gg.sr * 6.0) as usize {
                gg.voices.iter_mut().for_each(Voice::note_off);
            }
            let mut f = [0.0f32; 2];
            for v in gg.voices.iter_mut() {
                v.render(&s, &gg.current, &gg.window, &mut f);
            }
            let g = util::db_to_gain(-6.0);
            out.push(f[0] * g);
            out.push(f[1] * g);
        }

        assert!(out.iter().all(|v| v.is_finite()), "NaN/inf in output");
        let peak = out.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        let rms = (out.iter().map(|v| v * v).sum::<f32>() / out.len() as f32).sqrt();
        println!("peak {peak:.3}  rms {rms:.4}  voices still active after release: {}",
            gg.voices.iter().filter(|v| v.is_active()).count());
        assert!(rms > 0.01, "too quiet");
        assert!(peak < 1.0, "clipping");

        if let Ok(path) = std::env::var("GG_RENDER") {
            let spec = hound::WavSpec { channels: 2, sample_rate: 48000, bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float };
            let mut w = hound::WavWriter::create(path, spec).unwrap();
            out.iter().for_each(|v| w.write_sample(*v).unwrap());
            w.finalize().unwrap();
        }
    }

    /// Synth only, sine wave: note 48 then note 72. The second note should
    /// start near 48's pitch and arrive at 72's (an octave = double the
    /// zero crossings, so two octaves is about 4x).
    #[test]
    fn synth_glides_between_notes() {
        let mut gg = GlideGrain::default();
        gg.sr = 48000.0;
        gg.current = Arc::new(Sample::builtin());
        let mut s = gg.block_settings();
        s.grain_level = 0.0;
        s.synth_wave = params::Waveform::Sine;
        s.synth_detune = 0.0;
        s.synth_glide_s = 0.4;
        s.attack_inc = 1.0;

        gg.note_on(48, 1.0);
        gg.voices.iter_mut().for_each(Voice::kill);
        gg.note_on(72, 1.0);

        let mut buf = Vec::new();
        for _ in 0..(48000.0 * 0.6) as usize {
            let mut f = [0.0f32; 2];
            for v in gg.voices.iter_mut() {
                v.render(&s, &gg.current, &gg.window, &mut f);
            }
            buf.push(f[0]);
        }
        let crossings = |w: &[f32]| w.windows(2).filter(|p| p[0] < 0.0 && p[1] >= 0.0).count();
        let win = 4800; // 100 ms
        let start = crossings(&buf[..win]);
        let end = crossings(&buf[buf.len() - win..]);
        println!("cycles per 100 ms: start {start}, end {end}");
        assert!(end as f32 > start as f32 * 2.5, "pitch didn't glide up");
    }
}
