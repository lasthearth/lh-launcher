//! Обновление самого лаунчера: GitHub Releases + подпись своим ключом.
//!
//! Адрес `latest.json` и открытый ключ — в `tauri.conf.json` (`plugins.updater`). Обновление
//! скачивается, подпись проверяется (подменённый файл не поставится), затем ставится
//! установщиком NSIS в тихом режиме и лаунчер перезапускается.

use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Emitter};
use tauri_plugin_updater::{Update, UpdaterExt};

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub version: String,
    pub current: String,
    /// Что нового — из описания выпуска
    pub notes: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Progress {
    percent: f32,
}

static PENDING: Mutex<Option<Update>> = Mutex::new(None);

/// Есть ли новая версия. Нет сети или выпусков — просто «нет».
pub async fn check(app: &AppHandle) -> Option<UpdateInfo> {
    let found = match app.updater() {
        Ok(u) => u.check().await,
        Err(e) => {
            log::warn!("обновления: {e}");
            return None;
        }
    };
    match found {
        Ok(Some(update)) => {
            let info = UpdateInfo {
                version: update.version.clone(),
                current: update.current_version.clone(),
                notes: update.body.clone().filter(|b| !b.trim().is_empty()),
            };
            *PENDING.lock().unwrap() = Some(update);
            Some(info)
        }
        Ok(None) => None,
        Err(e) => {
            log::warn!("обновления: {e}");
            None
        }
    }
}

/// Скачать, проверить подпись, поставить и перезапуститься.
pub async fn install(app: &AppHandle) -> Result<(), String> {
    if crate::memory::game_pid().is_some() {
        return Err("Обновим лаунчер, когда вы выйдете из игры".into());
    }
    let update = PENDING.lock().unwrap().take().ok_or("Сначала проверим, есть ли обновление — перезапустите лаунчер")?;
    let mut got = 0usize;
    let emitter = app.clone();
    update
        .download_and_install(
            move |chunk, total| {
                got += chunk;
                if let Some(total) = total.filter(|&t| t > 0) {
                    let _ = emitter.emit("update-progress", Progress { percent: got as f32 * 100.0 / total as f32 });
                }
            },
            || {},
        )
        .await
        .map_err(|e| {
            log::warn!("обновление: {e}");
            "Не получилось обновить лаунчер. Попробуйте ещё раз чуть позже".to_string()
        })?;
    app.restart()
}
