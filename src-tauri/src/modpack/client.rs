//! Моды, которые игрок поставил сам: включить, выключить, добавить, убрать в корзину.
//! Выключенный мод переезжает в `ModsDisabled` — игра его не видит, но он не потерян.

use std::fs;
use std::path::{Path, PathBuf};

use super::local::{self, Profile, State};
use super::manifest::safe_file_name;

const EXTS: [&str; 3] = ["zip", "dll", "cs"];

fn check_name(file: &str) -> Result<(), String> {
    if safe_file_name(file) { Ok(()) } else { Err(format!("Странное имя файла: {file}")) }
}

/// Мод сборки игрок руками не двигает — им управляет лаунчер.
fn check_own(profile: &Profile, file: &str) -> Result<(), String> {
    let state = State::load(profile);
    if state.installed.keys().any(|k| k.eq_ignore_ascii_case(file)) {
        return Err("Это мод сервера — им управляет лаунчер".into());
    }
    Ok(())
}

/// Кто в Mods уже даёт игре мод с таким modid: `(файл, мод сервера?)`. `skip` — сам файл.
fn holder(profile: &Profile, id: &str, skip: &str) -> Option<(String, bool)> {
    if id.is_empty() {
        return None;
    }
    let state = State::load(profile);
    let items = local::scan(&profile.mods).ok()?;
    items.into_iter().filter(|it| !it.name.eq_ignore_ascii_case(skip)).find_map(|it| {
        let server = state.installed.iter().find(|(k, _)| k.eq_ignore_ascii_case(&it.name)).map(|(_, v)| v.id.clone());
        let theirs = server.clone().filter(|s| !s.is_empty()).or_else(|| local::modinfo(&profile.mods.join(&it.name)).map(|m| m.0))?;
        theirs.eq_ignore_ascii_case(id).then(|| (it.name, server.is_some()))
    })
}

fn modid(path: &Path) -> String {
    local::modinfo(path).map(|m| m.0).unwrap_or_default()
}

pub fn set_enabled(profile: &Profile, file: &str, enabled: bool) -> Result<(), String> {
    check_name(file)?;
    check_own(profile, file)?;
    if enabled {
        // Второй экземпляр одного мода игра загрузит рядом с первым — не даём
        match holder(profile, &modid(&profile.disabled.join(file)), file) {
            Some((_, true)) => return Err("Этот мод уже ставит сервер — вторая копия только помешает".into()),
            Some((other, false)) => return Err(format!("У вас уже включена другая версия этого мода ({other}). Сначала выключите её")),
            None => {}
        }
    }
    let (from, to) = if enabled { (&profile.disabled, &profile.mods) } else { (&profile.mods, &profile.disabled) };
    let src = from.join(file);
    let dst = to.join(file);
    if !src.exists() {
        return Err(format!("Не нашли {file} — возможно, его уже убрали"));
    }
    if dst.exists() {
        return Err(format!("{file} уже лежит в соседней папке — уберите одну из копий"));
    }
    fs::create_dir_all(to).map_err(|e| e.to_string())?;
    fs::rename(&src, &dst).map_err(|e| format!("Не получилось переложить {file}: {e}"))
}

/// Удалить в корзину: если передумаете — достанете оттуда.
pub fn remove(profile: &Profile, file: &str) -> Result<(), String> {
    check_name(file)?;
    check_own(profile, file)?;
    let path = [&profile.mods, &profile.disabled]
        .into_iter()
        .map(|d| d.join(file))
        .find(|p| p.exists())
        .ok_or_else(|| format!("Не нашли {file}"))?;
    to_recycle_bin(&path)
}

/// Скопировать выбранные файлы модов в папку Mods. Возвращает, сколько добавили.
pub fn add(profile: &Profile, paths: &[String]) -> Result<usize, String> {
    fs::create_dir_all(&profile.mods).map_err(|e| e.to_string())?;
    let mut added = 0;
    for p in paths {
        let src = PathBuf::from(p);
        let name = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let ext = src.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
        if !EXTS.contains(&ext.as_str()) {
            return Err(format!("{name}: это не мод — подходят файлы .zip, .dll и .cs"));
        }
        check_name(&name)?;
        check_own(profile, &name)?;
        if profile.mods.join(&name).exists() || profile.disabled.join(&name).exists() {
            return Err(format!("{name} уже есть среди ваших модов"));
        }
        match holder(profile, &modid(&src), &name) {
            Some((_, true)) => return Err(format!("{name}: этот мод уже ставит сервер, свою копию добавлять не нужно")),
            // Новая версия своего мода: старую — в выключенные, не в корзину
            Some((old, false)) => {
                fs::create_dir_all(&profile.disabled).map_err(|e| e.to_string())?;
                let to = profile.disabled.join(local::free_name(&profile.disabled, &old));
                fs::rename(profile.mods.join(&old), to).map_err(|e| format!("Не получилось убрать старую версию {old}: {e}"))?;
            }
            None => {}
        }
        fs::copy(&src, profile.mods.join(&name)).map_err(|e| format!("Не получилось скопировать {name}: {e}"))?;
        added += 1;
    }
    Ok(added)
}

#[cfg(windows)]
fn to_recycle_bin(path: &Path) -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::{
        SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE, SHFILEOPSTRUCTW,
    };
    // Путь должен кончаться двумя нулями
    let wide: Vec<u16> = path.as_os_str().to_string_lossy().encode_utf16().chain([0, 0]).collect();
    let mut op: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
    op.wFunc = FO_DELETE as _;
    op.pFrom = wide.as_ptr();
    op.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI) as _;
    let rc = unsafe { SHFileOperationW(&mut op) };
    if rc == 0 && op.fAnyOperationsAborted == 0 {
        Ok(())
    } else {
        Err(format!("Не получилось убрать в корзину (код {rc})"))
    }
}

#[cfg(not(windows))]
fn to_recycle_bin(path: &Path) -> Result<(), String> {
    if path.is_dir() { fs::remove_dir_all(path) } else { fs::remove_file(path) }.map_err(|e| e.to_string())
}
