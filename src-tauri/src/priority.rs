//! Приоритет процесса игры. Windows раздаёт время процессора сначала тем, у кого он выше,
//! поэтому браузер или Discord в фоне меньше отнимают у игры кадры.
//!
//! «Повышенный» (по умолчанию) — заметно помогает и ничего не ломает.
//! «Высокий» — ещё сильнее, но на слабых ПК может подтормаживать звук и мышь в других
//! программах. «Реального времени» нет намеренно: он умеет подвесить систему.
//!
//! Приоритет ставится при запуске из лаунчера, а присмотр за игрой (поток памяти)
//! раз в несколько секунд возвращает его, если игру запустили мимо лаунчера или
//! она сама его сбросила.

use std::sync::Mutex;

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Priority {
    /// Как у всех программ — лаунчер не вмешивается
    Normal,
    #[default]
    Above,
    High,
}

static CURRENT: Mutex<Priority> = Mutex::new(Priority::Above);

pub fn get() -> Priority {
    *CURRENT.lock().unwrap()
}

pub fn set(p: Priority) {
    *CURRENT.lock().unwrap() = p;
}

/// Флаг для CreateProcess: игра сразу стартует с нужным приоритетом.
pub fn creation_flag(p: Priority) -> u32 {
    match p {
        Priority::Normal => 0,
        Priority::Above => sys::ABOVE_NORMAL,
        Priority::High => sys::HIGH,
    }
}

/// Вернуть игре выбранный приоритет, если он слетел. «Обычный» — ничего не трогаем,
/// в том числе не понижаем то, что игрок выставил сам в диспетчере задач.
pub fn ensure(pid: u32) {
    let want = get();
    if want != Priority::Normal {
        sys::ensure(pid, creation_flag(want));
    }
}

#[cfg(windows)]
mod sys {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        GetPriorityClass, OpenProcess, SetPriorityClass, ABOVE_NORMAL_PRIORITY_CLASS, HIGH_PRIORITY_CLASS,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION,
    };

    pub const ABOVE_NORMAL: u32 = ABOVE_NORMAL_PRIORITY_CLASS;
    pub const HIGH: u32 = HIGH_PRIORITY_CLASS;

    pub fn ensure(pid: u32, class: u32) {
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_INFORMATION, 0, pid);
            if h.is_null() {
                return;
            }
            if GetPriorityClass(h) != class {
                SetPriorityClass(h, class);
            }
            CloseHandle(h);
        }
    }
}

#[cfg(not(windows))]
mod sys {
    pub const ABOVE_NORMAL: u32 = 0;
    pub const HIGH: u32 = 0;
    pub fn ensure(_: u32, _: u32) {}
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::os::windows::process::CommandExt;

    /// Дочерний процесс стартует с повышенным приоритетом, а присмотр возвращает его после сброса.
    #[test]
    fn launch_and_restore_priority() {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{
            GetPriorityClass, OpenProcess, SetPriorityClass, NORMAL_PRIORITY_CLASS, PROCESS_QUERY_LIMITED_INFORMATION,
            PROCESS_SET_INFORMATION,
        };
        let class_of = |pid: u32| unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_INFORMATION, 0, pid);
            let c = GetPriorityClass(h);
            CloseHandle(h);
            c
        };

        let mut child = std::process::Command::new("cmd")
            .args(["/C", "ping -n 4 127.0.0.1 >NUL"])
            .creation_flags(creation_flag(Priority::Above))
            .spawn()
            .unwrap();
        let pid = child.id();
        assert_eq!(class_of(pid), sys::ABOVE_NORMAL);

        unsafe {
            let h = OpenProcess(PROCESS_SET_INFORMATION, 0, pid);
            SetPriorityClass(h, NORMAL_PRIORITY_CLASS);
            CloseHandle(h);
        }
        set(Priority::Above);
        ensure(pid);
        assert_eq!(class_of(pid), sys::ABOVE_NORMAL);
        let _ = child.kill();
    }
}
