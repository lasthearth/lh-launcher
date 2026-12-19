//! Собирает manifest.json из папки модов сервера.
//!
//! cargo run --example make_manifest -- <папка модов> [базовый URL] [версия игры] > manifest.json
//!
//! Без базового URL ссылки относительные — файлы лежат рядом с манифестом.
//!
//! `extras.json` в папке модов — особые случаи по имени файла:
//! `{ "OptiTime-1.5.21.zip": { "url": "https://mods.vintagestory.at/download/…", "kind": "recommended",
//!    "about": "Больше кадров и меньше подтормаживаний" } }`
//! url — качать оттуда (например, с ModDB, без перезаливки);
//! kind: required (по умолчанию) · recommended — ставится сам, можно выключить · allowed — игрок включает сам.

use std::fs;
use std::path::Path;

use lh_launcher_lib::modpack::{modinfo, Manifest, ManifestMod, ModKind, SCHEMA};
use serde_json::Value;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(dir) = args.first() else {
        eprintln!("make_manifest <папка модов> [базовый URL] [версия игры]");
        std::process::exit(2);
    };
    let base = args.get(1).map(|s| s.trim_end_matches('/').to_string()).unwrap_or_default();
    let game_version = args.get(2).cloned();

    let mut entries: Vec<_> = fs::read_dir(dir).expect("папка модов").flatten().filter(|e| e.path().is_file()).collect();
    entries.sort_by_key(|e| e.file_name().to_string_lossy().to_lowercase());

    let extras: Value = fs::read(Path::new(dir).join("extras.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(Value::Null);

    let mut mods = Vec::new();
    for e in entries {
        let path = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        let ext = path.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
        if !matches!(ext.as_str(), "zip" | "dll" | "cs") {
            continue;
        }
        let bytes = fs::read(&path).expect("чтение мода");
        let stem = path.file_stem().unwrap().to_string_lossy().into_owned();
        let (id, title, version) = modinfo(&path).unwrap_or((stem.to_lowercase(), stem, String::new()));
        let extra = &extras[name.as_str()];
        let url = match extra["url"].as_str() {
            Some(u) => u.to_string(),
            None if base.is_empty() => name.clone(),
            None => format!("{base}/{name}"),
        };
        let kind = match extra["kind"].as_str() {
            Some("recommended") => ModKind::Recommended,
            Some("allowed") => ModKind::Allowed,
            _ => ModKind::Required,
        };
        let about = extra["about"].as_str().map(str::to_string);
        mods.push(ManifestMod {
            id,
            title,
            version,
            file: name,
            size: bytes.len() as u64,
            blake3: Some(blake3::hash(&bytes).to_hex().to_string()),
            sha256: None,
            url,
            kind,
            about,
        });
    }
    let m = Manifest { schema: SCHEMA, game_version, mods };
    if let Err(e) = m.validate() {
        eprintln!("{e}");
        std::process::exit(1);
    }
    println!("{}", serde_json::to_string_pretty(&m).unwrap());
}

