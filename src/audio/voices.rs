use super::dsp::{create_gain, highpass, lowpass, tonal_mid_dip};
use crate::constants::{
    DIST_NORM_DIVISOR, D_SEND_BASE, D_SEND_CLAMP_MAX, D_SEND_SPAN, LEVEL_BASE, LEVEL_SPAN,
    R_SEND_BASE, R_SEND_CLAMP_MAX, R_SEND_SPAN, SEND_BOOST_COEFF,
};
use crate::core::VoiceFilterConfig;
use glam::Vec3;
use web_sys as web;

pub struct VoiceRouting {
    pub voice_gains: Vec<web::GainNode>,
    pub voice_lowpasses: Vec<web::BiquadFilterNode>,
    pub voice_highpasses: Vec<web::BiquadFilterNode>,
    pub voice_panners: Vec<web::PannerNode>,
    pub delay_sends: Vec<web::GainNode>,
    pub reverb_sends: Vec<web::GainNode>,
}

/// Per-voice tonal filter defaults matching Geno-1's three spatial registers.
pub fn voice_filter_profile(index: usize) -> VoiceFilterConfig {
    match index {
        0 => VoiceFilterConfig::WARM_LOW,
        1 => VoiceFilterConfig::MID_BODY,
        _ => VoiceFilterConfig::AIRY_HIGH,
    }
}

/// Wire each voice's HRTF panner, gain, highpass/lowpass filters, and delay/reverb sends.
pub fn wire_voices(
    audio_ctx: &web::AudioContext,
    initial_positions: &[Vec3],
    master_gain: &web::GainNode,
    delay_in: &web::GainNode,
    reverb_in: &web::GainNode,
) -> anyhow::Result<VoiceRouting> {
    wire_voices_on(
        audio_ctx.as_ref(),
        initial_positions,
        master_gain,
        delay_in,
        reverb_in,
    )
}

pub(crate) fn wire_voices_on(
    ctx: &web::BaseAudioContext,
    initial_positions: &[Vec3],
    master_gain: &web::GainNode,
    delay_in: &web::GainNode,
    reverb_in: &web::GainNode,
) -> anyhow::Result<VoiceRouting> {
    let mut voice_gains = Vec::with_capacity(initial_positions.len());
    let mut voice_lowpasses = Vec::with_capacity(initial_positions.len());
    let mut voice_highpasses = Vec::with_capacity(initial_positions.len());
    let mut voice_panners = Vec::with_capacity(initial_positions.len());
    let mut delay_sends = Vec::with_capacity(initial_positions.len());
    let mut reverb_sends = Vec::with_capacity(initial_positions.len());

    for (i, pos) in initial_positions.iter().enumerate() {
        let profile = voice_filter_profile(i);
        let panner = web::PannerNode::new(ctx).map_err(|e| anyhow::anyhow!("PannerNode: {e:?}"))?;
        panner.set_panning_model(web::PanningModelType::Hrtf);
        panner.set_distance_model(web::DistanceModelType::Inverse);
        panner.set_ref_distance(0.5);
        panner.set_max_distance(50.0);
        panner.position_x().set_value(pos.x);
        panner.position_y().set_value(pos.y);
        panner.position_z().set_value(pos.z);

        let gain = create_gain(ctx, 0.0, "Voice gain")?;
        let hp = highpass(
            ctx,
            profile.highpass_hz,
            profile.highpass_q,
            "Voice highpass filter",
        )?;
        let lp = lowpass(
            ctx,
            profile.lowpass_hz,
            profile.lowpass_q,
            "Voice lowpass filter",
        )?;
        let mid_dip = tonal_mid_dip(ctx, "Voice mid dip")?;
        _ = gain.connect_with_audio_node(&hp);
        _ = hp.connect_with_audio_node(&lp);
        _ = lp.connect_with_audio_node(&mid_dip);
        _ = mid_dip.connect_with_audio_node(&panner);
        _ = panner.connect_with_audio_node(master_gain);

        let d_send = create_gain(ctx, 0.4, "Delay send")?;
        _ = d_send.connect_with_audio_node(delay_in);
        delay_sends.push(d_send);

        let r_send = create_gain(ctx, 0.65, "Reverb send")?;
        _ = r_send.connect_with_audio_node(reverb_in);
        reverb_sends.push(r_send);

        voice_gains.push(gain);
        voice_lowpasses.push(lp);
        voice_highpasses.push(hp);
        voice_panners.push(panner);
    }

    Ok(VoiceRouting {
        voice_gains,
        voice_lowpasses,
        voice_highpasses,
        voice_panners,
        delay_sends,
        reverb_sends,
    })
}

pub fn apply_voice_space_at(
    routing: &VoiceRouting,
    voice_positions: &[Vec3; 3],
    swirl_energy: f32,
    at: f64,
) {
    for (i, pos) in voice_positions.iter().enumerate() {
        let profile = voice_filter_profile(i);
        if let Some(panner) = routing.voice_panners.get(i) {
            _ = panner.position_x().set_value_at_time(pos.x, at);
            _ = panner.position_y().set_value_at_time(pos.y, at);
            _ = panner.position_z().set_value_at_time(pos.z, at);
        }
        let dist = (pos.x * pos.x + pos.z * pos.z).sqrt();
        let dist_norm = (dist / DIST_NORM_DIVISOR).clamp(0.0, 1.0);
        let boost = 1.0 + SEND_BOOST_COEFF * swirl_energy;
        if let Some(send) = routing.delay_sends.get(i) {
            let d_amt = ((D_SEND_BASE + D_SEND_SPAN * pos.x.abs().min(1.0)) * boost)
                .clamp(0.0, D_SEND_CLAMP_MAX);
            _ = send.gain().set_value_at_time(d_amt, at);
        }
        if let Some(send) = routing.reverb_sends.get(i) {
            let r_amt =
                ((R_SEND_BASE + R_SEND_SPAN * dist_norm) * boost).clamp(0.0, R_SEND_CLAMP_MAX);
            _ = send.gain().set_value_at_time(r_amt, at);
        }
        if let Some(gain) = routing.voice_gains.get(i) {
            let lvl = LEVEL_BASE + LEVEL_SPAN * (1.0 - dist_norm);
            _ = gain.gain().set_value_at_time(lvl, at);
        }
        if let Some(lp) = routing.voice_lowpasses.get(i) {
            let cutoff = profile.dynamic_lowpass_hz(1.0, 0.0, swirl_energy, dist_norm);
            _ = lp.frequency().set_value_at_time(cutoff, at);
        }
        if let Some(hp) = routing.voice_highpasses.get(i) {
            let cutoff = profile.dynamic_highpass_hz(dist_norm);
            _ = hp.frequency().set_value_at_time(cutoff, at);
        }
    }
}
