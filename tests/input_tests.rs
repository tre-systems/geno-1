use app_web::input::{nearest_index_by_uvx, ray_sphere, voice_world_spread};

#[test]
fn ray_sphere_intersection_basic() {
    let ray_origin = glam::Vec3::ZERO;
    let ray_dir = glam::Vec3::new(0.0, 0.0, 1.0);

    let center = glam::Vec3::new(0.0, 0.0, 5.0);
    let radius = 2.0;

    let result = ray_sphere(ray_origin, ray_dir, center, radius);
    assert!(result.is_some());

    let t = result.unwrap();
    assert!(t > 0.0);
    assert!(t < 10.0); // Should hit before z=10
}

#[test]
fn ray_sphere_intersection_miss() {
    let ray_origin = glam::Vec3::ZERO;
    let ray_dir = glam::Vec3::new(1.0, 0.0, 0.0);

    // Ray travels in X while the sphere sits in Z, so they never intersect.
    let center = glam::Vec3::new(0.0, 0.0, 5.0);
    let radius = 2.0;

    let result = ray_sphere(ray_origin, ray_dir, center, radius);
    assert!(result.is_none());
}

#[test]
fn ray_sphere_intersection_tangent() {
    let ray_origin = glam::Vec3::ZERO;
    let ray_dir = glam::Vec3::new(0.0, 0.0, 1.0);

    // Offset sphere so the ray grazes its edge (tangent).
    let center = glam::Vec3::new(2.0, 0.0, 5.0);
    let radius = 2.0;

    let result = ray_sphere(ray_origin, ray_dir, center, radius);
    assert!(result.is_some());

    let t = result.unwrap();
    assert!(t > 0.0);
}

#[test]
fn ray_sphere_intersection_inside() {
    // Ray starts inside the sphere, pointing outward.
    let ray_origin = glam::Vec3::new(0.0, 0.0, 5.0);
    let ray_dir = glam::Vec3::new(1.0, 0.0, 0.0);

    let center = glam::Vec3::new(0.0, 0.0, 5.0);
    let radius = 3.0;

    let result = ray_sphere(ray_origin, ray_dir, center, radius);
    assert!(
        result.is_some(),
        "ray from inside sphere should still intersect"
    );
    let t = result.unwrap();
    assert!(t > 0.0);
    // Should hit at radius distance from center
    assert!((t - 3.0).abs() < 0.1);
}

#[test]
fn nearest_index_by_uvx_basic() {
    let voice_xs = vec![0.1, 0.3, 0.5, 0.7, 0.9];

    assert_eq!(nearest_index_by_uvx(&voice_xs, 0.1), 0);
    assert_eq!(nearest_index_by_uvx(&voice_xs, 0.3), 1);
    assert_eq!(nearest_index_by_uvx(&voice_xs, 0.5), 2);
    assert_eq!(nearest_index_by_uvx(&voice_xs, 0.7), 3);
    assert_eq!(nearest_index_by_uvx(&voice_xs, 0.9), 4);
}

#[test]
fn nearest_index_by_uvx_interpolation() {
    let voice_xs = vec![0.1, 0.3, 0.5, 0.7, 0.9];

    assert_eq!(nearest_index_by_uvx(&voice_xs, 0.2), 0); // Closer to 0.1
    assert_eq!(nearest_index_by_uvx(&voice_xs, 0.4), 1); // Closer to 0.3
                                                         // 0.6 is equidistant between 0.5 and 0.7, so result depends on iteration order
    let result_06 = nearest_index_by_uvx(&voice_xs, 0.6);
    // Should be either 0.5 or 0.7, not 0.9
    assert!(
        result_06 == 2 || result_06 == 3,
        "Expected 2 or 3, got {} (value: {})",
        result_06,
        voice_xs[result_06]
    );
    // 0.8 is equidistant between 0.7 and 0.9, so result depends on iteration order
    let result_08 = nearest_index_by_uvx(&voice_xs, 0.8);
    assert!(
        result_08 == 3 || result_08 == 4,
        "Expected 3 or 4, got {} (value: {})",
        result_08,
        voice_xs[result_08]
    );
}

#[test]
fn nearest_index_by_uvx_edge_cases() {
    let voice_xs = vec![0.1, 0.3, 0.5, 0.7, 0.9];

    assert_eq!(nearest_index_by_uvx(&voice_xs, 0.0), 0); // Below range
    assert_eq!(nearest_index_by_uvx(&voice_xs, 1.0), 4); // Above range
    assert_eq!(nearest_index_by_uvx(&voice_xs, 0.05), 0); // Very close to 0.1
    assert_eq!(nearest_index_by_uvx(&voice_xs, 0.95), 4); // Very close to 0.9
}

#[test]
fn nearest_index_by_uvx_single_element() {
    let voice_xs = vec![0.5];

    assert_eq!(nearest_index_by_uvx(&voice_xs, 0.0), 0);
    assert_eq!(nearest_index_by_uvx(&voice_xs, 0.5), 0);
    assert_eq!(nearest_index_by_uvx(&voice_xs, 1.0), 0);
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
    let dz = 6.0_f32 - (-1.5);
    let half_w = dz * (std::f32::consts::FRAC_PI_4 * 0.5).tan() * aspect;
    let ndc_x = mobile.x / half_w;
    assert!(
        ndc_x < 0.80,
        "outer mobile voices must remain comfortably on-screen (ndc_x={ndc_x})"
    );
}
