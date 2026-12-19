use glam::Vec3;
use web_sys as web;

#[inline]
/// Compute a world-space ray from screen-space canvas coordinates.
///
/// Uses the exact analytical pinhole projection matching the 45° vertical FOV camera
/// at `(0, 0, camera_z)` looking toward the origin (same projection as `controls.wgsl`).
pub fn screen_to_world_ray(
    canvas: &web::HtmlCanvasElement,
    sx: f32,
    sy: f32,
    camera_z: f32,
) -> (Vec3, Vec3) {
    let width = canvas.width().max(1) as f32;
    let height = canvas.height().max(1) as f32;
    let ndc_x = (2.0 * sx / width) - 1.0;
    let ndc_y = 1.0 - (2.0 * sy / height);
    let aspect = width / height;
    let tan_half_fov = (std::f32::consts::FRAC_PI_4 * 0.5).tan();
    let ro = Vec3::new(0.0, 0.0, camera_z);
    let rd = Vec3::new(ndc_x * tan_half_fov * aspect, ndc_y * tan_half_fov, -1.0).normalize();
    (ro, rd)
}
