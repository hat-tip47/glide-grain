# Glide Grain

A granular instrument plugin (CLAP and VST3) for Linux. Each note sends a
playhead gliding through a sound. It slows to a stop at a target point, then
hovers there with jitter, turning any sample into evolving pads, drones and
textures. A simple synth layer underneath can glide its pitch on its own.

## Download

Linux builds (CLAP and VST3) are on the [Releases page](../../releases).
**Windows versions coming soon.**

## Features

- **Glide**: every note starts at **Start** and travels to **Target** over the
  **Glide** time. **Glide Curve** shapes the journey, from easing in to easing out.
- **Freeze and jitter**: once it arrives, the playhead stays at the target.
  **Jitter** and **Jitter Rate** keep it moving around that spot.
- **Grains**: **Grain Size**, **Density** and stereo **Spread**.
- **Load any WAV sample**, or use the built-in sound. The sample's path is saved
  with your project, so it reloads next time. **Root Note** sets the key that
  plays the sample at its original pitch.
- **Synth layer**: **Synth Wave**, **Synth Octave**, **Synth Detune** and its own
  **Synth Glide** (portamento), mixed against the grains with **Synth Level** and
  **Grain Level**.
- **Amp envelope** (Attack, Decay, Sustain, Release), **low-pass filter** (Cutoff,
  Resonance) and **Gain**.
- 16-voice polyphony.

## Building

Requires Rust (stable).

```sh
cargo xtask bundle glide_grain --release
./install.sh
```

`install.sh` copies the CLAP and VST3 bundles into `~/.clap` and `~/.vst3`. It
swaps the files in with a rename, so it's safe to run while a host has the old
version loaded. Restart the host, or re-add the plugin, to pick up the new one.

Run the tests with:

```sh
cargo test --release --lib
```

Set `GG_RENDER=<file.wav>` to also write the test render to a WAV file you can
listen to.

### Flatpak hosts

The plugin is built to load inside the Flatpak version of Bitwig Studio:

- `src/compat.rs` provides a few maths functions missing from the sandbox's older glibc.
- The file picker uses the desktop portal (via `rfd`), not GTK.

## Built with

- [nih-plug](https://github.com/robbert-vdh/nih-plug) and nih_plug_egui
- [rfd](https://github.com/PolyMeilex/rfd) for the file picker

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).
