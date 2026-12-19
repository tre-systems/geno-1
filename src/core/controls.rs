//! Pure geometry and catalog for Geno-1's tactile in-scene 3D controls.
//!
//! Both CPU ray-picking (`events::pointer`) and GPU SDF rendering (`controls.wgsl`)
//! consume these exact coordinates so visual orbs and hit spheres never drift apart.

use super::music::{
    AEOLIAN, C_MAJOR_PENTATONIC, DORIAN, DRIFT_DORIAN_JUST, DRIFT_JUST_PENTATONIC, IONIAN, LOCRIAN,
    LYDIAN, MIXOLYDIAN, PHRYGIAN, TET19_PENTATONIC, TET24_PENTATONIC, TET31_PENTATONIC,
};
use glam::Vec3;

/// Fixed world Z plane for the floating control dock.
pub const CONTROL_PLANE_Z: f32 = 0.0;
/// Camera distance used by `camera::screen_to_world_ray` and `controls.wgsl`.
pub const SCENE_CAMERA_Z: f32 = 6.0;
/// Tempo dial range shared by drag gestures and keyboard shortcuts.
pub const TEMPO_MIN_BPM: f32 = 40.0;
pub const TEMPO_MAX_BPM: f32 = 240.0;

/// Ordered tuning and mode catalog cycled by the in-scene scale selector orb.
/// Includes the composed-piece just tunings alongside the live microtonal and diatonic sets.
pub const LIVE_SCALES: [&[f32]; 13] = [
    TET31_PENTATONIC,
    TET19_PENTATONIC,
    TET24_PENTATONIC,
    DRIFT_JUST_PENTATONIC,
    DRIFT_DORIAN_JUST,
    C_MAJOR_PENTATONIC,
    IONIAN,
    DORIAN,
    PHRYGIAN,
    LYDIAN,
    MIXOLYDIAN,
    AEOLIAN,
    LOCRIAN,
];

/// Return the index of `current` inside [`LIVE_SCALES`], defaulting to `0`.
pub fn scale_index(current: &[f32]) -> usize {
    LIVE_SCALES.iter().position(|s| *s == current).unwrap_or(0)
}

/// Step forward or backward through [`LIVE_SCALES`] with wrap-around.
pub fn cycle_scale(current: &[f32], delta: i32) -> &'static [f32] {
    let idx = scale_index(current) as i32;
    let len = LIVE_SCALES.len() as i32;
    LIVE_SCALES[(idx + delta).rem_euclid(len) as usize]
}

/// Normalized position of a BPM value along the tempo dial arc (`0.0..=1.0`).
pub fn tempo_to_norm(bpm: f32) -> f32 {
    ((bpm - TEMPO_MIN_BPM) / (TEMPO_MAX_BPM - TEMPO_MIN_BPM)).clamp(0.0, 1.0)
}

/// Map a vertical drag delta (in canvas UV units, up = faster) to a new clamped BPM.
pub fn tempo_after_drag(start_bpm: f32, start_uv_y: f32, current_uv_y: f32) -> f32 {
    let delta_uv = start_uv_y - current_uv_y; // drag upward increases tempo
    (start_bpm + delta_uv * 220.0).clamp(TEMPO_MIN_BPM, TEMPO_MAX_BPM)
}

/// The four unobtrusive in-scene 3D control orbs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ControlId {
    PlayPause = 0,
    TempoDial = 1,
    Regenerate = 2,
    ScaleSelector = 3,
}

impl ControlId {
    pub const ALL: [Self; 4] = [
        Self::PlayPause,
        Self::TempoDial,
        Self::Regenerate,
        Self::ScaleSelector,
    ];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub fn from_index(idx: usize) -> Option<Self> {
        Self::ALL.get(idx).copied()
    }
}

/// Half vertical extent of the view frustum at `z = CONTROL_PLANE_Z`.
fn plane_half_height() -> f32 {
    SCENE_CAMERA_Z * (std::f32::consts::FRAC_PI_4 * 0.5).tan()
}

/// Normalized canvas UV `[u, v]` for a control orb at the given aspect ratio (`width / height`).
/// Keeps controls centered and compact on desktop while spreading comfortably for thumbs on mobile.
pub fn control_uv(id: ControlId, aspect: f32) -> [f32; 2] {
    let safe_aspect = aspect.max(0.4);
    let spacing_u = (0.145 / safe_aspect).clamp(0.068, 0.215);
    let i = id.index() as f32;
    let offset = i - 1.5;
    let u = 0.5 + offset * spacing_u;
    // Subtle concave arc elevates the inner pair gently above the outer pair.
    let v = if matches!(id, ControlId::TempoDial | ControlId::Regenerate) {
        0.876
    } else {
        0.890
    };
    [u, v]
}

/// World-space center of a control orb on the `z = CONTROL_PLANE_Z` plane.
pub fn control_world_position(id: ControlId, aspect: f32) -> Vec3 {
    let [u, v] = control_uv(id, aspect);
    let half_h = plane_half_height();
    let half_w = half_h * aspect.max(0.4);
    let ndc_x = 2.0 * u - 1.0;
    let ndc_y = 1.0 - 2.0 * v;
    Vec3::new(ndc_x * half_w, ndc_y * half_h, CONTROL_PLANE_Z)
}

/// World-space radius of each control orb (scaled so targets remain >= 44px on mobile
/// and compact/tactile on desktop).
pub fn control_world_radius(aspect: f32) -> f32 {
    let half_h = plane_half_height();
    let radius_uv_y = (0.038 * aspect.clamp(0.4, 1.0)).max(0.028);
    radius_uv_y * 2.0 * half_h
}

/// World-space voice spread for a given viewport aspect ratio (`width / height`).
///
/// Desktop viewports (`aspect >= ~1.39`) keep Geno-1's classic `(3.0, 3.0, 3.0)` spread;
/// narrow portrait viewports compress the horizontal axis smoothly so all three voice
/// spheres and drag limits stay visible and reachable by touch without altering stereo
/// audio coordinates (`engine_pos.x` stays in `-1..=1`).
pub fn voice_world_spread(aspect: f32) -> Vec3 {
    let x_scale = (aspect.max(0.35) * 0.72).clamp(0.32, 1.0);
    Vec3::new(3.0 * x_scale, 3.0, 3.0)
}
