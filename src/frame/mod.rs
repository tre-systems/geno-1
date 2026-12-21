mod commands;
mod state;
mod systems;

pub use state::{AudioFrameState, CompositionState, InteractionState, VisualState};

use crate::constants::{CAMERA_Z, MAX_FRAME_DT_SEC};
use crate::core::MusicEngine;
use crate::events::InputCommand;
use crate::{overlay, render};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;
use web_sys as web;
use web_time::Instant;

pub struct FrameContext<'a> {
    pub engine: Rc<RefCell<MusicEngine>>,
    pub paused: Rc<RefCell<bool>>,
    pub input_queue: Rc<RefCell<VecDeque<InputCommand>>>,
    pub audio: AudioFrameState,
    pub interaction: InteractionState,
    pub visual: VisualState<'a>,
    pub composition: CompositionState,
    pub fps_ema: Rc<RefCell<f32>>,
    /// Playback has run at least once. Until then, closing the help panel
    /// starts it; afterwards a pause is the player's own and is left alone.
    pub started: Rc<RefCell<bool>>,
}

impl<'a> FrameContext<'a> {
    pub fn frame(&mut self) {
        let now = Instant::now();
        let dt = now - self.visual.last_instant;
        self.visual.last_instant = now;
        // Clamp the delta so a stall (background tab, GC) eases the visuals back in.
        let dt_sec = dt.as_secs_f32().min(MAX_FRAME_DT_SEC);

        // Ordered per-frame systems. Note generation + audio scheduling run off-frame
        // in the Web Worker audio scheduler; the frame fires timed pulses and renders.
        self.update_fps(dt_sec);
        self.advance_composition(dt_sec);
        if !*self.paused.borrow() {
            *self.started.borrow_mut() = true;
        }
        self.apply_input_commands();
        self.sync_harmonic_drift_hint();
        self.update_pulses(dt_sec);
        self.update_swirl_and_fx(dt_sec);
        self.update_spatial_audio();
        self.update_sculpture_audio();
        self.update_ambient();
        self.render_scene(dt_sec);
    }
}

pub async fn init_gpu(canvas: &web::HtmlCanvasElement) -> Option<render::GpuState<'static>> {
    // Leak a canvas clone to satisfy `'static` lifetime for the WebGPU surface.
    let leaked_canvas = Box::leak(Box::new(canvas.clone()));
    match render::GpuState::new(leaked_canvas, CAMERA_Z).await {
        Ok(g) => {
            log::info!("WebGPU initialized successfully");
            Some(g)
        }
        Err(e) => {
            log::error!("WebGPU init error: {:?}", e);
            if let Some(document) = web::window().and_then(|w| w.document()) {
                overlay::show_no_webgpu(&document);
            }
            None
        }
    }
}

type RafTick = Rc<RefCell<Option<Closure<dyn FnMut()>>>>;

pub fn start_loop(frame_ctx: Rc<RefCell<FrameContext<'static>>>) {
    let tick: RafTick = Rc::new(RefCell::new(None));
    let tick_clone = tick.clone();
    let frame_ctx_tick = frame_ctx.clone();
    *tick.borrow_mut() = Some(Closure::wrap(Box::new(move || {
        frame_ctx_tick.borrow_mut().frame();
        if let Some(w) = web::window() {
            _ = w.request_animation_frame(
                tick_clone
                    .borrow()
                    .as_ref()
                    .unwrap()
                    .as_ref()
                    .unchecked_ref(),
            );
        }
    }) as Box<dyn FnMut()>));
    if let Some(w) = web::window() {
        _ = w.request_animation_frame(tick.borrow().as_ref().unwrap().as_ref().unchecked_ref());
    }
}
