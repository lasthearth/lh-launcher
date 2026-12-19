//! Профиль на диске: папка Mods, учёт поставленных лаунчером файлов и кеш хешей.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

/// Расширение недокачанных файлов.
pub const PART_EXT: &str = "lhpart";

#[derive(Clone, Debug)]
pub struct Profile {
    pub root: PathBuf,
    pub mods: PathBuf,
    /// Выключенные моды игрока: игра эту папку не читает
    pub disabled: PathBuf,
}

impl Profile {
    pub fn at(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        Self { mods: root.join("Mods"), disabled: root.join("ModsDisabled"), root }
    }

    /// `LH_PROFILE_DIR` или `%APPDATA%\LastHearth`.
    pub fn default_location() -> Result<Self, String> {
        if let Some(dir) = std::env::var_os("LH_PROFILE_DIR") {
            return Ok(Self::at(dir));
        }
        let appdata = std::env::var_os("APPDATA").ok_or("Не найдена папка APPDATA")?;
        Ok(Self::at(PathBuf::from(appdata).join("LastHearth")))
    }

    pub fn state_file(&self) -> PathBuf {
        self.root.join("launcher-state.json")
    }

    pub fn config_file(&self) -> PathBuf {
        self.root.join("launcher.json")
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Installed {
    pub id: String,
    pub title: String,
    pub version: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Cached {
    pub size: u64,
    pub mtime_ms: u64,
    pub blake3: String,
}

#[derive(Serialize, Deserialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct State {
    /// Файлы, которые поставил лаунчер: только их он вправе удалять.
    #[serde(default)]
    pub installed: BTreeMap<String, Installed>,
    #[serde(default)]
    pub cache: BTreeMap<String, Cached>,
    /// Файлы Mods, уже сверенные с модом сервера: что ждали (`expect`) и blake3 того, что
    /// лежало. Совпало и то и другое — второй раз архив не разбираем.
    #[serde(default)]
    pub verified: BTreeMap<String, Verified>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Verified {
    pub expect: String,
    pub blake3: String,
}

impl State {
    pub fn load(p: &Profile) -> State {
        fs::read(p.state_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self, p: &Profile) -> io::Result<()> {
        fs::create_dir_all(&p.root)?;
        let tmp = p.root.join("launcher-state.json.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(self).map_err(io::Error::other)?)?;
        fs::rename(tmp, p.state_file())
    }

    /// Хеш файла из Mods; пересчёт — только если поменялись размер или время правки.
    pub fn hash(&mut self, mods: &Path, name: &str) -> io::Result<String> {
        let path = mods.join(name);
        let meta = fs::metadata(&path)?;
        let (size, mtime_ms) = (meta.len(), mtime_ms(&meta));
        if let Some(c) = self.cache.get(name) {
            if c.size == size && c.mtime_ms == mtime_ms {
                return Ok(c.blake3.clone());
            }
        }
        let mut h = blake3::Hasher::new();
        h.update_reader(fs::File::open(&path)?)?;
        let hex = h.finalize().to_hex().to_string();
        self.cache.insert(name.into(), Cached { size, mtime_ms, blake3: hex.clone() });
        Ok(hex)
    }

    /// Запомнить хеш только что проверенного файла, чтобы не считать его заново.
    pub fn remember(&mut self, mods: &Path, name: &str, blake3: &str) {
        if let Ok(meta) = fs::metadata(mods.join(name)) {
            self.cache.insert(
                name.into(),
                Cached { size: meta.len(), mtime_ms: mtime_ms(&meta), blake3: blake3.to_lowercase() },
            );
        }
    }
}

fn mtime_ms(meta: &fs::Metadata) -> u64 {
    meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64)
}

pub struct LocalItem {
    pub name: String,
    pub size: u64,
    pub is_dir: bool,
}

/// Содержимое Mods (без недокачанных `.lhpart`).
pub fn scan(mods: &Path) -> io::Result<Vec<LocalItem>> {
    let mut out = Vec::new();
    let rd = match fs::read_dir(mods) {
        Ok(r) => r,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(out),
        Err(e) => return Err(e),
    };
    for e in rd {
        let e = e?;
        let name = e.file_name().to_string_lossy().into_owned();
        if is_part(&name) {
            continue;
        }
        let meta = e.metadata()?;
        out.push(LocalItem { name, size: meta.len(), is_dir: meta.is_dir() });
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(out)
}

pub fn is_part(name: &str) -> bool {
    name.to_lowercase().ends_with(&format!(".{PART_EXT}"))
}

/// Убрать недокачанное с прошлого раза (только наши `.lhpart`).
pub fn clean_parts(mods: &Path) {
    if let Ok(rd) = fs::read_dir(mods) {
        for e in rd.flatten() {
            if is_part(&e.file_name().to_string_lossy()) {
                let _ = fs::remove_file(e.path());
            }
        }
    }
}

/// (modid, name, version) из modinfo.json — в zip или в папке мода. Ключи без учёта регистра.
pub fn modinfo(path: &Path) -> Option<(String, String, String)> {
    use std::io::Read;
    let text = if path.is_dir() {
        let entry = fs::read_dir(path).ok()?.flatten().find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case("modinfo.json"))?;
        fs::read_to_string(entry.path()).ok()?
    } else if path.extension().is_some_and(|x| x.eq_ignore_ascii_case("zip")) {
        let mut zip = zip::ZipArchive::new(fs::File::open(path).ok()?).ok()?;
        let idx = (0..zip.len())
            .find(|&i| zip.by_index(i).map(|f| f.name().is_ok_and(|n| n.eq_ignore_ascii_case("modinfo.json"))).unwrap_or(false))?;
        let mut text = String::new();
        zip.by_index(idx).ok()?.take(1 << 20).read_to_string(&mut text).ok()?;
        text
    } else {
        return None;
    };
    parse_modinfo(&text)
}

fn parse_modinfo(text: &str) -> Option<(String, String, String)> {
    let v: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let get = |k: &str| {
        v.as_object()?.iter().find(|(key, _)| key.eq_ignore_ascii_case(k)).and_then(|(_, x)| x.as_str()).map(str::to_string)
    };
    let name = get("name")?;
    let id = get("modid").unwrap_or_else(|| name.to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect());
    Some((id, name, get("version").unwrap_or_default()))
}

/// Что внутри архива мода: все файлы читаются целиком (zip сверяет CRC каждого),
/// так ловится недокачанный или битый архив. Расширение не важно — проверяем и `.lhpart`.
/// `Ok(None)` — архив цел, но modinfo.json в нём нет (бывает у модов-библиотек).
pub fn inspect_zip(path: &Path) -> Result<Option<(String, String, String)>, ()> {
    use std::io::Read;
    let mut zip = zip::ZipArchive::new(fs::File::open(path).map_err(|_| ())?).map_err(|_| ())?;
    let mut info = None;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|_| ())?;
        if f.is_dir() {
            continue;
        }
        if f.name().is_ok_and(|n| n.eq_ignore_ascii_case("modinfo.json")) {
            let mut text = String::new();
            f.by_ref().take(1 << 20).read_to_string(&mut text).map_err(|_| ())?;
            info = parse_modinfo(&text);
        }
        io::copy(&mut f, &mut io::sink()).map_err(|_| ())?;
    }
    Ok(info)
}

/// Свободное имя в папке: `mod.zip` → `mod (2).zip`, если такое уже есть.
pub fn free_name(dir: &Path, name: &str) -> String {
    if !dir.join(name).exists() {
        return name.to_string();
    }
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    (2..).map(|n| format!("{stem} ({n}){ext}")).find(|n| !dir.join(n).exists()).unwrap()
}
