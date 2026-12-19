pub use crate::core::scale_name;
use web_sys as web;

#[inline]
fn show(document: &web::Document) {
    if let Some(el) = document.get_element_by_id("start-overlay") {
        let cl = el.class_list();
        _ = cl.remove_1("hidden");
        // fallback for environments without CSS class
        _ = el.set_attribute("style", "");
    }
}

#[inline]
pub fn hide(document: &web::Document) {
    if let Some(el) = document.get_element_by_id("start-overlay") {
        let cl = el.class_list();
        _ = cl.add_1("hidden");
        // fallback for environments without CSS class
        _ = el.set_attribute("style", "display:none");
    }
}

#[inline]
pub fn is_hidden(document: &web::Document) -> bool {
    if let Some(el) = document.get_element_by_id("start-overlay") {
        if el.class_list().contains("hidden") {
            return true;
        }
        return el
            .get_attribute("style")
            .map(|s| s.contains("display:none"))
            .unwrap_or(false);
    }
    false
}

#[inline]
pub fn toggle(document: &web::Document) {
    if is_hidden(document) {
        show(document);
    } else {
        hide(document);
    }
}

/// Mark the page as running without WebGPU; the stylesheet then shows the
/// notices that explain the missing visuals.
pub fn show_no_webgpu(document: &web::Document) {
    if let Some(root) = document.document_element() {
        _ = root.class_list().add_1("no-webgpu");
    }
}

/// Update the hint overlay with current engine state.
#[allow(clippy::too_many_arguments)]
pub fn update_hint(
    document: &web::Document,
    detune_cents: f32,
    bpm: f32,
    scale_name: &str,
    grid_label: &str,
    fm_label: &str,
    memory_label: &str,
    drift_on: bool,
) {
    if let Some(el) = document.get_element_by_id("hint-overlay") {
        let detune_text = if detune_cents.abs() < 0.1 {
            "Detune: 0¢".to_string()
        } else {
            let sign = if detune_cents > 0.0 { "+" } else { "" };
            format!("Detune: {}{:.0}¢", sign, detune_cents)
        };

        let bpm_text = format!("BPM: {:.0}", bpm);
        let scale_text = format!("Scale: {}", scale_name);
        let mut extras = Vec::new();
        if grid_label != "1/8" {
            extras.push(format!("Grid: {}", grid_label));
        }
        if fm_label != "Off" {
            extras.push(format!("FM: {}", fm_label));
        }
        if memory_label != "Free" {
            extras.push(format!("Mem: {}", memory_label));
        }
        if drift_on {
            extras.push("Drift: On".to_string());
        }
        let summary = if extras.is_empty() {
            format!("{} • {} • {}", detune_text, bpm_text, scale_text)
        } else {
            format!(
                "{} • {} • {} • {}",
                detune_text,
                bpm_text,
                scale_text,
                extras.join(" • ")
            )
        };

        let hint_html = format!(
            "<div style='color: #cfe7ff; font: 13px system-ui; background: rgba(10, 14, 24, 0.8); padding: 8px 12px; border-radius: 6px; border: 1px solid rgba(80, 110, 150, 0.35);'>{}</div>",
            summary
        );

        el.set_inner_html(&hint_html);
    }
}

/// Position and show (or hide) the floating tooltip pill for hovered 3D controls.
pub fn update_tooltip(document: &web::Document, label: Option<&str>, px_x: f32, px_y: f32) {
    let Some(el) = document.get_element_by_id("control-tooltip") else {
        return;
    };
    match label {
        Some(text) => {
            el.set_text_content(Some(text));
            let style = format!(
                "left:{:.1}px;top:{:.1}px;opacity:1;",
                px_x,
                (px_y - 44.0).max(16.0)
            );
            _ = el.set_attribute("style", &style);
        }
        None => {
            _ = el.set_attribute("style", "opacity:0;");
        }
    }
}

/// Show or hide the unobtrusive corner help button (hidden during composed-piece capture).
pub fn set_help_button_visible(document: &web::Document, visible: bool) {
    if let Some(el) = document.get_element_by_id("help-toggle") {
        let cl = el.class_list();
        if visible {
            _ = cl.remove_1("hidden");
        } else {
            _ = cl.add_1("hidden");
        }
    }
}

/// Show the hint overlay
pub fn show_hint(document: &web::Document) {
    if let Some(el) = document.get_element_by_id("hint-overlay") {
        el.set_attribute("style", "").ok();
    }
}
