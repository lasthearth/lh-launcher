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
    if let Some(main) = main_data_dir() {
        share_login(&main, &profile.root);
    }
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

/// Папка данных обычной Vintage Story — там игрок уже вошёл в аккаунт.
fn main_data_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("VintagestoryData"))
}

/// Поля входа в аккаунт Vintage Story в `clientsettings.json` (раздел `stringSettings`).
const LOGIN_KEYS: [&str; 7] = ["sessionkey", "sessionsignature", "useremail", "playername", "playeruid", "mptoken", "entitlements"];

fn read_settings(path: &Path) -> Option<serde_json::Value> {
    let bytes = std::fs::read(path).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}

fn has_login(v: &serde_json::Value) -> bool {
    v.pointer("/stringSettings/sessionkey").and_then(|s| s.as_str()).is_some_and(|s| !s.is_empty())
}

/// Профиль сервера — отдельная папка данных, и вход в аккаунт Vintage Story в ней свой.
/// Если там входа нет, а в обычной игре есть, переносим сохранённую игрой сессию (не пароль),
/// чтобы «Играть» сразу вело на сервер, а не в окно входа. Только на этом компьютере,
/// между двумя папками одной игры. Вход в профиле уже есть — его не трогаем.
/// Профиля ещё нет — берём настройки обычной игры целиком: графика и управление тоже переедут.
pub fn share_login(main: &Path, profile_root: &Path) -> bool {
    let from = main.join("clientsettings.json");
    let to = profile_root.join("clientsettings.json");
    let Some(src) = read_settings(&from).filter(has_login) else { return false };
    let mut dst = match read_settings(&to) {
        Some(v) if has_login(&v) => return false,
        Some(v) => v,
        None if to.exists() => return false, // испорченный файл — не перезаписываем
        None => src.clone(),
    };
    if !dst.get("stringSettings").is_some_and(|s| s.is_object()) {
        dst["stringSettings"] = serde_json::json!({});
    }
    for k in LOGIN_KEYS {
        if let Some(v) = src.pointer(&format!("/stringSettings/{k}")) {
            dst["stringSettings"][k] = v.clone();
        }
    }
    let Ok(bytes) = serde_json::to_vec_pretty(&dst) else { return false };
    let tmp = profile_root.join("clientsettings.json.lhtmp");
    if std::fs::create_dir_all(profile_root).is_err() || std::fs::write(&tmp, bytes).is_err() {
        return false;
    }
    std::fs::rename(&tmp, &to).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn write(dir: &Path, v: serde_json::Value) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("clientsettings.json"), format!("\u{feff}{v}")).unwrap();
    }

    fn read(dir: &Path) -> serde_json::Value {
        read_settings(&dir.join("clientsettings.json")).unwrap()
    }

    #[test]
    fn shares_login_into_empty_profile() {
        let tmp = tempfile::tempdir().unwrap();
        let (main, prof) = (tmp.path().join("main"), tmp.path().join("prof"));
        write(&main, json!({"stringSettings": {"sessionkey": "k", "playeruid": "u", "playername": "Fox", "defaultFontName": "x"}, "intSettings": {"gameWindowMode": 1}}));
        write(&prof, json!({"stringSettings": {"sessionkey": "", "defaultFontName": "mine"}, "intSettings": {"gameWindowMode": 3}}));
        assert!(share_login(&main, &prof));
        let v = read(&prof);
        assert_eq!(v["stringSettings"]["sessionkey"], "k");
        assert_eq!(v["stringSettings"]["playername"], "Fox");
        // Своё в профиле остаётся своим
        assert_eq!(v["stringSettings"]["defaultFontName"], "mine");
        assert_eq!(v["intSettings"]["gameWindowMode"], 3);
        // Вход уже есть — второй раз не трогаем
        assert!(!share_login(&main, &prof));
    }

    #[test]
    fn new_profile_takes_main_settings_and_nothing_without_login() {
        let tmp = tempfile::tempdir().unwrap();
        let (main, prof) = (tmp.path().join("main"), tmp.path().join("prof"));
        write(&main, json!({"stringSettings": {"sessionkey": ""}}));
        assert!(!share_login(&main, &prof));
        assert!(!prof.join("clientsettings.json").exists());
        write(&main, json!({"stringSettings": {"sessionkey": "k"}, "intSettings": {"gameWindowMode": 1}}));
        assert!(share_login(&main, &prof));
        assert_eq!(read(&prof)["intSettings"]["gameWindowMode"], 1);
    }
}
