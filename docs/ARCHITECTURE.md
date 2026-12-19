# Architecture Guide

This document explains how Geno-1's code is organized — the system shape, the patterns that explain
most of it, and the audio/visual pipelines. For controls and the build/run/deploy commands see the
[README](../README.md); the backlog of intended work lives in [`TODO.md`](TODO.md).

## System Overview

Geno-1 is a single Rust crate (`app-web`) compiled to WebAssembly. Two loops drive it: an audio-clock
scheduler ([`scheduler.rs`](../src/scheduler.rs)) advances a deterministic music engine and schedules
notes ahead through a Web Audio graph, and a `requestAnimationFrame` loop ([`frame/mod.rs`](../src/frame/mod.rs))
drains a shared input queue, fires timed visual pulses, modulates global effects from pointer gestures,
updates per-voice spatial audio, and renders an audio-reactive wave field with WebGPU. A deterministic
composed-piece model ([`core/piece.rs`](../src/core/piece.rs)) can take over those same controls for
video capture: one seed drives tempo, tuning, voice positions, swirl, ripples, and the matching offline
audio export. The core logic (engine, arrangement, key maps, picking, the key→command mapping) is plain
host-testable Rust; everything browser-facing is gated to the wasm target.

Three subsystems share memory in that one module: an **audio engine** (generation and spatial sound), a
**visual engine** (the WebGPU wave field and post-processing), and an **interaction layer** (keyboard
and pointer translated into engine and audio changes). The target is desktop browsers with WebGPU —
there is no WebGL fallback, and mobile is not a focus.

![System overview](diagrams/system-overview.png)

_Diagrams (Graphviz sources + rendered PNGs) live in [diagrams/](diagrams/README.md)._

## Core Patterns

Geno-1 is small, but it leans on a consistent set of patterns. Knowing these explains most of the
code, and new code should fit one of them rather than inventing a parallel mechanism.

### The engine core (`core/`, `input`, `events::keymap`, `events::command`)

- **Host-testable core, wasm-gated shell.** [`lib.rs`](../src/lib.rs) exports `core`, `events`, and
  `input` unconditionally and gates everything browser-facing (`audio`, `render`, `frame`, `wasm_app`,
  `constants`, …) behind `#[cfg(target_arch = "wasm32")]`. Pure logic — the music engine, key tables,
  ray-picking, the key→command map — compiles and is unit-tested on the host; Web Audio / WebGPU / DOM
  code never leaks into it. **New logic that can be expressed without the browser belongs here so it
  stays testable.**
- **Strongly-typed domain units.** [`units.rs`](../src/core/units.rs) wraps the domain's numbers in
  `Copy` newtypes — `MidiNote`, `Hz`, `Cents`, `Bpm`, `VoiceIndex` — so a frequency can't be passed
  where a note is expected and a voice index can't be confused with any other `usize`. Domain rules
  (clamps, `MidiNote::to_hz`, `Bpm::eighth_step_seconds`) live on the types, applied uniformly.
- **Deterministic, seeded engine.** [`MusicEngine`](../src/core/music.rs) owns per-voice `StdRng`s
  plus one `aux_rng`, all derived from a single base seed by hash-mixing, so a seed reproduces the
  music and every randomized action — including the `T` key (`randomize_root_and_mode`) — is
  deterministic and host-testable. No wall-clock, no I/O in the engine.
- **Deterministic composed piece.** [`PieceArrangement`](../src/core/piece.rs) is pure Rust. It maps
  `(seed, duration, time)` to a [`PieceMoment`](../src/core/piece.rs): five-section macro form, BPM,
  just-tuned root/scale, detune, voice positions, trigger probabilities, scripted swirl/ripples, and
  continuous sculpture audio targets. The live frame loop and the offline audio renderer consume the
  same moments.
- **One grid step at a time.** [`MusicEngine::step`](../src/core/music.rs) advances exactly one
  eighth-note grid step, pushing any triggered notes. The audio scheduler drives it directly on the
  audio clock; `tick(dt)` wraps it in a wall-clock accumulator for the host tests. No wall-clock or
  audio I/O lives in the engine.
- **Plain structs, not an ECS.** The voice set is tiny and fixed, so the engine holds `Vec<VoiceState>`
  + `Vec<VoiceConfig>` as plain fields and iterates them in `step`.
- **Pure functions for math/lookup.** [`midi_to_hz`](../src/core/music.rs),
  [`quantize_uvx_to_hz`](../src/core/music.rs), [`harmony_color`](../src/core/music.rs) (root +
  scale → scene colour), [`scale_name`](../src/core/music.rs),
  [`control_uv` / `control_world_position` / `voice_world_spread`](../src/core/controls.rs),
  [`SessionSnapshot`](../src/core/session.rs) (URL hash preset serialisation/restoration),
  [`ray_sphere` / `nearest_index_by_uvx`](../src/input.rs), [`screen_to_world_ray`](../src/camera.rs),
  [`root_midi_for_key` / `mode_scale_for_digit`](../src/events/keymap.rs), and
  [`command_for_key`](../src/events/command.rs) are pure and host-tested. The 64 host tests include
  a golden snapshot of the engine's seeded note sequence, cent-level tuning accuracy across all 13
  scales, URL hash preset roundtrip and bounds checks, click quantisation, harmonic drift, 3D
  control and portrait layout checks, and `naga` validation of all three WGSL shaders.

### Input

- **Pure key→command mapping.** [`command_for_key`](../src/events/command.rs) maps a key (+ shift) to
  an `InputCommand` with no side effects, so it is host-tested. The keyboard closure
  ([`keyboard.rs`](../src/events/keyboard.rs)) is a thin shell: map the key, enqueue the command,
  `preventDefault` if needed. There is exactly one `window` `keydown` listener — the help toggle is a
  normal command, not a separate listener. The closure also resumes the `AudioContext`, as the overlay
  buttons do: browsers unlock audio only inside the gesture, and the frame loop runs after it.
- **One input command queue (plus low-latency note trigger).** Discrete intents — keyboard actions,
  in-scene control clicks, tempo dial updates, voice mute/solo/reseed, control pulses, and ripples —
  are pushed as [`InputCommand`](../src/events/command.rs) values onto a shared `VecDeque` and drained
  in [`FrameContext::apply_input_commands`](../src/frame/commands.rs). Empty-space click-to-play notes bypass
  the queue and schedule directly on `AudioContext::current_time()` with `AdsrEnvelope::CLICK` inside
  [`pointer.rs`](../src/events/pointer.rs) (also resuming `AudioContext` on `pointerdown`), cutting
  gesture latency while keeping ripples and UI updates frame-ordered.

### Audio scheduling (`scheduler.rs` + `scheduler-worker.js`)

- **Worker-driven lookahead scheduler on the audio clock.** Note generation and scheduling run off
  the render frame. An [`AudioScheduler`](../src/scheduler.rs) ticked every 25 ms by a dedicated Web
  Worker ([`scheduler-worker.js`](../scheduler-worker.js), with a `window.setInterval` fallback if
  workers fail or are unavailable) advances the engine one grid step (`RhythmGrid`) at a time and
  schedules each note at its exact `AudioContext` time ~0.15 s ahead, so timing stays smooth even
  when a tab is backgrounded. It emits timed visual pulses (`(voice, audio_time, velocity, pitch)`)
  that the frame loop fires when they sound.

### The frame loop (`src/frame/`)

![Frame pipeline](diagrams/frame-pipeline.png)

- **Focused sub-states and ordered systems.** [`FrameContext`](../src/frame/mod.rs) composes four
  explicit sub-states in [`state.rs`](../src/frame/state.rs) (`AudioFrameState`, `InteractionState`,
  `VisualState`, `CompositionState`) and delegates command draining to
  [`commands.rs`](../src/frame/commands.rs) and ordered per-frame systems to
  [`systems.rs`](../src/frame/systems.rs): `apply_input_commands` → `sync_harmonic_drift_hint` →
  `update_pulses` → `update_controls_ui` → `update_swirl_and_fx` → `update_spatial_audio` →
  `update_sculpture_audio` → `update_ambient` → `render_scene`.
- **Interior mutability with scoped borrows.** Shared mutable state — the engine, `paused`, the input
  queue, the visual `pulses`, and the pointer's hover/drag state — is held in `Rc<RefCell<_>>` and
  shared between the RAF loop and the event closures. Borrows are deliberately scoped and dropped before
  re-borrowing or calling out — the single-threaded discipline that keeps `RefCell` from panicking.

### WASM runtime & shared state

- **`wasm-bindgen` facade.** [`wasm_app::start`](../src/wasm_app.rs) is the only `#[wasm_bindgen(start)]`
  surface; it builds the graph and hands off to the frame loop. Additional `wasm-bindgen` exports
  (`start_arrangement`, `generate_piece`, `fps`, `is_ready`) form the headless production control
  surface used by `scripts/produce.mjs`; JS still holds no application state.
- **Aggregate / parameter-object structs.** Per-frame state and resources are bundled into one
  [`FrameContext`](../src/frame/mod.rs); likewise [`FxBuses`](../src/audio/buses.rs) /
  [`VoiceRouting`](../src/audio/voices.rs) and
  [`InputWiring`](../src/events/pointer.rs). One struct in, one `frame()` method out.
- **Closure-and-`forget` event wiring.** Every listener follows `Closure::wrap(Box::new(move |ev| …))`
  → `add_event_listener_with_callback` → `closure.forget()` for a `'static` lifetime; the RAF loop is a
  self-rescheduling `Rc<RefCell<Option<Closure>>>` ([`start_loop`](../src/frame/mod.rs)).
- **Optional subsystems degrade gracefully.** `gpu: Option<GpuState>` and `analyser: Option<AnalyserNode>`
  let the app run (and the headless test pass) without WebGPU or an analyser; [`init_gpu`](../src/frame/mod.rs)
  returns `None` and marks the page `no-webgpu` instead of panicking; the stylesheet then shows a
  notice in the help panel and a note on the empty stage.
- **Once-guard and module singletons.** A `static STARTED: AtomicBool` guards one-time init; a
  `thread_local! MASTER_UNMUTED_GAIN` in [`audio/mod.rs`](../src/audio/mod.rs) remembers the pre-mute gain.
- **Shareable URL hash presets.** [`SessionSnapshot`](../src/core/session.rs) parses `#root=...&scale=...&bpm=...`
  on startup in [`wasm_app.rs`](../src/wasm_app.rs) and syncs live parameter changes back via
  `history.replaceState` inside [`commands.rs`](../src/frame/commands.rs) (disabled during composed-piece mode).

### Audio graph (`src/audio/`)

See the [audio graph diagram](diagrams/audio-graph.png) for the full signal flow. The audio subsystem
is split into focused modules: `mod.rs` (public facade, mute toggle, analyser, offline render),
`dsp.rs` (filters, shapers, brown noise, convolution IR), `buses.rs` (FX buses + `SculptureLayer`),
`voices.rs` (per-voice routing + dual highpass/lowpass filters), and `synth.rs` (ADSR envelopes,
optional FM modulator, bounded `ActiveNote` pool).

Each note runs an oscillator (plus optional decaying FM modulator) → ADSR envelope `GainNode` →
voice `GainNode` → per-voice highpass & lowpass `BiquadFilterNode`s → mid-dip peaking filter →
`PannerNode` (HRTF) into the master bus with convolution reverb, feedback delay, saturation, and
compression; filter cutoffs respond smoothly to voice pulses, swirl energy, distance, and `[`/`]`
brightness scaling. Around those event voices, a persistent sculpture layer adds the sustained pad,
centred sub, brown-weighted noise bed, starfield harmonics, and shimmer send.

- **Construction via factories returning bundle structs.** [`build_fx_buses`](../src/audio/buses.rs) →
  `FxBuses`, [`wire_voices`](../src/audio/voices.rs) → `VoiceRouting`, and
  [`create_analyser`](../src/audio/mod.rs) build the Web Audio graph once and return structs of the
  nodes the frame loop modulates.
- **Fire-and-forget JS calls (`_ = …`).** Node `connect` / `set_value` / ramp calls return `Result`s
  whose failure is non-fatal; they are discarded with `_ = …`, reserving real handling for construction.
- **Errors as `anyhow` at construction boundaries.** The `build_*` / `wire_*` factories and `init()`
  all use `anyhow::Result` + `?`, carrying the failing node's name; init shows a user-facing DOM
  message on failure. Per-frame code never returns `Result`.
- **Bounded note pool.** [`trigger_one_shot`](../src/audio/synth.rs) returns the `ActiveNote`
  (oscillator + optional FM modulator/gain + envelope gain + stop time) it creates, and
  [`spawn_note`](../src/audio/synth.rs) tracks it in a shared pool, disconnecting finished nodes and
  capping concurrency at `MAX_POLYPHONY`. Both the scheduler and direct pointer clicks spawn through it.
- **Shared live/offline graph.** The same bus and voice builders run on `AudioContext` for live
  playback and `OfflineAudioContext` for `generate_piece`. Offline rendering replays the arrangement
  timeline, schedules the same `MusicEngine` notes, and passes the stereo buffer through
  [`mastering.rs`](../src/mastering.rs) for LUFS normalization, mono low bass, true-peak limiting,
  and 24-bit WAV encoding.

References: [Web Audio API](https://developer.mozilla.org/en-US/docs/Web/API/Web_Audio_API),
[OscillatorNode](https://developer.mozilla.org/en-US/docs/Web/API/OscillatorNode),
[PannerNode](https://developer.mozilla.org/en-US/docs/Web/API/PannerNode) /
[AudioListener](https://developer.mozilla.org/en-US/docs/Web/API/AudioListener),
[ConvolverNode](https://developer.mozilla.org/en-US/docs/Web/API/ConvolverNode),
[DelayNode](https://developer.mozilla.org/en-US/docs/Web/API/DelayNode),
[WaveShaperNode](https://developer.mozilla.org/en-US/docs/Web/API/WaveShaperNode),
[AnalyserNode](https://developer.mozilla.org/en-US/docs/Web/API/AnalyserNode).

### Rendering (`render/`)

See the [render pipeline diagram](diagrams/render-pipeline.png) for the passes: a fullscreen **waves**
pass (`waves.wgsl`) writes layered noise sheets with swirl displacement, per-voice displacement and
point lighting, and a 4-slot concurrent ripple ring buffer into an HDR (`Rgba16Float`) target; a
**controls** pass (`controls.wgsl`) blends smoked-glass 3D control orbs, portrait-aware spatial voice
spheres with note-triggered embers, listener tether lines, and the drag boundary into the same HDR
target (faded to zero during composed-piece capture); then a **bright** pass extracts highlights, a
**separable blur** builds bloom, and a **composite** pass applies ACES tonemapping, vignette, a hue
warp, and film grain to the swapchain (`post.wgsl`).

- **Resource-bundle structs + factories** (the GPU mirror of the audio side):
  [`WavesResources` / `create_waves_resources`](../src/render/waves.rs),
  [`ControlsResources` / `create_controls_resources`](../src/render/controls.rs), `PostResources`,
  `RenderTargets`, with shared builders [`create_color_texture` / `make_post_pipeline`](../src/render/helpers.rs).
- **Shared control geometry.** [`core/controls.rs`](../src/core/controls.rs) computes the control orb
  UVs, world positions, and radii consumed by both CPU ray-picking and `controls.wgsl` projection so
  hit targets and visuals never drift apart.
- **`#[repr(C)]` Pod uniforms.** GPU-facing data is `bytemuck::Pod` / `Zeroable` (`WavesUniforms`,
  `VoicePacked`) uploaded straight to uniform buffers ([`waves.rs`](../src/render/waves.rs)).
- **Ping-pong offscreen targets.** Bloom runs HDR → half-res `bloom_a` / `bloom_b` ping-pong, recreated
  on resize (`RenderTargets`).

References: [WebGPU API](https://developer.mozilla.org/en-US/docs/Web/API/WebGPU_API),
[wgpu](https://docs.rs/wgpu), [WGSL spec](https://www.w3.org/TR/WGSL/).

### Tuning

- **Const defaults, runtime `Config`.** [`constants.rs`](../src/constants.rs) holds the named tuning
  values as the compile-time defaults. The interactive-feel subset (inertial swirl, swirl energy, and
  the global FX it drives) is mirrored into a cloneable [`Config`](../src/constants.rs) seeded from
  those consts via `Default`; the frame holds one `Config` and the swirl/FX systems read it, so a preset
  or live-tuning layer can vary the feel without a rebuild. Structural constants (camera, picking,
  bloom, click-to-note mapping) stay compile-time.

## Intentional Boundaries

Deliberate choices, so they are not mistaken for missing patterns:

- **Continuous manipulation stays frame-coupled.** Voice drag (`pointermove` → `set_voice_position`)
  and the pointer swirl are continuous, per-frame manipulations rather than discrete intents, so they
  update state directly instead of going through the command queue.
- **Direct click-to-note scheduling.** The pointer handler quantises empty-space taps to the active
  scale, root, and detune and schedules the one-shot note directly on `AudioContext::current_time()`
  with `AdsrEnvelope::CLICK` to avoid a 1-frame audio delay, while still pushing the visual click
  ripple through `InputCommand`.

## Future Directions

Patterns worth extending (see [`TODO.md`](TODO.md) for the full backlog):

- Extend `Config` to the remaining tuning groups (sends, pulse, analyser, render strength) and add a
  preset/serialization layer on top of it.
- Capture/restore engine + RNG state for deterministic session replay.
- Route future input sources (touch, MIDI) through `InputCommand` rather than new listeners.

## Codebase Map

| Module | Path | Role | Host-testable |
| --- | --- | --- | --- |
| **core** | [`src/core/`](../src/core/) | Generative engine, scales, synth/grid/memory types (`synth.rs`), 3D control geometry (`controls.rs`), URL hash presets (`session.rs`), and domain units (`units.rs`). | ✅ |
| **piece** | [`src/core/piece.rs`](../src/core/piece.rs) | Drift Lattice arrangement, scripted macro controls, and continuous audio targets. | ✅ |
| **input** | [`src/input.rs`](../src/input.rs) | Pure picking math (`ray_sphere`, nearest-by-UV) + pointer/drag state. | ✅ |
| **events** | [`src/events/`](../src/events/) | `keymap` + `command` (pure, tested), `keyboard`, and `pointer` (3D control picking + direct low-latency click-to-play). | partial |
| **audio** | [`src/audio/`](../src/audio/) | Modular Web Audio graph (`mod.rs`, `dsp.rs`, `buses.rs`, `voices.rs`, `synth.rs`) with ADSR, optional FM, and dual filters. | wasm-only |
| **mastering** | [`src/mastering.rs`](../src/mastering.rs) | Offline mastering, loudness/peak analysis, and 24-bit WAV encoding. | ✅ |
| **scheduler** | [`src/scheduler.rs`](../src/scheduler.rs), [`scheduler-worker.js`](../scheduler-worker.js) | Web Worker lookahead audio-clock scheduler (with `setInterval` fallback): drives `engine.step`, schedules notes, emits timed pulses. | wasm-only |
| **render** | [`src/render.rs`](../src/render.rs), [`src/render/`](../src/render/) | WebGPU pipelines: waves, 3D controls & spatial mixing visuals, bloom, post, targets. | wasm-only |
| **frame** | [`src/frame/`](../src/frame/) | Modular RAF loop (`mod.rs`, `state.rs`, `commands.rs`, `systems.rs`) with focused audio/interaction/visual/composition sub-states. | wasm-only |
| **wasm_app** | [`src/wasm_app.rs`](../src/wasm_app.rs) | `#[wasm_bindgen(start)]` entry; builds the graph, wires input, starts the loop. | wasm-only |
| **constants** | [`src/constants.rs`](../src/constants.rs) | Tuning constants and the runtime `Config`. | wasm-only |
| **dom / overlay / camera** | [`src/`](../src/) | Canvas sizing, hint/help overlay, view math. | mixed |
