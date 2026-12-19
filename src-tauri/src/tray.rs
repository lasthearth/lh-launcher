//! Значок в трее и окно лаунчера на время игры.
//!
//! Пока идёт игра, лаунчер (если игрок не выключил `tray` в launcher.json) прячется в трей:
//! не мелькает в Alt+Tab и на панели задач. Игру закрыли — окно возвращается само.
//! Значок есть всегда: клик — показать окно, меню — «Открыть» и «Выйти».

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

use crate::modpack::Profile;

/// Прятать ли окно в трей на время игры (по умолчанию — да).
pub fn enabled(profile: &Profile) -> bool {
    crate::config::read(profile).get("tray").and_then(|v| v.as_bool()).unwrap_or(true)
}

pub fn set_enabled(profile: &Profile, on: bool) -> Result<(), String> {
    crate::config::update(profile, |cfg| cfg["tray"] = serde_json::json!(on))
}

pub fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

pub fn init(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Открыть лаунчер", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Выйти", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &quit])?;
    let mut tray = TrayIconBuilder::with_id("main")
        .tooltip("Last Hearth")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| match e.id().as_ref() {
            "open" => show(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, e| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                show(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

/// Игра запустилась.
pub fn game_started(app: &AppHandle, profile: &Profile) {
    if enabled(profile) {
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.hide();
        }
    }
}

/// Игру закрыли — окно обратно (если прятали).
pub fn game_stopped(app: &AppHandle, profile: &Profile) {
    if enabled(profile) {
        show(app);
    }
}
