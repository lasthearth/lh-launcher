//! Анонимный счётчик установок: сколько людей поставили лаунчер и какие версии у них.
//!
//! Раз в сутки (при запуске) лаунчер шлёт `POST {apiUrl}/v1/launcher/ping`:
//! `{"install_id": "<случайный id>", "version": "0.1.0"}`. Id создаётся один раз и лежит
//! в `launcher.json` (`installId`); с игроком, аккаунтом и компьютером он не связан.
//! Не дошло — не страшно: попробуем при следующем запуске. Выключить — `"telemetry": false`.

use std::time::Duration;

use serde_json::{json, Value};

use crate::modpack::Profile;

const DAY: u64 = 24 * 3600;

fn now_s() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn new_id() -> String {
    let mut b = [0u8; 16];
    if getrandom::fill(&mut b).is_err() {
        return String::new();
    }
    // UUID v4
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

/// Id установки: тот же при каждом запуске.
pub fn install_id(profile: &Profile) -> Option<String> {
    let cfg = crate::config::read(profile);
    if let Some(id) = cfg.get("installId").and_then(Value::as_str).filter(|s| s.len() == 36) {
        return Some(id.to_string());
    }
    let id = new_id();
    if id.is_empty() {
        return None;
    }
    if let Err(e) = crate::config::update(profile, |c| c["installId"] = json!(id)) {
        log::warn!("счётчик установок: не записали launcher.json: {e}");
        return None;
    }
    Some(id)
}

/// Нужно ли слать сегодня.
fn due(cfg: &Value) -> bool {
    if cfg.get("telemetry").and_then(Value::as_bool) == Some(false) {
        return false;
    }
    let last = cfg.get("pingAt").and_then(Value::as_u64).unwrap_or(0);
    now_s().saturating_sub(last) >= DAY
}

/// Отметиться, если сегодня ещё не отмечались. Тихо, в фоне.
pub fn ping(profile: &Profile) {
    let cfg = crate::config::read(profile);
    if !due(&cfg) {
        return;
    }
    let Some(id) = install_id(profile) else { return };
    let api = cfg.get("apiUrl").and_then(Value::as_str).unwrap_or(crate::auth::DEFAULT_API).trim_end_matches('/').to_string();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .user_agent("LastHearthLauncher/0.1")
        .build()
        .into();
    let body = json!({ "install_id": id, "version": env!("CARGO_PKG_VERSION") });
    match agent.post(&format!("{api}/v1/launcher/ping")).send_json(&body) {
        Ok(_) => {
            let _ = crate::config::update(profile, |c| c["pingAt"] = json!(now_s()));
        }
        Err(e) => log::info!("счётчик установок: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_is_stable_uuid() {
        let tmp = tempfile::tempdir().unwrap();
        let profile = Profile::at(tmp.path());
        let a = install_id(&profile).unwrap();
        assert_eq!(a.len(), 36);
        assert_eq!(&a[14..15], "4");
        assert_eq!(install_id(&profile).unwrap(), a);
    }

    #[test]
    fn pings_once_a_day_and_can_be_off() {
        assert!(due(&json!({})));
        assert!(!due(&json!({ "pingAt": now_s() - 3600 })));
        assert!(due(&json!({ "pingAt": now_s() - DAY - 1 })));
        assert!(!due(&json!({ "telemetry": false })));
    }
}
