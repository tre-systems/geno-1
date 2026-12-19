use app_web::core::*;
use app_web::events::command::{command_for_key, InputCommand};

#[test]
fn rhythm_grid_step_durations_match_musical_ratios() {
    let bpm = Bpm(120.0); // beat = 0.5 s
    assert!((RhythmGrid::Eighth.step_seconds(bpm) - 0.25).abs() < 1e-9);
    assert!((RhythmGrid::Sixteenth.step_seconds(bpm) - 0.125).abs() < 1e-9);
    assert!((RhythmGrid::Triplet.step_seconds(bpm) - (0.5 / 3.0)).abs() < 1e-9);
    assert!((RhythmGrid::DottedEighth.step_seconds(bpm) - 0.375).abs() < 1e-9);
    assert_eq!(
        RhythmGrid::Eighth.next().next().next().next(),
        RhythmGrid::Eighth
    );
}

#[test]
fn adsr_and_fm_helpers_stay_bounded() {
    let env = AdsrEnvelope {
        attack_sec: -1.0,
        decay_sec: 10.0,
        sustain_level: 2.5,
        release_sec: 0.0,
    }
    .clamped();
    assert!((0.005..=4.0).contains(&env.attack_sec));
    assert!((0.01..=4.0).contains(&env.decay_sec));
    assert_eq!(env.sustain_level, 1.0);
    assert!(env.stop_offset_sec(0.5) > env.attack_sec as f64 + env.decay_sec as f64);

    const { assert!(AdsrEnvelope::CLICK.attack_sec < AdsrEnvelope::AMBIENT.attack_sec) };

    let fm = FmPreset::WarmBell.params();
    assert!(fm.enabled);
    assert!((fm.modulator_hz(Hz(440.0)).0 - 880.0).abs() < 1e-3);
    assert!(fm.deviation_hz(Hz(440.0)) > 0.0);
    assert!(!FmPreset::Off.params().enabled);
    assert_eq!(FmPreset::Off.next().next().next().next(), FmPreset::Off);
}

#[test]
fn voice_filters_respond_to_brightness_pulse_swirl_and_distance() {
    let lp = VoiceFilterConfig::MID_BODY;
    let base = lp.dynamic_lowpass_hz(1.0, 0.0, 0.0, 0.0);
    let bright = lp.dynamic_lowpass_hz(1.5, 0.8, 0.6, 0.0);
    let far = lp.dynamic_lowpass_hz(1.0, 0.0, 0.0, 1.0);
    assert!(bright > base);
    assert!(far < base);
    assert!(lp.dynamic_highpass_hz(1.0) > lp.dynamic_highpass_hz(0.0));
}

#[test]
fn pattern_memory_loops_and_evolves_deterministically() {
    let configs = default_voice_configs();
    let mut engine = MusicEngine::new(configs, EngineParams::default(), 99);
    engine.cycle_memory_mode(); // Free -> Loop
    assert_eq!(engine.memory_mode, MemoryMode::Loop);

    let mut pass1 = Vec::new();
    for _ in 0..PATTERN_LEN {
        engine.step(&mut pass1);
    }
    let mut pass2 = Vec::new();
    for _ in 0..PATTERN_LEN {
        engine.step(&mut pass2);
    }
    let sig1: Vec<(usize, u32)> = pass1
        .iter()
        .map(|e| (e.voice.0, e.freq.0.round() as u32))
        .collect();
    let sig2: Vec<(usize, u32)> = pass2
        .iter()
        .map(|e| (e.voice.0, e.freq.0.round() as u32))
        .collect();
    assert_eq!(
        sig1, sig2,
        "Loop mode must repeat the captured 16-step phrase"
    );

    // Evolve mode should gradually depart from the initial phrase over many passes.
    engine.cycle_memory_mode(); // Loop -> Evolve
    assert_eq!(engine.memory_mode, MemoryMode::Evolve);
    let mut evolved = Vec::new();
    for _ in 0..(PATTERN_LEN * 8) {
        engine.step(&mut evolved);
    }
    assert!(!evolved.is_empty());

    // Reseed clears pattern memory and switching back to Free works cleanly.
    engine.reseed_voice(VoiceIndex(0), Some(7));
    engine.cycle_memory_mode(); // Evolve -> Free
    assert_eq!(engine.memory_mode, MemoryMode::Free);
}

#[test]
fn new_synth_keys_do_not_conflict_with_roots_or_modes() {
    assert_eq!(
        command_for_key("x", false),
        Some(InputCommand::CycleFmPreset)
    );
    assert_eq!(command_for_key("q", false), Some(InputCommand::CycleGrid));
    assert_eq!(
        command_for_key("l", false),
        Some(InputCommand::CycleMemoryMode)
    );
    assert_eq!(
        command_for_key("j", false),
        Some(InputCommand::CycleJustTuning)
    );
    assert_eq!(
        command_for_key("k", false),
        Some(InputCommand::ToggleHarmonicDrift)
    );
    assert_eq!(
        command_for_key("[", false),
        Some(InputCommand::FilterBrightnessDelta(-0.15))
    );
    assert_eq!(
        command_for_key("]", false),
        Some(InputCommand::FilterBrightnessDelta(0.15))
    );
    // Existing root keys remain intact.
    assert_eq!(
        command_for_key("f", false),
        Some(InputCommand::SetRoot(MidiNote(65.0)))
    );
    assert_eq!(
        command_for_key("e", false),
        Some(InputCommand::SetRoot(MidiNote(64.0)))
    );
}

#[test]
fn harmonic_drift_modulates_to_related_keys_deterministically() {
    let mut e1 = MusicEngine::new(default_voice_configs(), EngineParams::default(), 77);
    let mut e2 = MusicEngine::new(default_voice_configs(), EngineParams::default(), 77);
    e1.params.scale = IONIAN;
    e2.params.scale = IONIAN;
    assert!(e1.toggle_harmonic_drift());
    assert!(e2.toggle_harmonic_drift());
    e1.harmonic_drift.period_steps = 8;
    e2.harmonic_drift.period_steps = 8;

    let mut ev1 = Vec::new();
    let mut ev2 = Vec::new();
    let mut changed = false;
    for _ in 0..32 {
        e1.step(&mut ev1);
        e2.step(&mut ev2);
        if e1.take_harmony_changed() {
            changed = true;
        }
    }
    assert!(changed, "harmonic drift should trigger modulation");
    assert_eq!(e1.params.root, e2.params.root);
    assert_eq!(e1.params.scale, e2.params.scale);
    assert!(MODES_ORDER.contains(&e1.params.scale));
}

#[test]
fn click_quantisation_snaps_to_active_scale_and_detune() {
    let root = MidiNote(62.0); // D4 -> folded to D3 (50.0)
    let lo = quantize_uvx_to_hz(0.0, root, C_MAJOR_PENTATONIC, Cents(0.0));
    let hi = quantize_uvx_to_hz(1.0, root, C_MAJOR_PENTATONIC, Cents(0.0));
    // Two-octave span from uvx=0 to uvx=1 yields an exact 4x frequency ratio.
    assert!((hi.0 / lo.0 - 4.0).abs() < 1e-4);

    // Every step across 0..=1 is monotonic and matches an exact scale degree.
    let mut prev = 0.0_f32;
    for step in 0..=40 {
        let u = step as f32 / 40.0;
        let hz = quantize_uvx_to_hz(u, root, TET31_PENTATONIC, Cents(25.0));
        assert!(
            hz.0 >= prev - 1e-5,
            "quantised click pitch must be monotonic"
        );
        prev = hz.0;
        let base_hz = quantize_uvx_to_hz(u, root, TET31_PENTATONIC, Cents(0.0));
        let cents_diff = 1200.0 * (hz.0 / base_hz.0).log2();
        assert!(
            (cents_diff - 25.0).abs() < 0.05,
            "detune must shift quantised note by 25 cents (got {cents_diff})"
        );
    }
}

#[test]
fn cent_level_accuracy_across_all_tuning_systems() {
    let root = MidiNote(60.0);
    let root_hz = root.to_hz().0;

    // 19 / 24 / 31-TET pentatonics must match exact N-TET cent steps within 0.05 cents.
    for (scale, n_tet, step_mul) in [
        (TET19_PENTATONIC, 19.0_f32, 4.0_f32),
        (TET24_PENTATONIC, 24.0_f32, 5.0_f32),
        (TET31_PENTATONIC, 31.0_f32, 6.0_f32),
    ] {
        for (i, &deg) in scale.iter().enumerate() {
            let hz = root.shifted(deg).to_hz().0;
            let actual_cents = 1200.0 * (hz / root_hz).log2();
            let expected_cents = if i == scale.len() - 1 {
                1200.0
            } else {
                (i as f32) * step_mul * (1200.0 / n_tet)
            };
            assert!(
                (actual_cents - expected_cents).abs() < 0.05,
                "{n_tet}-TET degree {i}: expected {expected_cents:.3}c, got {actual_cents:.3}c"
            );
        }
    }

    // Just-intonation ratios in Drift Just Pentatonic (1/1, 9/8, 5/4, 3/2, 5/3, 2/1).
    let expected_ratios = [1.0_f32, 9.0 / 8.0, 5.0 / 4.0, 3.0 / 2.0, 5.0 / 3.0, 2.0];
    for (deg, ratio) in DRIFT_JUST_PENTATONIC.iter().zip(expected_ratios) {
        let hz = root.shifted(*deg).to_hz().0;
        let err_cents = 1200.0 * ((hz / root_hz) / ratio).log2().abs();
        assert!(
            err_cents < 0.8,
            "Drift Just degree {deg} drifted {err_cents:.3}c from pure ratio {ratio}"
        );
    }

    // All 13 live scales start on unison (0c), end on octave (1200c), and stay monotonic.
    for scale in LIVE_SCALES {
        let first_cents = 1200.0 * (root.shifted(scale[0]).to_hz().0 / root_hz).log2();
        let last_cents = 1200.0 * (root.shifted(*scale.last().unwrap()).to_hz().0 / root_hz).log2();
        assert!(first_cents.abs() < 0.05);
        assert!((last_cents - 1200.0).abs() < 0.05);
        for w in scale.windows(2) {
            assert!(w[1] > w[0]);
        }
    }
}
