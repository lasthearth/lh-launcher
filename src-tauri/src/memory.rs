//! Освобождение оперативной памяти во время игры (как MemReduct, но само и бережно).
//!
//! - Сжимает рабочие наборы других процессов (права администратора не нужны).
//!   Процесс игры не трогаем никогда — иначе она сама начнёт подтормаживать.
//! - Если лаунчер запущен с правами администратора — ещё сбрасывает изменённые
//!   страницы на диск и чистит резервный список (standby) — то, что даёт ISLC.
//! - Автоматически: только пока запущена игра, свободной памяти мало и с прошлой
//!   очистки прошло не меньше `COOLDOWN`. Раз в `TICK` шлёт в интерфейс событие `memory`.

use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

const TICK: Duration = Duration::from_secs(3);
const COOLDOWN: Duration = Duration::from_secs(120);
const GAME_EXE: &str = "vintagestory.exe";

#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
#[serde(rename_all = "camelCase")]
pub struct MemorySettings {
    /// Чистить само во время игры
    pub auto: bool,
    /// Порог занятой памяти, %
    pub threshold: u32,
}

impl Default for MemorySettings {
    fn default() -> Self {
        Self { auto: true, threshold: 80 }
    }
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct CleanResult {
    /// Насколько выросла доступная память, МБ (может быть 0, если память и так свободна)
    pub freed_mb: u64,
    /// Сколько процессов поджали
    pub trimmed: u32,
    /// Удалось ли почистить кеш (нужны права администратора)
    pub deep: bool,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct MemoryStatus {
    pub total_mb: u64,
    pub avail_mb: u64,
    /// Занято, %
    pub load: u32,
    pub game_running: bool,
    /// Глубокая очистка доступна (лаунчер с правами администратора)
    pub deep_available: bool,
    pub settings: MemorySettings,
    /// Последняя очистка: сколько освободили и сколько секунд назад
    pub last_freed_mb: Option<u64>,
    pub last_ago_s: Option<u64>,
    pub last_auto: bool,
    /// Приоритет, который лаунчер держит у игры
    pub priority: crate::priority::Priority,
}

struct Shared {
    settings: MemorySettings,
    last: Option<(Instant, u64, bool)>,
}

static SHARED: Mutex<Shared> = Mutex::new(Shared { settings: MemorySettings { auto: true, threshold: 80 }, last: None });

pub fn set_settings(s: MemorySettings) {
    SHARED.lock().unwrap().settings = MemorySettings { auto: s.auto, threshold: s.threshold.clamp(50, 95) };
}

pub fn status() -> MemoryStatus {
    let (total_mb, avail_mb, load) = sys::memory();
    let sh = SHARED.lock().unwrap();
    MemoryStatus {
        total_mb,
        avail_mb,
        load,
        game_running: sys::find_process(GAME_EXE).is_some(),
        deep_available: sys::deep_available(),
        settings: sh.settings,
        last_freed_mb: sh.last.map(|l| l.1),
        last_ago_s: sh.last.map(|l| l.0.elapsed().as_secs()),
        last_auto: sh.last.is_some_and(|l| l.2),
        priority: crate::priority::get(),
    }
}

/// (всего МБ, доступно МБ, занято %) — для отчёта о вылете.
pub fn totals() -> (u64, u64, u32) {
    sys::memory()
}

/// pid запущенной игры, если она запущена.
pub fn game_pid() -> Option<u32> {
    sys::find_process(GAME_EXE)
}

/// Очистить сейчас (кнопка). Игру не трогаем.
pub fn clean_now() -> CleanResult {
    run_clean(false)
}

fn run_clean(auto: bool) -> CleanResult {
    let game = sys::find_process(GAME_EXE);
    let (_, before, _) = sys::memory();
    // Сама — бережно (только низкоприоритетный кеш), по кнопке — полностью
    let (trimmed, deep) = sys::clean(game, !auto);
    // Система раскладывает освобождённое не мгновенно
    thread::sleep(Duration::from_millis(300));
    let (_, after, _) = sys::memory();
    let res = CleanResult { freed_mb: after.saturating_sub(before), trimmed, deep };
    SHARED.lock().unwrap().last = Some((Instant::now(), res.freed_mb, auto));
    res
}

/// Фоновый присмотр за памятью.
pub fn start(app: AppHandle) {
    thread::Builder::new()
        .name("lh-memory".into())
        .spawn(move || {
          let profile = crate::modpack::Profile::default_location().ok();
          let mut was_running = false;
          loop {
            let game = game_pid();
            if let Some(pid) = game {
                crate::priority::ensure(pid);
            }
            // Начало и конец игры: питание, таймер, проверка на вылет
            if let Some(profile) = &profile {
                if game.is_some() && !was_running {
                    crate::session::on_start(profile);
                    crate::tray::game_started(&app, profile);
                } else if game.is_none() && was_running {
                    crate::tray::game_stopped(&app, profile);
                    if let Some(crash) = crate::session::on_stop(profile) {
                        let _ = app.emit("game-crashed", crash);
                    }
                }
            }
            was_running = game.is_some();
            let st = status();
            let due = SHARED.lock().unwrap().last.is_none_or(|l| l.0.elapsed() >= COOLDOWN);
            if st.settings.auto && st.game_running && st.load >= st.settings.threshold && due {
                let res = run_clean(true);
                let _ = app.emit("memory-cleaned", res);
            }
            let _ = app.emit("memory", status());
            thread::sleep(TICK);
          }
        })
        .expect("поток памяти");
}

#[cfg(windows)]
mod sys {
    use std::ffi::c_void;
    use std::mem::{size_of, zeroed};

    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, HANDLE, LUID};
    use windows_sys::Win32::Security::{
        AdjustTokenPrivileges, LookupPrivilegeValueW, LUID_AND_ATTRIBUTES, SE_PRIVILEGE_ENABLED, TOKEN_ADJUST_PRIVILEGES,
        TOKEN_PRIVILEGES, TOKEN_QUERY,
    };
    use windows_sys::Win32::System::ProcessStatus::{K32EmptyWorkingSet, K32EnumProcesses};
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
        PROCESS_SET_QUOTA,
    };

    const ERROR_NOT_ALL_ASSIGNED: u32 = 1300;
    const SYSTEM_MEMORY_LIST_INFORMATION: i32 = 80;
    const MEMORY_FLUSH_MODIFIED_LIST: i32 = 3;
    const MEMORY_PURGE_STANDBY_LIST: i32 = 4;
    const MEMORY_PURGE_LOW_PRIORITY_STANDBY_LIST: i32 = 5;

    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtSetSystemInformation(class: i32, info: *mut c_void, len: u32) -> i32;
    }

    /// (всего МБ, доступно МБ, занято %)
    pub fn memory() -> (u64, u64, u32) {
        unsafe {
            let mut m: MEMORYSTATUSEX = zeroed();
            m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
            if GlobalMemoryStatusEx(&mut m) == 0 {
                return (0, 0, 0);
            }
            (m.ullTotalPhys >> 20, m.ullAvailPhys >> 20, m.dwMemoryLoad)
        }
    }

    fn pids() -> Vec<u32> {
        let mut buf = vec![0u32; 2048];
        loop {
            let mut needed = 0u32;
            let bytes = (buf.len() * 4) as u32;
            if unsafe { K32EnumProcesses(buf.as_mut_ptr(), bytes, &mut needed) } == 0 {
                return vec![];
            }
            if needed < bytes {
                buf.truncate(needed as usize / 4);
                return buf;
            }
            buf.resize(buf.len() * 2, 0);
        }
    }

    fn image_name(h: HANDLE) -> Option<String> {
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        if unsafe { QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) } == 0 {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        Some(path.rsplit('\\').next().unwrap_or(&path).to_lowercase())
    }

    pub fn find_process(exe: &str) -> Option<u32> {
        pids().into_iter().filter(|&p| p > 4).find(|&pid| unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return false;
            }
            let hit = image_name(h).is_some_and(|n| n == exe);
            CloseHandle(h);
            hit
        })
    }

    /// Включить привилегию в токене процесса; false — если её нет (нет прав администратора).
    fn enable_privilege(name: &str) -> bool {
        unsafe {
            let mut token: HANDLE = std::ptr::null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token) == 0 {
                return false;
            }
            let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
            let mut luid: LUID = zeroed();
            let mut ok = LookupPrivilegeValueW(std::ptr::null(), wide.as_ptr(), &mut luid) != 0;
            if ok {
                let tp = TOKEN_PRIVILEGES {
                    PrivilegeCount: 1,
                    Privileges: [LUID_AND_ATTRIBUTES { Luid: luid, Attributes: SE_PRIVILEGE_ENABLED }],
                };
                ok = AdjustTokenPrivileges(token, 0, &tp, 0, std::ptr::null_mut(), std::ptr::null_mut()) != 0
                    && GetLastError() != ERROR_NOT_ALL_ASSIGNED;
            }
            CloseHandle(token);
            ok
        }
    }

    pub fn deep_available() -> bool {
        enable_privilege("SeProfileSingleProcessPrivilege")
    }

    fn memory_list(cmd: i32) -> bool {
        let mut c = cmd;
        unsafe { NtSetSystemInformation(SYSTEM_MEMORY_LIST_INFORMATION, &mut c as *mut i32 as *mut c_void, 4) >= 0 }
    }

    /// (сколько процессов поджали, почищен ли кеш)
    pub fn clean(skip: Option<u32>, full: bool) -> (u32, bool) {
        let mut trimmed = 0;
        for pid in pids() {
            if pid <= 4 || Some(pid) == skip {
                continue;
            }
            unsafe {
                let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_QUOTA, 0, pid);
                if h.is_null() {
                    continue;
                }
                if K32EmptyWorkingSet(h) != 0 {
                    trimmed += 1;
                }
                CloseHandle(h);
            }
        }
        let deep = deep_available()
            && memory_list(MEMORY_FLUSH_MODIFIED_LIST)
            && memory_list(if full { MEMORY_PURGE_STANDBY_LIST } else { MEMORY_PURGE_LOW_PRIORITY_STANDBY_LIST });
        (trimmed, deep)
    }
}

#[cfg(not(windows))]
mod sys {
    pub fn memory() -> (u64, u64, u32) {
        (0, 0, 0)
    }
    pub fn find_process(_: &str) -> Option<u32> {
        None
    }
    pub fn deep_available() -> bool {
        false
    }
    pub fn clean(_: Option<u32>, _: bool) -> (u32, bool) {
        (0, false)
    }
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn reads_memory_and_processes() {
        let (total, avail, load) = super::sys::memory();
        assert!(total > 512 && avail > 0 && avail <= total && load <= 100, "{total} {avail} {load}");
        // Сам тестовый процесс должен находиться по имени
        let me = std::env::current_exe().unwrap();
        let name = me.file_name().unwrap().to_string_lossy().to_lowercase();
        assert_eq!(super::sys::find_process(&name), Some(std::process::id()));
        println!("всего {total} МБ, доступно {avail} МБ, занято {load}%, глубокая: {}", super::sys::deep_available());
    }
}
