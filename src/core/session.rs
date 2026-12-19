//! Shareable URL hash presets (`#root=D&scale=31tet&bpm=86&...`) for reproducing
//! and sharing Geno-1 moods and generative sessions without any backend storage.

use super::controls::{TEMPO_MAX_BPM, TEMPO_MIN_BPM};
use super::music::{
    MusicEngine, AEOLIAN, C_MAJOR_PENTATONIC, DORIAN, DRIFT_DORIAN_JUST, DRIFT_JUST_PENTATONIC,
    IONIAN, LOCRIAN, LYDIAN, MIXOLYDIAN, PHRYGIAN, TET19_PENTATONIC, TET24_PENTATONIC,
    TET31_PENTATONIC,
};
use super::synth::{FmPreset, MemoryMode, RhythmGrid};
use super::units::{Bpm, Cents, MidiNote};

const NOTE_SLUGS: [&str; 12] = [
    "C", "Cs", "D", "Ds", "E", "F", "Fs", "G", "Gs", "A", "As", "B",
];

/// Complete live-engine configuration serialisable to/from a compact URL fragment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SessionSnapshot {
    pub root: MidiNote,
    pub scale: &'static [f32],
    pub bpm: Bpm,
    pub detune: Cents,
    pub fm: FmPreset,
    pub grid: RhythmGrid,
    pub memory: MemoryMode,
    pub drift: bool,
    pub brightness: f32,
    pub seed: Option<u64>,
}

impl SessionSnapshot {
    /// Capture the current live parameters of a [`MusicEngine`].
    pub fn from_engine(engine: &MusicEngine) -> Self {
        Self {
            root: engine.params.root,
            scale: engine.params.scale,
            bpm: engine.params.bpm,
            detune: engine.params.detune,
            fm: engine.fm_preset,
            grid: engine.grid,
            memory: engine.memory_mode,
            drift: engine.harmonic_drift.enabled,
            brightness: engine.filter_brightness,
            seed: None,
        }
    }

    /// Apply this snapshot onto a [`MusicEngine`], clamping numeric fields safely.
    pub fn apply_to_engine(&self, engine: &mut MusicEngine) {
        engine.params.root = self.root;
        engine.params.scale = self.scale;
        engine.set_bpm(Bpm(self.bpm.0.clamp(TEMPO_MIN_BPM, TEMPO_MAX_BPM)));
        engine.set_detune_cents(self.detune);
        engine.fm_preset = self.fm;
        engine.grid = self.grid;
        engine.memory_mode = self.memory;
        engine.clear_pattern_memories();
        engine.harmonic_drift.set_enabled(self.drift);
        engine.filter_brightness = self.brightness.clamp(0.35, 1.85);
        if let Some(seed) = self.seed {
            engine.reseed_all_from(seed);
        }
    }

    /// Encode this snapshot as a compact URL hash string (always prefixed with `#`).
    pub fn to_hash(&self) -> String {
        let mut parts = vec![
            format!("root={}", root_slug(self.root)),
            format!("scale={}", scale_slug(self.scale)),
            format!("bpm={:.0}", self.bpm.0.clamp(TEMPO_MIN_BPM, TEMPO_MAX_BPM)),
        ];
        if self.detune.0.abs() >= 0.5 {
            parts.push(format!("detune={:.0}", self.detune.clamped().0));
        }
        if self.fm != FmPreset::Off {
            parts.push(format!("fm={}", fm_slug(self.fm)));
        }
        if self.grid != RhythmGrid::Eighth {
            parts.push(format!("grid={}", grid_slug(self.grid)));
        }
        if self.memory != MemoryMode::Free {
            parts.push(format!("mem={}", memory_slug(self.memory)));
        }
        if self.drift {
            parts.push("drift=1".to_string());
        }
        if (self.brightness - 1.0).abs() >= 0.02 {
            parts.push(format!("tone={:.2}", self.brightness.clamp(0.35, 1.85)));
        }
        if let Some(seed) = self.seed {
            parts.push(format!("seed={seed}"));
        }
        format!("#{}", parts.join("&"))
    }

    /// Parse a URL hash fragment (`#root=D&scale=just&...`) onto `base`.
    /// Unknown keys or invalid values are safely ignored; returns `(snapshot, matched_any)`.
    pub fn parse_hash(hash: &str, base: Self) -> (Self, bool) {
        let trimmed = hash.trim().trim_start_matches('#').trim_start_matches('?');
        if trimmed.is_empty() {
            return (base, false);
        }
        let mut out = base;
        let mut matched = false;
        for pair in trimmed.split('&') {
            let Some((raw_k, raw_v)) = pair.split_once('=') else {
                continue;
            };
            let k = raw_k.trim().to_ascii_lowercase();
            let v = raw_v.trim();
            match k.as_str() {
                "root" => {
                    if let Some(note) = parse_root(v, base.root) {
                        out.root = note;
                        matched = true;
                    }
                }
                "scale" => {
                    if let Some(s) = parse_scale(v) {
                        out.scale = s;
                        matched = true;
                    }
                }
                "bpm" => {
                    if let Ok(b) = v.parse::<f32>() {
                        if b.is_finite() {
                            out.bpm = Bpm(b.clamp(TEMPO_MIN_BPM, TEMPO_MAX_BPM));
                            matched = true;
                        }
                    }
                }
                "detune" => {
                    if let Ok(c) = v.parse::<f32>() {
                        if c.is_finite() {
                            out.detune = Cents(c).clamped();
                            matched = true;
                        }
                    }
                }
                "fm" => {
                    if let Some(fm) = parse_fm(v) {
                        out.fm = fm;
                        matched = true;
                    }
                }
                "grid" => {
                    if let Some(g) = parse_grid(v) {
                        out.grid = g;
                        matched = true;
                    }
                }
                "mem" | "memory" => {
                    if let Some(m) = parse_memory(v) {
                        out.memory = m;
                        matched = true;
                    }
                }
                "drift" => {
                    if let Some(d) = parse_bool(v) {
                        out.drift = d;
                        matched = true;
                    }
                }
                "tone" | "filter" => {
                    if let Ok(b) = v.parse::<f32>() {
                        if b.is_finite() {
                            out.brightness = b.clamp(0.35, 1.85);
                            matched = true;
                        }
                    }
                }
                "seed" => {
                    if let Ok(s) = v.parse::<u64>() {
                        out.seed = Some(s);
                        matched = true;
                    }
                }
                _ => {}
            }
        }
        (out, matched)
    }
}

pub fn root_slug(root: MidiNote) -> &'static str {
    let pc = (root.0.round() as i32).rem_euclid(12) as usize;
    NOTE_SLUGS[pc]
}

fn parse_root(s: &str, fallback: MidiNote) -> Option<MidiNote> {
    if let Ok(midi) = s.parse::<f32>() {
        if midi.is_finite() {
            return Some(MidiNote(midi.clamp(24.0, 96.0)));
        }
    }
    let lower = s.to_ascii_lowercase();
    let pc: f32 = match lower.as_str() {
        "c" => 0.0,
        "cs" | "c#" | "db" => 1.0,
        "d" => 2.0,
        "ds" | "d#" | "eb" => 3.0,
        "e" => 4.0,
        "f" => 5.0,
        "fs" | "f#" | "gb" => 6.0,
        "g" => 7.0,
        "gs" | "g#" | "ab" => 8.0,
        "a" => 9.0,
        "as" | "a#" | "bb" => 10.0,
        "b" => 11.0,
        _ => return None,
    };
    let base_oct = if fallback.0 < 60.0 { 48.0 } else { 60.0 };
    Some(MidiNote(base_oct + pc))
}

pub fn scale_slug(scale: &[f32]) -> &'static str {
    match scale {
        s if s == TET31_PENTATONIC => "31tet",
        s if s == TET19_PENTATONIC => "19tet",
        s if s == TET24_PENTATONIC => "24tet",
        s if s == DRIFT_JUST_PENTATONIC => "just",
        s if s == DRIFT_DORIAN_JUST => "just-dorian",
        s if s == C_MAJOR_PENTATONIC => "pent",
        s if s == IONIAN => "ionian",
        s if s == DORIAN => "dorian",
        s if s == PHRYGIAN => "phrygian",
        s if s == LYDIAN => "lydian",
        s if s == MIXOLYDIAN => "mixolydian",
        s if s == AEOLIAN => "aeolian",
        s if s == LOCRIAN => "locrian",
        _ => "31tet",
    }
}

fn parse_scale(s: &str) -> Option<&'static [f32]> {
    match s.to_ascii_lowercase().as_str() {
        "31tet" | "31" => Some(TET31_PENTATONIC),
        "19tet" | "19" => Some(TET19_PENTATONIC),
        "24tet" | "24" => Some(TET24_PENTATONIC),
        "just" | "drift-just" => Some(DRIFT_JUST_PENTATONIC),
        "just-dorian" | "drift-dorian" => Some(DRIFT_DORIAN_JUST),
        "pent" | "pentatonic" => Some(C_MAJOR_PENTATONIC),
        "ionian" | "major" => Some(IONIAN),
        "dorian" => Some(DORIAN),
        "phrygian" => Some(PHRYGIAN),
        "lydian" => Some(LYDIAN),
        "mixolydian" => Some(MIXOLYDIAN),
        "aeolian" | "minor" => Some(AEOLIAN),
        "locrian" => Some(LOCRIAN),
        _ => None,
    }
}

fn fm_slug(fm: FmPreset) -> &'static str {
    match fm {
        FmPreset::Off => "off",
        FmPreset::WarmBell => "bell",
        FmPreset::Glass => "glass",
        FmPreset::DeepHarmonic => "deep",
    }
}

fn parse_fm(s: &str) -> Option<FmPreset> {
    match s.to_ascii_lowercase().as_str() {
        "off" | "0" => Some(FmPreset::Off),
        "bell" | "warm-bell" => Some(FmPreset::WarmBell),
        "glass" => Some(FmPreset::Glass),
        "deep" => Some(FmPreset::DeepHarmonic),
        _ => None,
    }
}

fn grid_slug(g: RhythmGrid) -> &'static str {
    match g {
        RhythmGrid::Eighth => "8",
        RhythmGrid::Sixteenth => "16",
        RhythmGrid::Triplet => "8t",
        RhythmGrid::DottedEighth => "8d",
    }
}

fn parse_grid(s: &str) -> Option<RhythmGrid> {
    match s.to_ascii_lowercase().as_str() {
        "8" | "1/8" | "eighth" => Some(RhythmGrid::Eighth),
        "16" | "1/16" | "sixteenth" => Some(RhythmGrid::Sixteenth),
        "8t" | "1/8t" | "triplet" => Some(RhythmGrid::Triplet),
        "8d" | "1/8." | "dotted" => Some(RhythmGrid::DottedEighth),
        _ => None,
    }
}

fn memory_slug(m: MemoryMode) -> &'static str {
    match m {
        MemoryMode::Free => "free",
        MemoryMode::Loop => "loop",
        MemoryMode::Evolve => "evolve",
    }
}

fn parse_memory(s: &str) -> Option<MemoryMode> {
    match s.to_ascii_lowercase().as_str() {
        "free" => Some(MemoryMode::Free),
        "loop" => Some(MemoryMode::Loop),
        "evolve" => Some(MemoryMode::Evolve),
        _ => None,
    }
}

fn parse_bool(s: &str) -> Option<bool> {
    match s.to_ascii_lowercase().as_str() {
        "1" | "true" | "on" | "yes" => Some(true),
        "0" | "false" | "off" | "no" => Some(false),
        _ => None,
    }
}
