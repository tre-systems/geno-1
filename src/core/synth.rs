//! Pure, host-testable synthesis and generative rhythm/memory types.
//!
//! All defaults preserve Geno-1's warm ambient voice character and the seeded
//! `MusicEngine` golden snapshot when optional FM synthesis and pattern memory
//! are left off.

use super::units::{Bpm, Cents, Hz, MidiNote};
use rand::prelude::*;

/// Number of steps stored in each voice's looping/evolving pattern buffer.
pub const PATTERN_LEN: usize = 16;

/// Per-voice amplitude ADSR envelope (seconds for A/D/R, 0..=1 sustain level).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AdsrEnvelope {
    pub attack_sec: f32,
    pub decay_sec: f32,
    pub sustain_level: f32,
    pub release_sec: f32,
}

impl AdsrEnvelope {
    /// Ambient swell matching Geno-1's soft bowed/plucked voice character.
    pub const AMBIENT: Self = Self {
        attack_sec: 0.18,
        decay_sec: 0.22,
        sustain_level: 0.68,
        release_sec: 0.45,
    };

    /// Snappy envelope for direct click/tap one-shot notes so gestures feel immediate.
    pub const CLICK: Self = Self {
        attack_sec: 0.018,
        decay_sec: 0.14,
        sustain_level: 0.42,
        release_sec: 0.34,
    };

    /// Return a sanitized envelope with strictly positive stage times and bounded sustain.
    pub fn clamped(self) -> Self {
        Self {
            attack_sec: self.attack_sec.clamp(0.005, 4.0),
            decay_sec: self.decay_sec.clamp(0.01, 4.0),
            sustain_level: self.sustain_level.clamp(0.0, 1.0),
            release_sec: self.release_sec.clamp(0.04, 8.0),
        }
    }

    /// Total time after note start when the tail is safely inaudible and the node can stop.
    pub fn stop_offset_sec(self, note_duration_sec: f64) -> f64 {
        let env = self.clamped();
        let dur = note_duration_sec.max(0.05);
        let release_tau = (env.release_sec as f64 * 0.65 + dur * 0.38).max(0.05);
        env.attack_sec as f64 + env.decay_sec as f64 + dur * 0.35 + release_tau * 4.5
    }

    /// Release exponential time constant (for `AudioParam::set_target_at_time`).
    pub fn release_tau_sec(self, note_duration_sec: f64) -> f64 {
        let env = self.clamped();
        (env.release_sec as f64 * 0.65 + note_duration_sec.max(0.05) * 0.38).max(0.05)
    }
}

impl Default for AdsrEnvelope {
    fn default() -> Self {
        Self::AMBIENT
    }
}

/// Per-voice dual-filter configuration (lowpass + highpass) for tonal separation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoiceFilterConfig {
    pub lowpass_hz: f32,
    pub lowpass_q: f32,
    pub highpass_hz: f32,
    pub highpass_q: f32,
    /// Octaves the lowpass opens upward on note pulses and swirl energy.
    pub env_octaves: f32,
}

impl VoiceFilterConfig {
    pub const WARM_LOW: Self = Self {
        lowpass_hz: 1180.0,
        lowpass_q: 0.72,
        highpass_hz: 52.0,
        highpass_q: 0.5,
        env_octaves: 0.9,
    };

    pub const MID_BODY: Self = Self {
        lowpass_hz: 1520.0,
        lowpass_q: 0.78,
        highpass_hz: 90.0,
        highpass_q: 0.55,
        env_octaves: 1.15,
    };

    pub const AIRY_HIGH: Self = Self {
        lowpass_hz: 1920.0,
        lowpass_q: 0.68,
        highpass_hz: 140.0,
        highpass_q: 0.55,
        env_octaves: 1.25,
    };

    /// Compute the effective lowpass cutoff given global brightness (0..=2),
    /// voice pulse (0..=1.5), swirl energy (0..=1), and normalised distance (0..=1).
    pub fn dynamic_lowpass_hz(
        self,
        brightness: f32,
        pulse: f32,
        swirl_energy: f32,
        dist_norm: f32,
    ) -> f32 {
        let oct = (brightness.clamp(0.25, 2.0).log2())
            + self.env_octaves
                * (0.45 * pulse.clamp(0.0, 1.5) + 0.50 * swirl_energy.clamp(0.0, 1.0))
            - 0.48 * dist_norm.clamp(0.0, 1.0);
        (self.lowpass_hz * 2.0_f32.powf(oct)).clamp(160.0, 9600.0)
    }

    /// Compute the effective highpass cutoff, rising gently with distance to keep
    /// distant washes airy instead of muddy.
    pub fn dynamic_highpass_hz(self, dist_norm: f32) -> f32 {
        (self.highpass_hz * (1.0 + 0.55 * dist_norm.clamp(0.0, 1.0))).clamp(30.0, 620.0)
    }
}

impl Default for VoiceFilterConfig {
    fn default() -> Self {
        Self::MID_BODY
    }
}

/// Optional FM synthesis parameters applied to each note when enabled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FmParams {
    pub enabled: bool,
    /// Modulator-to-carrier frequency ratio (e.g. 2.0 = octave bell, 1.5 = fifth).
    pub ratio: f32,
    /// Modulation index (deviation in Hz = carrier_hz * index).
    pub index: f32,
    /// Exponential decay time constant for the modulation index envelope.
    pub mod_decay_sec: f32,
}

impl FmParams {
    pub const OFF: Self = Self {
        enabled: false,
        ratio: 2.0,
        index: 0.0,
        mod_decay_sec: 0.25,
    };

    /// Modulator frequency for a given carrier frequency.
    pub fn modulator_hz(self, carrier: Hz) -> Hz {
        Hz((carrier.0 * self.ratio.max(0.1)).clamp(1.0, 20_000.0))
    }

    /// Peak frequency deviation in Hertz for the modulator gain node.
    pub fn deviation_hz(self, carrier: Hz) -> f32 {
        (carrier.0 * self.index.clamp(0.0, 4.0)).min(4_800.0)
    }
}

impl Default for FmParams {
    fn default() -> Self {
        Self::OFF
    }
}

/// Curated, tasteful FM timbre presets for live performance.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FmPreset {
    #[default]
    Off,
    WarmBell,
    Glass,
    DeepHarmonic,
}

impl FmPreset {
    pub const ALL: [Self; 4] = [Self::Off, Self::WarmBell, Self::Glass, Self::DeepHarmonic];

    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::WarmBell,
            Self::WarmBell => Self::Glass,
            Self::Glass => Self::DeepHarmonic,
            Self::DeepHarmonic => Self::Off,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::WarmBell => "Warm Bell",
            Self::Glass => "Glass",
            Self::DeepHarmonic => "Deep",
        }
    }

    pub fn params(self) -> FmParams {
        match self {
            Self::Off => FmParams::OFF,
            Self::WarmBell => FmParams {
                enabled: true,
                ratio: 2.0,
                index: 0.55,
                mod_decay_sec: 0.32,
            },
            Self::Glass => FmParams {
                enabled: true,
                ratio: 3.0,
                index: 0.42,
                mod_decay_sec: 0.22,
            },
            Self::DeepHarmonic => FmParams {
                enabled: true,
                ratio: 0.5,
                index: 0.78,
                mod_decay_sec: 0.48,
            },
        }
    }
}

/// Configurable rhythmic subdivision grid for the generative engine.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RhythmGrid {
    #[default]
    Eighth,
    Sixteenth,
    Triplet,
    DottedEighth,
}

impl RhythmGrid {
    pub const ALL: [Self; 4] = [
        Self::Eighth,
        Self::Sixteenth,
        Self::Triplet,
        Self::DottedEighth,
    ];

    /// Length of one grid step in seconds at the supplied tempo.
    pub fn step_seconds(self, bpm: Bpm) -> f64 {
        let beat = 60.0 / bpm.0 as f64;
        match self {
            Self::Eighth => beat / 2.0,
            Self::Sixteenth => beat / 4.0,
            Self::Triplet => beat / 3.0,
            Self::DottedEighth => beat * 0.75,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Eighth => Self::Sixteenth,
            Self::Sixteenth => Self::Triplet,
            Self::Triplet => Self::DottedEighth,
            Self::DottedEighth => Self::Eighth,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Eighth => "1/8",
            Self::Sixteenth => "1/16",
            Self::Triplet => "1/8T",
            Self::DottedEighth => "1/8.",
        }
    }
}

/// Controls how each voice uses its 16-step pattern memory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MemoryMode {
    /// Pure stochastic generation with no pattern buffer reads/writes.
    #[default]
    Free,
    /// Captures one 16-step phrase and repeats it verbatim.
    Loop,
    /// Repeats the captured phrase while gradually mutating steps over time.
    Evolve,
}

impl MemoryMode {
    pub fn next(self) -> Self {
        match self {
            Self::Free => Self::Loop,
            Self::Loop => Self::Evolve,
            Self::Evolve => Self::Free,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Free => "Free",
            Self::Loop => "Loop",
            Self::Evolve => "Evolve",
        }
    }
}

/// Optional gradual key modulation for long-form free play.
///
/// Every `period_steps` grid steps (default 64), smoothly shifts either the root by
/// a fifth (±7 semitones, kept in a comfortable octave) or the mode to a closely
/// related diatonic neighbour (when a diatonic mode is active).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HarmonicDrift {
    pub enabled: bool,
    pub period_steps: u32,
    steps_since_shift: u32,
}

impl Default for HarmonicDrift {
    fn default() -> Self {
        Self::new()
    }
}

impl HarmonicDrift {
    pub const DEFAULT_PERIOD_STEPS: u32 = 64;

    pub const fn new() -> Self {
        Self {
            enabled: false,
            period_steps: Self::DEFAULT_PERIOD_STEPS,
            steps_since_shift: 0,
        }
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        self.steps_since_shift = 0;
    }

    pub fn toggle(&mut self) -> bool {
        self.set_enabled(!self.enabled);
        self.enabled
    }

    pub fn reset_counter(&mut self) {
        self.steps_since_shift = 0;
    }

    /// Advance by one grid step; returns `true` when it is time to modulate.
    pub fn tick_step(&mut self) -> bool {
        if !self.enabled {
            return false;
        }
        self.steps_since_shift = self.steps_since_shift.saturating_add(1);
        if self.steps_since_shift >= self.period_steps.max(1) {
            self.steps_since_shift = 0;
            true
        } else {
            false
        }
    }
}

/// A single memorized step relative to the current root and octave.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PatternSlot {
    pub degree: f32,
    pub velocity: f32,
    pub duration_sec: f32,
}

impl PatternSlot {
    pub fn to_hz(self, root: MidiNote, octave_offset: i32, detune: Cents) -> Hz {
        root.shifted(self.degree + (octave_offset * 12) as f32)
            .to_hz_detuned(detune)
    }
}

/// Fixed-length ring memory allowing a voice to lock into and mutate motifs.
#[derive(Clone, Debug)]
pub struct PatternMemory {
    slots: [Option<PatternSlot>; PATTERN_LEN],
    filled: [bool; PATTERN_LEN],
    cursor: usize,
}

impl Default for PatternMemory {
    fn default() -> Self {
        Self::new()
    }
}

impl PatternMemory {
    pub const fn new() -> Self {
        Self {
            slots: [None; PATTERN_LEN],
            filled: [false; PATTERN_LEN],
            cursor: 0,
        }
    }

    pub fn clear(&mut self) {
        self.slots = [None; PATTERN_LEN];
        self.filled = [false; PATTERN_LEN];
        self.cursor = 0;
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn slot(&self, index: usize) -> Option<PatternSlot> {
        self.slots.get(index).copied().flatten()
    }

    /// Advance the cursor for a step, returning either the replayed/mutated slot or
    /// calling `generate` to capture a fresh slot on the first pass (or on mutation).
    pub fn next_slot<R, F>(
        &mut self,
        mode: MemoryMode,
        rng: &mut R,
        generate: F,
    ) -> Option<PatternSlot>
    where
        R: Rng + ?Sized,
        F: FnOnce(&mut R) -> Option<PatternSlot>,
    {
        if mode == MemoryMode::Free {
            return generate(rng);
        }
        let idx = self.cursor;
        self.cursor = (self.cursor + 1) % PATTERN_LEN;

        if !self.filled[idx] {
            let slot = generate(rng);
            self.slots[idx] = slot;
            self.filled[idx] = true;
            return slot;
        }

        if mode == MemoryMode::Evolve && rng.random::<f32>() < 0.18 {
            let mutated = match self.slots[idx] {
                Some(existing) if rng.random::<f32>() < 0.55 => {
                    // Subtle rhythmic/dynamic drift keeps the motif recognizable.
                    let vel =
                        (existing.velocity + (rng.random::<f32>() - 0.5) * 0.08).clamp(0.08, 0.34);
                    let dur =
                        (existing.duration_sec + (rng.random::<f32>() - 0.5) * 0.25).max(0.20);
                    Some(PatternSlot {
                        degree: existing.degree,
                        velocity: vel,
                        duration_sec: dur,
                    })
                }
                _ => generate(rng),
            };
            self.slots[idx] = mutated;
            return mutated;
        }

        self.slots[idx]
    }
}
