//! Список модов с сайта: `GET {apiUrl}/v1/mods`.
//!
//! Обязательные моды в нём бэкенд раз в минуту берёт из манифеста самого игрового
//! сервера (файлы — с CDN), необязательные добавляет администрация с ModDB. Значит,
//! это ровно то, что стоит на сервере, и второй список рядом не нужен: два источника —
//! это и есть путь к дублям.
//!
//! Ответ — protojson с именами полей как в proto (`file_url`, `release`); перечисления
//! приходят строками (`MOD_AUDIENCE_REQUIRED`), но на всякий случай понимаем и числа.

use std::collections::HashSet;

use serde_json::Value;

use super::manifest::{is_hex64, safe_file_name, Manifest, ManifestMod, ModKind, SCHEMA};

/// Необязательные моды, которые лаунчер включает сам (игрок может выключить).
/// OptiTime — заметно больше кадров без вреда для игры.
pub const RECOMMENDED: &[&str] = &["optitime"];

/// Похоже ли на ответ сайта, а не на наш `manifest.json`.
pub fn looks_like(v: &Value) -> bool {
    v.get("schema").is_none() && v.get("mods").is_some_and(Value::is_array)
}

fn enum_is(v: Option<&Value>, name: &str, num: i64) -> bool {
    match v {
        Some(Value::String(s)) => s == name,
        Some(Value::Number(n)) => n.as_i64() == Some(num),
        _ => false,
    }
}

fn text(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).map(str::trim).unwrap_or_default().to_string()
}

/// protojson отдаёт int64 строкой, но мало ли.
fn number(v: &Value, key: &str) -> u64 {
    match v.get(key) {
        Some(Value::String(s)) => s.trim().parse().unwrap_or(0),
        Some(Value::Number(n)) => n.as_u64().unwrap_or(0),
        _ => 0,
    }
}

/// Имя файла в Mods. Если сайт прислал странное — своё, по id и версии.
fn file_name(id: &str, version: &str, given: &str) -> String {
    if safe_file_name(given) {
        return given.to_string();
    }
    let clean = |s: &str| s.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')).collect::<String>();
    format!("{}_{}.zip", clean(id), clean(version))
}

pub fn parse(v: &Value) -> Result<Manifest, String> {
    let list = v.get("mods").and_then(Value::as_array).ok_or("Сайт прислал список модов, который лаунчер не понимает. Напишите администрации")?;
    let mut out = Vec::new();
    let mut ids = HashSet::new();
    let mut files = HashSet::new();
    let mut game_version = None;
    for m in list {
        let id = text(m, "id");
        let audience = m.get("audience");
        let kind = if enum_is(audience, "MOD_AUDIENCE_REQUIRED", 1) {
            ModKind::Required
        } else if enum_is(audience, "MOD_AUDIENCE_OPTIONAL", 2) {
            if RECOMMENDED.iter().any(|r| r.eq_ignore_ascii_case(&id)) { ModKind::Recommended } else { ModKind::Allowed }
        } else {
            continue;
        };
        if enum_is(m.get("side"), "MOD_SIDE_SERVER", 3) || id.is_empty() {
            continue;
        }
        let Some(rel) = m.get("release").filter(|r| r.is_object()) else {
            if kind == ModKind::Required {
                return Err(format!("Для «{}» на сайте не выбрана версия. Напишите администрации", text(m, "name")));
            }
            continue;
        };
        let version = text(rel, "version");
        // Один мод — одна строка: повтор того же id ниже по списку пропускаем
        if !ids.insert(id.to_lowercase()) {
            log::warn!("/v1/mods: {id} записан дважды, берём первый");
            continue;
        }
        let mut file = file_name(&id, &version, &text(rel, "file_name"));
        if !files.insert(file.to_lowercase()) {
            file = file_name(&id, &version, "");
            files.insert(file.to_lowercase());
        }
        if game_version.is_none() && kind == ModKind::Required {
            game_version = rel.get("game_versions").and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_str).map(str::to_string);
        }
        let hash = |k: &str| Some(text(rel, k).to_lowercase()).filter(|h| is_hex64(h));
        let name = text(m, "name");
        let note = text(m, "note");
        out.push(ManifestMod {
            title: if name.is_empty() { id.clone() } else { name },
            id,
            version,
            file,
            size: number(rel, "file_size"),
            blake3: hash("blake3"),
            sha256: hash("sha256"),
            url: text(rel, "file_url"),
            kind,
            about: Some(note).filter(|n| !n.is_empty()),
        });
    }
    Ok(Manifest { schema: SCHEMA, game_version, mods: out })
}
