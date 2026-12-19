# Geno-1: Drift Lattice

<div align="center">

![Rust](https://img.shields.io/badge/Rust-000000?style=for-the-badge&logo=rust&logoColor=white)
![WebAssembly](https://img.shields.io/badge/WebAssembly-654FF0?style=for-the-badge&logo=webassembly&logoColor=white)
![WebGPU](https://img.shields.io/badge/WebGPU-005A9C?style=for-the-badge&logo=gpu&logoColor=white)
[![CI](https://github.com/tre-systems/geno-1/actions/workflows/ci.yml/badge.svg)](https://github.com/tre-systems/geno-1/actions/workflows/ci.yml)

</div>

<div align="center">
  <img src="docs/screenshot.png" alt="geno-1 screenshot" width="902" />
</div>

Geno-1 is a generative audiovisual sound sculpture built with Rust + WebAssembly + WebGPU + WebAudio.
Three spatialised voices improvise inside a pointer-driven swirl field and click ripples, and the same
engine drives **Drift Lattice**: a deterministic composed piece with a sustained pad, sub,
brown-weighted noise bed, dark starfield, shimmer, offline mastering, and synchronized video
production. It is the foundational Geno instrument; its sibling
[Geno-2](https://github.com/tre-systems/geno-2) takes the same stack in a different artistic direction.

- Live: [https://geno-1.tre.systems/](https://geno-1.tre.systems/)
- [Buy me a coffee](https://ko-fi.com/N4N31DPNUS)

## Moods & Shareable Presets

Every live tweak syncs cleanly to the URL hash (`#root=...&scale=...&bpm=...&fm=...&grid=...&mem=...&drift=...`), so any mood can be bookmarked or shared as a link — no backend required:

- **[Drift Glass](https://geno-1.tre.systems/#root=D&scale=just&bpm=68&fm=glass&grid=8t&mem=evolve&drift=1&tone=1.15)** — slow just-tuned triplets, evolving glass FM overtones, gradual harmonic drift
- **[Midnight Bells](https://geno-1.tre.systems/#root=A&scale=dorian&bpm=78&fm=bell&grid=8d&mem=loop&tone=0.80)** — dark Dorian dotted-eighth pulse with looping warm bell harmonics
- **[Microtonal Pulse](https://geno-1.tre.systems/#root=F&scale=31tet&bpm=112&fm=deep&grid=16&mem=evolve&detune=-15)** — brisk 31-TET 16th-note lattice with deep harmonic partials
- **[Lydian Horizon](https://geno-1.tre.systems/#root=C&scale=lydian&bpm=92&grid=8&mem=free&drift=1&tone=1.30)** — bright open Lydian fifths drifting across neighbouring keys

## Highlights

- Three-voice generative engine (sine / triangle) on configurable rhythm grids (1/8, 1/16, 1/8T,
  1/8.), with per-voice trigger probability, octave offset, note duration, optional 16-step pattern
  memory (`Free`, `Loop`, `Evolve`), optional gradual harmonic drift (`K`), and optional FM synthesis
  presets (`Off`, `Warm Bell`, `Glass`, `Deep`).
- Drift Lattice composed-piece mode: one seed drives a five-section arc of tempo, just-tuned harmony,
  voice positions, scripted swirl, ripples, and the matching offline-rendered audio.
- Full diatonic mode set (`A`–`G` roots, Ionian through Locrian) plus microtonal and just tunings:
  global ±200¢ detune, 19/24/31-TET pentatonic scales, `Drift Just Pentatonic`, and `Drift Dorian Just`.
- Spatial audio: per-voice dual highpass/lowpass filters, ADSR envelopes, and HRTF panners feed a
  shared convolution reverb, feedback delay, and saturation bus; a continuous
  pad/sub/brown-noise/star/shimmer layer gives the piece its long-form body.
- Dedicated Web Worker lookahead scheduler (`scheduler-worker.js`) with a `setInterval` fallback keeps
  background-tab timing smooth; empty-space clicks quantise to the active scale, root, and detune
  and schedule immediately on the audio clock with a snappy click envelope.
- Interactive in-scene 3D controls and spatial mixing visuals rendered in HDR before bloom: play/pause
  orb, rotary tempo dial, regenerate trigger, scale/tuning prism selector, hover tooltips, drag
  boundary, distance-scaled voice spheres with note-triggered embers, listener tether lines, and a
  corner `?` help button for touch devices (all automatically hidden during composed-piece capture;
  voice spread adapts smoothly on portrait screens).
- WebGPU wave field: layered noise sheets with voice-reactive displacement, dynamic per-voice point
  lighting, a pointer-driven swirl with inertial physics, and a 4-slot multi-ripple ring buffer — with
  a palette that follows the current key and mode.
- HDR post-processing: bright-pass bloom, separable blur, ACES tonemap, vignette, and film grain.
- Host-tested core (64 tests including cent-level tuning accuracy, URL preset roundtrips, and WGSL
  `naga` validation) plus a headless Playwright suite with SwiftShader WebGPU, `_headers`/`worker.js`
  policy checks, URL preset restoration, and deterministic offline-audio verification; host and
  `wasm32` `clippy -D warnings` clean.

## Stack

- Rust 2021, single `app-web` crate
- WebAssembly (`wasm-pack`)
- WebGPU (`wgpu` 29, WGSL shaders) — required, no WebGL fallback
- WebAudio (procedural synthesis + FX graph)
- Cloudflare Workers static hosting (`wrangler`)

## Controls

The Start overlay lists every binding; press `H` at any time to toggle it. Closing it for the first
time — with OK, ×, or `H` — starts playback.

**Keyboard**

- `A`–`G`: set root note
- `1`–`7`: set diatonic mode (Ionian, Dorian, Phrygian, Lydian, Mixolydian, Aeolian, Locrian)
- `8` / `9` / `0`: select 19 / 24 / 31-TET pentatonic (the instrument starts in 31-TET)
- `P`: select C Major pentatonic
- `R`: regenerate all voice sequences
- `T`: randomise root + mode
- `Space`: pause / resume
- `,` / `.`: detune ±50¢ (hold `Shift` for ±10¢ fine steps)
- `/`: reset detune to 0¢
- `←` / `→`: tempo (BPM, clamped 40–240)
- `↑` / `↓`: master volume
- `M`: mute / unmute master
- `X`: cycle FM timbre preset (`Off`, `Warm Bell`, `Glass`, `Deep`)
- `Q`: cycle rhythm grid (`1/8`, `1/16`, `1/8T`, `1/8.`)
- `L`: cycle 16-step pattern memory (`Free`, `Loop`, `Evolve`)
- `J`: toggle `Drift Just Pentatonic` / `Drift Dorian Just`
- `K`: toggle gradual harmonic drift (periodic fifth / neighbouring-mode modulation)
- `[` / `]`: darken / brighten per-voice lowpass filters
- `Enter` / `Esc`: enter / exit fullscreen
- `H` (or top-right `?` button): toggle the help panel

**In-scene 3D controls & Pointer**

- Bottom control orbs (hover for tooltip; hidden during composed-piece capture):
  - **Play / Pause orb**: warm pulsing amber when playing, calm blue when paused
  - **Tempo dial**: drag vertically (40–240 BPM) or tap to step tempo
  - **Regenerate orb**: reseed all voices and clear pattern memory
  - **Tuning prism**: click to cycle all live modes, N-TET, and just tunings (`Shift`+click reverses)
- Click empty space: play an immediate low-latency note quantised to the active scale, root, and detune (pitch from horizontal position, velocity from vertical) and spawn a ripple
- Click a voice: toggle mute (`Alt`+click solos, `Shift`+click reseeds)
- Drag a voice: reposition it inside the spatial boundary; HRTF panning, reverb/delay sends, and filters follow
- Move the pointer: drive the swirl distortion field

Touch drives all three voices (compressed onto portrait screens while preserving full stereo pan),
the four bottom control orbs, and the top-right `?` help button.

## Requirements

- Node 20+
- Rust (stable, 2021 edition)
- `wasm-pack` (`curl -sSfL https://rustwasm.github.io/wasm-pack/installer/init.sh | sh`)
- A WebGPU-capable browser (a current Chrome or Edge). Without WebGPU the help panel says so and the
  instrument plays sound only. If audio does not start, close the Start overlay.

## Local Development

- `npm install`
- `npm run dev` — builds, serves at <http://localhost:8787>, and live-reloads

Additional scripts:

- `npm run serve` — serve an already-built `dist/` locally
- `npm run produce -- --seed 7 --duration 600` — render a finished MP4 with mastered audio and captions
- `npm run video:capture` / `npm run video:captions` — lower-level production helpers
- `npm run clean` — remove build artifacts
- `npm run nuke` — full reset (remove `node_modules`, reinstall, run dev)
- `npm run deps` / `npm run deps:update` — check / apply dependency updates

## Quality Gate

`npm run check` runs the full gate (also enforced by the git hooks below):

- `cargo fmt --check`
- `cargo clippy --workspace --all-targets -- -D warnings` and `cargo clippy --target wasm32-unknown-unknown --lib -- -D warnings`
- `cargo test`
- Graphviz diagram render check (`check:diagrams`)
- production wasm build (`wasm-pack` + `scripts/assemble-dist.mjs` + `scripts/verify-build.mjs`)
- headless browser integration test (`web-test.js`, Playwright)

For quick local iteration, `npm run check:rust` runs the Rust checks only.

## Git Hooks

This repo uses native Git hooks in `.githooks` (no Husky). Enable them once per clone:

```bash
npm run setup   # or: git config core.hooksPath .githooks
```

- `pre-commit`: fast Rust checks (`npm run check:rust`)
- `pre-push`: the full project check (`npm run check`)

## Deployment

Deployed to Cloudflare Workers as static assets.

- Build: `npm run build` — compiles release WASM (`wasm-pack`), stamps `pkg/env.js` and
  `pkg/sentry-config.js`, runs `scripts/assemble-dist.mjs` to populate `dist/` (including
  `scheduler-worker.js` and `_headers` without leaking raw `wasm-pack` metadata), and runs
  `scripts/verify-build.mjs` to assert required artifacts, policies, metadata, and the WASM size budget.
- Discovery: the HTML provides canonical and social metadata; `robots.txt` and `sitemap.xml`
  are static build assets. `social-preview.png` reuses `docs/screenshot.png`. Browser tests
  serve `dist/` and verify these assets, `scheduler-worker.js`, and their content types.
- Deploy: `npx --yes wrangler deploy` (config in `wrangler.toml`)
- `_headers` and `worker.js` align on security headers (CSP with `worker-src 'self'`, nosniff, HSTS)
  and cache-control (`no-cache` for HTML, `pkg/env.js`, `pkg/sentry-config.js`, and
  `scheduler-worker.js`; immutable caching for `pkg/app_web.js` and `pkg/app_web_bg.wasm`, which
  `index.html` imports with `?v=<version>`).

CI (`.github/workflows/ci.yml`) runs `npm run check` on every push/PR and deploys on push to `main`
when `CLOUDFLARE_DEPLOY_API_TOKEN` and `CLOUDFLARE_ACCOUNT_ID` are configured.

## Project Structure

- `src/core/music.rs`, `src/core/synth.rs`, `src/core/controls.rs`, `src/core/session.rs` —
  generative music engine, ADSR/FM/filter/grid/pattern-memory types, shared 3D control geometry, and
  shareable URL hash session presets
- `src/audio/` — modular WebAudio graph (`mod.rs`, `dsp.rs`, `buses.rs`, `voices.rs`, `synth.rs`)
- `src/scheduler.rs`, `scheduler-worker.js` — Web Worker lookahead scheduler (with `setInterval` fallback)
- `src/render.rs`, `src/render/` — WebGPU pipeline (waves, controls/spatial overlay, bloom, post, targets)
- `src/events/` — keyboard and pointer input (direct low-latency click-to-play + 3D control picking)
- `src/frame/` — modular animation loop (`mod.rs`, `state.rs`, `commands.rs`, `systems.rs`)
- `src/wasm_app.rs` — WASM entry point and initialisation
- `shaders/` — WGSL shaders (`waves.wgsl`, `controls.wgsl`, `post.wgsl`)
- `scripts/assemble-dist.mjs`, `scripts/verify-build.mjs` — clean deploy assembly and artifact/policy checks
- `index.html`, `_headers`, `worker.js`, `wrangler.toml` — web front-end and deployment

## Docs

- Architecture, patterns & pipelines: [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md)
- Video production workflow: [`docs/VIDEO_PRODUCTION.md`](docs/VIDEO_PRODUCTION.md)
- Diagrams (Graphviz): [`docs/diagrams/`](docs/diagrams/README.md)
- Backlog: [`docs/TODO.md`](docs/TODO.md)
