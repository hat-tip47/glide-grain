//! The plugin's controls.

use nih_plug::prelude::*;
use nih_plug_egui::EguiState;
use std::sync::{Arc, RwLock};

#[derive(Params)]
pub struct GgParams {
    #[persist = "editor-state"]
    pub editor_state: Arc<EguiState>,

    /// The loaded file, saved with the project so it reloads next time.
    #[persist = "sample-path"]
    pub sample_path: Arc<RwLock<String>>,

    // --- Scan ---
    /// The key that plays the sample at its original pitch.
    #[id = "root"]
    pub root: IntParam,
    #[id = "start"]
    pub start: FloatParam,
    #[id = "target"]
    pub target: FloatParam,
    #[id = "glide"]
    pub glide: FloatParam,
    #[id = "curve"]
    pub curve: FloatParam,

    // --- Jitter ---
    #[id = "jitter"]
    pub jitter: FloatParam,
    #[id = "jrate"]
    pub jitter_rate: FloatParam,

    // --- Grains ---
    #[id = "gsize"]
    pub grain_size: FloatParam,
    #[id = "density"]
    pub density: FloatParam,
    #[id = "spread"]
    pub spread: FloatParam,

    // --- Envelope ---
    #[id = "attack"]
    pub attack: FloatParam,
    #[id = "decay"]
    pub decay: FloatParam,
    #[id = "sustain"]
    pub sustain: FloatParam,
    #[id = "release"]
    pub release: FloatParam,

    // --- Synth layer ---
    #[id = "slevel"]
    pub synth_level: FloatParam,
    #[id = "swave"]
    pub synth_wave: EnumParam<Waveform>,
    #[id = "soct"]
    pub synth_octave: IntParam,
    #[id = "sdetune"]
    pub synth_detune: FloatParam,
    #[id = "sglide"]
    pub synth_glide: FloatParam,
    #[id = "glevel"]
    pub grain_level: FloatParam,

    // --- Filter / output ---
    #[id = "cutoff"]
    pub cutoff: FloatParam,
    #[id = "reso"]
    pub resonance: FloatParam,
    #[id = "gain"]
    pub gain: FloatParam,
}

fn percent(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max: 1.0 })
        .with_unit("%")
        .with_value_to_string(formatters::v2s_f32_percentage(0))
        .with_string_to_value(formatters::s2v_f32_percentage())
}

#[derive(Enum, PartialEq, Clone, Copy)]
pub enum Waveform {
    Sine,
    Triangle,
    Saw,
    Square,
}

impl Default for GgParams {
    fn default() -> Self {
        Self {
            editor_state: EguiState::from_size(560, 620),
            sample_path: Arc::new(RwLock::new(String::new())),

            root: IntParam::new("Root Note", 48, IntRange::Linear { min: 24, max: 96 })
                .with_value_to_string(Arc::new(|n| {
                    const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
                    format!("{}{}", NAMES[n as usize % 12], n / 12 - 2)
                })),
            start: percent("Start", 0.0),
            target: percent("Target", 0.6),
            glide: time_param("Glide Time", 10.0, 20000.0, 3000.0),
            curve: FloatParam::new("Glide Curve", 0.5, FloatRange::Linear { min: -1.0, max: 1.0 })
                .with_value_to_string(Arc::new(|v| {
                    if v > 0.05 {
                        format!("Ease in {:.0}%", v * 100.0)
                    } else if v < -0.05 {
                        format!("Slam {:.0}%", -v * 100.0)
                    } else {
                        "Linear".into()
                    }
                })),

            jitter: percent("Jitter", 0.25),
            jitter_rate: FloatParam::new(
                "Jitter Speed",
                6.0,
                FloatRange::Skewed { min: 0.1, max: 40.0, factor: FloatRange::skew_factor(-2.0) },
            )
            .with_unit(" Hz")
            .with_value_to_string(formatters::v2s_f32_rounded(2)),

            grain_size: time_param("Grain Size", 5.0, 500.0, 80.0),
            density: FloatParam::new(
                "Density",
                30.0,
                FloatRange::Skewed { min: 1.0, max: 200.0, factor: FloatRange::skew_factor(-1.5) },
            )
            .with_unit(" /s")
            .with_value_to_string(formatters::v2s_f32_rounded(1)),
            spread: percent("Stereo Spread", 0.5),

            attack: time_param("Attack", 1.0, 5000.0, 50.0),
            decay: time_param("Decay", 1.0, 5000.0, 300.0),
            sustain: percent("Sustain", 0.8),
            release: time_param("Release", 1.0, 10000.0, 1500.0),

            synth_level: percent("Synth Level", 0.4),
            synth_wave: EnumParam::new("Synth Wave", Waveform::Saw),
            synth_octave: IntParam::new("Synth Octave", 0, IntRange::Linear { min: -3, max: 2 }),
            synth_detune: FloatParam::new("Synth Detune", 8.0, FloatRange::Linear { min: 0.0, max: 50.0 })
                .with_unit(" ct")
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
            synth_glide: time_param("Synth Glide", 0.0, 10000.0, 400.0),
            grain_level: percent("Grain Level", 1.0),

            cutoff: FloatParam::new(
                "Filter Cutoff",
                12000.0,
                FloatRange::Skewed { min: 40.0, max: 20000.0, factor: FloatRange::skew_factor(-2.2) },
            )
            .with_value_to_string(formatters::v2s_f32_hz_then_khz(1))
            .with_string_to_value(formatters::s2v_f32_hz_then_khz()),
            resonance: percent("Resonance", 0.1),
            gain: FloatParam::new(
                "Output",
                util::db_to_gain(-6.0),
                FloatRange::Skewed {
                    min: util::db_to_gain(-36.0),
                    max: util::db_to_gain(12.0),
                    factor: FloatRange::gain_skew_factor(-36.0, 12.0),
                },
            )
            .with_smoother(SmoothingStyle::Logarithmic(30.0))
            .with_unit(" dB")
            .with_value_to_string(formatters::v2s_f32_gain_to_db(1))
            .with_string_to_value(formatters::s2v_f32_gain_to_db()),
        }
    }
}

fn time_param(name: &str, min: f32, max: f32, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min, max, factor: FloatRange::skew_factor(-2.0) })
        .with_value_to_string(Arc::new(|v| {
            if v >= 1000.0 { format!("{:.2} s", v / 1000.0) } else { format!("{v:.0} ms") }
        }))
}
