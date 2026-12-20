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
        let taken = crate::config::read(profile).get("gameSettingsTaken").and_then(|v| v.as_bool()) == Some(true);
        if !taken && take_game_settings(&main, &profile.root) {
            log::info!("настройки обычной игры перенесены в профиль");
            let _ = crate::config::update(profile, |c| c["gameSettingsTaken"] = serde_json::json!(true));
        }
        share_login(&main, &profile.root);
    }
    let parked = crate::modpack::park_duplicates(profile)?;
    if !parked.is_empty() {
        log::warn!("вторые копии модов убраны в ModsDisabled: {}", parked.join(", "));
    }
    own_mod_paths(&profile.root);
    let dir = PathBuf::from(&game.path);
    let mut cmd = std::process::Command::new(dir.join(EXE));
    cmd.current_dir(&dir).arg("--dataPath").arg(&profile.root);
    let address = crate::realm::address(profile);
    cmd.arg("--connect").arg(&address);
    // Сервер с паролем: без него игра отвечает «Invalid password»
    if let Some(pw) = server_password(profile, &address) {
        cmd.arg("--pw").arg(pw);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(crate::priority::creation_flag(crate::priority::get()));
    }
    let child = cmd.spawn().map_err(|e| format!("Vintage Story не запустилась: {e}"))?;
    Ok(child.id())
}

/// Один раз на профиль: настройки обычной игры (графика, управление, звук, сохранённые сервера)
/// переезжают в профиль сервера, иначе там всё по умолчанию. Вход в профиле, если он есть,
/// и выключенные в профиле моды остаются свои. Прежний файл профиля — `clientsettings.before-launcher.json`.
/// Настройки модов (`ModConfig`) — только тех файлов, которых в профиле ещё нет.
pub fn take_game_settings(main: &Path, profile_root: &Path) -> bool {
    let Some(mut v) = read_settings(&main.join("clientsettings.json")) else { return false };
    let to = profile_root.join("clientsettings.json");
    if let Some(old) = read_settings(&to) {
        if has_login(&old) {
            for k in LOGIN_KEYS {
                if let Some(x) = old.pointer(&format!("/stringSettings/{k}")) {
                    v["stringSettings"][k] = x.clone();
                }
            }
        }
        v["stringListSettings"]["disabledMods"] =
            old.pointer("/stringListSettings/disabledMods").cloned().unwrap_or_else(|| serde_json::json!([]));
        let _ = std::fs::copy(&to, profile_root.join("clientsettings.before-launcher.json"));
    } else if v.get("stringListSettings").is_some_and(|s| s.is_object()) {
        v["stringListSettings"]["disabledMods"] = serde_json::json!([]);
    }
    let Ok(bytes) = serde_json::to_vec_pretty(&v) else { return false };
    let tmp = profile_root.join("clientsettings.json.lhtmp");
    if std::fs::create_dir_all(profile_root).is_err() || std::fs::write(&tmp, bytes).is_err() || std::fs::rename(&tmp, &to).is_err() {
        return false;
    }
    copy_missing(&main.join("ModConfig"), &profile_root.join("ModConfig"));
    true
}

fn copy_missing(from: &Path, to: &Path) {
    let Ok(rd) = std::fs::read_dir(from) else { return };
    for e in rd.flatten() {
        let (src, dst) = (e.path(), to.join(e.file_name()));
        if src.is_dir() {
            copy_missing(&src, &dst);
        } else if !dst.exists() && std::fs::create_dir_all(to).is_ok() {
            let _ = std::fs::copy(&src, &dst);
        }
    }
}

/// Игра ищет моды по `modPaths` из clientsettings.json, а не по `--dataPath`. Настройки,
/// перенесённые из обычной игры, указывают на `VintagestoryData\Mods` — там чужой набор,
/// и моды сервера из профиля игра не видит. Оставляем встроенную `Mods` и папку профиля.
pub fn own_mod_paths(profile_root: &Path) -> bool {
    let file = profile_root.join("clientsettings.json");
    let Some(mut v) = read_settings(&file) else { return false };
    let own = profile_root.join("Mods").to_string_lossy().into_owned();
    let want = serde_json::json!(["Mods", own]);
    if v.pointer("/stringListSettings/modPaths") == Some(&want) {
        return false;
    }
    if !v.get("stringListSettings").is_some_and(|s| s.is_object()) {
        v["stringListSettings"] = serde_json::json!({});
    }
    v["stringListSettings"]["modPaths"] = want;
    let Ok(bytes) = serde_json::to_vec_pretty(&v) else { return false };
    let tmp = profile_root.join("clientsettings.json.lhtmp");
    std::fs::write(&tmp, bytes).is_ok() && std::fs::rename(&tmp, &file).is_ok()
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

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Ready {
    /// Пароль сервера известен (launcher.json или сохранён в игре)
    pub password: bool,
    /// В Vintage Story уже входили (в профиле или в обычной игре)
    pub vs_login: bool,
}

pub fn ready(profile: &crate::modpack::Profile) -> Ready {
    let address = crate::realm::address(profile);
    let mut dirs = vec![profile.root.clone()];
    dirs.extend(main_data_dir());
    let vs_login = dirs.iter().any(|d| read_settings(&d.join("clientsettings.json")).is_some_and(|v| has_login(&v)));
    Ready { password: server_password(profile, &address).is_some(), vs_login }
}

/// `play.lasthearth.ru:42420` и `PLAY.lasthearth.ru` — один сервер.
fn same_host(a: &str, b: &str) -> bool {
    let norm = |s: &str| {
        let s = s.trim().to_ascii_lowercase();
        s.strip_suffix(":42420").map(str::to_string).unwrap_or(s)
    };
    norm(a) == norm(b)
}

/// Сохранённые в игре сервера: строки «имя,адрес,пароль» в `stringListSettings.multiplayerservers`.
fn saved_servers(v: &serde_json::Value) -> Vec<String> {
    v.pointer("/stringListSettings/multiplayerservers")
        .and_then(|l| l.as_array())
        .map(|l| l.iter().filter_map(|e| e.as_str().map(str::to_string)).collect())
        .unwrap_or_default()
}

fn password_in(entries: &[String], address: &str) -> Option<String> {
    entries.iter().find_map(|e| {
        let parts: Vec<&str> = e.split(',').collect();
        (parts.len() >= 3 && same_host(parts[1], address)).then(|| parts[2].to_string()).filter(|p| !p.is_empty())
    })
}

/// Пароль сервера: `serverPassword` в launcher.json, иначе тот, что игрок уже сохранил в игре —
/// в профиле сервера или в обычной Vintage Story. В лаунчере и в репозитории пароля нет.
pub fn server_password(profile: &crate::modpack::Profile, address: &str) -> Option<String> {
    let cfg = crate::config::read(profile);
    if let Some(pw) = cfg.get("serverPassword").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
        return Some(pw.to_string());
    }
    let mut dirs = vec![profile.root.clone()];
    dirs.extend(main_data_dir());
    let found = dirs.iter().find_map(|d| {
        read_settings(&d.join("clientsettings.json")).and_then(|v| password_in(&saved_servers(&v), address))
    });
    if found.is_none() {
        log::warn!("пароль сервера {address} не нашли ни в launcher.json, ни в сохранённых серверах игры");
    }
    found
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
    fn game_settings_move_into_profile_once() {
        let tmp = tempfile::tempdir().unwrap();
        let (main, prof) = (tmp.path().join("main"), tmp.path().join("prof"));
        write(&main, json!({"intSettings": {"viewDistance": 512}, "stringSettings": {"sessionkey": "main", "playername": "m"},
            "stringListSettings": {"disabledMods": ["lhinsignia@1.1.1"], "modPaths": ["Mods", "x"]}}));
        std::fs::create_dir_all(main.join("ModConfig/sub")).unwrap();
        std::fs::write(main.join("ModConfig/a.json"), "main").unwrap();
        std::fs::write(main.join("ModConfig/sub/b.json"), "main").unwrap();
        write(&prof, json!({"intSettings": {"viewDistance": 128}, "stringSettings": {"sessionkey": "prof", "playername": "p"},
            "stringListSettings": {"disabledMods": []}}));
        std::fs::create_dir_all(prof.join("ModConfig")).unwrap();
        std::fs::write(prof.join("ModConfig/a.json"), "prof").unwrap();
        assert!(take_game_settings(&main, &prof));
        let v = read(&prof);
        assert_eq!(v["intSettings"]["viewDistance"], 512);
        assert_eq!(v["stringSettings"]["sessionkey"], "prof", "вход профиля остаётся");
        assert_eq!(v["stringListSettings"]["disabledMods"], json!([]), "выключенные моды профиля свои");
        assert_eq!(std::fs::read_to_string(prof.join("ModConfig/a.json")).unwrap(), "prof");
        assert_eq!(std::fs::read_to_string(prof.join("ModConfig/sub/b.json")).unwrap(), "main");
        assert_eq!(read(&prof.join("..").join("prof"))["intSettings"]["viewDistance"], 512);
        assert!(prof.join("clientsettings.before-launcher.json").is_file());
        assert!(!take_game_settings(&tmp.path().join("none"), &prof));
    }

    #[test]
    fn profile_reads_only_its_own_mods() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("LastHearth");
        write(&root, json!({"stringListSettings": {"modPaths": ["Mods", "C:\\Users\\x\\AppData\\Roaming\\VintagestoryData\\Mods"], "disabledMods": []}, "stringSettings": {"playername": "x"}}));
        assert!(own_mod_paths(&root));
        let v = read(&root);
        assert_eq!(v["stringListSettings"]["modPaths"], json!(["Mods", root.join("Mods").to_string_lossy()]));
        assert_eq!(v["stringSettings"]["playername"], "x");
        assert!(!own_mod_paths(&root), "уже верно — файл не трогаем");
        assert!(!own_mod_paths(&tmp.path().join("none")), "нет настроек — игра создаст свои, верные");
    }

    #[test]
    fn finds_saved_server_password() {
        let list = vec!["Test,1.2.3.4:42422,".to_string(), "Last Hearth,PLAY.lasthearth.ru:42420,secret".to_string()];
        assert_eq!(password_in(&list, "play.lasthearth.ru").as_deref(), Some("secret"));
        assert_eq!(password_in(&list, "1.2.3.4:42422"), None);
        assert_eq!(password_in(&list, "other.ru"), None);
        let v = json!({"stringListSettings": {"multiplayerservers": list}});
        assert_eq!(saved_servers(&v).len(), 2);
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
