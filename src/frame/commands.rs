use super::FrameContext;
use crate::audio;
use crate::core::{
    cycle_scale, Bpm, SessionSnapshot, VoiceIndex, C_MAJOR_PENTATONIC, DRIFT_DORIAN_JUST,
    DRIFT_JUST_PENTATONIC, TEMPO_MAX_BPM, TEMPO_MIN_BPM,
};
use crate::events::InputCommand;
use crate::overlay;
use wasm_bindgen::JsValue;
use web_sys as web;

impl<'a> FrameContext<'a> {
    /// Drain the shared input queue and apply each discrete command. This is the
    /// single point where keyboard and control intents mutate engine, audio, and UI state.
    pub(crate) fn apply_input_commands(&mut self) {
        let cmds: Vec<InputCommand> = self.input_queue.borrow_mut().drain(..).collect();
        if cmds.is_empty() {
            return;
        }
        let mut params_changed = false;
        for cmd in cmds {
            match cmd {
                InputCommand::SetRoot(root) => {
                    self.engine.borrow_mut().params.root = root;
                    params_changed = true;
                }
                InputCommand::SetScale(scale) => {
                    self.engine.borrow_mut().params.scale = scale;
                    params_changed = true;
                }
                InputCommand::CycleScale(delta) => {
                    let mut eng = self.engine.borrow_mut();
                    eng.params.scale = cycle_scale(eng.params.scale, delta);
                    let name = overlay::scale_name(eng.params.scale);
                    drop(eng);
                    log::info!("[control] scale={name}");
                    params_changed = true;
                }
                InputCommand::PresetPentatonic => {
                    self.engine.borrow_mut().params.scale = C_MAJOR_PENTATONIC;
                    params_changed = true;
                }
                InputCommand::CycleJustTuning => {
                    let mut eng = self.engine.borrow_mut();
                    eng.params.scale = if eng.params.scale == DRIFT_JUST_PENTATONIC {
                        DRIFT_DORIAN_JUST
                    } else {
                        DRIFT_JUST_PENTATONIC
                    };
                    params_changed = true;
                }
                InputCommand::ReseedAll => {
                    let mut eng = self.engine.borrow_mut();
                    let n = eng.voices.len();
                    for i in 0..n {
                        eng.reseed_voice(VoiceIndex(i), None);
                    }
                    drop(eng);
                    log::info!("[keys] reseeded all voices");
                }
                InputCommand::RandomizeRootMode => {
                    self.engine.borrow_mut().randomize_root_and_mode();
                    params_changed = true;
                }
                InputCommand::TogglePause => {
                    let mut p = self.paused.borrow_mut();
                    *p = !*p;
                    let now_paused = *p;
                    drop(p);
                    if !now_paused && !self.started {
                        self.started = true;
                    }
                    log::info!("[keys] paused={}", now_paused);
                }
                InputCommand::SetBpm(bpm) => {
                    let clamped = Bpm(bpm.0.clamp(TEMPO_MIN_BPM, TEMPO_MAX_BPM));
                    self.engine.borrow_mut().set_bpm(clamped);
                    params_changed = true;
                }
                InputCommand::TempoDelta(d) => {
                    let mut eng = self.engine.borrow_mut();
                    let nb = (eng.params.bpm.0 + d).clamp(TEMPO_MIN_BPM, TEMPO_MAX_BPM);
                    eng.set_bpm(Bpm(nb));
                    params_changed = true;
                }
                InputCommand::CycleFmPreset => {
                    let preset = self.engine.borrow_mut().cycle_fm_preset();
                    log::info!("[keys] fm={}", preset.label());
                    params_changed = true;
                }
                InputCommand::CycleGrid => {
                    let grid = self.engine.borrow_mut().cycle_grid();
                    log::info!("[keys] grid={}", grid.label());
                    params_changed = true;
                }
                InputCommand::CycleMemoryMode => {
                    let mode = self.engine.borrow_mut().cycle_memory_mode();
                    log::info!("[keys] memory={}", mode.label());
                    params_changed = true;
                }
                InputCommand::ToggleHarmonicDrift => {
                    let on = self.engine.borrow_mut().toggle_harmonic_drift();
                    log::info!("[keys] drift={}", on);
                    params_changed = true;
                }
                InputCommand::FilterBrightnessDelta(d) => {
                    let b = self.engine.borrow_mut().adjust_filter_brightness(d);
                    log::info!("[keys] filter_brightness={:.2}", b);
                    params_changed = true;
                }
                InputCommand::VolumeDelta(d) => {
                    let v = self.audio.master_gain.gain().value();
                    self.audio
                        .master_gain
                        .gain()
                        .set_value((v + d).clamp(0.0, 1.0));
                }
                InputCommand::ToggleMute => {
                    let muted = audio::toggle_master_mute(&self.audio.master_gain);
                    log::info!("[keys] master muted={}", muted);
                }
                InputCommand::DetuneDelta(c) => {
                    self.engine.borrow_mut().adjust_detune_cents(c);
                    params_changed = true;
                }
                InputCommand::ResetDetune => {
                    self.engine.borrow_mut().reset_detune();
                    params_changed = true;
                }
                InputCommand::ToggleFullscreen => {
                    if let Some(doc) = web::window().and_then(|w| w.document()) {
                        if doc.fullscreen_element().is_some() {
                            doc.exit_fullscreen();
                        } else {
                            _ = self.interaction.canvas.request_fullscreen();
                        }
                    }
                }
                InputCommand::ExitFullscreen => {
                    // Leaving fullscreen when not in it rejects with an error.
                    if let Some(doc) = web::window().and_then(|w| w.document()) {
                        if doc.fullscreen_element().is_some() {
                            doc.exit_fullscreen();
                        }
                    }
                }
                InputCommand::ToggleHelp => {
                    if let Some(doc) = web::window().and_then(|w| w.document()) {
                        overlay::toggle(&doc);
                        if overlay::is_hidden(&doc) && !self.started {
                            *self.paused.borrow_mut() = false;
                            self.started = true;
                            log::info!("[keys] help closed, playback started");
                        }
                    }
                }
                InputCommand::VoiceMute(v) => {
                    self.engine.borrow_mut().toggle_mute(v);
                    log::info!("[click] toggle mute voice {}", v.0);
                }
                InputCommand::VoiceSolo(v) => {
                    self.engine.borrow_mut().toggle_solo(v);
                    log::info!("[click] solo voice {}", v.0);
                }
                InputCommand::VoiceReseed(v) => {
                    self.engine.borrow_mut().reseed_voice(v, None);
                    log::info!("[click] reseed voice {}", v.0);
                }
                InputCommand::ControlPulse(idx) => {
                    if let Some(p) = self.visual.control_pulse.get_mut(idx) {
                        *p = 1.0;
                    }
                }
                InputCommand::Ripple(uv) => self.visual.pending_ripples.push(uv),
            }
        }
        if params_changed {
            self.refresh_hint();
        }
    }

    pub(crate) fn sync_harmonic_drift_hint(&mut self) {
        if self.engine.borrow_mut().take_harmony_changed() {
            self.refresh_hint();
        }
    }

    fn refresh_hint(&self) {
        if let Some(window) = web::window() {
            let (detune, bpm, name, grid, fm, mem, drift, hash) = {
                let eng = self.engine.borrow();
                (
                    eng.params.detune.0,
                    eng.params.bpm.0,
                    overlay::scale_name(eng.params.scale),
                    eng.grid.label(),
                    eng.fm_preset.label(),
                    eng.memory_mode.label(),
                    eng.harmonic_drift.enabled,
                    SessionSnapshot::from_engine(&eng).to_hash(),
                )
            };
            if let Some(doc) = window.document() {
                overlay::update_hint(&doc, detune, bpm, name, grid, fm, mem, drift);
                overlay::show_hint(&doc);
            }
            if self.composition.moment.is_none() {
                if let Ok(history) = window.history() {
                    _ = history.replace_state_with_url(&JsValue::NULL, "", Some(&hash));
                }
            }
        }
    }
}
