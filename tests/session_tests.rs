use app_web::core::*;

#[test]
fn session_hash_roundtrips_all_live_parameters() {
    let mut engine = MusicEngine::new(default_voice_configs(), EngineParams::default(), 42);
    let snap = SessionSnapshot {
        root: MidiNote(57.0), // A3
        scale: DRIFT_DORIAN_JUST,
        bpm: Bpm(74.0),
        detune: Cents(-15.0),
        fm: FmPreset::Glass,
        grid: RhythmGrid::Triplet,
        memory: MemoryMode::Evolve,
        drift: true,
        brightness: 1.30,
        seed: Some(1234),
    };
    let hash = snap.to_hash();
    assert_eq!(
        hash,
        "#root=A&scale=just-dorian&bpm=74&detune=-15&fm=glass&grid=8t&mem=evolve&drift=1&tone=1.30&seed=1234"
    );

    let base = SessionSnapshot::from_engine(&engine);
    let (parsed, matched) = SessionSnapshot::parse_hash(&hash, base);
    assert!(matched);
    assert_eq!(root_slug(parsed.root), "A");
    assert_eq!(parsed.scale, DRIFT_DORIAN_JUST);
    assert_eq!(parsed.bpm, Bpm(74.0));
    assert_eq!(parsed.detune, Cents(-15.0));
    assert_eq!(parsed.fm, FmPreset::Glass);
    assert_eq!(parsed.grid, RhythmGrid::Triplet);
    assert_eq!(parsed.memory, MemoryMode::Evolve);
    assert!(parsed.drift);
    assert!((parsed.brightness - 1.30).abs() < 1e-4);
    assert_eq!(parsed.seed, Some(1234));

    parsed.apply_to_engine(&mut engine);
    assert_eq!(engine.params.scale, DRIFT_DORIAN_JUST);
    assert_eq!(engine.params.bpm, Bpm(74.0));
    assert_eq!(engine.fm_preset, FmPreset::Glass);
    assert_eq!(engine.grid, RhythmGrid::Triplet);
    assert_eq!(engine.memory_mode, MemoryMode::Evolve);
    assert!(engine.harmonic_drift.enabled);
}

#[test]
fn session_hash_ignores_invalid_tokens_and_clamps_bounds() {
    let engine = MusicEngine::new(default_voice_configs(), EngineParams::default(), 42);
    let base = SessionSnapshot::from_engine(&engine);

    let (empty, matched_empty) = SessionSnapshot::parse_hash("", base);
    assert!(!matched_empty);
    assert_eq!(empty, base);

    let (clamped, matched) = SessionSnapshot::parse_hash(
        "#bpm=999&detune=-500&tone=99&scale=nonexistent&foo=bar&root=Fs&fm=bell",
        base,
    );
    assert!(matched);
    assert_eq!(clamped.bpm, Bpm(TEMPO_MAX_BPM));
    assert_eq!(clamped.detune, Cents(-200.0));
    assert!((clamped.brightness - 1.85).abs() < 1e-6);
    assert_eq!(clamped.scale, base.scale);
    assert_eq!(root_slug(clamped.root), "Fs");
    assert_eq!(clamped.fm, FmPreset::WarmBell);
}
