// Bundled into the WASM binary via include_str! in src/core/mod.rs.
// Renders Geno-1's spatial mixing visuals (drag boundary, listener anchor, voice tether lines,
// 3D voice spheres) and tactile in-scene control orbs directly into HDR before bloom.

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

struct VoiceVisual {
    // xyz = world position, w = pulse (0..1.5)
    world_pulse: vec4<f32>,
    // x = muted (0..1), y = hovered (0..1), z = dist_norm (0..1), w = pitch_norm (0..1)
    flags: vec4<f32>,
};

struct ControlOrb {
    // xy = center UV (0..1), z = hover (0..1), w = click pulse (0..1)
    uv_state: vec4<f32>,
};

struct ControlsUniforms {
    resolution: vec2<f32>,
    time: f32,
    dock_alpha: f32,
    playing: f32,
    tempo_norm: f32,
    beat_phase: f32,
    orb_radius_uv_y: f32,
    // x = hue_shift, y = warmth, z = scale_norm, w = drag_active
    harmony: vec4<f32>,
    listener_uv: vec2<f32>,
    camera_z: f32,
    rail_half_x: f32,
    voices: array<VoiceVisual, 3>,
    controls: array<ControlOrb, 4>,
};

@group(0) @binding(0) var<uniform> u: ControlsUniforms;

const TAN_HALF_FOV: f32 = 0.41421356; // tan(pi / 8)
const TAU: f32 = 6.2831853;

@vertex
fn vs_fullscreen(@builtin(vertex_index) vid: u32) -> VsOut {
    let pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(-1.0, 1.0),
        vec2<f32>(3.0, 1.0),
    );
    let uv = array<vec2<f32>, 3>(
        vec2<f32>(0.0, 2.0),
        vec2<f32>(0.0, 0.0),
        vec2<f32>(2.0, 0.0),
    );

    var out: VsOut;
    out.pos = vec4<f32>(pos[vid], 0.0, 1.0);
    out.uv = uv[vid];
    return out;
}

fn project_world(p: vec3<f32>, aspect: f32) -> vec3<f32> {
    let dz = max(u.camera_z - p.z, 0.25);
    let ndc_x = p.x / (dz * TAN_HALF_FOV * aspect);
    let ndc_y = p.y / (dz * TAN_HALF_FOV);
    let uv = vec2<f32>(ndc_x * 0.5 + 0.5, 0.5 - ndc_y * 0.5);
    return vec3<f32>(uv, dz);
}

fn sd_segment(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let pa = p - a;
    let ba = b - a;
    let h = clamp(dot(pa, ba) / max(dot(ba, ba), 1e-6), 0.0, 1.0);
    return length(pa - ba * h);
}

fn sd_triangle(p_in: vec2<f32>, r: f32) -> f32 {
    let k = sqrt(3.0);
    var p = p_in;
    p.x = abs(p.x) - r;
    p.y = p.y + r / k;
    if p.x + k * p.y > 0.0 {
        p = vec2<f32>(p.x - k * p.y, -k * p.x - p.y) * 0.5;
    }
    p.x -= clamp(p.x, -2.0 * r, 0.0);
    return -length(p) * sign(p.y);
}

fn sd_box(p: vec2<f32>, b: vec2<f32>) -> f32 {
    let d = abs(p) - b;
    return length(max(d, vec2<f32>(0.0))) + min(max(d.x, d.y), 0.0);
}

fn hsv_shift(base: vec3<f32>, shift: f32) -> vec3<f32> {
    let a = shift * TAU;
    let k = vec3<f32>(0.57735);
    let cs = cos(a);
    return base * cs + cross(k, base) * sin(a) + k * dot(k, base) * (1.0 - cs);
}

fn glass_orb(local: vec2<f32>, radius: f32, tint: vec3<f32>, glow: f32, hover: f32) -> vec4<f32> {
    let d = length(local);
    let aa = max(0.0022, radius * 0.045);
    let mask = 1.0 - smoothstep(radius - aa, radius + aa, d);

    // Outer bloom halo around the orb.
    let halo = exp(-max(d - radius, 0.0) / max(radius * (0.65 + 0.35 * hover), 0.001));
    var col = tint * halo * (0.14 + 0.24 * glow + 0.24 * hover);
    var alpha = halo * (0.08 + 0.16 * glow + 0.14 * hover);

    if mask > 0.001 {
        let q = local / max(radius, 1e-4);
        let z = sqrt(max(1.0 - dot(q, q), 0.0));
        let n = normalize(vec3<f32>(q.x, -q.y, z));
        let fresnel = pow(1.0 - max(n.z, 0.0), 2.2);
        let l1 = normalize(vec3<f32>(-0.42, 0.52, 0.74));
        let spec = pow(max(dot(n, normalize(l1 + vec3<f32>(0.0, 0.0, 1.0))), 0.0), 40.0);
        // Smoked midnight glass core keeps icons legible over bright HDR wave crests.
        let core = mix(vec3<f32>(0.016, 0.026, 0.062), tint * 0.28, 0.22 + 0.24 * glow);
        let rim = tint * (0.48 + 0.72 * fresnel + 0.48 * hover);
        let orb_col = core + rim * fresnel + vec3<f32>(1.0, 0.98, 0.94) * (0.34 * spec);
        let rim_line = smoothstep(0.10, 0.02, abs(d - radius * 0.93));
        let shaded = orb_col + tint * rim_line * (0.38 + 0.40 * hover + 0.24 * glow);
        let orb_alpha = clamp(0.80 + 0.16 * fresnel + 0.06 * hover, 0.0, 0.97) * mask;
        col = mix(col, shaded, mask);
        alpha = max(alpha, orb_alpha);
    }

    return vec4<f32>(col, alpha);
}

@fragment
fn fs_controls(inp: VsOut) -> @location(0) vec4<f32> {
    let aspect = u.resolution.x / max(u.resolution.y, 1.0);
    let p = vec2<f32>(inp.uv.x * aspect, inp.uv.y);
    let warmth = u.harmony.y;
    let hue_shift = u.harmony.x;
    let drag_active = u.harmony.w;
    let warm = vec3<f32>(1.05, 0.80, 0.44) * (0.80 + 0.40 * warmth);
    let cool = vec3<f32>(0.54, 0.84, 1.06) * (0.80 + 0.36 * (1.0 - warmth));
    let prism_tint = clamp(abs(hsv_shift(cool, hue_shift)), vec3<f32>(0.25), vec3<f32>(1.25));

    var out_col = vec3<f32>(0.0);
    var out_alpha = 0.0;

    // Spatial mixing layer (hidden during composed-piece capture when dock_alpha == 0).
    let mix_alpha = u.dock_alpha;
    if mix_alpha > 0.001 {
        let left_bound = project_world(vec3<f32>(-u.rail_half_x, 0.0, -1.5), aspect).xy;
        let right_bound = project_world(vec3<f32>(u.rail_half_x, 0.0, -1.5), aspect).xy;
        let rail_a = vec2<f32>(left_bound.x * aspect, left_bound.y);
        let rail_b = vec2<f32>(right_bound.x * aspect, right_bound.y);
        let rail_d = sd_segment(p, rail_a, rail_b);
        let dash = smoothstep(0.18, 0.55, sin(inp.uv.x * 95.0) * 0.5 + 0.5);
        let rail_glow = smoothstep(0.0055, 0.0012, rail_d) * (0.14 + 0.28 * drag_active) * mix(0.45, 1.0, dash);
        out_col += cool * rail_glow * mix_alpha;
        out_alpha = max(out_alpha, rail_glow * 0.8 * mix_alpha);

        // End caps marking the outer drag limit at X = ±3.0 (engine radius 1.0).
        let cap_l = abs(p.y - rail_a.y);
        let end_l = smoothstep(0.004, 0.001, abs(p.x - rail_a.x)) * smoothstep(0.030, 0.012, cap_l);
        let end_r = smoothstep(0.004, 0.001, abs(p.x - rail_b.x)) * smoothstep(0.030, 0.012, cap_l);
        let ends = (end_l + end_r) * (0.28 + 0.34 * drag_active) * mix_alpha;
        out_col += warm * ends;
        out_alpha = max(out_alpha, ends * 0.85);

        // Listener anchor marker and voice tether lines.
        let listener_p = vec2<f32>(u.listener_uv.x * aspect, u.listener_uv.y);
        let ld = length(p - listener_p);
        let listener_ring = smoothstep(0.0032, 0.0009, abs(ld - 0.013));
        let listener_dot = smoothstep(0.0065, 0.0015, ld);
        let listener_halo = exp(-ld * 24.0) * 0.16;
        let l_strength = (listener_ring * 0.52 + listener_dot * 0.36 + listener_halo) * mix_alpha;
        out_col += mix(cool, warm, 0.35) * l_strength;
        out_alpha = max(out_alpha, l_strength * 0.72);

        for (var i = 0; i < 3; i = i + 1) {
            let v = u.voices[i];
            let proj = project_world(v.world_pulse.xyz, aspect);
            let vp = vec2<f32>(proj.x * aspect, proj.y);
            let pulse = clamp(v.world_pulse.w, 0.0, 1.5);
            let muted = v.flags.x;
            let hovered = v.flags.y;
            let dist_norm = v.flags.z;
            let pitch_norm = v.flags.w;

            let v_tint = mix(warm, cool, 0.35 * dist_norm + 0.55 * pitch_norm);
            let active_k = 1.0 - muted * 0.72;

            // Tether line linking each voice sphere to the listener anchor.
            let seg_d = sd_segment(p, vp, listener_p);
            let along = clamp(dot(p - vp, listener_p - vp) / max(dot(listener_p - vp, listener_p - vp), 1e-5), 0.0, 1.0);
            let line_dash = mix(1.0, smoothstep(0.2, 0.6, sin(along * 34.0 - u.time * 1.4) * 0.5 + 0.5), muted);
            let tether = smoothstep(0.0040 + 0.0015 * hovered, 0.0008, seg_d)
                * (0.14 + 0.22 * (1.0 - dist_norm) + 0.22 * pulse + 0.22 * hovered)
                * active_k
                * line_dash
                * mix_alpha;
            out_col += v_tint * tether;
            out_alpha = max(out_alpha, tether * 0.78);

            // Distance-scaled voice sphere (closer = larger and brighter).
            let depth_scale = clamp(7.2 / proj.z, 0.58, 1.18);
            let v_rad = 0.025 * depth_scale * (1.0 + 0.14 * hovered + 0.08 * pulse);
            let local = p - vp;
            let orb = glass_orb(local, v_rad, v_tint, (0.35 + 0.70 * pulse) * active_k, hovered);
            var v_col = orb.rgb;
            var v_a = orb.a * mix(1.0, 0.42, muted);

            // Waveform silhouette glyph inside each voice orb.
            let q = local / max(v_rad, 1e-4);
            var glyph = 0.0;
            if i == 0 {
                glyph = smoothstep(0.11, 0.03, abs(length(q) - 0.42));
            } else if i == 1 {
                let tri = sd_triangle(vec2<f32>(q.x, -q.y) * 1.25, 0.42);
                glyph = smoothstep(0.10, 0.025, abs(tri));
            } else {
                glyph = smoothstep(0.09, 0.02, abs(length(q) - 0.30))
                    + 0.7 * smoothstep(0.08, 0.02, abs(length(q) - 0.56));
            }
            v_col += v_tint * glyph * (0.45 + 0.45 * pulse) * active_k;
            v_a = max(v_a, glyph * 0.55 * active_k);

            if muted > 0.5 {
                let slash = sd_segment(q, vec2<f32>(-0.56, 0.56), vec2<f32>(0.56, -0.56));
                let s_mask = smoothstep(0.12, 0.035, slash);
                v_col = mix(v_col, vec3<f32>(0.96, 0.20, 0.22), s_mask * 0.94);
                v_a = max(v_a, s_mask * 0.92);
            } else if pulse > 0.06 {
                // Note-triggered luminous embers rising softly above pulsing voices.
                let fi = f32(i);
                for (var e = 0; e < 3; e = e + 1) {
                    let fe = f32(e);
                    let life = fract(u.time * (0.42 + 0.11 * fe) + fi * 0.37 + fe * 0.31);
                    let drift_x = sin(life * 5.2 + fi * 2.1 + fe * 1.9) * (0.018 + 0.022 * life);
                    let drift_y = -(v_rad * 0.8 + life * (0.065 + 0.040 * pulse));
                    let ep = vp + vec2<f32>(drift_x, drift_y);
                    let ed = length(p - ep);
                    let ember_fade = sin(life * 3.14159) * clamp(pulse * 0.95, 0.0, 1.0);
                    let spark = exp(-ed / max(0.0045 * depth_scale, 0.001)) * ember_fade;
                    out_col += v_tint * spark * 0.72 * mix_alpha;
                    out_alpha = max(out_alpha, spark * 0.45 * mix_alpha);
                }
            }

            let mix_k = v_a * mix_alpha;
            out_col = out_col * (1.0 - mix_k * 0.55) + v_col * mix_alpha;
            out_alpha = max(out_alpha, mix_k);
        }

        // Tactile bottom dock of four 3D control orbs.
        let base_r = max(u.orb_radius_uv_y, 0.022);
        for (var c = 0; c < 4; c = c + 1) {
            let ctrl = u.controls[c];
            let cp = vec2<f32>(ctrl.uv_state.x * aspect, ctrl.uv_state.y);
            let hover = ctrl.uv_state.z;
            let click_p = ctrl.uv_state.w;
            let r = base_r * (1.0 + 0.13 * hover + 0.10 * click_p);
            let local = p - cp;
            let d = length(local);

            // Expanding ripple ring on activation.
            if click_p > 0.01 {
                let ring_r = r * (1.05 + (1.0 - click_p) * 1.45);
                let ring = smoothstep(0.0045, 0.001, abs(d - ring_r)) * click_p;
                out_col += warm * ring * 0.95 * mix_alpha;
                out_alpha = max(out_alpha, ring * 0.85 * mix_alpha);
            }

            var tint = cool;
            var glow = 0.25 + 0.65 * click_p;
            if c == 0 {
                // Play/Pause orb: warm pulsing amber while playing, calm blue when paused.
                let beat = exp(-u.beat_phase * 4.5);
                tint = mix(vec3<f32>(0.50, 0.68, 0.94), warm, u.playing);
                glow = mix(0.18, 0.55 + 0.55 * beat, u.playing) + 0.5 * click_p;
            } else if c == 1 {
                tint = mix(cool, warm, 0.30 + 0.55 * u.tempo_norm);
                glow = 0.22 + 0.35 * u.tempo_norm + 0.5 * click_p;
            } else if c == 2 {
                tint = mix(cool, warm, 0.55);
                glow = 0.22 + 0.85 * click_p;
            } else {
                tint = prism_tint;
                glow = 0.30 + 0.65 * click_p;
            }

            let orb = glass_orb(local, r, tint, glow, hover);
            var c_col = orb.rgb;
            var c_a = orb.a;
            let q = local / max(r, 1e-4);

            // Crisp SDF iconography inside each orb.
            if c == 0 {
                if u.playing > 0.5 {
                    let b1 = sd_box(q - vec2<f32>(-0.18, 0.0), vec2<f32>(0.085, 0.30));
                    let b2 = sd_box(q - vec2<f32>(0.18, 0.0), vec2<f32>(0.085, 0.30));
                    let bars = 1.0 - smoothstep(-0.02, 0.04, min(b1, b2));
                    c_col += vec3<f32>(1.0, 0.95, 0.82) * bars * 0.95;
                    c_a = max(c_a, bars * 0.92);
                } else {
                    // Triangle pointing right (play).
                    let rot_q = vec2<f32>(-q.y, q.x - 0.05);
                    let tri = sd_triangle(rot_q * 1.15, 0.33);
                    let icon = 1.0 - smoothstep(-0.02, 0.05, tri);
                    c_col += vec3<f32>(0.88, 0.95, 1.0) * icon * 0.92;
                    c_a = max(c_a, icon * 0.90);
                }
            } else if c == 1 {
                // Rotary tempo arc spanning -135° to +135° from top.
                let ang = atan2(q.x, -q.y); // 0 at top, -pi..pi
                let arc_span = 2.3561945; // 135 deg
                let norm_ang = (ang + arc_span) / (2.0 * arc_span);
                let in_arc = step(-arc_span, ang) * step(ang, arc_span);
                let track = smoothstep(0.09, 0.025, abs(length(q) - 0.60)) * in_arc;
                let filled = track * step(norm_ang, u.tempo_norm + 0.01);
                c_col += tint * track * 0.25 + warm * filled * 0.95;
                c_a = max(c_a, max(track * 0.45, filled * 0.92));

                let needle_ang = -arc_span + u.tempo_norm * (2.0 * arc_span);
                let n_dir = vec2<f32>(sin(needle_ang), -cos(needle_ang));
                let nd = sd_segment(q, vec2<f32>(0.0), n_dir * 0.56);
                let needle = smoothstep(0.085, 0.02, nd);
                c_col += vec3<f32>(1.0, 0.96, 0.88) * needle * 0.98;
                c_a = max(c_a, needle * 0.94);
            } else if c == 2 {
                // Regenerate orb: rotating dual orbit arcs.
                let spin = (1.0 - click_p) * 3.14159 + u.time * 0.35;
                let cs = cos(spin);
                let sn = sin(spin);
                let rq = vec2<f32>(q.x * cs - q.y * sn, q.x * sn + q.y * cs);
                let ang = atan2(rq.y, rq.x);
                let gap = smoothstep(0.28, 0.65, abs(sin(ang)));
                let orbit = smoothstep(0.10, 0.028, abs(length(rq) - 0.44)) * gap;
                let core_dot = smoothstep(0.17, 0.06, length(q));
                c_col += vec3<f32>(1.0, 0.92, 0.78) * (orbit * 0.95 + core_dot * 0.85);
                c_a = max(c_a, max(orbit, core_dot) * 0.90);
            } else {
                // Scale / tuning prism: rotating polygon ring shifted by harmony.
                let ang = atan2(q.y, q.x) + u.harmony.z * TAU + u.time * 0.14;
                let sides = 5.0 + floor(u.harmony.z * 3.99);
                let poly = cos(ang * sides) * 0.09 + 0.42;
                let ring = smoothstep(0.095, 0.025, abs(length(q) - poly));
                let inner = smoothstep(0.18, 0.06, length(q));
                c_col += mix(prism_tint, vec3<f32>(1.0, 0.96, 0.90), 0.35) * (ring * 0.95 + inner * 0.62);
                c_a = max(c_a, max(ring, inner * 0.75) * 0.92);
            }

            let mix_k = clamp(c_a, 0.0, 1.0) * mix_alpha;
            out_col = out_col * (1.0 - mix_k * 0.78) + c_col * mix_alpha;
            out_alpha = max(out_alpha, mix_k);
        }
    }

    return vec4<f32>(out_col, clamp(out_alpha, 0.0, 1.0));
}
