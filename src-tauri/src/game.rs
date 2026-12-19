//! Поиск установленной Vintage Story.

use std::path::{Path, PathBuf};

use crate::models::GameInstall;

const EXE: &str = "Vintagestory.exe";

/// Обычные места установки игры в Windows.
fn candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(appdata) = std::env::var_os("APPDATA") {
        out.push(PathBuf::from(appdata).join("Vintagestory"));
    }
    for base in ["C:\\Games", "D:\\Games", "C:\\Program Files", "C:\\Program Files (x86)"] {
        out.push(Path::new(base).join("Vintagestory"));
    }
    out
}

/// Версию берём из имени папки `assets/version-*`, если она есть; иначе — неизвестна.
fn read_version(dir: &Path) -> Option<String> {
    let entries = std::fs::read_dir(dir.join("assets")).ok()?;
    entries
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().into_string().ok())
        // В assets лежит `version-1.22.7.txt` (у старых сборок — папка `version-1.22.7`)
        .find_map(|n| {
            let v = n.strip_prefix("version-")?;
            let v = v.strip_suffix(".txt").unwrap_or(v);
            (!v.is_empty() && v.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))).then(|| v.to_owned())
        })
}

pub fn detect() -> Option<GameInstall> {
    // Папка, которую игрок указал сам (`gamePath` в launcher.json), важнее догадок
    let chosen = crate::modpack::Profile::default_location()
        .ok()
        .and_then(|p| crate::config::read(&p).get("gamePath").and_then(|v| v.as_str()).map(PathBuf::from));
    chosen.into_iter().chain(candidates()).find(|d| d.join(EXE).is_file()).map(|d| GameInstall {
        version: read_version(&d),
        path: d.to_string_lossy().into_owned(),
    })
}

/// Игрок сам указал папку (или сам exe) — запоминаем, если там правда Vintage Story.
pub fn set_path(profile: &crate::modpack::Profile, picked: &str) -> Result<GameInstall, String> {
    let p = PathBuf::from(picked.trim());
    let dir = if p.is_file() { p.parent().map(Path::to_path_buf).unwrap_or(p) } else { p };
    if !dir.join(EXE).is_file() {
        return Err(format!("В этой папке нет {EXE}. Выберите папку, куда установлена Vintage Story"));
    }
    crate::config::update(profile, |cfg| cfg["gamePath"] = serde_json::json!(dir.to_string_lossy()))?;
    Ok(GameInstall { version: read_version(&dir), path: dir.to_string_lossy().into_owned() })
}

/// Запустить игру с профилем сервера (`--dataPath`): свои настройки, свои моды,
/// одиночная игра не задета. Адрес сервера (`serverAddress` в launcher.json, по умолчанию play.lasthearth.ru) —
/// чтобы игра сразу подключилась. Возвращает pid.
pub fn launch(profile: &crate::modpack::Profile) -> Result<u32, String> {
    let game = detect().ok_or("Не нашли Vintage Story. Укажите папку с игрой в настройках")?;
    if crate::memory::game_pid().is_some() {
        return Err("Игра уже запущена".into());
    }
    crate::session::before_launch(profile);
    let dir = PathBuf::from(&game.path);
    let mut cmd = std::process::Command::new(dir.join(EXE));
    cmd.current_dir(&dir).arg("--dataPath").arg(&profile.root);
    cmd.arg("--connect").arg(crate::realm::address(profile));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(crate::priority::creation_flag(crate::priority::get()));
    }
    let child = cmd.spawn().map_err(|e| format!("Vintage Story не запустилась: {e}"))?;
    Ok(child.id())
}
