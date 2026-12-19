//! Игровая сессия: что лаунчер включает, пока идёт игра, и что возвращает после.
//!
//! - **Питание.** На время игры — схема «Высокая производительность», после — та, что была.
//!   Прежняя схема записана в launcher.json (`powerRestore`), так что даже если лаунчер
//!   закрыли посреди игры, при следующем запуске он вернёт всё как было.
//! - **Точный таймер.** Пока идёт игра, системный таймер тикает раз в 0,5 мс вместо 15,6 —
//!   кадры ровнее, меньше микрорывков. В Windows 11 это действует на другие программы только
//!   с ключом реестра `GlobalTimerResolutionRequests` (и после перезагрузки); в Windows 10
//!   начиная с версии 2004 так нельзя вовсе — честно об этом говорим.
//! - **Кеш игры.** Перед запуском, если моды поменялись или кеш разросся больше 2 ГБ, папка
//!   `Cache` профиля очищается (игра пересоберёт её сама); старые логи — старше 30 дней — тоже.
//! - **Вылет.** Если после закрытия игры в `Logs` появился свежий crash-лог — сообщаем
//!   интерфейсу, и игрок одной кнопкой собирает отчёт.

use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::modpack::Profile;

const CACHE_LIMIT: u64 = 2 << 30;
const LOG_DAYS: u64 = 30;
const LOG_TAIL: u64 = 4 << 20;
/// 0,5 мс в единицах по 100 нс
const TIMER_100NS: u32 = 5000;

#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Boost {
    pub power: bool,
    pub timer: bool,
    pub clean_cache: bool,
}

impl Default for Boost {
    fn default() -> Self {
        Self { power: true, timer: true, clean_cache: true }
    }
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TimerState {
    /// Работает на игру
    Works,
    /// Ключ в реестре записан, нужна перезагрузка
    NeedsReboot,
    /// В этой версии Windows лаунчер не может ускорить таймер для игры
    Unsupported,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Crash {
    /// Когда игра вылетела, unix-секунды
    pub at: u64,
    /// Первая строка ошибки из лога — для подсказки
    pub reason: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SessionStatus {
    pub boost: Boost,
    /// Схема питания сейчас «Высокая производительность»
    pub power_active: bool,
    /// Схему не получилось включить (на ноутбуках её иногда нет)
    pub power_missing: bool,
    pub timer: TimerState,
    /// Текущий шаг системного таймера, мс
    pub timer_ms: f32,
    pub cache_mb: u64,
    pub last_crash: Option<Crash>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ReportResult {
    pub path: String,
    /// Отправлен на сервер (иначе — сохранён и показан в папке)
    pub sent: bool,
}

struct Live {
    boost: Boost,
    power_prev: Option<String>,
    power_missing: bool,
    timer_on: bool,
    started: Option<SystemTime>,
    last_crash: Option<Crash>,
}

static LIVE: Mutex<Live> = Mutex::new(Live {
    boost: Boost { power: true, timer: true, clean_cache: true },
    power_prev: None,
    power_missing: false,
    timer_on: false,
    started: None,
    last_crash: None,
});

fn now_s() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

// ---------- настройки ----------

pub fn load(profile: &Profile) {
    let cfg = crate::config::read(profile);
    if let Some(b) = cfg.get("boost").cloned().and_then(|b| serde_json::from_value(b).ok()) {
        LIVE.lock().unwrap().boost = b;
    }
    // Лаунчер закрыли посреди игры — вернуть схему питания
    if crate::memory::game_pid().is_none() {
        if let Some(prev) = cfg.get("powerRestore").and_then(|v| v.as_str()) {
            sys::set_scheme(prev);
            let _ = crate::config::update(profile, |c| {
                c.as_object_mut().map(|o| o.remove("powerRestore"));
            });
        }
    }
    if LIVE.lock().unwrap().boost.timer {
        prepare_timer(profile);
    }
}

pub fn set_boost(profile: &Profile, b: Boost) -> Result<(), String> {
    LIVE.lock().unwrap().boost = b;
    if b.timer {
        prepare_timer(profile);
    }
    crate::config::update(profile, |cfg| cfg["boost"] = serde_json::json!(b))
}

pub fn status(profile: &Profile) -> SessionStatus {
    let live = LIVE.lock().unwrap();
    SessionStatus {
        boost: live.boost,
        power_active: sys::active_scheme().is_some_and(|g| g.eq_ignore_ascii_case(sys::HIGH_PERFORMANCE)),
        power_missing: live.power_missing,
        timer: timer_state(profile),
        timer_ms: sys::timer_now() as f32 / 10_000.0,
        cache_mb: dir_size(&profile.root.join("Cache")) >> 20,
        last_crash: live.last_crash.clone(),
    }
}

// ---------- таймер ----------

/// На Windows 11 таймер, который просит лаунчер, действует на игру только с этим ключом.
const KERNEL_KEY: &str = "SYSTEM\\CurrentControlSet\\Control\\Session Manager\\kernel";
const GLOBAL_TIMER: &str = "GlobalTimerResolutionRequests";

fn timer_state(profile: &Profile) -> TimerState {
    let build = sys::windows_build();
    if build < 19041 {
        return TimerState::Works;
    }
    if build < 22000 {
        return TimerState::Unsupported;
    }
    if sys::reg_dword(KERNEL_KEY, GLOBAL_TIMER) != Some(1) {
        return TimerState::NeedsReboot;
    }
    // Ключ записали мы — работает только после перезагрузки
    let set_at = crate::config::read(profile).get("timerKeySetAt").and_then(|v| v.as_u64());
    let boot_at = now_s().saturating_sub(sys::uptime_s());
    match set_at {
        Some(t) if t > boot_at => TimerState::NeedsReboot,
        _ => TimerState::Works,
    }
}

/// Записать ключ реестра (Windows 11), если его ещё нет. Нужны права администратора.
fn prepare_timer(profile: &Profile) {
    if sys::windows_build() >= 22000 && sys::reg_dword(KERNEL_KEY, GLOBAL_TIMER) != Some(1) && sys::set_reg_dword(KERNEL_KEY, GLOBAL_TIMER, 1) {
        let _ = crate::config::update(profile, |cfg| cfg["timerKeySetAt"] = serde_json::json!(now_s()));
    }
}

// ---------- начало и конец игры (зовёт присмотр за игрой) ----------

pub fn on_start(profile: &Profile) {
    let mut live = LIVE.lock().unwrap();
    live.started = Some(SystemTime::now());
    if live.boost.power {
        let prev = sys::active_scheme();
        if prev.as_deref().is_some_and(|p| !p.eq_ignore_ascii_case(sys::HIGH_PERFORMANCE)) {
            if sys::set_scheme(sys::HIGH_PERFORMANCE) {
                live.power_missing = false;
                live.power_prev = prev.clone();
                let _ = crate::config::update(profile, |cfg| cfg["powerRestore"] = serde_json::json!(prev));
            } else {
                live.power_missing = true;
            }
        }
    }
    if live.boost.timer && timer_state(profile) != TimerState::Unsupported {
        live.timer_on = sys::set_timer(true);
    }
}

/// Игра закрылась: вернуть питание и таймер; если был вылет — вернуть его.
pub fn on_stop(profile: &Profile) -> Option<Crash> {
    let mut live = LIVE.lock().unwrap();
    if let Some(prev) = live.power_prev.take() {
        sys::set_scheme(&prev);
        let _ = crate::config::update(profile, |cfg| {
            cfg.as_object_mut().map(|o| o.remove("powerRestore"));
        });
    }
    if live.timer_on {
        sys::set_timer(false);
        live.timer_on = false;
    }
    let started = live.started.take()?;
    let log = crash_log(profile)?;
    let mtime = fs::metadata(&log).and_then(|m| m.modified()).ok()?;
    if mtime + Duration::from_secs(5) < started {
        return None;
    }
    let crash = Crash {
        at: mtime.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()),
        reason: first_error_line(&log),
    };
    live.last_crash = Some(crash.clone());
    Some(crash)
}

pub fn forget_crash() {
    LIVE.lock().unwrap().last_crash = None;
}

// ---------- кеш и логи ----------

fn dir_size(path: &Path) -> u64 {
    let Ok(rd) = fs::read_dir(path) else { return 0 };
    rd.flatten()
        .map(|e| match e.metadata() {
            Ok(m) if m.is_dir() => dir_size(&e.path()),
            Ok(m) => m.len(),
            Err(_) => 0,
        })
        .sum()
}

/// Отпечаток папки Mods: поменялись моды — кеш игры пора пересобрать.
fn mods_stamp(profile: &Profile) -> String {
    let mut items: Vec<String> = fs::read_dir(&profile.mods)
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let m = e.metadata().ok()?;
                    let t = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs();
                    Some(format!("{}:{}:{t}", e.file_name().to_string_lossy().to_lowercase(), m.len()))
                })
                .collect()
        })
        .unwrap_or_default();
    items.sort();
    blake3::hash(items.join("\n").as_bytes()).to_hex()[..16].to_string()
}

/// Очистить кеш игры. Только когда игра закрыта. Возвращает, сколько МБ освободили.
pub fn clean_cache(profile: &Profile) -> Result<u64, String> {
    if crate::memory::game_pid().is_some() {
        return Err("Закройте игру — кеш можно чистить, только пока она не запущена".into());
    }
    wipe_cache(profile)
}

/// Сама очистка, без проверки игры: перед запуском её проверяет `game::launch`.
fn wipe_cache(profile: &Profile) -> Result<u64, String> {
    let dir = profile.root.join("Cache");
    let size = dir_size(&dir);
    if dir.exists() {
        fs::remove_dir_all(&dir).map_err(|e| format!("Не получилось очистить кеш: {e}"))?;
    }
    Ok(size >> 20)
}

fn clean_old_logs(dir: &Path) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    let limit = SystemTime::now() - Duration::from_secs(LOG_DAYS * 86_400);
    for e in rd.flatten() {
        let Ok(m) = e.metadata() else { continue };
        if m.is_dir() {
            clean_old_logs(&e.path());
        } else if m.modified().is_ok_and(|t| t < limit) {
            let _ = fs::remove_file(e.path());
        }
    }
}

/// Перед запуском: моды поменялись или кеш больше 2 ГБ — чистим; старые логи — тоже.
pub fn before_launch(profile: &Profile) {
    if !LIVE.lock().unwrap().boost.clean_cache {
        return;
    }
    let stamp = mods_stamp(profile);
    let cfg = crate::config::read(profile);
    let changed = cfg.get("modsStamp").and_then(|v| v.as_str()) != Some(stamp.as_str());
    if changed || dir_size(&profile.root.join("Cache")) > CACHE_LIMIT {
        let _ = wipe_cache(profile);
    }
    clean_old_logs(&profile.root.join("Logs"));
    let _ = crate::config::update(profile, |c| c["modsStamp"] = serde_json::json!(stamp));
}

// ---------- отчёт о вылете ----------

fn find_log(profile: &Profile, stem: &str) -> Option<PathBuf> {
    ["txt", "log"]
        .iter()
        .map(|ext| profile.root.join("Logs").join(format!("{stem}.{ext}")))
        .filter(|p| p.is_file())
        .max_by_key(|p| fs::metadata(p).and_then(|m| m.modified()).ok())
}

fn crash_log(profile: &Profile) -> Option<PathBuf> {
    find_log(profile, "client-crash")
}

fn first_error_line(path: &Path) -> Option<String> {
    let mut text = String::new();
    fs::File::open(path).ok()?.take(64 * 1024).read_to_string(&mut text).ok()?;
    text.lines()
        .map(str::trim)
        .find(|l| l.contains("Exception") || l.contains("Error"))
        .map(|l| l.chars().take(200).collect())
}

/// Хвост файла — логи бывают большими, нам нужен конец.
fn tail(path: &Path, limit: u64) -> std::io::Result<Vec<u8>> {
    let mut f = fs::File::open(path)?;
    let len = f.metadata()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(limit)))?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf)?;
    Ok(buf)
}

/// Собрать отчёт: логи игры, список модов, версия Windows и памяти, настройки лаунчера.
/// Если в launcher.json задан `reportUrl` — отправить туда, иначе показать файл в папке.
pub fn report(profile: &Profile, mods: &[crate::models::ModEntry], send: bool) -> Result<ReportResult, String> {
    let dir = profile.root.join("Reports");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("report-{}.zip", now_s()));
    let mut zip = zip::ZipWriter::new(fs::File::create(&path).map_err(|e| e.to_string())?);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    for stem in ["client-crash", "client-main", "client-debug"] {
        if let Some(p) = find_log(profile, stem) {
            if let Ok(data) = tail(&p, LOG_TAIL) {
                let name = p.file_name().unwrap().to_string_lossy().into_owned();
                zip.start_file(format!("Logs/{name}"), opts).map_err(|e| e.to_string())?;
                zip.write_all(&data).map_err(|e| e.to_string())?;
            }
        }
    }

    let (total_mb, avail_mb, load) = crate::memory::totals();
    let mut info = String::new();
    info += &format!("Лаунчер: {}\n", env!("CARGO_PKG_VERSION"));
    info += &format!("Windows: сборка {}\n", sys::windows_build());
    info += &format!("Память: {total_mb} МБ, свободно {avail_mb} МБ, занято {load}%\n");
    if let Some(g) = crate::game::detect() {
        info += &format!("Игра: {} ({})\n", g.version.as_deref().unwrap_or("версия неизвестна"), g.path);
    }
    info += &format!("Приоритет: {:?}\n", crate::priority::get());
    info += &format!("Ускорение: {:?}\n", LIVE.lock().unwrap().boost);
    info += "\nМоды:\n";
    for m in mods {
        info += &format!("  [{:?}/{:?}] {} {} ({})\n", m.kind, m.state, m.title, m.version, m.file);
    }
    zip.start_file("launcher.txt", opts).map_err(|e| e.to_string())?;
    zip.write_all(info.as_bytes()).map_err(|e| e.to_string())?;
    zip.finish().map_err(|e| e.to_string())?;

    let shown = path.to_string_lossy().into_owned();
    let url = crate::config::read(profile).get("reportUrl").and_then(|v| v.as_str()).map(str::to_string);
    if let (true, Some(url)) = (send, url.filter(|u| !u.trim().is_empty())) {
        let body = fs::read(&path).map_err(|e| e.to_string())?;
        let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(60))).build().into();
        agent
            .post(&url)
            .header("Content-Type", "application/zip")
            .send(&body[..])
            .map_err(|_| "Не получилось отправить отчёт. Файл сохранён — его можно прислать вручную".to_string())?;
        return Ok(ReportResult { path: shown, sent: true });
    }
    #[cfg(not(test))]
    let _ = std::process::Command::new("explorer").arg(format!("/select,{shown}")).spawn();
    Ok(ReportResult { path: shown, sent: false })
}

// ---------- Windows ----------

#[cfg(windows)]
mod sys {
    use std::ffi::c_void;
    use std::mem::zeroed;

    use windows_sys::core::GUID;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::System::Power::{PowerGetActiveScheme, PowerSetActiveScheme};
    use windows_sys::Win32::System::Registry::{RegGetValueW, RegSetKeyValueW, HKEY_LOCAL_MACHINE, REG_DWORD, RRF_RT_REG_DWORD};
    use windows_sys::Win32::System::SystemInformation::{GetTickCount64, OSVERSIONINFOW};

    pub const HIGH_PERFORMANCE: &str = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";

    unsafe extern "system" {
        fn NtSetTimerResolution(desired: u32, set: u8, current: *mut u32) -> i32;
        fn NtQueryTimerResolution(min: *mut u32, max: *mut u32, current: *mut u32) -> i32;
        fn RtlGetVersion(info: *mut OSVERSIONINFOW) -> i32;
    }

    fn guid_str(g: &GUID) -> String {
        let d = g.data4;
        format!(
            "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
            g.data1, g.data2, g.data3, d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]
        )
    }

    fn parse_guid(s: &str) -> Option<GUID> {
        let h: String = s.chars().filter(|c| c.is_ascii_hexdigit()).collect();
        if h.len() != 32 {
            return None;
        }
        let n = u128::from_str_radix(&h, 16).ok()?;
        Some(GUID::from_u128(n))
    }

    pub fn active_scheme() -> Option<String> {
        unsafe {
            let mut p: *mut GUID = std::ptr::null_mut();
            if PowerGetActiveScheme(std::ptr::null_mut(), &mut p) != 0 || p.is_null() {
                return None;
            }
            let s = guid_str(&*p);
            LocalFree(p as *mut c_void);
            Some(s)
        }
    }

    pub fn set_scheme(guid: &str) -> bool {
        parse_guid(guid).is_some_and(|g| unsafe { PowerSetActiveScheme(std::ptr::null_mut(), &g) } == 0)
    }

    pub fn set_timer(on: bool) -> bool {
        let mut cur = 0u32;
        unsafe { NtSetTimerResolution(super::TIMER_100NS, on as u8, &mut cur) >= 0 }
    }

    pub fn timer_now() -> u32 {
        let (mut a, mut b, mut c) = (0u32, 0u32, 0u32);
        unsafe { NtQueryTimerResolution(&mut a, &mut b, &mut c) };
        c
    }

    pub fn windows_build() -> u32 {
        unsafe {
            let mut v: OSVERSIONINFOW = zeroed();
            v.dwOSVersionInfoSize = size_of::<OSVERSIONINFOW>() as u32;
            RtlGetVersion(&mut v);
            v.dwBuildNumber
        }
    }

    pub fn uptime_s() -> u64 {
        unsafe { GetTickCount64() / 1000 }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    pub fn reg_dword(key: &str, name: &str) -> Option<u32> {
        let (k, n) = (wide(key), wide(name));
        let mut val = 0u32;
        let mut len = 4u32;
        let rc = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                k.as_ptr(),
                n.as_ptr(),
                RRF_RT_REG_DWORD,
                std::ptr::null_mut(),
                &mut val as *mut u32 as *mut c_void,
                &mut len,
            )
        };
        (rc == 0).then_some(val)
    }

    pub fn set_reg_dword(key: &str, name: &str, value: u32) -> bool {
        let (k, n) = (wide(key), wide(name));
        unsafe {
            RegSetKeyValueW(HKEY_LOCAL_MACHINE, k.as_ptr(), n.as_ptr(), REG_DWORD, &value as *const u32 as *const c_void, 4) == 0
        }
    }
}

#[cfg(not(windows))]
mod sys {
    pub const HIGH_PERFORMANCE: &str = "";
    pub fn active_scheme() -> Option<String> {
        None
    }
    pub fn set_scheme(_: &str) -> bool {
        false
    }
    pub fn set_timer(_: bool) -> bool {
        false
    }
    pub fn timer_now() -> u32 {
        0
    }
    pub fn windows_build() -> u32 {
        0
    }
    pub fn uptime_s() -> u64 {
        0
    }
    pub fn reg_dword(_: &str, _: &str) -> Option<u32> {
        None
    }
    pub fn set_reg_dword(_: &str, _: &str, _: u32) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_cleaned_when_mods_change() {
        let tmp = tempfile::tempdir().unwrap();
        let p = Profile::at(tmp.path());
        fs::create_dir_all(p.root.join("Cache/sub")).unwrap();
        fs::write(p.root.join("Cache/sub/a.bin"), vec![0u8; 1 << 20]).unwrap();
        fs::create_dir_all(&p.mods).unwrap();
        fs::write(p.mods.join("m.zip"), b"1").unwrap();

        before_launch(&p);
        assert!(!p.root.join("Cache").exists(), "первый запуск: отпечатка нет — чистим");

        fs::create_dir_all(p.root.join("Cache")).unwrap();
        fs::write(p.root.join("Cache/b.bin"), b"x").unwrap();
        before_launch(&p);
        assert!(p.root.join("Cache/b.bin").exists(), "моды те же — кеш не трогаем");

        fs::write(p.mods.join("n.zip"), b"2").unwrap();
        before_launch(&p);
        assert!(!p.root.join("Cache").exists(), "моды поменялись — кеш пересобрать");
    }

    #[test]
    fn crash_detected_and_report_built() {
        let tmp = tempfile::tempdir().unwrap();
        let p = Profile::at(tmp.path());
        LIVE.lock().unwrap().started = Some(SystemTime::now());
        assert!(on_stop(&p).is_none(), "нет crash-лога — нет вылета");

        LIVE.lock().unwrap().started = Some(SystemTime::now());
        fs::create_dir_all(p.root.join("Logs")).unwrap();
        fs::write(p.root.join("Logs/client-crash.txt"), "Game crashed\nSystem.NullReferenceException: boom\n").unwrap();
        fs::write(p.root.join("Logs/client-main.txt"), "hello").unwrap();
        let c = on_stop(&p).expect("вылет");
        assert!(c.reason.unwrap().contains("NullReferenceException"));

        let r = report(&p, &[], false).unwrap();
        let mut z = zip::ZipArchive::new(fs::File::open(&r.path).unwrap()).unwrap();
        let names: Vec<String> = (0..z.len()).map(|i| z.by_index(i).unwrap().name().unwrap().to_string()).collect();
        assert!(names.contains(&"Logs/client-crash.txt".to_string()) && names.contains(&"launcher.txt".to_string()), "{names:?}");
    }

    #[cfg(windows)]
    #[test]
    fn reads_windows_state() {
        assert!(sys::windows_build() > 10000);
        assert!(sys::active_scheme().is_some_and(|g| g.len() == 36));
        assert!(sys::timer_now() > 0);
    }
}
