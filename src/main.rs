#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod audio;
mod context;
mod dictation;
use dictation::{start_hold, Holds};
mod files;
use files::{list_dir, places, save_txt};
use std::sync::Mutex;
mod engine;
mod giga;
mod jobs;
mod models;
use models::{cancel_download, manage_model, model_status};
mod sources;
mod tray;
mod update;
use audio::{CANCEL, PAUSE, RUN, STOP};
use jobs::{Control, Job};
use std::sync::atomic::Ordering::SeqCst;
use tauri::{
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, State, WebviewWindow, WindowEvent,
};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};
use update::{app_version, check_update, install_update};

fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}
fn tuck(app: &AppHandle) {
    app.state::<Control>().hide();
    let _ = app.emit("tuck", ());
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
    }
}
#[tauri::command]
fn present(app: AppHandle) {
    show(&app)
}
#[derive(Default)]
struct Binding(Mutex<Option<Shortcut>>);
#[tauri::command]
fn bind(app: AppHandle, state: State<Binding>, combo: String) -> Result<(), String> {
    let mut slot = state.0.lock().map_err(|_| "Ошибка горячих клавиш")?;
    let new = if combo.is_empty() {
        None
    } else {
        Some(
            combo
                .parse::<Shortcut>()
                .map_err(|_| "Неподдерживаемое сочетание")?,
        )
    };
    if *slot == new {
        return Ok(());
    }
    let manager = app.global_shortcut();
    // Reserve the new chord first. On conflict the current binding stays usable.
    if let Some(key) = new {
        manager
            .on_shortcut(key, |app, _, event| dictation::hotkey(app, event.state))
            .map_err(|_| "Сочетание занято или недоступно в Windows. Выберите другое.")?;
    }
    if let Some(old) = *slot {
        if manager.unregister(old).is_err() {
            if let Some(key) = new {
                let _ = manager.unregister(key);
            }
            return Err("Не удалось освободить прежнее сочетание".into());
        }
    }
    *slot = new;
    Ok(())
}
#[tauri::command]
fn quit(app: AppHandle, state: State<Control>) {
    state.status.store(CANCEL, SeqCst);
    app.exit(0);
}
#[tauri::command]
fn hide_panel(app: AppHandle) {
    tuck(&app)
}
#[tauri::command]
fn start(job: Job, state: State<Control>) -> Result<(), String> {
    state.start(job)
}
#[tauri::command]
fn control(action: String, state: State<Control>) -> bool {
    state
        .status
        .fetch_update(SeqCst, SeqCst, |s| match (s, action.as_str()) {
            (RUN, "pause") => Some(PAUSE),
            (PAUSE, "resume") => Some(RUN),
            (RUN | PAUSE, "stop") => Some(STOP),
            (RUN | PAUSE | STOP, "cancel") => Some(CANCEL),
            _ => None,
        })
        .is_ok()
}
#[tauri::command]
fn devices() -> Vec<String> {
    audio::inputs()
}
#[tauri::command]
fn validate(custom: String, standard: bool) -> Result<(), String> {
    engine::Dictionary::new(&custom, standard)
        .map(|_| ())
        .map_err(|e| e.to_string())
}
#[tauri::command]
fn pin(window: WebviewWindow, value: bool) -> Result<(), String> {
    window.set_always_on_top(value).map_err(|e| e.to_string())
}
#[tauri::command]
fn resize(window: WebviewWindow, height: u32) -> tauri::Result<()> {
    let h = height.clamp(62, 550);
    let scale = window.scale_factor()?;
    if let Some(mon) = window.current_monitor()? {
        let work = mon.work_area();
        let p = window.outer_position()?;
        let limit =
            work.position.y + work.size.height as i32 - (h as f64 * scale).ceil() as i32 - 5;
        let y = p.y.min(limit).max(work.position.y);
        if p.y != y {
            window.set_position(tauri::PhysicalPosition::new(p.x, y))?
        }
    }
    window.set_size(tauri::LogicalSize::new(if h == 62 { 344 } else { 408 }, h))
}
#[tauri::command]
fn copy_text(text: String) -> Result<(), String> {
    clipboard_win::set_clipboard_string(&text).map_err(|_| "Буфер обмена занят".to_string())
}
fn main() {
    update::after_restart();
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show(app)))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .setup(|app| {
            app.manage(models::Store(
                app.path().app_local_data_dir()?.join("models"),
            ));
            app.manage(Control::new(app.handle().clone()));
            app.manage(Binding::default());
            app.manage(Holds::default());
            TrayIconBuilder::with_id("sona")
                .icon(tauri::include_image!("icons/tray.png"))
                .tooltip("Sona")
                .show_menu_on_left_click(false)
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button,
                        position,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app = tray.app_handle();
                        match button {
                            MouseButton::Left => show(app),
                            MouseButton::Right => {
                                let point = [position.x.round() as i32, position.y.round() as i32];
                                let _ = app.emit_to("main", "tray-request", point);
                            }
                            _ => {}
                        }
                    }
                })
                .build(app)?;
            Ok(())
        })
        .on_window_event(|w, e| {
            if w.label() == "tray-menu" {
                if matches!(e, WindowEvent::Focused(false)) {
                    let _ = w.hide();
                }
                return;
            }
            if let WindowEvent::CloseRequested { api, .. } = e {
                api.prevent_close();
                tuck(w.app_handle());
            }
        })
        .invoke_handler(tauri::generate_handler![
            present,
            tray::popup_tray,
            tray::position_tray,
            tray::tray_action,
            hide_panel,
            start_hold,
            start,
            control,
            devices,
            pin,
            resize,
            places,
            list_dir,
            save_txt,
            bind,
            quit,
            copy_text,
            validate,
            model_status,
            manage_model,
            cancel_download,
            app_version,
            check_update,
            install_update
        ])
        .run(tauri::generate_context!())
        .expect("Sona startup");
}
