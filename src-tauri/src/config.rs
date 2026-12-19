//! Настройки лаунчера в `%APPDATA%\\LastHearth\\launcher.json`.
//! Читаем и пишем как JSON-объект целиком, чтобы не терять ключи, о которых эта версия не знает.

use std::fs;

use serde_json::{Map, Value};

use crate::modpack::Profile;

pub fn read(profile: &Profile) -> Value {
    fs::read(profile.config_file())
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&b)).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| Value::Object(Map::new()))
}

pub fn update(profile: &Profile, f: impl FnOnce(&mut Value)) -> Result<(), String> {
    let mut cfg = read(profile);
    f(&mut cfg);
    fs::create_dir_all(&profile.root).map_err(|e| e.to_string())?;
    let tmp = profile.root.join("launcher.json.tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(&cfg).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    fs::rename(tmp, profile.config_file()).map_err(|e| e.to_string())
}
