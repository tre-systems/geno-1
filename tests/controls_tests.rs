use app_web::core::*;
use app_web::input::ray_sphere;
use glam::Vec3;

#[test]
fn control_orbs_stay_in_bounds_and_non_overlapping_on_desktop_and_mobile() {
    for aspect in [16.0 / 9.0, 4.0 / 3.0, 390.0 / 844.0] {
        let radius = control_world_radius(aspect);
        assert!(radius > 0.0);

        let positions: Vec<Vec3> = ControlId::ALL
            .iter()
            .map(|&id| control_world_position(id, aspect))
            .collect();

        for &id in &ControlId::ALL {
            let [u, v] = control_uv(id, aspect);
            assert!(
                (0.1..=0.9).contains(&u),
                "control {id:?} u={u} too close to horizontal edge at aspect {aspect}"
            );
            assert!(
                (0.75..=0.95).contains(&v),
                "control {id:?} v={v} out of dock band at aspect {aspect}"
            );
        }

        for i in 0..positions.len() {
            for j in (i + 1)..positions.len() {
                let d = positions[i].distance(positions[j]);
                assert!(
                    d > radius * 2.4,
                    "controls {i} and {j} overlap at aspect {aspect}: d={d}, r={radius}"
                );
            }
        }

        // Center ray (used by voice 2 picking & regression tests) must never hit a control orb.
        let ro = Vec3::new(0.0, 0.0, SCENE_CAMERA_Z);
        let rd = Vec3::new(0.0, 0.0, -1.0);
        for (i, &pos) in positions.iter().enumerate() {
            assert!(
                ray_sphere(ro, rd, pos, radius * 1.18).is_none(),
                "control {i} blocks center voice ray at aspect {aspect}"
            );
        }
    }
}

#[test]
fn tempo_dial_mapping_clamps_and_is_monotonic() {
    assert!((tempo_to_norm(TEMPO_MIN_BPM) - 0.0).abs() < 1e-6);
    assert!((tempo_to_norm(TEMPO_MAX_BPM) - 1.0).abs() < 1e-6);
    assert!(tempo_after_drag(100.0, 0.8, 0.6) > 100.0);
    assert!(tempo_after_drag(100.0, 0.6, 0.8) < 100.0);
    assert_eq!(tempo_after_drag(100.0, 1.0, -2.0), TEMPO_MAX_BPM);
    assert_eq!(tempo_after_drag(100.0, 0.0, 2.0), TEMPO_MIN_BPM);
}

#[test]
fn scale_selector_cycles_all_live_and_just_tunings() {
    let mut cur = LIVE_SCALES[0];
    for _ in 0..LIVE_SCALES.len() {
        cur = cycle_scale(cur, 1);
    }
    assert_eq!(cur, LIVE_SCALES[0], "full forward cycle wraps");
    assert_eq!(
        cycle_scale(LIVE_SCALES[0], -1),
        LIVE_SCALES[LIVE_SCALES.len() - 1]
    );
    assert!(LIVE_SCALES.contains(&DRIFT_JUST_PENTATONIC));
    assert!(LIVE_SCALES.contains(&DRIFT_DORIAN_JUST));
    assert_eq!(scale_name(DRIFT_JUST_PENTATONIC), "Drift Just Pentatonic");
    assert_eq!(scale_name(DRIFT_DORIAN_JUST), "Drift Dorian Just");
}

#[test]
fn portrait_voice_spread_keeps_outer_voices_inside_narrow_viewports() {
    let desktop = voice_world_spread(16.0 / 9.0);
    assert!(
        (desktop.x - 3.0).abs() < 1e-6,
        "desktop preserves 3.0 spread"
    );

    let aspect = 390.0_f32 / 844.0_f32;
    let mobile = voice_world_spread(aspect);
    assert!(
        mobile.x < 1.3,
        "mobile X spread compresses cleanly: {}",
        mobile.x
    );
    let dz = SCENE_CAMERA_Z - (-1.5);
    let half_w = dz * (std::f32::consts::FRAC_PI_4 * 0.5).tan() * aspect;
    let ndc_x = mobile.x / half_w;
    assert!(
        ndc_x < 0.80,
        "outer mobile voices must remain comfortably on-screen (ndc_x={ndc_x})"
    );
}
