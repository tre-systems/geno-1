use super::state::{smooth_pulses, step_inertial_swirl, update_listener_to_camera};
use super::FrameContext;
use crate::audio::{self, voice_filter_profile};
use crate::constants::{
    AMBIENT_CLEAR_SCALE, AMBIENT_PULSE_GAIN, ANALYSER_BINS_SAMPLED, ANALYSER_DB_FLOOR, CAMERA_Z,
    DIST_NORM_DIVISOR, D_SEND_BASE, D_SEND_CLAMP_MAX, D_SEND_SPAN, LEVEL_BASE, LEVEL_SPAN,
    PULSE_ENERGY_MAX, PULSE_MAX, R_SEND_BASE, R_SEND_CLAMP_MAX, R_SEND_SPAN, SEND_BOOST_COEFF,
    Z_OFFSET,
};
use crate::core::{
    control_uv, control_world_radius, live_sculpture_audio, scale_index, tempo_to_norm,
    voice_world_spread, ControlId, PieceMoment, Waveform, LIVE_SCALES,
};
use crate::{input, overlay, render};
use glam::Vec3;
use web_sys as web;

impl<'a> FrameContext<'a> {
    pub(crate) fn update_fps(&mut self, dt_sec: f32) {
        if dt_sec <= 0.0 {
            return;
        }
        let fps = 1.0 / dt_sec;
        let mut ema = self.fps_ema.borrow_mut();
        *ema = if *ema <= 0.0 {
            fps
        } else {
            *ema * 0.92 + fps * 0.08
        };
    }

    pub(crate) fn advance_composition(&mut self, dt_sec: f32) {
        self.composition.moment = None;
        let arr = *self.composition.arrangement.borrow();
        let Some(arrangement) = arr else {
            return;
        };

        let mut t = self.composition.time.borrow_mut();
        let moment = arrangement.moment(*t);
        moment.apply_to_engine(&mut self.engine.borrow_mut());
        *self.paused.borrow_mut() = false;
        if *t <= f64::EPSILON {
            self.composition.ripple_index = moment.ripple_index;
        } else if moment.ripple_index != self.composition.ripple_index {
            self.visual.pending_ripples.push(moment.ripple_uv);
            self.composition.ripple_index = moment.ripple_index;
        }
        self.composition.moment = Some(moment);
        *t += dt_sec as f64;
        if *t >= arrangement.duration + crate::core::EXPORT_TAIL_SEC {
            *self.composition.arrangement.borrow_mut() = None;
        }
    }

    /// Fire scheduled pulses whose audio time has arrived, then smooth the visual pulses.
    pub(crate) fn update_pulses(&mut self, dt_sec: f32) {
        let now = self.audio.audio_ctx.current_time();
        {
            let mut pending = self.visual.pending_pulses.borrow_mut();
            while let Some(&(voice, at, velocity, pitch)) = pending.front() {
                if at > now {
                    break; // pending is ordered by scheduled time
                }
                if voice.0 < self.visual.pulse_energy.len() {
                    self.visual.pulse_energy[voice.0] =
                        (self.visual.pulse_energy[voice.0] + velocity).min(PULSE_ENERGY_MAX);
                    self.visual.voice_pitch[voice.0] = pitch;
                }
                pending.pop_front();
            }
        }
        let mut pulses_ref = self.visual.pulses.borrow_mut();
        smooth_pulses(&mut pulses_ref, &mut self.visual.pulse_energy, dt_sec);
    }

    /// Animate hover/click feedback on the 3D control orbs, position the tooltip, and
    /// toggle the corner help button cleanly during composed-piece capture.
    pub(crate) fn update_controls_ui(&mut self, dt_sec: f32) {
        let playing = !*self.paused.borrow();
        if playing {
            let bpm = self.engine.borrow().params.bpm.0.max(1.0);
            self.visual.beat_phase = (self.visual.beat_phase + dt_sec * bpm / 60.0).fract();
        }
        let hover_ctrl = *self.interaction.hover_control.borrow();
        let hover_voice = *self.interaction.hover_index.borrow();
        let alpha = 1.0 - (-dt_sec / 0.08).exp();
        let pulse_decay = (-dt_sec * 2.8).exp();

        for i in 0..4 {
            let target = if hover_ctrl.map(ControlId::index) == Some(i) {
                1.0
            } else {
                0.0
            };
            self.visual.control_hover_anim[i] +=
                (target - self.visual.control_hover_anim[i]) * alpha;
            self.visual.control_pulse[i] *= pulse_decay;
        }
        for (i, anim) in self.visual.voice_hover_anim.iter_mut().enumerate() {
            let target = if hover_voice == Some(i) { 1.0 } else { 0.0 };
            *anim += (target - *anim) * alpha;
        }

        if let Some(doc) = web::window().and_then(|w| w.document()) {
            let live_mode = self.composition.moment.is_none();
            overlay::set_help_button_visible(&doc, live_mode);
            let controls_visible = live_mode && overlay::is_hidden(&doc);
            if !controls_visible {
                overlay::update_tooltip(&doc, None, 0.0, 0.0);
                return;
            }
            let rect = self.interaction.canvas.get_bounding_client_rect();
            let cw = rect.width() as f32;
            let ch = rect.height() as f32;
            let aspect = self.interaction.canvas.width().max(1) as f32
                / self.interaction.canvas.height().max(1) as f32;
            if let Some(ctrl) = hover_ctrl {
                let [u, v] = control_uv(ctrl, aspect);
                let label = {
                    let eng = self.engine.borrow();
                    match ctrl {
                        ControlId::PlayPause => {
                            if playing {
                                "Pause".to_string()
                            } else {
                                "Play".to_string()
                            }
                        }
                        ControlId::TempoDial => {
                            format!("Tempo · {:.0} BPM (drag / tap)", eng.params.bpm.0)
                        }
                        ControlId::Regenerate => "Regenerate voices".to_string(),
                        ControlId::ScaleSelector => {
                            format!("Tuning · {}", overlay::scale_name(eng.params.scale))
                        }
                    }
                };
                overlay::update_tooltip(&doc, Some(&label), u * cw, v * ch);
            } else if let Some(vi) = hover_voice {
                let eng = self.engine.borrow();
                let spread = voice_world_spread(aspect);
                let wp = eng.voices[vi].position * spread + Z_OFFSET;
                let dz = (CAMERA_Z - wp.z).max(0.25);
                let tan_half = (std::f32::consts::FRAC_PI_4 * 0.5).tan();
                let u = wp.x / (dz * tan_half * aspect) * 0.5 + 0.5;
                let v = 0.5 - wp.y / (dz * tan_half) * 0.5;
                let shape = match eng.configs[vi].waveform {
                    Waveform::Sine => "Sine",
                    Waveform::Saw => "Saw",
                    Waveform::Triangle => "Triangle",
                };
                let state = if eng.voices[vi].muted {
                    "muted"
                } else {
                    "active"
                };
                let label = format!(
                    "Voice {} ({shape}, {state}) · drag / click mute / Alt solo",
                    vi + 1
                );
                overlay::update_tooltip(&doc, Some(&label), u * cw, v * ch);
            } else {
                overlay::update_tooltip(&doc, None, 0.0, 0.0);
            }
        }
    }

    /// Update the inertial swirl from pointer input or the composed-piece script.
    pub(crate) fn update_swirl_and_fx(&mut self, dt_sec: f32) {
        if let Some(moment) = self.composition.moment {
            self.update_scripted_swirl(moment, dt_sec);
        } else {
            let (uv, mouse_down) = {
                let ms = self.interaction.mouse.borrow();
                (input::mouse_uv(&self.interaction.canvas, &ms), ms.down)
            };
            self.update_swirl(uv, dt_sec, mouse_down);
        }
    }

    fn update_swirl(&mut self, uv: [f32; 2], dt_sec: f32, mouse_down: bool) {
        let inter = &mut self.interaction;
        step_inertial_swirl(
            &mut inter.swirl_initialized,
            &mut inter.swirl_pos,
            &mut inter.swirl_vel,
            uv,
            dt_sec,
            &inter.config,
        );
        let du = uv[0] - inter.prev_uv[0];
        let dv = uv[1] - inter.prev_uv[1];
        let pointer_speed =
            ((du * du + dv * dv).sqrt() / (dt_sec + 1e-5)).min(inter.config.pointer_speed_max);
        let swirl_speed = (inter.swirl_vel[0] * inter.swirl_vel[0]
            + inter.swirl_vel[1] * inter.swirl_vel[1])
            .sqrt();
        let target = ((pointer_speed * inter.config.swirl_target_weight_pointer)
            + (swirl_speed * inter.config.swirl_target_weight_velocity)
            + if mouse_down {
                inter.config.swirl_target_click_bonus
            } else {
                0.0
            })
        .clamp(0.0, 1.0);
        inter.swirl_energy = (1.0 - inter.config.swirl_energy_blend_alpha) * inter.swirl_energy
            + inter.config.swirl_energy_blend_alpha * target;
        inter.prev_uv = uv;
    }

    fn update_scripted_swirl(&mut self, moment: PieceMoment, dt_sec: f32) {
        let inter = &mut self.interaction;
        step_inertial_swirl(
            &mut inter.swirl_initialized,
            &mut inter.swirl_pos,
            &mut inter.swirl_vel,
            moment.swirl_uv,
            dt_sec,
            &inter.config,
        );
        let alpha = 1.0 - (-dt_sec / 0.7).exp();
        inter.swirl_energy += (moment.swirl_energy - inter.swirl_energy) * alpha;
        inter.prev_uv = moment.swirl_uv;
    }

    /// Position each voice's panner and set its distance-based sends and filters.
    pub(crate) fn update_spatial_audio(&mut self) {
        let now = self.audio.audio_ctx.current_time();
        let (voice_positions, brightness): (Vec<Vec3>, f32) = {
            let eng = self.engine.borrow();
            (
                eng.voices.iter().map(|v| v.position).collect(),
                eng.filter_brightness,
            )
        };
        let pulse_snapshot: Vec<f32> = self.visual.pulses.borrow().clone();
        for (i, &pos) in voice_positions.iter().enumerate() {
            self.audio.voice_panners[i].position_x().set_value(pos.x);
            self.audio.voice_panners[i].position_y().set_value(pos.y);
            self.audio.voice_panners[i].position_z().set_value(pos.z);
            let dist = (pos.x * pos.x + pos.z * pos.z).sqrt();
            let dist_norm = (dist / DIST_NORM_DIVISOR).clamp(0.0, 1.0);
            let mut d_amt = (D_SEND_BASE + D_SEND_SPAN * pos.x.abs().min(1.0)).clamp(0.0, 1.0);
            let mut r_amt = (R_SEND_BASE + R_SEND_SPAN * dist_norm).clamp(0.0, R_SEND_CLAMP_MAX);
            let boost = 1.0 + SEND_BOOST_COEFF * self.interaction.swirl_energy;
            d_amt = (d_amt * boost).clamp(0.0, D_SEND_CLAMP_MAX);
            r_amt = (r_amt * boost).clamp(0.0, R_SEND_CLAMP_MAX);
            self.audio.delay_sends[i].gain().set_value(d_amt);
            self.audio.reverb_sends[i].gain().set_value(r_amt);
            let lvl = LEVEL_BASE + LEVEL_SPAN * (1.0 - dist_norm);
            self.audio.voice_gains[i].gain().set_value(lvl);
            let profile = voice_filter_profile(i);
            let pulse = pulse_snapshot.get(i).copied().unwrap_or(0.0);
            let lp_hz = profile.dynamic_lowpass_hz(
                brightness,
                pulse,
                self.interaction.swirl_energy,
                dist_norm,
            );
            let hp_hz = profile.dynamic_highpass_hz(dist_norm);
            _ = self.audio.voice_lowpasses[i]
                .frequency()
                .set_target_at_time(lp_hz, now, 0.08);
            _ = self.audio.voice_highpasses[i]
                .frequency()
                .set_target_at_time(hp_hz, now, 0.12);
        }
    }

    pub(crate) fn update_sculpture_audio(&mut self) {
        let now = self.audio.audio_ctx.current_time();
        let target = if let Some(moment) = self.composition.moment {
            moment.audio
        } else {
            let eng = self.engine.borrow();
            live_sculpture_audio(
                eng.params.root,
                eng.params.detune,
                self.interaction.swirl_energy,
                self.interaction.swirl_pos,
                now as f32,
            )
        };
        let on = !*self.paused.borrow();
        audio::apply_sculpture_layer(&self.audio.sculpture, &target, on, now);
        audio::apply_sculpture_bus(
            &self.audio.reverb_wet,
            &self.audio.delay_wet,
            &self.audio.delay_feedback,
            &self.audio.sat_pre,
            &self.audio.sat_wet,
            &self.audio.sat_dry,
            &target,
            now,
        );
    }

    /// Feed analyser energy into the visual pulses and the background clear amount.
    pub(crate) fn update_ambient(&mut self) {
        if let Some(a) = &self.audio.analyser {
            let bins = a.frequency_bin_count() as usize;
            {
                let mut buf = self.audio.analyser_buf.borrow_mut();
                if buf.len() != bins {
                    buf.resize(bins, 0.0);
                }
                a.get_float_frequency_data(&mut buf);
            }
            let take = bins.min(ANALYSER_BINS_SAMPLED);
            let sum: f32 = {
                let buf = self.audio.analyser_buf.borrow();
                buf[..take]
                    .iter()
                    .map(|&v| ((v + ANALYSER_DB_FLOOR) / ANALYSER_DB_FLOOR).clamp(0.0, 1.0))
                    .sum()
            };
            let avg = sum / take as f32;
            {
                let mut pulses_ref = self.visual.pulses.borrow_mut();
                let n = pulses_ref.len().min(3);
                for pulse in pulses_ref.iter_mut().take(n) {
                    *pulse = (*pulse + avg * AMBIENT_PULSE_GAIN).min(PULSE_MAX);
                }
            }
            if let Some(g) = &mut self.visual.gpu {
                g.set_ambient_clear(avg * AMBIENT_CLEAR_SCALE);
            }
        }
    }

    /// Sync the audio listener to the camera and render the scene (no-op without WebGPU).
    pub(crate) fn render_scene(&mut self, dt_sec: f32) {
        let cam_eye = Vec3::new(0.0, 0.0, CAMERA_Z);
        let cam_target = Vec3::ZERO;
        update_listener_to_camera(&self.audio.listener, cam_eye, cam_target);

        if let Some(g) = &mut self.visual.gpu {
            g.set_camera(cam_eye, cam_target);
            for uvr in self.visual.pending_ripples.drain(..) {
                g.set_ripple(uvr, 1.0);
            }
            g.set_swirl(self.interaction.swirl_pos, true);
            let (hue_shift, warmth) = {
                let eng = self.engine.borrow();
                crate::core::harmony_color(eng.params.root, eng.params.scale)
            };
            g.set_harmony(hue_shift, warmth);
            let w = self.interaction.canvas.width();
            let h = self.interaction.canvas.height();
            g.resize_if_needed(w, h);
            let (voice_positions, voice_muted, voice_dist_norm, tempo_norm, scale_norm) = {
                let eng = self.engine.borrow();
                let positions: Vec<Vec3> = eng.voices.iter().map(|v| v.position).collect();
                let muted = std::array::from_fn(|i| eng.voices[i].muted);
                let dists = std::array::from_fn(|i| {
                    let pos = eng.voices[i].position;
                    ((pos.x * pos.x + pos.z * pos.z).sqrt() / DIST_NORM_DIVISOR).clamp(0.0, 1.0)
                });
                let s_norm =
                    scale_index(eng.params.scale) as f32 / (LIVE_SCALES.len() - 1).max(1) as f32;
                (
                    positions,
                    muted,
                    dists,
                    tempo_to_norm(eng.params.bpm.0),
                    s_norm,
                )
            };
            let aspect = w.max(1) as f32 / h.max(1) as f32;
            let controls_frame = render::ControlsFrame {
                dock_alpha: if self.composition.moment.is_some() {
                    0.0
                } else {
                    1.0
                },
                playing: !*self.paused.borrow(),
                tempo_norm,
                beat_phase: self.visual.beat_phase,
                scale_norm,
                drag_active: self.interaction.drag_state.borrow().active,
                voice_muted,
                voice_hover: self.visual.voice_hover_anim,
                voice_dist_norm,
                control_uv: std::array::from_fn(|i| {
                    ControlId::from_index(i)
                        .map(|id| control_uv(id, aspect))
                        .unwrap_or([0.5, 0.88])
                }),
                control_hover: self.visual.control_hover_anim,
                control_pulse: self.visual.control_pulse,
                orb_radius_uv_y: control_world_radius(aspect)
                    / (2.0 * CAMERA_Z * (std::f32::consts::FRAC_PI_4 * 0.5).tan()),
            };
            let pulse_energy_snapshot: Vec<f32> = self.visual.pulses.borrow().clone();
            if let Err(e) = g.render(
                dt_sec,
                &voice_positions,
                &pulse_energy_snapshot,
                &self.visual.voice_pitch,
                &controls_frame,
            ) {
                log::error!("render error: {:?}", e);
            }
        }
    }
}
