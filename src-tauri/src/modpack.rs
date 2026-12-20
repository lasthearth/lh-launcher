//! Моды сервера и моды игрока.
//!
//! Откуда список: по умолчанию `{apiUrl}/v1/mods` с сайта (см. [`site`]) — обязательные
//! моды туда приходят из манифеста самого игрового сервера. `LH_MANIFEST_URL` или
//! `manifestUrl` в `%APPDATA%\LastHearth\launcher.json` подменяют его своим
//! `manifest.json` (см. [`Manifest`]) или путём на диске — для проверки сборки.
//! Источник всегда один: два списка рядом — прямой путь к дублям.
//!
//! Сверка: файл проверяется по blake3 или sha256, а если сервер хеша не дал — по размеру,
//! целостности архива и modinfo (тот же modid и версия). Проверенное запоминается в
//! `launcher-state.json`, дальше хватает кеша по времени правки. Недостающее качается
//! параллельно во временные `.lhpart`. Удаляет лаунчер только то, что ставил сам.
//!
//! Дубли: моды сравниваются по modid из modinfo, а не по имени файла. Копия серверного
//! мода или вторая версия вашего мода при сверке уезжает в `ModsDisabled` (не удаляется),
//! чтобы игра не загрузила один мод дважды.

pub mod client;
mod fetch;
mod local;
mod manifest;
mod site;
mod sync;
#[cfg(test)]
mod tests;

pub use local::{modinfo, Profile, State};
pub use manifest::{safe_file_name, Manifest, ManifestMod, ModKind, SCHEMA};
pub use sync::{is_enabled, known_game_version, overview, park_duplicates, plan, sync, Choices, Plan};

/// Выбор игрока по необязательным модам сборки (`modChoices` в launcher.json).
pub fn choices(profile: &Profile) -> Choices {
    crate::config::read(profile)
        .get("modChoices")
        .and_then(|v| v.as_object())
        .map(|o| o.iter().filter_map(|(k, v)| v.as_bool().map(|b| (k.clone(), b))).collect())
        .unwrap_or_default()
}

/// Включить или выключить необязательный мод сборки; применяется при следующей сверке.
pub fn set_choice(profile: &Profile, id: &str, enabled: bool) -> Result<(), String> {
    crate::config::update(profile, |cfg| {
        if !cfg["modChoices"].is_object() {
            cfg["modChoices"] = serde_json::json!({});
        }
        cfg["modChoices"][id] = serde_json::json!(enabled);
    })
}

/// Адрес списка модов: из окружения, из настроек профиля или сайт сервера.
pub fn manifest_url(profile: &Profile) -> Result<String, String> {
    if let Ok(u) = std::env::var("LH_MANIFEST_URL") {
        if !u.trim().is_empty() {
            return Ok(u.trim().to_string());
        }
    }
    let cfg = crate::config::read(profile);
    let get = |k: &str| cfg.get(k).and_then(|u| u.as_str()).map(str::trim).filter(|u| !u.is_empty()).map(str::to_string);
    if let Some(u) = get("manifestUrl") {
        return Ok(u);
    }
    let api = get("apiUrl").unwrap_or_else(|| crate::auth::DEFAULT_API.to_string());
    Ok(format!("{}/v1/mods", api.trim_end_matches('/')))
}
