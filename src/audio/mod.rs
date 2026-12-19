mod buses;
mod dsp;
mod synth;
mod voices;

pub use buses::{
    apply_sculpture_bus, apply_sculpture_fx, apply_sculpture_layer, build_fx_buses, SculptureLayer,
};
pub use synth::{spawn_note, ActiveNote, NoteParams};
pub use voices::{voice_filter_profile, wire_voices};

use crate::core::{AdsrEnvelope, FmParams, EXPORT_TAIL_SEC};
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use web_sys as web;

thread_local! {
    static MASTER_UNMUTED_GAIN: RefCell<Option<f32>> = const { RefCell::new(None) };
}

/// Toggle the master bus between muted and its previous gain (remembered across
/// toggles). Returns the new muted state.
pub fn toggle_master_mute(master_gain: &web::GainNode) -> bool {
    let current = master_gain.gain().value();
    if current <= 0.0001 {
        let restored = MASTER_UNMUTED_GAIN
            .with(|s| s.borrow_mut().take())
            .unwrap_or(0.25)
            .clamp(0.0, 1.0);
        master_gain.gain().set_value(restored);
        false
    } else {
        MASTER_UNMUTED_GAIN.with(|s| *s.borrow_mut() = Some(current));
        master_gain.gain().set_value(0.0);
        true
    }
}

/// Create an analyser node and a buffer sized to its frequency-bin count, used to
/// drive ambient visuals from the audio output.
pub fn create_analyser(
    audio_ctx: &web::AudioContext,
) -> (Option<web::AnalyserNode>, Rc<RefCell<Vec<f32>>>) {
    let analyser: Option<web::AnalyserNode> = web::AnalyserNode::new(audio_ctx).ok();
    if let Some(a) = &analyser {
        a.set_fft_size(256);
    }
    let buf: Rc<RefCell<Vec<f32>>> = Rc::new(RefCell::new(Vec::new()));
    if let Some(a) = &analyser {
        let bins = a.frequency_bin_count() as usize;
        buf.borrow_mut().resize(bins, 0.0);
    }
    (analyser, buf)
}

/// Render a deterministic Drift Lattice piece offline using the same bus and voice
/// builders as live playback.
pub async fn render_piece_offline(
    arrangement: &crate::core::PieceArrangement,
    sample_rate: u32,
    render_level: f32,
    note_seed: u64,
) -> Option<(Vec<f32>, Vec<f32>)> {
    let length = ((arrangement.duration + EXPORT_TAIL_SEC) * sample_rate as f64).ceil() as u32;
    let octx = web::OfflineAudioContext::new_with_number_of_channels_and_length_and_sample_rate(
        2,
        length,
        sample_rate as f32,
    )
    .ok()?;
    let ctx: &web::BaseAudioContext = octx.as_ref();
    let fx = buses::build_fx_buses_on(ctx).ok()?;
    fx.sculpture.ensure_started();
    fx.master_gain.gain().set_value(render_level);

    let first = arrangement.moment(0.0);
    let routing = voices::wire_voices_on(
        ctx,
        &first.voice_positions,
        &fx.master_gain,
        &fx.delay_in,
        &fx.reverb_in,
    )
    .ok()?;

    let timeline = arrangement.timeline(1.0 / 30.0);
    for (t, moment) in &timeline {
        apply_sculpture_fx(&fx, &moment.audio, true, *t);
        voices::apply_voice_space_at(&routing, &moment.voice_positions, moment.swirl_energy, *t);
    }

    let mut engine = crate::core::MusicEngine::new(
        crate::core::default_voice_configs(),
        crate::core::EngineParams::default(),
        note_seed,
    );
    engine.reseed_all_from(note_seed);

    let mut next = 0.0_f64;
    let mut notes = Vec::new();
    while next < arrangement.duration {
        let moment = arrangement.moment(next);
        moment.apply_to_engine(&mut engine);
        notes.clear();
        engine.step(&mut notes);
        for ev in &notes {
            let waveform = engine.configs[ev.voice.0].waveform;
            let _ = synth::trigger_one_shot(
                ctx,
                NoteParams {
                    waveform,
                    freq: ev.freq,
                    velocity: ev.velocity,
                    duration_sec: ev.duration_sec as f64,
                    at_time: next,
                    envelope: AdsrEnvelope::AMBIENT,
                    fm: FmParams::OFF,
                },
                &routing.voice_gains[ev.voice.0],
                &routing.delay_sends[ev.voice.0],
                &routing.reverb_sends[ev.voice.0],
            );
        }
        next += engine.step_seconds().max(0.01);
    }

    let rendered = wasm_bindgen_futures::JsFuture::from(octx.start_rendering().ok()?)
        .await
        .ok()?;
    let buffer: web::AudioBuffer = rendered.dyn_into().ok()?;
    let left = buffer.get_channel_data(0).ok()?;
    let right = buffer.get_channel_data(1).ok()?;
    Some((left, right))
}
