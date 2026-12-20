mod auth;
mod shell;
mod config;
mod game;
mod memory;
mod priority;
mod realm;
mod session;
mod telemetry;
mod tray;
mod update;
pub mod modpack;
pub mod models;

use models::{GameInstall, ModEntry, Overview, ServerInfo};
use std::sync::atomic::{AtomicBool, Ordering};

use tauri::Emitter;

/// Тяжёлую работу (сеть, диск) — вне главного потока.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

/// Онлайн, время в мире и пинг до сервера.
#[tauri::command]
async fn server_info() -> Result<ServerInfo, String> {
    blocking(|| Ok(realm::server_info(&modpack::Profile::default_location()?, modpack::known_game_version()))).await
}

/// Летопись и ближайшие события с сайта; без сети — последнее сохранённое.
#[tauri::command]
async fn chronicle() -> Result<realm::Chronicle, String> {
    blocking(|| Ok(realm::chronicle(&modpack::Profile::default_location()?))).await
}

/// Страница сайта сервера в браузере.
#[tauri::command]
fn open_link(url: String) -> Result<(), String> {
    realm::open(&url)
}

/// Список модов: сервер, разрешённые и ваши. `fresh` — не брать список сервера из кеша.
#[tauri::command]
async fn modpack(fresh: Option<bool>) -> Result<Overview, String> {
    blocking(move || Ok(overview_now(fresh.unwrap_or(false)))).await
}

fn overview_now(fresh: bool) -> Overview {
    match modpack::Profile::default_location() {
        Ok(profile) => {
            let url = modpack::manifest_url(&profile);
            modpack::overview(&profile, url, &modpack::choices(&profile), fresh)
        }
        Err(e) => Overview { mods: vec![], error: Some(e), notice: None, game_version: None },
    }
}

#[tauri::command]
fn detect_game() -> Option<GameInstall> {
    game::detect()
}

#[tauri::command]
async fn sync_modpack(app: tauri::AppHandle) -> Result<Vec<ModEntry>, String> {
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::SeqCst) {
        return Err("Моды уже обновляются — подождите немного".into());
    }
    let res = blocking(move || {
        let profile = modpack::Profile::default_location()?;
        let url = modpack::manifest_url(&profile)?;
        modpack::sync(&profile, &url, &modpack::choices(&profile), &|p| {
            let _ = app.emit("sync-progress", p);
        })
    })
    .await;
    BUSY.store(false, Ordering::SeqCst);
    res
}

/// Включить или выключить необязательный мод сервера (рекомендованный или разрешённый).
#[tauri::command]
async fn set_mod_enabled(id: String, enabled: bool) -> Result<Overview, String> {
    blocking(move || {
        modpack::set_choice(&modpack::Profile::default_location()?, &id, enabled)?;
        Ok(overview_now(false))
    })
    .await
}

/// Ваш мод: включить или выключить (переложить в ModsDisabled и обратно).
#[tauri::command]
async fn set_own_mod_enabled(file: String, enabled: bool) -> Result<Overview, String> {
    blocking(move || {
        modpack::client::set_enabled(&modpack::Profile::default_location()?, &file, enabled)?;
        Ok(overview_now(false))
    })
    .await
}

/// Ваш мод — в корзину.
#[tauri::command]
async fn remove_own_mod(file: String) -> Result<Overview, String> {
    blocking(move || {
        modpack::client::remove(&modpack::Profile::default_location()?, &file)?;
        Ok(overview_now(false))
    })
    .await
}

/// Добавить ваши моды из выбранных файлов.
#[tauri::command]
async fn add_own_mods(paths: Vec<String>) -> Result<Overview, String> {
    blocking(move || {
        modpack::client::add(&modpack::Profile::default_location()?, &paths)?;
        Ok(overview_now(false))
    })
    .await
}

#[tauri::command]
async fn memory_status() -> Result<memory::MemoryStatus, String> {
    blocking(|| Ok(memory::status())).await
}

#[tauri::command]
async fn memory_clean() -> Result<memory::CleanResult, String> {
    blocking(|| Ok(memory::clean_now())).await
}

#[tauri::command]
fn set_memory_settings(settings: memory::MemorySettings) -> Result<(), String> {
    memory::set_settings(settings);
    let profile = modpack::Profile::default_location()?;
    config::update(&profile, |cfg| cfg["memory"] = serde_json::json!(settings))
}

/// Открыть папку модов профиля в проводнике.
#[tauri::command]
fn open_mods_folder() -> Result<(), String> {
    let profile = modpack::Profile::default_location()?;
    std::fs::create_dir_all(&profile.mods).map_err(|e| e.to_string())?;
    std::process::Command::new("explorer").arg(&profile.mods).spawn().map_err(|e| e.to_string())?;
    Ok(())
}

/// Открыть папку профиля сервера.
#[tauri::command]
fn open_profile_folder() -> Result<(), String> {
    let profile = modpack::Profile::default_location()?;
    std::fs::create_dir_all(&profile.root).map_err(|e| e.to_string())?;
    std::process::Command::new("explorer").arg(&profile.root).spawn().map_err(|e| e.to_string())?;
    Ok(())
}

/// Папка игры, которую выбрал игрок.
#[tauri::command]
async fn set_game_path(path: String) -> Result<models::GameInstall, String> {
    blocking(move || game::set_path(&modpack::Profile::default_location()?, &path)).await
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct LauncherInfo {
    version: &'static str,
    profile: String,
    tray: bool,
}

#[tauri::command]
fn launcher_info() -> Result<LauncherInfo, String> {
    let profile = modpack::Profile::default_location()?;
    Ok(LauncherInfo { version: env!("CARGO_PKG_VERSION"), profile: profile.root.to_string_lossy().into_owned(), tray: tray::enabled(&profile) })
}

#[tauri::command]
fn set_tray(enabled: bool) -> Result<(), String> {
    tray::set_enabled(&modpack::Profile::default_location()?, enabled)
}

/// Есть ли новая версия лаунчера.
#[tauri::command]
async fn update_check(app: tauri::AppHandle) -> Option<update::UpdateInfo> {
    update::check(&app).await
}

/// Поставить найденное обновление и перезапуститься.
#[tauri::command]
async fn update_install(app: tauri::AppHandle) -> Result<(), String> {
    update::install(&app).await
}

/// Готово ли всё для входа на сервер: пароль сервера и вход в аккаунт Vintage Story.
#[tauri::command]
async fn game_ready() -> Result<game::Ready, String> {
    blocking(|| Ok(game::ready(&modpack::Profile::default_location()?))).await
}

#[tauri::command]
async fn set_server_password(password: String) -> Result<(), String> {
    blocking(move || {
        let profile = modpack::Profile::default_location()?;
        let pw = password.trim().to_string();
        if pw.is_empty() || pw.contains(',') {
            return Err("Проверьте пароль: он пустой или с лишними знаками".into());
        }
        config::update(&profile, |c| c["serverPassword"] = serde_json::json!(pw))
    })
    .await
}

#[tauri::command]
async fn launch_game() -> Result<(), String> {
    blocking(|| {
        let profile = modpack::Profile::default_location()?;
        game::launch(&profile).map(|_| ())
    })
    .await
}

/// Кто вошёл (и подключён ли вход вообще). При запуске тихо входит по сохранённому токену.
#[tauri::command]
async fn auth_status() -> Result<auth::AuthStatus, String> {
    blocking(|| Ok(auth::status(&modpack::Profile::default_location()?))).await
}

/// Вход через браузер; ждёт, пока игрок подтвердит.
#[tauri::command]
async fn auth_login() -> Result<auth::User, String> {
    blocking(|| auth::login(&modpack::Profile::default_location()?)).await
}

#[tauri::command]
fn auth_reopen() -> Result<(), String> {
    auth::reopen()
}

#[tauri::command]
fn auth_login_url() -> Option<String> {
    auth::pending_url()
}

#[tauri::command]
fn auth_cancel() {
    auth::cancel();
}

#[tauri::command]
async fn auth_logout() -> Result<(), String> {
    blocking(|| {
        auth::logout(&modpack::Profile::default_location()?);
        Ok(())
    })
    .await
}

#[tauri::command]
async fn session_status() -> Result<session::SessionStatus, String> {
    blocking(|| Ok(session::status(&modpack::Profile::default_location()?))).await
}

/// Ускорения на время игры: схема питания, точный таймер, автоочистка кеша.
#[tauri::command]
async fn set_boost(boost: session::Boost) -> Result<session::SessionStatus, String> {
    blocking(move || {
        let profile = modpack::Profile::default_location()?;
        session::set_boost(&profile, boost)?;
        Ok(session::status(&profile))
    })
    .await
}

/// Очистить кеш игры сейчас; возвращает, сколько МБ освободили.
#[tauri::command]
async fn clean_game_cache() -> Result<u64, String> {
    blocking(|| session::clean_cache(&modpack::Profile::default_location()?)).await
}

/// Собрать отчёт о вылете (и отправить, если задан адрес).
#[tauri::command]
async fn crash_report(send: bool) -> Result<session::ReportResult, String> {
    blocking(move || {
        let profile = modpack::Profile::default_location()?;
        let mods = overview_now(false).mods;
        let r = session::report(&profile, &mods, send)?;
        session::forget_crash();
        Ok(r)
    })
    .await
}

#[tauri::command]
fn dismiss_crash() {
    session::forget_crash();
}

/// Приоритет игры: обычный, повышенный, высокий. Действует сразу, если игра уже идёт.
#[tauri::command]
fn set_game_priority(priority: priority::Priority) -> Result<(), String> {
    priority::set(priority);
    if let Some(pid) = memory::game_pid() {
        priority::ensure(pid);
    }
    let profile = modpack::Profile::default_location()?;
    config::update(&profile, |cfg| cfg["priority"] = serde_json::json!(priority))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Второй запуск не открывает второе окно, а показывает первое
        .plugin(tauri_plugin_single_instance::init(|app, _, _| tray::show(app)))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            if let Ok(profile) = modpack::Profile::default_location() {
                if let Some(p) = config::read(&profile).get("priority").cloned() {
                    if let Ok(p) = serde_json::from_value(p) {
                        priority::set(p);
                    }
                }
                if let Some(m) = config::read(&profile).get("memory").cloned() {
                    if let Ok(m) = serde_json::from_value(m) {
                        memory::set_settings(m);
                    }
                }
            }
            if let Ok(profile) = modpack::Profile::default_location() {
                session::load(&profile);
            }
            tray::init(app.handle())?;
            memory::start(app.handle().clone());
            // Анонимный счётчик установок — в фоне, не задерживая окно
            std::thread::spawn(|| {
                if let Ok(profile) = modpack::Profile::default_location() {
                    telemetry::ping(&profile);
                }
            });
            // Журнал и в выпуске: %LOCALAPPDATA%\ru.lasthearth.launcher\logs, не больше ~1 МБ
            app.handle().plugin(
                tauri_plugin_log::Builder::default()
                    .level(log::LevelFilter::Info)
                    .max_file_size(1 << 20)
                    .rotation_strategy(tauri_plugin_log::RotationStrategy::KeepOne)
                    .build(),
            )?;
            log::info!(
                "лаунчер {} · профиль {:?}",
                env!("CARGO_PKG_VERSION"),
                modpack::Profile::default_location().map(|p| p.root)
            );
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            server_info,
            modpack,
            detect_game,
            sync_modpack,
            chronicle,
            open_link,
            open_mods_folder,
            open_profile_folder,
            set_game_path,
            launcher_info,
            update_check,
            update_install,
            set_tray,
            memory_status,
            memory_clean,
            set_memory_settings,
            set_mod_enabled,
            set_own_mod_enabled,
            remove_own_mod,
            add_own_mods,
            launch_game,
            game_ready,
            set_server_password,
            set_game_priority,
            session_status,
            set_boost,
            clean_game_cache,
            crash_report,
            dismiss_crash,
            auth_status,
            auth_reopen,
            auth_login_url,
            auth_login,
            auth_cancel,
            auth_logout
        ])
        .run(tauri::generate_context!())
        .expect("не удалось запустить лаунчер");
}
