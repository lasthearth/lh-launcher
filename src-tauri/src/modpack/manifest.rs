//! Список сборки, который публикует сервер (`manifest.json`).

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

pub const SCHEMA: u32 = 1;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub schema: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_version: Option<String>,
    pub mods: Vec<ManifestMod>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ManifestMod {
    pub id: String,
    pub title: String,
    pub version: String,
    /// Имя файла в папке Mods
    pub file: String,
    /// Байты; 0 — неизвестно (тогда сверяем по содержимому архива)
    #[serde(default)]
    pub size: u64,
    /// blake3, 64 hex-символа; если нет — sha256 или проверка содержимого
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blake3: Option<String>,
    /// sha256, 64 hex-символа (так файл описывает игровой сервер)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    /// Полный адрес или путь относительно манифеста; пусто — скачать неоткуда
    #[serde(default)]
    pub url: String,
    /// Обязательный, рекомендованный (ставится сам, можно выключить) или разрешённый (по желанию)
    #[serde(default)]
    pub kind: ModKind,
    /// Пара слов для игрока: зачем этот мод
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ModKind {
    /// Без него на сервер не пустит
    #[default]
    Required,
    /// Клиентский, ставится сам (OptiTime), игрок может выключить
    Recommended,
    /// Клиентский, сервер разрешает; игрок включает сам
    Allowed,
}

impl Manifest {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema != SCHEMA {
            return Err(format!("Список модов новее, чем этот лаунчер (формат {}). Обновите лаунчер", self.schema));
        }
        let mut seen = HashSet::new();
        let mut ids = HashSet::new();
        for m in &self.mods {
            if !safe_file_name(&m.file) {
                return Err(format!("В списке модов странное имя файла: {}. Напишите администрации", m.file));
            }
            if [&m.blake3, &m.sha256].into_iter().flatten().any(|h| !is_hex64(h)) {
                return Err(format!("В списке модов испорчена контрольная сумма у {}. Напишите администрации", m.file));
            }
            if !seen.insert(m.file.to_lowercase()) {
                return Err(format!("В списке модов {} записан дважды. Напишите администрации", m.file));
            }
            if !ids.insert(m.id.to_lowercase()) {
                return Err(format!("В списке модов «{}» записан дважды. Напишите администрации", m.title));
            }
            if m.url.contains("://") && !super::fetch::is_http(&m.url) {
                return Err(format!("У {} в списке модов странная ссылка для скачивания. Напишите администрации", m.file));
            }
        }
        Ok(())
    }
}

pub fn is_hex64(h: &str) -> bool {
    h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Простое имя файла: без каталогов, `..`, запрещённых в Windows символов и нашего `.lhpart`.
pub fn safe_file_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 200
        && !name.starts_with('.')
        && !name.ends_with('.')
        && !name.ends_with(' ')
        && !name.chars().any(|c| matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control())
        && !name.to_lowercase().ends_with(&format!(".{}", super::local::PART_EXT))
}
