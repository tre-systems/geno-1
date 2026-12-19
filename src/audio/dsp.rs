use web_sys as web;

pub(crate) const TONAL_MID_DIP_HZ: f32 = 760.0;
pub(crate) const TONAL_MID_DIP_Q: f32 = 0.72;
pub(crate) const TONAL_MID_DIP_DB: f32 = -10.0;

pub(crate) fn create_gain(
    audio_ctx: &web::BaseAudioContext,
    value: f32,
    label: &str,
) -> anyhow::Result<web::GainNode> {
    let g =
        web::GainNode::new(audio_ctx).map_err(|e| anyhow::anyhow!("{label} GainNode: {e:?}"))?;
    g.gain().set_value(value);
    Ok(g)
}

pub(crate) fn ramp(param: &web::AudioParam, value: f32, now: f64, tau: f32) {
    let _ = param.set_target_at_time(value, now, tau as f64);
}

pub(crate) fn connect_param(node: &web::AudioNode, param: &web::AudioParam) {
    let _ = node.connect_with_audio_param(param);
}

pub(crate) fn lowpass(
    ctx: &web::BaseAudioContext,
    freq: f32,
    q: f32,
    label: &str,
) -> anyhow::Result<web::BiquadFilterNode> {
    biquad(ctx, web::BiquadFilterType::Lowpass, freq, q, label)
}

pub(crate) fn highpass(
    ctx: &web::BaseAudioContext,
    freq: f32,
    q: f32,
    label: &str,
) -> anyhow::Result<web::BiquadFilterNode> {
    biquad(ctx, web::BiquadFilterType::Highpass, freq, q, label)
}

pub(crate) fn bandpass(
    ctx: &web::BaseAudioContext,
    freq: f32,
    q: f32,
    label: &str,
) -> anyhow::Result<web::BiquadFilterNode> {
    biquad(ctx, web::BiquadFilterType::Bandpass, freq, q, label)
}

fn biquad(
    ctx: &web::BaseAudioContext,
    kind: web::BiquadFilterType,
    freq: f32,
    q: f32,
    label: &str,
) -> anyhow::Result<web::BiquadFilterNode> {
    let node = web::BiquadFilterNode::new(ctx).map_err(|e| anyhow::anyhow!("{label}: {e:?}"))?;
    node.set_type(kind);
    node.frequency().set_value(freq);
    node.q().set_value(q);
    Ok(node)
}

pub(crate) fn tonal_mid_dip(
    ctx: &web::BaseAudioContext,
    label: &str,
) -> anyhow::Result<web::BiquadFilterNode> {
    let node = web::BiquadFilterNode::new(ctx).map_err(|e| anyhow::anyhow!("{label}: {e:?}"))?;
    node.set_type(web::BiquadFilterType::Peaking);
    node.frequency().set_value(TONAL_MID_DIP_HZ);
    node.q().set_value(TONAL_MID_DIP_Q);
    node.gain().set_value(TONAL_MID_DIP_DB);
    Ok(node)
}

pub(crate) fn tape_saturator(
    ctx: &web::BaseAudioContext,
    label: &str,
) -> anyhow::Result<web::WaveShaperNode> {
    let shaper = web::WaveShaperNode::new(ctx).map_err(|e| anyhow::anyhow!("{label}: {e:?}"))?;
    let mut curve = vec![0.0_f32; 2048];
    let drive = 2.0_f32;
    let last = curve.len() as f32 - 1.0;
    for (i, c) in curve.iter_mut().enumerate() {
        let x = (i as f32 / last) * 2.0 - 1.0;
        *c = (drive * x).tanh() / drive;
    }
    shaper.set_curve_opt_f32_slice(Some(&mut curve));
    shaper.set_oversample(web::OverSampleType::N4x);
    Ok(shaper)
}

pub(crate) fn octave_up_shaper(
    ctx: &web::BaseAudioContext,
    label: &str,
) -> anyhow::Result<web::WaveShaperNode> {
    let shaper = web::WaveShaperNode::new(ctx).map_err(|e| anyhow::anyhow!("{label}: {e:?}"))?;
    let mut curve = vec![0.0_f32; 1024];
    let last = curve.len() as f32 - 1.0;
    for (i, c) in curve.iter_mut().enumerate() {
        let x = -1.0 + 2.0 * i as f32 / last;
        *c = 2.0 * x * x - 1.0;
    }
    shaper.set_curve_opt_f32_slice(Some(&mut curve));
    shaper.set_oversample(web::OverSampleType::N4x);
    Ok(shaper)
}

pub(crate) fn make_noise_buffer(
    ctx: &web::BaseAudioContext,
    seconds: f32,
) -> Option<web::AudioBuffer> {
    let sr = ctx.sample_rate();
    let len = (sr * seconds) as u32;
    let buf = ctx.create_buffer(2, len, sr).ok()?;
    for (ch, seed) in [0x2545_F491u32, 0x9E37_79B9].into_iter().enumerate() {
        let mut brown = 0.0_f32;
        let mut dc = 0.0_f32;
        let mut peak = 1e-6_f32;
        let mut data = Vec::with_capacity(len as usize);
        for white in Noise(seed).take(len as usize) {
            brown = (0.9965 * brown + 0.035 * white).clamp(-1.0, 1.0);
            dc += 0.00035 * (brown - dc);
            let sample = brown - dc;
            peak = peak.max(sample.abs());
            data.push(sample);
        }
        let gain = 0.58 / peak;
        for sample in &mut data {
            *sample *= gain;
        }
        let _ = buf.copy_to_channel(&data, ch as i32);
    }
    Some(buf)
}

pub(crate) fn make_impulse_response(
    ctx: &web::BaseAudioContext,
    seconds: f32,
) -> Option<web::AudioBuffer> {
    let sr = ctx.sample_rate();
    let len = (sr * seconds) as u32;
    let ir = ctx.create_buffer(2, len, sr).ok()?;
    let dt = 1.0 / sr;
    for (ch, seed, jitter) in [(0usize, 0x1234_ABCDu32, 0.0_f32), (1, 0x7890_FEDC, 1.0)] {
        let mut buf = vec![0.0_f32; len as usize];
        let mut lp = 0.0_f32;
        for (i, n) in Noise(seed).take(len as usize).enumerate() {
            let t = i as f32 * dt;
            let cutoff = 0.04 + 0.5 * (-t / 1.1).exp();
            lp += cutoff * (n - lp);
            let decay = (-t / 3.2).exp();
            let onset = 1.0 - (-t / 0.015).exp();
            buf[i] = lp * decay * onset;
        }
        for (k, (time, gain)) in [
            (0.007, 0.70),
            (0.013, 0.55),
            (0.019, 0.62),
            (0.027, 0.45),
            (0.037, 0.50),
            (0.049, 0.38),
            (0.063, 0.42),
            (0.079, 0.30),
            (0.097, 0.33),
            (0.119, 0.24),
            (0.143, 0.26),
            (0.171, 0.19),
        ]
        .iter()
        .enumerate()
        {
            let idx = ((time + jitter * 0.0017 * (k as f32 + 1.0)) * sr) as usize;
            if idx < buf.len() {
                buf[idx] += gain * if k % 2 == 0 { 1.0 } else { -1.0 };
            }
        }
        let _ = ir.copy_to_channel(&buf, ch as i32);
    }
    Some(ir)
}

struct Noise(u32);

impl Iterator for Noise {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        Some(self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0)
    }
}
