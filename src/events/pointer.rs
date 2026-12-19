use crate::audio::{self, ActiveNote, NoteParams};
use crate::constants::{
    CAMERA_Z, CLICK_DUR_BASE_SEC, CLICK_DUR_SPAN_SEC, CLICK_VEL_BASE, CLICK_VEL_SPAN,
    ENGINE_DRAG_MAX_RADIUS, PICK_SPHERE_RADIUS, Z_OFFSET,
};
use crate::core::{
    control_uv, control_world_position, control_world_radius, quantize_uvx_to_hz, tempo_after_drag,
    voice_world_spread, AdsrEnvelope, Bpm, ControlId, MusicEngine, PieceArrangement, VoiceIndex,
};
use crate::events::command::InputCommand;
use crate::input::{self, DragKind};
use crate::render;
use crate::scheduler::PulseQueue;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use web_sys as web;

/// Shared Web Audio targets used by pointer handlers to schedule click-to-play
/// notes directly on the audio clock instead of waiting for the next render frame.
#[derive(Clone)]
pub struct ClickAudioTarget {
    pub audio_ctx: web::AudioContext,
    pub voice_gains: Rc<Vec<web::GainNode>>,
    pub delay_sends: Rc<Vec<web::GainNode>>,
    pub reverb_sends: Rc<Vec<web::GainNode>>,
    pub active_notes: Rc<RefCell<Vec<ActiveNote>>>,
    pub pending_pulses: PulseQueue,
}

#[derive(Clone)]
pub struct InputWiring {
    pub canvas: web::HtmlCanvasElement,
    pub engine: Rc<RefCell<MusicEngine>>,
    pub composition: Rc<RefCell<Option<PieceArrangement>>>,
    pub mouse_state: Rc<RefCell<input::MouseState>>,
    pub hover_index: Rc<RefCell<Option<usize>>>,
    pub hover_control: Rc<RefCell<Option<ControlId>>>,
    pub drag_state: Rc<RefCell<input::DragState>>,
    pub queue: Rc<RefCell<VecDeque<InputCommand>>>,
    pub audio: ClickAudioTarget,
}

pub fn wire_input_handlers(w: InputWiring) {
    wire_pointermove(&w);
    wire_pointerdown(&w);
    wire_pointerup(&w);
}

fn canvas_aspect(canvas: &web::HtmlCanvasElement) -> f32 {
    canvas.width().max(1) as f32 / canvas.height().max(1) as f32
}

fn hit_test_control(
    canvas: &web::HtmlCanvasElement,
    ro: glam::Vec3,
    rd: glam::Vec3,
) -> Option<ControlId> {
    let aspect = canvas_aspect(canvas);
    let hit_radius = control_world_radius(aspect) * 1.18;
    let mut best = None::<(ControlId, f32)>;
    for id in ControlId::ALL {
        let center = control_world_position(id, aspect);
        if let Some(t) = input::ray_sphere(ro, rd, center, hit_radius) {
            if t >= 0.0 && best.is_none_or(|(_, bt)| t < bt) {
                best = Some((id, t));
            }
        }
    }
    best.map(|(id, _)| id)
}

fn set_cursor(canvas: &web::HtmlCanvasElement, cursor: &str) {
    if let Some(el) = canvas.dyn_ref::<web::Element>() {
        _ = el.set_attribute("style", &format!("cursor:{cursor};"));
    }
}

fn wire_pointermove(w: &InputWiring) {
    let w = w.clone();
    let canvas_connected = w.canvas.is_connected();

    let closure = wasm_bindgen::closure::Closure::wrap(Box::new(move |ev: web::PointerEvent| {
        if !canvas_connected {
            return;
        }

        let pos = input::pointer_canvas_px(&ev, &w.canvas);
        {
            let mut ms = w.mouse_state.borrow_mut();
            ms.x = pos.x;
            ms.y = pos.y;
        }

        let ds_snapshot = *w.drag_state.borrow();
        if ds_snapshot.active && ds_snapshot.kind == DragKind::TempoDial {
            let [_, uvy] = input::pointer_canvas_uv(&ev, &w.canvas);
            if (uvy - ds_snapshot.start_uv_y).abs() > 0.008 {
                w.drag_state.borrow_mut().moved = true;
            }
            let bpm = tempo_after_drag(ds_snapshot.start_bpm, ds_snapshot.start_uv_y, uvy);
            w.queue
                .borrow_mut()
                .push_back(InputCommand::SetBpm(Bpm(bpm)));
            set_cursor(&w.canvas, "ns-resize");
            return;
        }

        let (ro, rd) = render::screen_to_world_ray(&w.canvas, pos.x, pos.y, CAMERA_Z);
        let spread = voice_world_spread(canvas_aspect(&w.canvas));
        let controls_visible = w.composition.borrow().is_none();

        if ds_snapshot.active && ds_snapshot.kind == DragKind::Voice {
            let [uvx, uvy] = input::pointer_canvas_uv(&ev, &w.canvas);
            if (uvx - ds_snapshot.start_uv_x).abs() > 0.008
                || (uvy - ds_snapshot.start_uv_y).abs() > 0.008
            {
                w.drag_state.borrow_mut().moved = true;
            }
            let plane_z = ds_snapshot.plane_z_world;
            if rd.z.abs() > 1e-6 {
                let t = (plane_z - ro.z) / rd.z;
                if t >= 0.0 {
                    let hit_world = ro + rd * t;
                    let mut eng_pos = (hit_world - Z_OFFSET) / spread;
                    let len = (eng_pos.x * eng_pos.x + eng_pos.z * eng_pos.z).sqrt();
                    if len > ENGINE_DRAG_MAX_RADIUS {
                        let scale = ENGINE_DRAG_MAX_RADIUS / len;
                        eng_pos.x *= scale;
                        eng_pos.z *= scale;
                    }
                    let mut eng = w.engine.borrow_mut();
                    eng.set_voice_position(
                        VoiceIndex(ds_snapshot.voice),
                        glam::Vec3::new(eng_pos.x, 0.0, eng_pos.z),
                    );
                }
            }
            set_cursor(&w.canvas, "grabbing");
            return;
        }

        let hit_ctrl = if controls_visible {
            hit_test_control(&w.canvas, ro, rd)
        } else {
            None
        };
        *w.hover_control.borrow_mut() = hit_ctrl;

        if let Some(ctrl) = hit_ctrl {
            *w.hover_index.borrow_mut() = None;
            set_cursor(
                &w.canvas,
                if ctrl == ControlId::TempoDial {
                    "ns-resize"
                } else {
                    "pointer"
                },
            );
            return;
        }

        let mut best = None::<(usize, f32)>;
        {
            let engine_snapshot = w.engine.borrow();
            for (i, v) in engine_snapshot.voices.iter().enumerate() {
                let center_world = v.position * spread + Z_OFFSET;
                if let Some(t) = input::ray_sphere(ro, rd, center_world, PICK_SPHERE_RADIUS) {
                    if t >= 0.0 && best.is_none_or(|(_, bt)| t < bt) {
                        best = Some((i, t));
                    }
                }
            }
        }
        *w.hover_index.borrow_mut() = best.map(|(i, _)| i);
        set_cursor(
            &w.canvas,
            if best.is_some() { "pointer" } else { "default" },
        );
    }) as Box<dyn FnMut(_)>);

    if let Some(wnd) = web::window() {
        _ = wnd.add_event_listener_with_callback("pointermove", closure.as_ref().unchecked_ref());
    }

    closure.forget();
}

fn wire_pointerdown(w: &InputWiring) {
    let w = w.clone();
    let canvas_for_listener = w.canvas.clone();

    let closure = wasm_bindgen::closure::Closure::wrap(Box::new(move |ev: web::PointerEvent| {
        // Resume AudioContext directly inside the pointer gesture for reliable unlock.
        _ = w.audio.audio_ctx.resume();

        let pos = input::pointer_canvas_px(&ev, &w.canvas);
        {
            let mut ms = w.mouse_state.borrow_mut();
            ms.x = pos.x;
            ms.y = pos.y;
            ms.down = true;
        }

        // Re-test on pointerdown so touch taps (without a prior hover move) pick accurately.
        let (ro, rd) = render::screen_to_world_ray(&w.canvas, pos.x, pos.y, CAMERA_Z);
        let controls_visible = w.composition.borrow().is_none();
        let hit_ctrl = if controls_visible {
            hit_test_control(&w.canvas, ro, rd)
        } else {
            None
        };
        *w.hover_control.borrow_mut() = hit_ctrl;

        if hit_ctrl == Some(ControlId::TempoDial) {
            let [_, uvy] = input::pointer_canvas_uv(&ev, &w.canvas);
            let start_bpm = w.engine.borrow().params.bpm.0;
            *w.drag_state.borrow_mut() = input::DragState {
                active: true,
                kind: DragKind::TempoDial,
                voice: 0,
                plane_z_world: 0.0,
                start_bpm,
                start_uv_x: 0.0,
                start_uv_y: uvy,
                moved: false,
            };
        } else if hit_ctrl.is_none() {
            let spread = voice_world_spread(canvas_aspect(&w.canvas));
            let mut best = None::<(usize, f32)>;
            {
                let eng = w.engine.borrow();
                for (i, v) in eng.voices.iter().enumerate() {
                    let center_world = v.position * spread + Z_OFFSET;
                    if let Some(t) = input::ray_sphere(ro, rd, center_world, PICK_SPHERE_RADIUS) {
                        if t >= 0.0 && best.is_none_or(|(_, bt)| t < bt) {
                            best = Some((i, t));
                        }
                    }
                }
            }
            *w.hover_index.borrow_mut() = best.map(|(i, _)| i);
            if let Some((i, _)) = best {
                let [uvx, uvy] = input::pointer_canvas_uv(&ev, &w.canvas);
                let plane_z = w.engine.borrow().voices[i].position.z * spread.z + Z_OFFSET.z;
                *w.drag_state.borrow_mut() = input::DragState {
                    active: true,
                    kind: DragKind::Voice,
                    voice: i,
                    plane_z_world: plane_z,
                    start_bpm: 0.0,
                    start_uv_x: uvx,
                    start_uv_y: uvy,
                    moved: false,
                };
                log::info!("[mouse] begin drag on voice {}", i);
            }
        }
        _ = w.canvas.set_pointer_capture(ev.pointer_id());
        ev.prevent_default();
    }) as Box<dyn FnMut(_)>);
    _ = canvas_for_listener
        .add_event_listener_with_callback("pointerdown", closure.as_ref().unchecked_ref());
    closure.forget();
}

fn wire_pointerup(w: &InputWiring) {
    let w = w.clone();

    let closure = wasm_bindgen::closure::Closure::wrap(Box::new(move |ev: web::PointerEvent| {
        if let Some(target) = ev.target().and_then(|t| t.dyn_into::<web::Element>().ok()) {
            if matches!(
                target.id().as_str(),
                "help-toggle" | "overlay-close" | "overlay-ok"
            ) {
                w.mouse_state.borrow_mut().down = false;
                return;
            }
        }
        let ds = *w.drag_state.borrow();
        let hover_ctrl = *w.hover_control.borrow();
        let hover_voice = *w.hover_index.borrow();

        if ds.active && ds.kind == DragKind::TempoDial {
            w.drag_state.borrow_mut().active = false;
            if !ds.moved {
                // Quick tap nudges tempo cleanly across the ambient-to-energetic range.
                let cur = w.engine.borrow().params.bpm.0;
                let next = if cur >= 195.0 { 60.0 } else { cur + 10.0 };
                let mut queue = w.queue.borrow_mut();
                queue.push_back(InputCommand::SetBpm(Bpm(next)));
                queue.push_back(InputCommand::ControlPulse(ControlId::TempoDial.index()));
                let uv = control_uv(ControlId::TempoDial, canvas_aspect(&w.canvas));
                queue.push_back(InputCommand::Ripple(uv));
            }
        } else if ds.active && ds.kind == DragKind::Voice {
            w.drag_state.borrow_mut().active = false;
            if !ds.moved {
                if let Some(i) = hover_voice {
                    let cmd = if ev.alt_key() {
                        InputCommand::VoiceSolo(VoiceIndex(i))
                    } else if ev.shift_key() {
                        InputCommand::VoiceReseed(VoiceIndex(i))
                    } else {
                        InputCommand::VoiceMute(VoiceIndex(i))
                    };
                    w.queue.borrow_mut().push_back(cmd);
                }
            }
        } else if let Some(ctrl) = hover_ctrl {
            let aspect = canvas_aspect(&w.canvas);
            let uv = control_uv(ctrl, aspect);
            let mut queue = w.queue.borrow_mut();
            match ctrl {
                ControlId::PlayPause => queue.push_back(InputCommand::TogglePause),
                ControlId::TempoDial => {}
                ControlId::Regenerate => queue.push_back(InputCommand::ReseedAll),
                ControlId::ScaleSelector => {
                    let delta = if ev.shift_key() { -1 } else { 1 };
                    queue.push_back(InputCommand::CycleScale(delta));
                }
            }
            queue.push_back(InputCommand::ControlPulse(ctrl.index()));
            queue.push_back(InputCommand::Ripple(uv));
        } else if let Some(i) = hover_voice {
            let cmd = if ev.alt_key() {
                InputCommand::VoiceSolo(VoiceIndex(i))
            } else if ev.shift_key() {
                InputCommand::VoiceReseed(VoiceIndex(i))
            } else {
                InputCommand::VoiceMute(VoiceIndex(i))
            };
            w.queue.borrow_mut().push_back(cmd);
        } else {
            let [uvx, uvy] = input::pointer_canvas_uv(&ev, &w.canvas);
            if uvx.is_finite() && uvy.is_finite() {
                let velocity = CLICK_VEL_BASE + CLICK_VEL_SPAN * uvy;
                let duration_sec = CLICK_DUR_BASE_SEC + CLICK_DUR_SPAN_SEC * (1.0 - uvy as f64);
                let (best_i, waveform, freq, fm_params) = {
                    let eng = w.engine.borrow();
                    let norm_xs: Vec<f32> = eng
                        .voices
                        .iter()
                        .map(|v| v.position.x.clamp(-1.0, 1.0) * 0.5 + 0.5)
                        .collect();
                    let idx = input::nearest_index_by_uvx(&norm_xs, uvx);
                    let hz = quantize_uvx_to_hz(
                        uvx,
                        eng.params.root,
                        eng.params.scale,
                        eng.params.detune,
                    );
                    (idx, eng.configs[idx].waveform, hz, eng.fm_preset.params())
                };
                // Schedule immediately on the audio clock to avoid waiting for the next RAF tick.
                let at_time = w.audio.audio_ctx.current_time();
                audio::spawn_note(
                    &w.audio.audio_ctx,
                    NoteParams {
                        waveform,
                        freq,
                        velocity,
                        duration_sec,
                        at_time,
                        envelope: AdsrEnvelope::CLICK,
                        fm: fm_params,
                    },
                    &w.audio.voice_gains[best_i],
                    &w.audio.delay_sends[best_i],
                    &w.audio.reverb_sends[best_i],
                    &w.audio.active_notes,
                );
                w.audio.pending_pulses.borrow_mut().push_back((
                    VoiceIndex(best_i),
                    at_time,
                    velocity,
                    crate::core::pitch_norm(freq.0),
                ));
                log::info!("[click] note voice {} {:.1}Hz", best_i, freq.0);
                w.queue
                    .borrow_mut()
                    .push_back(InputCommand::Ripple([uvx, uvy]));
            }
        }
        w.mouse_state.borrow_mut().down = false;
        ev.prevent_default();
    }) as Box<dyn FnMut(_)>);

    if let Some(wnd) = web::window() {
        _ = wnd.add_event_listener_with_callback("pointerup", closure.as_ref().unchecked_ref());
    }

    closure.forget();
}
