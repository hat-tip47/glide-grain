//! The plugin window: a sample loader and the controls.

use crate::params::GgParams;
use crate::sample::{Sample, SampleSlot};
use nih_plug::prelude::*;
use nih_plug_egui::{create_egui_editor, egui, widgets::ParamSlider};
use parking_lot::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub fn create(
    params: Arc<GgParams>,
    slot: Arc<SampleSlot>,
    sample_name: Arc<RwLock<String>>,
) -> Option<Box<dyn Editor>> {
    let dialog_open = Arc::new(AtomicBool::new(false));

    create_egui_editor(
        params.editor_state.clone(),
        (),
        |_, _| {},
        move |ctx, setter, _| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.heading("Glide Grain");
                ui.label(format!("Sound: {}", sample_name.read()));

                ui.horizontal(|ui| {
                    let busy = dialog_open.load(Ordering::Relaxed);
                    if ui.add_enabled(!busy, egui::Button::new("Load sample…")).clicked() {
                        open_file_dialog(&params, &slot, &sample_name, &dialog_open);
                    }
                    if ui.button("Use built-in sound").clicked() {
                        let (slot, name, path) =
                            (slot.clone(), sample_name.clone(), params.sample_path.clone());
                        std::thread::spawn(move || {
                            let s = Sample::builtin();
                            *name.write() = s.name.clone();
                            if let Ok(mut p) = path.write() {
                                p.clear();
                            }
                            slot.publish(s);
                        });
                    }
                });
                ui.separator();

                egui::ScrollArea::vertical().show(ui, |ui| {
                    let p = &params;
                    ui.horizontal(|ui| {
                        ui.strong("Root Note");
                        ui.add(ParamSlider::for_param(&p.root, setter).with_width(200.0));
                        ui.label("(the key that plays your sample at its normal pitch: lower it to make every key brighter)");
                    });
                    section(ui, setter, "Scan", &[&p.start, &p.target, &p.glide, &p.curve]);
                    section(ui, setter, "Jitter", &[&p.jitter, &p.jitter_rate]);
                    section(ui, setter, "Grains", &[&p.grain_size, &p.density, &p.spread]);
                    ui.add_space(6.0);
                    ui.strong("Synth Layer");
                    egui::Grid::new("synth").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
                        ui.label(p.synth_level.name());
                        ui.add(ParamSlider::for_param(&p.synth_level, setter).with_width(300.0));
                        ui.end_row();
                        ui.label(p.synth_wave.name());
                        ui.add(ParamSlider::for_param(&p.synth_wave, setter).with_width(300.0));
                        ui.end_row();
                        ui.label(p.synth_octave.name());
                        ui.add(ParamSlider::for_param(&p.synth_octave, setter).with_width(300.0));
                        ui.end_row();
                        ui.label(p.synth_detune.name());
                        ui.add(ParamSlider::for_param(&p.synth_detune, setter).with_width(300.0));
                        ui.end_row();
                        ui.label(p.synth_glide.name());
                        ui.add(ParamSlider::for_param(&p.synth_glide, setter).with_width(300.0));
                        ui.end_row();
                        ui.label(p.grain_level.name());
                        ui.add(ParamSlider::for_param(&p.grain_level, setter).with_width(300.0));
                        ui.end_row();
                    });
                    section(ui, setter, "Envelope", &[&p.attack, &p.decay, &p.sustain, &p.release]);
                    section(ui, setter, "Filter & Output", &[&p.cutoff, &p.resonance, &p.gain]);
                });
            });
        },
    )
}

fn section(ui: &mut egui::Ui, setter: &ParamSetter, title: &str, params: &[&FloatParam]) {
    ui.add_space(6.0);
    ui.strong(title);
    egui::Grid::new(title).num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
        for param in params {
            ui.label(param.name());
            ui.add(ParamSlider::for_param(*param, setter).with_width(300.0));
            ui.end_row();
        }
    });
}

/// Opens the desktop's file picker on a background thread (so the DAW never
/// freezes), loads the chosen WAV there, then hands it to the audio thread.
fn open_file_dialog(
    params: &Arc<GgParams>,
    slot: &Arc<SampleSlot>,
    sample_name: &Arc<RwLock<String>>,
    dialog_open: &Arc<AtomicBool>,
) {
    dialog_open.store(true, Ordering::Relaxed);
    let (slot, name, path_store, open) =
        (slot.clone(), sample_name.clone(), params.sample_path.clone(), dialog_open.clone());

    std::thread::spawn(move || {
        // Re-enable the button when this thread ends, even if it fails.
        struct Reopen(Arc<AtomicBool>);
        impl Drop for Reopen {
            fn drop(&mut self) {
                self.0.store(false, Ordering::Relaxed);
            }
        }
        let _reopen = Reopen(open);

        let mut dialog = rfd::FileDialog::new().set_title("Load sample").add_filter("WAV audio", &["wav", "WAV"]);
        // Start in Bitwig's sound library if it's there.
        if let Ok(home) = std::env::var("HOME") {
            let lib = std::path::Path::new(&home).join(".BitwigStudio/installed-packages");
            if lib.is_dir() {
                dialog = dialog.set_directory(lib);
            }
        }

        if let Some(file) = dialog.pick_file() {
            match Sample::load(&file) {
                Ok(s) => {
                    *name.write() = s.name.clone();
                    if let Ok(mut p) = path_store.write() {
                        *p = s.path.clone();
                    }
                    slot.publish(s);
                }
                Err(e) => *name.write() = format!("Couldn't load that file: {e}"),
            }
        }
    });
}
