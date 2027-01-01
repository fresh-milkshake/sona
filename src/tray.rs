use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};

const LABEL: &str = "tray-menu";
const WIDTH: f64 = 226.;
const HEIGHT: f64 = 168.;

// Coordinates in the tray event, monitor bounds and work area are physical,
// including on a second monitor left of the primary screen.
fn place(point: [i32; 2], work: [i32; 4], scale: f64) -> ([i32; 2], [u32; 2]) {
    let [x, y] = point;
    let [left, top, width, height] = work;
    let px = |v: f64| (v * scale).round() as i32;
    let (w, h, gap) = (px(WIDTH), px(HEIGHT), px(6.));
    let clamp = |v: i32, a: i32, b: i32| v.clamp(a + gap, (b - gap).max(a + gap));
    let x = if x + w + gap > left + width { x - w } else { x };
    let y = if y - h - gap < top {
        y + gap
    } else {
        y - h - gap
    };
    (
        [
            clamp(x, left, left + width - w),
            clamp(y, top, top + height - h),
        ],
        [w as u32, h as u32],
    )
}

// Build the small, independent webview only on demand. A right click never
// shows, moves or resizes the dictation window.
#[tauri::command]
pub async fn popup_tray(app: AppHandle, menu: serde_json::Value) -> Result<(), String> {
    if let Some(window) = app.get_webview_window(LABEL) {
        return window
            .emit("tray-refresh", &menu)
            .map_err(|e| e.to_string());
    }
    WebviewWindowBuilder::new(&app, LABEL, WebviewUrl::App("tray.html".into()))
        .title("Sona · Menu")
        .inner_size(WIDTH, HEIGHT)
        .initialization_script(format!("window.initialMenu={menu};"))
        .visible(false)
        .focused(false)
        .decorations(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .transparent(true)
        .shadow(false)
        .build()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn position_tray(window: WebviewWindow, point: [i32; 2]) -> tauri::Result<()> {
    if window.label() != LABEL {
        return Ok(());
    }
    if let Some(m) = window.monitor_from_point(point[0] as f64, point[1] as f64)? {
        let a = m.work_area();
        let ([x, y], [w, h]) = place(
            point,
            [
                a.position.x,
                a.position.y,
                a.size.width as i32,
                a.size.height as i32,
            ],
            m.scale_factor(),
        );
        window.set_position(PhysicalPosition::new(x, y))?;
        window.set_size(PhysicalSize::new(w, h))?;
    }
    window.show()?;
    window.set_focus()
}

#[tauri::command]
pub fn tray_action(window: WebviewWindow, action: String) -> tauri::Result<()> {
    if window.label() != LABEL {
        return Ok(());
    }
    if action == "dispose" {
        if !window.is_visible()? {
            window.destroy()?;
        }
        return Ok(());
    }
    window.hide()?;
    if matches!(
        action.as_str(),
        "open" | "record" | "stop" | "file" | "exit" | "models"
    ) {
        window.emit_to("main", "tray-action", action)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn menu_stays_next_to_click_inside_each_work_area() {
        assert_eq!(
            place([1860, 1064], [0, 0, 1920, 1040], 1.),
            ([1634, 866], [226, 168])
        );
        assert_eq!(
            place([-1900, 20], [-1920, 60, 1920, 1020], 1.5),
            ([-1900, 69], [339, 252])
        );
        assert_eq!(
            place([300, 400], [0, 0, 1280, 720], 1.25),
            ([300, 182], [283, 210])
        );
    }
}
