use crate::audio::{self, ActiveNote, NoteParams};
use crate::core::{AdsrEnvelope, MusicEngine, VoiceIndex};
use js_sys::{Object, Reflect};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use web_sys as web;

const INTERVAL_MS: i32 = 25;
const LOOKAHEAD_SEC: f64 = 0.15;
const ANCHOR_OFFSET_SEC: f64 = 0.06;

/// A pending visual pulse: which voice, at what AudioContext time, its velocity, and the
/// note's normalised pitch. The frame loop fires these when their time arrives so visuals
/// match the sound.
pub type PulseQueue = Rc<RefCell<VecDeque<(VoiceIndex, f64, f32, f32)>>>;

/// Lookahead audio scheduler. Driven by a dedicated Web Worker timer (with a
/// `setInterval` fallback) so background-tab throttling does not make scheduling choppy.
pub struct AudioScheduler {
    engine: Rc<RefCell<MusicEngine>>,
    paused: Rc<RefCell<bool>>,
    audio_ctx: web::AudioContext,
    voice_gains: Rc<Vec<web::GainNode>>,
    delay_sends: Rc<Vec<web::GainNode>>,
    reverb_sends: Rc<Vec<web::GainNode>>,
    active_notes: Rc<RefCell<Vec<ActiveNote>>>,
    pending_pulses: PulseQueue,
    next_note_time: f64,
}

impl AudioScheduler {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        engine: Rc<RefCell<MusicEngine>>,
        paused: Rc<RefCell<bool>>,
        audio_ctx: web::AudioContext,
        voice_gains: Rc<Vec<web::GainNode>>,
        delay_sends: Rc<Vec<web::GainNode>>,
        reverb_sends: Rc<Vec<web::GainNode>>,
        active_notes: Rc<RefCell<Vec<ActiveNote>>>,
        pending_pulses: PulseQueue,
    ) -> Self {
        Self {
            engine,
            paused,
            audio_ctx,
            voice_gains,
            delay_sends,
            reverb_sends,
            active_notes,
            pending_pulses,
            next_note_time: 0.0,
        }
    }

    fn tick(&mut self) {
        let now = self.audio_ctx.current_time();

        // While paused, keep the grid anchored just ahead of "now" so resuming does
        // not burst-schedule a backlog of missed beats.
        if *self.paused.borrow() {
            self.next_note_time = now + ANCHOR_OFFSET_SEC;
            return;
        }
        // First run, or we fell behind (e.g. tab suspension): re-anchor instead of
        // catching up with a burst of past notes.
        if self.next_note_time < now {
            self.next_note_time = now + ANCHOR_OFFSET_SEC;
        }

        while self.next_note_time < now + LOOKAHEAD_SEC {
            let mut events = Vec::new();
            let (step_sec, fm_params) = {
                let mut eng = self.engine.borrow_mut();
                eng.step(&mut events);
                (eng.step_seconds().max(0.01), eng.fm_preset.params())
            };
            for ev in &events {
                let waveform = self.engine.borrow().configs[ev.voice.0].waveform;
                audio::spawn_note(
                    &self.audio_ctx,
                    NoteParams {
                        waveform,
                        freq: ev.freq,
                        velocity: ev.velocity,
                        duration_sec: ev.duration_sec as f64,
                        at_time: self.next_note_time,
                        envelope: AdsrEnvelope::AMBIENT,
                        fm: fm_params,
                    },
                    &self.voice_gains[ev.voice.0],
                    &self.delay_sends[ev.voice.0],
                    &self.reverb_sends[ev.voice.0],
                    &self.active_notes,
                );
                self.pending_pulses.borrow_mut().push_back((
                    ev.voice,
                    self.next_note_time,
                    ev.velocity,
                    crate::core::pitch_norm(ev.freq.0),
                ));
            }
            self.next_note_time += step_sec;
        }
    }
}

/// Start the scheduler from `./scheduler-worker.js`, falling back to `window.setInterval`
/// if Web Workers cannot be constructed in the current host environment.
pub fn start(scheduler: AudioScheduler) {
    let scheduler = Rc::new(RefCell::new(scheduler));
    if start_worker_timer(&scheduler) {
        log::info!("[scheduler] worker timer active ({INTERVAL_MS}ms)");
        return;
    }
    log::warn!("[scheduler] worker unavailable; using setInterval fallback ({INTERVAL_MS}ms)");
    start_interval_fallback(scheduler);
}

fn start_worker_timer(scheduler: &Rc<RefCell<AudioScheduler>>) -> bool {
    let Ok(worker) = web::Worker::new("./scheduler-worker.js") else {
        return false;
    };
    let sched_tick = scheduler.clone();
    let on_msg = Closure::wrap(Box::new(move |_ev: web::MessageEvent| {
        sched_tick.borrow_mut().tick();
    }) as Box<dyn FnMut(web::MessageEvent)>);
    worker.set_onmessage(Some(on_msg.as_ref().unchecked_ref()));
    on_msg.forget();

    // Fall back transparently if the worker script fails to load at runtime.
    let sched_err = scheduler.clone();
    let fallback_started = Rc::new(RefCell::new(false));
    let on_err = Closure::wrap(Box::new(move |_ev: web::Event| {
        let mut started = fallback_started.borrow_mut();
        if !*started {
            *started = true;
            log::warn!("[scheduler] worker error; switching to setInterval fallback");
            start_interval_fallback(sched_err.clone());
        }
    }) as Box<dyn FnMut(web::Event)>);
    worker.set_onerror(Some(on_err.as_ref().unchecked_ref()));
    on_err.forget();

    let msg = Object::new();
    _ = Reflect::set(&msg, &"cmd".into(), &"start".into());
    _ = Reflect::set(
        &msg,
        &"intervalMs".into(),
        &JsValue::from_f64(INTERVAL_MS as f64),
    );
    if worker.post_message(&msg).is_err() {
        return false;
    }
    // Keep the Worker alive for the lifetime of the page.
    Box::leak(Box::new(worker));
    true
}

fn start_interval_fallback(scheduler: Rc<RefCell<AudioScheduler>>) {
    let closure = Closure::wrap(Box::new(move || {
        scheduler.borrow_mut().tick();
    }) as Box<dyn FnMut()>);
    if let Some(window) = web::window() {
        _ = window.set_interval_with_callback_and_timeout_and_arguments_0(
            closure.as_ref().unchecked_ref(),
            INTERVAL_MS,
        );
    }
    closure.forget();
}
