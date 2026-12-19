use crate::audio;
use crate::constants::{
    Config, PULSE_ENERGY_DECAY_PER_SEC, PULSE_FALL_TAU_SEC, PULSE_MAX, PULSE_RISE_TAU_SEC,
};
use crate::core::{ControlId, PieceArrangement, PieceMoment};
use crate::input;
use crate::render;
use crate::scheduler::PulseQueue;
use glam::Vec3;
use std::cell::RefCell;
use std::rc::Rc;
use web_sys as web;
use web_time::Instant;

/// Web Audio handles modulated each frame (listener, per-voice spatial routing,
/// filters, FX buses, continuous sculpture layer, and analyser).
pub struct AudioFrameState {
    pub audio_ctx: web::AudioContext,
    pub master_gain: web::GainNode,
    pub listener: web::AudioListener,
    pub voice_gains: Rc<Vec<web::GainNode>>,
    pub voice_lowpasses: Vec<web::BiquadFilterNode>,
    pub voice_highpasses: Vec<web::BiquadFilterNode>,
    pub delay_sends: Rc<Vec<web::GainNode>>,
    pub reverb_sends: Rc<Vec<web::GainNode>>,
    pub voice_panners: Vec<web::PannerNode>,
    pub reverb_wet: web::GainNode,
    pub delay_wet: web::GainNode,
    pub delay_feedback: web::GainNode,
    pub sat_pre: web::GainNode,
    pub sat_wet: web::GainNode,
    pub sat_dry: web::GainNode,
    pub sculpture: audio::SculptureLayer,
    pub analyser: Option<web::AnalyserNode>,
    pub analyser_buf: Rc<RefCell<Vec<f32>>>,
}

/// Pointer, drag, hover, and inertial swirl physics state.
pub struct InteractionState {
    pub canvas: web::HtmlCanvasElement,
    pub mouse: Rc<RefCell<input::MouseState>>,
    pub hover_index: Rc<RefCell<Option<usize>>>,
    pub hover_control: Rc<RefCell<Option<ControlId>>>,
    pub drag_state: Rc<RefCell<input::DragState>>,
    pub prev_uv: [f32; 2],
    pub swirl_energy: f32,
    pub swirl_pos: [f32; 2],
    pub swirl_vel: [f32; 2],
    pub swirl_initialized: bool,
    pub config: Config,
}

/// GPU renderer, smoothed voice/control animation states, timed pulses, and ripples.
pub struct VisualState<'a> {
    pub gpu: Option<render::GpuState<'a>>,
    pub pulses: Rc<RefCell<Vec<f32>>>,
    pub pending_pulses: PulseQueue,
    pub pending_ripples: Vec<[f32; 2]>,
    pub last_instant: Instant,
    pub pulse_energy: [f32; 3],
    pub voice_pitch: [f32; 3],
    pub control_hover_anim: [f32; 4],
    pub control_pulse: [f32; 4],
    pub voice_hover_anim: [f32; 3],
    pub beat_phase: f32,
}

/// Composed-piece (Drift Lattice) playback cursor and cached moment.
pub struct CompositionState {
    pub arrangement: Rc<RefCell<Option<PieceArrangement>>>,
    pub time: Rc<RefCell<f64>>,
    pub moment: Option<PieceMoment>,
    pub ripple_index: u32,
}

#[inline]
pub(crate) fn smooth_pulses(pulses: &mut [f32], pulse_energy: &mut [f32; 3], dt_sec: f32) {
    let n = pulses.len().min(3);
    let energy_decay = (-dt_sec * PULSE_ENERGY_DECAY_PER_SEC).exp();
    for e in pulse_energy.iter_mut().take(n) {
        *e *= energy_decay;
    }
    let alpha_up = 1.0 - (-dt_sec / PULSE_RISE_TAU_SEC).exp();
    let alpha_down = 1.0 - (-dt_sec / PULSE_FALL_TAU_SEC).exp();
    for i in 0..n {
        let target = pulse_energy[i].clamp(0.0, PULSE_MAX);
        let alpha = if target > pulses[i] {
            alpha_up
        } else {
            alpha_down
        };
        pulses[i] += (target - pulses[i]) * alpha;
    }
}

pub(crate) fn step_inertial_swirl(
    initialized: &mut bool,
    swirl_pos: &mut [f32; 2],
    swirl_vel: &mut [f32; 2],
    target_uv: [f32; 2],
    dt_sec: f32,
    cfg: &Config,
) {
    if !*initialized {
        *swirl_pos = target_uv;
        swirl_vel[0] = 0.0;
        swirl_vel[1] = 0.0;
        *initialized = true;
        return;
    }
    let omega = cfg.swirl_omega;
    let k = omega * omega;
    let c = 2.0 * omega * cfg.swirl_damping_ratio;
    let dx = target_uv[0] - swirl_pos[0];
    let dy = target_uv[1] - swirl_pos[1];
    let ax = k * dx - c * swirl_vel[0];
    let ay = k * dy - c * swirl_vel[1];
    swirl_vel[0] += ax * dt_sec;
    swirl_vel[1] += ay * dt_sec;
    let mut nx = swirl_pos[0] + swirl_vel[0] * dt_sec;
    let mut ny = swirl_pos[1] + swirl_vel[1] * dt_sec;
    let sdx = nx - swirl_pos[0];
    let sdy = ny - swirl_pos[1];
    let step = (sdx * sdx + sdy * sdy).sqrt();
    let max_step = cfg.swirl_max_step_per_sec * dt_sec;
    if step > max_step {
        let inv = 1.0 / (step + 1e-6);
        nx = swirl_pos[0] + sdx * inv * max_step;
        ny = swirl_pos[1] + sdy * inv * max_step;
    }
    swirl_pos[0] = nx.clamp(0.0, 1.0);
    swirl_pos[1] = ny.clamp(0.0, 1.0);
}

pub(crate) fn update_listener_to_camera(
    listener: &web::AudioListener,
    cam_eye: Vec3,
    cam_target: Vec3,
) {
    let fwd = (cam_target - cam_eye).normalize();
    listener.set_position(cam_eye.x as f64, cam_eye.y as f64, cam_eye.z as f64);
    listener.set_orientation(fwd.x as f64, fwd.y as f64, fwd.z as f64, 0.0, 1.0, 0.0);
}
