# Geno-1 Backlog

Forward-looking work, roughly in priority order. Current behaviour and architecture are described in
[`ARCHITECTURE.md`](ARCHITECTURE.md).

## Audio engine

- AudioWorklet path for sample-accurate synthesis.

## Optional production workflow

These proposals need a selected piece or performance before implementation.

- Prepare a manual handover manifest for an approved `npm run produce` output, recording its seed,
  duration, title, render settings and exact WAV/MP4 files. Multivibrator's daily candidate programme
  is retired; this proposal has no automatic review-queue dependency.
- Add stem export or at least separate dry/bed/reverb WAVs for Logic finishing once the first proof
  render has passed listening review.
- Consider a long-set scheduler if an hour-long performance is commissioned, with compatible pieces
  and explicit overlap / transition notes.

## Architecture & types

- Give the runtime `Config` tier a consumer (a preset / live-tuning surface) and extend it to the
  remaining tuning groups; until something varies it at runtime, it is indirection ahead of need.
- Generalise beyond three hardcoded voices — the count is baked into the WGSL uniform (`[VoicePacked; 3]`)
  and the pulse arrays (`[f32; 3]`). Needs a dynamic uniform array + `Vec`-based pulses.
- Capture/restore engine + RNG state for deterministic session replay.
- Extract initialisation and WebGPU pipeline builders into focused submodules.
- Add rustdoc with examples for the public API surface.

## Visuals

- Configurable bloom intensity/threshold.
- Optional shader-based spectrum/waveform display.
- Adaptive quality that reduces effects on lower-end GPUs.

## Performance

- Reuse GPU buffers and minimise per-frame allocations.
- Minimise JS↔WASM transfers.
- Profile and confirm steady 60 FPS on mid-range desktop GPUs.

## Testing & docs

- Add `criterion` benchmarks for the pure engine to inform synthesis / scheduling decisions.
- Migrate the browser smoke test from Puppeteer to Playwright (consistency with the other projects;
  enables visual / snapshot tests).
- Cross-browser WebGPU checks (Chrome / Edge, and Firefox once supported). The app is WebGPU-only by
  design (no WebGL fallback).

## Maintenance

- Upgrade `wgpu` (24 → 29, ~5 majors behind), `rand` (0.8 → 0.9), and `glam`. The `wgpu` jump is mostly
  mechanical given the app only uses uniform buffers, but spans several breaking releases.
