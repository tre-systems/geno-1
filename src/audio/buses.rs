use super::dsp::{
    bandpass, connect_param, create_gain, lowpass, make_impulse_response, make_noise_buffer,
    octave_up_shaper, ramp, tape_saturator, tonal_mid_dip,
};
use crate::core::SculptureAudio;
use std::cell::Cell;
use std::rc::Rc;
use web_sys as web;

const STAR_VOICES: usize = 5;
const STAR_MULT: [f32; STAR_VOICES] = [4.0, 6.0, 8.0, 12.0, 16.0];
const PAD_DRIFT_LFO_HZ: [f32; 3] = [0.019, 0.031, 0.047];
const PAD_DRIFT_SCALE: [f32; 3] = [0.72, 1.0, 1.24];

pub struct FxBuses {
    pub master_gain: web::GainNode,
    pub sat_pre: web::GainNode,
    pub sat_wet: web::GainNode,
    pub sat_dry: web::GainNode,
    pub reverb_in: web::GainNode,
    pub reverb_wet: web::GainNode,
    pub delay_in: web::GainNode,
    pub delay_feedback: web::GainNode,
    pub delay_wet: web::GainNode,
    pub sculpture: SculptureLayer,
}

#[derive(Clone)]
pub struct SculptureLayer {
    pub pad_oscs: Vec<web::OscillatorNode>,
    pad_drift_depths: Vec<web::GainNode>,
    pad_drift_lfos: Vec<web::OscillatorNode>,
    pub pad_gain: web::GainNode,
    pub pad_lp: web::BiquadFilterNode,
    pub field_pan: web::StereoPannerNode,
    pub sub_osc: web::OscillatorNode,
    pub sub_gain: web::GainNode,
    pub star_oscs: Vec<web::OscillatorNode>,
    pub star_lp: web::BiquadFilterNode,
    pub star_gain: web::GainNode,
    pub shimmer_gain: web::GainNode,
    pub noise_gain: web::GainNode,
    noise_src: web::AudioBufferSourceNode,
    started: Rc<Cell<bool>>,
}

impl SculptureLayer {
    /// Start the continuous sculpture sources once. Deferred until playback begins in
    /// live mode so browsers do not emit autoplay console warnings on initial page load.
    pub fn ensure_started(&self) {
        if self.started.replace(true) {
            return;
        }
        for osc in &self.pad_drift_lfos {
            _ = osc.start();
        }
        for osc in &self.pad_oscs {
            _ = osc.start();
        }
        _ = self.sub_osc.start();
        for osc in &self.star_oscs {
            _ = osc.start();
        }
        _ = self.noise_src.start();
    }
}

pub fn build_fx_buses(audio_ctx: &web::AudioContext) -> anyhow::Result<FxBuses> {
    build_fx_buses_on(audio_ctx.as_ref())
}

pub(crate) fn build_fx_buses_on(ctx: &web::BaseAudioContext) -> anyhow::Result<FxBuses> {
    let master_gain = create_gain(ctx, 0.25, "Master")?;

    let sat_pre = create_gain(ctx, 0.9, "sat pre")?;
    let saturator = tape_saturator(ctx, "WaveShaperNode")?;
    let sat_wet = create_gain(ctx, 0.35, "sat wet")?;
    let sat_dry = create_gain(ctx, 0.65, "sat dry")?;
    let output_pre = create_gain(ctx, 1.0, "output pre")?;
    let comp = web::DynamicsCompressorNode::new(ctx)
        .map_err(|e| anyhow::anyhow!("DynamicsCompressorNode: {e:?}"))?;
    comp.threshold().set_value(-20.0);
    comp.knee().set_value(18.0);
    comp.ratio().set_value(2.6);
    comp.attack().set_value(0.006);
    comp.release().set_value(0.32);

    _ = master_gain.connect_with_audio_node(&sat_pre);
    _ = sat_pre.connect_with_audio_node(&saturator);
    _ = saturator.connect_with_audio_node(&sat_wet);
    _ = sat_wet.connect_with_audio_node(&output_pre);
    _ = master_gain.connect_with_audio_node(&sat_dry);
    _ = sat_dry.connect_with_audio_node(&output_pre);
    _ = output_pre.connect_with_audio_node(&comp);
    _ = comp.connect_with_audio_node(&ctx.destination());

    let reverb_in = create_gain(ctx, 1.0, "Reverb in")?;
    let reverb =
        web::ConvolverNode::new(ctx).map_err(|e| anyhow::anyhow!("ConvolverNode: {e:?}"))?;
    reverb.set_normalize(true);
    if let Some(ir) = make_impulse_response(ctx, 7.0) {
        reverb.set_buffer(Some(&ir));
    }
    let reverb_tone = lowpass(ctx, 1050.0, 0.50, "reverb tone")?;
    let reverb_mid_dip = tonal_mid_dip(ctx, "reverb mid dip")?;
    let reverb_wet = create_gain(ctx, 0.62, "Reverb wet")?;
    _ = reverb_in.connect_with_audio_node(&reverb);
    _ = reverb.connect_with_audio_node(&reverb_tone);
    _ = reverb_tone.connect_with_audio_node(&reverb_mid_dip);
    _ = reverb_mid_dip.connect_with_audio_node(&reverb_wet);
    _ = reverb_wet.connect_with_audio_node(&master_gain);

    let delay_in = create_gain(ctx, 1.0, "Delay in")?;
    let delay = ctx
        .create_delay_with_max_delay_time(3.0)
        .map_err(|e| anyhow::anyhow!("DelayNode: {e:?}"))?;
    delay.delay_time().set_value(0.55);
    let delay_tone = lowpass(ctx, 780.0, 0.62, "delay tone")?;
    let delay_mid_dip = tonal_mid_dip(ctx, "delay mid dip")?;
    let delay_feedback = create_gain(ctx, 0.56, "Delay feedback")?;
    let delay_wet = create_gain(ctx, 0.34, "Delay wet")?;
    _ = delay_in.connect_with_audio_node(&delay);
    _ = delay.connect_with_audio_node(&delay_tone);
    _ = delay_tone.connect_with_audio_node(&delay_mid_dip);
    _ = delay_mid_dip.connect_with_audio_node(&delay_feedback);
    _ = delay_feedback.connect_with_audio_node(&delay);
    _ = delay_mid_dip.connect_with_audio_node(&delay_wet);
    _ = delay_wet.connect_with_audio_node(&master_gain);

    let sculpture = build_sculpture_layer(ctx, &master_gain, &reverb_in)?;

    Ok(FxBuses {
        master_gain,
        sat_pre,
        sat_wet,
        sat_dry,
        reverb_in,
        reverb_wet,
        delay_in,
        delay_feedback,
        delay_wet,
        sculpture,
    })
}

fn build_sculpture_layer(
    ctx: &web::BaseAudioContext,
    master_gain: &web::GainNode,
    reverb_in: &web::GainNode,
) -> anyhow::Result<SculptureLayer> {
    let field_pan =
        web::StereoPannerNode::new(ctx).map_err(|e| anyhow::anyhow!("StereoPannerNode: {e:?}"))?;
    _ = field_pan.connect_with_audio_node(master_gain);
    _ = field_pan.connect_with_audio_node(reverb_in);

    let pad_gain = create_gain(ctx, 0.0, "pad gain")?;
    let pad_lp = lowpass(ctx, 620.0, 0.7, "pad lowpass")?;
    let pad_mid_dip = tonal_mid_dip(ctx, "pad mid dip")?;
    _ = pad_gain.connect_with_audio_node(&pad_lp);
    _ = pad_lp.connect_with_audio_node(&pad_mid_dip);
    _ = pad_mid_dip.connect_with_audio_node(&field_pan);

    let mut pad_oscs = Vec::with_capacity(3);
    let mut pad_drift_depths = Vec::with_capacity(3);
    let mut pad_drift_lfos = Vec::with_capacity(3);
    for (i, &drift_hz) in PAD_DRIFT_LFO_HZ.iter().enumerate() {
        let osc = web::OscillatorNode::new(ctx)
            .map_err(|e| anyhow::anyhow!("pad OscillatorNode: {e:?}"))?;
        osc.set_type(if i == 0 {
            web::OscillatorType::Sine
        } else {
            web::OscillatorType::Triangle
        });
        osc.frequency().set_value(110.0);
        osc.detune().set_value((i as f32 - 1.0) * 4.0);
        let drift = web::OscillatorNode::new(ctx)
            .map_err(|e| anyhow::anyhow!("pad drift OscillatorNode: {e:?}"))?;
        drift.set_type(web::OscillatorType::Sine);
        drift.frequency().set_value(drift_hz);
        let drift_depth = create_gain(ctx, 0.0, "pad drift depth")?;
        _ = drift.connect_with_audio_node(&drift_depth);
        connect_param(&drift_depth, &osc.detune());
        _ = osc.connect_with_audio_node(&pad_gain);
        pad_oscs.push(osc);
        pad_drift_depths.push(drift_depth);
        pad_drift_lfos.push(drift);
    }

    let shimmer = octave_up_shaper(ctx, "shimmer shaper")?;
    let shimmer_band = bandpass(ctx, 560.0, 0.32, "shimmer bandpass")?;
    let shimmer_mid_dip = tonal_mid_dip(ctx, "shimmer mid dip")?;
    let shimmer_gain = create_gain(ctx, 0.0, "shimmer gain")?;
    _ = pad_mid_dip.connect_with_audio_node(&shimmer);
    _ = shimmer.connect_with_audio_node(&shimmer_band);
    _ = shimmer_band.connect_with_audio_node(&shimmer_mid_dip);
    _ = shimmer_mid_dip.connect_with_audio_node(&shimmer_gain);
    _ = shimmer_gain.connect_with_audio_node(reverb_in);

    let sub_osc =
        web::OscillatorNode::new(ctx).map_err(|e| anyhow::anyhow!("sub OscillatorNode: {e:?}"))?;
    sub_osc.set_type(web::OscillatorType::Sine);
    sub_osc.frequency().set_value(55.0);
    let sub_lp = lowpass(ctx, 120.0, 0.5, "sub lowpass")?;
    let sub_gain = create_gain(ctx, 0.0, "sub gain")?;
    _ = sub_osc.connect_with_audio_node(&sub_lp);
    _ = sub_lp.connect_with_audio_node(&sub_gain);
    _ = sub_gain.connect_with_audio_node(master_gain);

    let star_lp = lowpass(ctx, 820.0, 0.50, "star lowpass")?;
    let star_mid_dip = tonal_mid_dip(ctx, "star mid dip")?;
    let star_gain = create_gain(ctx, 0.0, "star gain")?;
    _ = star_lp.connect_with_audio_node(&star_mid_dip);
    _ = star_mid_dip.connect_with_audio_node(&star_gain);
    _ = star_gain.connect_with_audio_node(&field_pan);
    let mut star_oscs = Vec::with_capacity(STAR_VOICES);
    for i in 0..STAR_VOICES {
        let osc = web::OscillatorNode::new(ctx)
            .map_err(|e| anyhow::anyhow!("star OscillatorNode: {e:?}"))?;
        osc.set_type(web::OscillatorType::Sine);
        osc.frequency().set_value(360.0 + 70.0 * i as f32);
        osc.detune().set_value((i as f32 - 2.0) * 3.0);
        let voice_gain = create_gain(ctx, 0.26, "star voice gain")?;
        _ = osc.connect_with_audio_node(&voice_gain);
        _ = voice_gain.connect_with_audio_node(&star_lp);
        star_oscs.push(osc);
    }

    let noise_src = web::AudioBufferSourceNode::new(ctx)
        .map_err(|e| anyhow::anyhow!("noise AudioBufferSourceNode: {e:?}"))?;
    if let Some(buf) = make_noise_buffer(ctx, 4.0) {
        noise_src.set_buffer(Some(&buf));
    }
    noise_src.set_loop(true);
    let noise_lp = lowpass(ctx, 360.0, 0.45, "noise lowpass")?;
    let noise_gain = create_gain(ctx, 0.0, "noise gain")?;
    _ = noise_src.connect_with_audio_node(&noise_lp);
    _ = noise_lp.connect_with_audio_node(&noise_gain);
    _ = noise_gain.connect_with_audio_node(master_gain);

    Ok(SculptureLayer {
        pad_oscs,
        pad_drift_depths,
        pad_drift_lfos,
        pad_gain,
        pad_lp,
        field_pan,
        sub_osc,
        sub_gain,
        star_oscs,
        star_lp,
        star_gain,
        shimmer_gain,
        noise_gain,
        noise_src,
        started: Rc::new(Cell::new(false)),
    })
}

pub fn apply_sculpture_fx(fx: &FxBuses, target: &SculptureAudio, on: bool, now: f64) {
    apply_sculpture_layer(&fx.sculpture, target, on, now);
    apply_sculpture_bus(
        &fx.reverb_wet,
        &fx.delay_wet,
        &fx.delay_feedback,
        &fx.sat_pre,
        &fx.sat_wet,
        &fx.sat_dry,
        target,
        now,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn apply_sculpture_bus(
    reverb_wet: &web::GainNode,
    delay_wet: &web::GainNode,
    delay_feedback: &web::GainNode,
    sat_pre: &web::GainNode,
    sat_wet: &web::GainNode,
    sat_dry: &web::GainNode,
    target: &SculptureAudio,
    now: f64,
) {
    ramp(&reverb_wet.gain(), target.reverb_wet, now, 0.45);
    ramp(&delay_wet.gain(), target.delay_wet, now, 0.30);
    ramp(&delay_feedback.gain(), target.delay_feedback, now, 0.35);
    ramp(&sat_pre.gain(), target.analog_drive, now, 0.70);
    let wet = target.analog_wet.clamp(0.0, 1.0);
    ramp(&sat_wet.gain(), wet, now, 0.55);
    ramp(&sat_dry.gain(), 1.0 - wet, now, 0.55);
}

pub fn apply_sculpture_layer(layer: &SculptureLayer, target: &SculptureAudio, on: bool, now: f64) {
    if on {
        layer.ensure_started();
    }
    for (i, osc) in layer.pad_oscs.iter().enumerate() {
        ramp(&osc.frequency(), target.pad_freqs[i], now, 0.35);
        ramp(
            &osc.detune(),
            (i as f32 - 1.0) * target.pad_detune_cents,
            now,
            0.50,
        );
    }
    for (i, depth) in layer.pad_drift_depths.iter().enumerate() {
        let cents = if on {
            target.analog_drift_cents * PAD_DRIFT_SCALE[i]
        } else {
            0.0
        };
        ramp(&depth.gain(), cents, now, 0.90);
    }
    ramp(
        &layer.pad_gain.gain(),
        if on { target.pad_gain } else { 0.0 },
        now,
        0.80,
    );
    ramp(&layer.pad_lp.frequency(), target.pad_cutoff_hz, now, 0.45);
    ramp(&layer.sub_osc.frequency(), target.sub_freq, now, 0.40);
    ramp(
        &layer.sub_gain.gain(),
        if on { target.sub_gain } else { 0.0 },
        now,
        0.70,
    );
    for (osc, mult) in layer.star_oscs.iter().zip(STAR_MULT) {
        ramp(
            &osc.frequency(),
            (target.pad_freqs[0] * mult).clamp(95.0, 1450.0),
            now,
            0.45,
        );
    }
    ramp(&layer.star_lp.frequency(), target.star_cutoff_hz, now, 0.45);
    ramp(
        &layer.star_gain.gain(),
        if on { target.star_gain } else { 0.0 },
        now,
        0.65,
    );
    ramp(
        &layer.shimmer_gain.gain(),
        if on { target.shimmer_gain } else { 0.0 },
        now,
        0.55,
    );
    ramp(
        &layer.noise_gain.gain(),
        if on { target.noise_gain } else { 0.0 },
        now,
        0.75,
    );
    ramp(&layer.field_pan.pan(), target.field_pan, now, 0.35);
}
