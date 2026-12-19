use crate::constants::MAX_POLYPHONY;
use crate::core::{AdsrEnvelope, FmParams, Hz, Waveform};
use std::cell::RefCell;
use web_sys as web;

/// Synthesis parameters for a single scheduled or gesture-triggered note.
#[derive(Clone, Copy, Debug)]
pub struct NoteParams {
    pub waveform: Waveform,
    pub freq: Hz,
    pub velocity: f32,
    pub duration_sec: f64,
    pub at_time: f64,
    pub envelope: AdsrEnvelope,
    pub fm: FmParams,
}

/// A scheduled note's Web Audio nodes, retained so they can be disconnected once it
/// has finished (rather than left for the garbage collector).
pub struct ActiveNote {
    pub osc: web::OscillatorNode,
    pub mod_osc: Option<web::OscillatorNode>,
    pub mod_gain: Option<web::GainNode>,
    pub gain: web::GainNode,
    pub stop_time: f64,
}

impl ActiveNote {
    pub fn disconnect(&self) {
        _ = self.osc.disconnect();
        if let Some(mod_osc) = &self.mod_osc {
            _ = mod_osc.disconnect();
        }
        if let Some(mod_gain) = &self.mod_gain {
            _ = mod_gain.disconnect();
        }
        _ = self.gain.disconnect();
    }
}

/// Fire a one-shot oscillator (with optional FM modulator) routed through a voice's
/// gain and delay/reverb sends using an ADSR amplitude envelope.
pub(crate) fn trigger_one_shot(
    audio_ctx: &web::BaseAudioContext,
    params: NoteParams,
    voice_gain: &web::GainNode,
    delay_send: &web::GainNode,
    reverb_send: &web::GainNode,
) -> Option<ActiveNote> {
    let src = web::OscillatorNode::new(audio_ctx).ok()?;
    match params.waveform {
        Waveform::Sine => src.set_type(web::OscillatorType::Sine),
        Waveform::Saw => src.set_type(web::OscillatorType::Sawtooth),
        Waveform::Triangle => src.set_type(web::OscillatorType::Triangle),
    }
    src.frequency().set_value(params.freq.0);

    let env = params.envelope.clamped();
    let t0 = params.at_time;
    let attack_end = t0 + env.attack_sec as f64;
    let decay_end = attack_end + env.decay_sec as f64;
    let release_start = decay_end + params.duration_sec.max(0.05) * 0.35;
    let release_tau = env.release_tau_sec(params.duration_sec);
    let stop_time = t0 + env.stop_offset_sec(params.duration_sec);

    let gain = web::GainNode::new(audio_ctx).ok()?;
    gain.gain().set_value(0.0);
    _ = gain.gain().set_value_at_time(0.0, t0);
    _ = gain
        .gain()
        .linear_ramp_to_value_at_time(params.velocity, attack_end);
    _ = gain
        .gain()
        .linear_ramp_to_value_at_time(params.velocity * env.sustain_level, decay_end);
    _ = gain
        .gain()
        .set_target_at_time(0.0, release_start, release_tau);

    let (mod_osc, mod_gain) = if params.fm.enabled && params.fm.index > 0.001 {
        let mod_src = web::OscillatorNode::new(audio_ctx).ok()?;
        mod_src.set_type(web::OscillatorType::Sine);
        mod_src
            .frequency()
            .set_value(params.fm.modulator_hz(params.freq).0);
        let depth = web::GainNode::new(audio_ctx).ok()?;
        let dev_hz = params.fm.deviation_hz(params.freq);
        depth.gain().set_value(0.0);
        _ = depth.gain().set_value_at_time(dev_hz, t0);
        _ = depth
            .gain()
            .set_target_at_time(0.0, t0, params.fm.mod_decay_sec.max(0.04) as f64);
        _ = mod_src.connect_with_audio_node(&depth);
        _ = depth.connect_with_audio_param(&src.frequency());
        _ = mod_src.start_with_when(t0);
        _ = mod_src.stop_with_when(stop_time);
        (Some(mod_src), Some(depth))
    } else {
        (None, None)
    };

    _ = src.connect_with_audio_node(&gain);
    _ = gain.connect_with_audio_node(voice_gain);
    _ = gain.connect_with_audio_node(delay_send);
    _ = gain.connect_with_audio_node(reverb_send);
    _ = src.start_with_when(t0);
    _ = src.stop_with_when(stop_time);

    Some(ActiveNote {
        osc: src,
        mod_osc,
        mod_gain,
        gain,
        stop_time,
    })
}

/// Spawn a note into `active_notes`, reaping finished notes and enforcing the
/// polyphony cap first. Shared by the audio scheduler (rhythmic notes) and pointer
/// click-to-play (direct low-latency scheduling on the audio clock).
pub fn spawn_note(
    audio_ctx: &web::AudioContext,
    params: NoteParams,
    voice_gain: &web::GainNode,
    delay_send: &web::GainNode,
    reverb_send: &web::GainNode,
    active_notes: &RefCell<Vec<ActiveNote>>,
) {
    let now = audio_ctx.current_time();
    {
        let mut notes = active_notes.borrow_mut();
        notes.retain(|n| {
            if n.stop_time <= now {
                n.disconnect();
                false
            } else {
                true
            }
        });
        if notes.len() >= MAX_POLYPHONY {
            return;
        }
    }
    if let Some(note) = trigger_one_shot(
        audio_ctx.as_ref(),
        params,
        voice_gain,
        delay_send,
        reverb_send,
    ) {
        active_notes.borrow_mut().push(note);
    }
}
