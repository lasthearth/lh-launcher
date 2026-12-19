//! Открыть ссылку в браузере игрока.
//!
//! Лаунчер работает с правами администратора, а браузер должен открыться обычным —
//! в той же сессии, где игрок уже вошёл на сайт. Поэтому ссылку открывает процесс,
//! чьим «родителем» записан рабочий стол (explorer): он наследует его обычные права.
//! Не вышло — открываем напрямую через ShellExecute.

pub fn open_url(url: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        match win::open_unelevated(url) {
            Ok(()) => return Ok(()),
            Err(e) => log::warn!("браузер через рабочий стол: {e}"),
        }
        match win::shell_execute(url) {
            Ok(()) => return Ok(()),
            Err(e) => log::warn!("браузер через ShellExecute: {e}"),
        }
    }
    std::process::Command::new("explorer").arg(url).spawn().map(|_| ()).map_err(|e| {
        log::warn!("браузер через explorer: {e}");
        format!("Не получилось открыть браузер: {e}")
    })
}

#[cfg(windows)]
mod win {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::null_mut;

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::Threading::{
        CreateProcessW, DeleteProcThreadAttributeList, InitializeProcThreadAttributeList, OpenProcess,
        UpdateProcThreadAttribute, CREATE_NO_WINDOW, EXTENDED_STARTUPINFO_PRESENT, LPPROC_THREAD_ATTRIBUTE_LIST,
        PROCESS_CREATE_PROCESS, PROCESS_INFORMATION, PROC_THREAD_ATTRIBUTE_PARENT_PROCESS, STARTUPINFOEXW,
    };
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId, SW_SHOWNORMAL};

    fn wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(Some(0)).collect()
    }

    fn last_error() -> String {
        std::io::Error::last_os_error().to_string()
    }

    /// rundll32 url.dll,FileProtocolHandler <url> — от имени рабочего стола.
    pub fn open_unelevated(url: &str) -> Result<(), String> {
        if url.contains('"') || url.contains('\n') {
            return Err("странная ссылка".into());
        }
        unsafe {
            let desktop = GetShellWindow();
            if desktop.is_null() {
                return Err("рабочий стол не найден".into());
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(desktop, &mut pid);
            if pid == 0 {
                return Err("нет процесса рабочего стола".into());
            }
            let parent: HANDLE = OpenProcess(PROCESS_CREATE_PROCESS, 0, pid);
            if parent.is_null() {
                return Err(format!("OpenProcess: {}", last_error()));
            }

            let mut size = 0usize;
            InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut size);
            let mut buf = vec![0u8; size];
            let list = buf.as_mut_ptr() as LPPROC_THREAD_ATTRIBUTE_LIST;
            let result = (|| {
                if InitializeProcThreadAttributeList(list, 1, 0, &mut size) == 0 {
                    return Err(format!("InitializeProcThreadAttributeList: {}", last_error()));
                }
                let parent_ref = parent;
                let ok = UpdateProcThreadAttribute(
                    list,
                    0,
                    PROC_THREAD_ATTRIBUTE_PARENT_PROCESS as usize,
                    &parent_ref as *const HANDLE as *const _,
                    std::mem::size_of::<HANDLE>(),
                    null_mut(),
                    null_mut(),
                );
                if ok == 0 {
                    DeleteProcThreadAttributeList(list);
                    return Err(format!("UpdateProcThreadAttribute: {}", last_error()));
                }

                let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
                let exe = wide(&format!(r"{system}\System32\rundll32.exe"));
                let mut cmd = wide(&format!("rundll32.exe url.dll,FileProtocolHandler \"{url}\""));
                let mut si: STARTUPINFOEXW = std::mem::zeroed();
                si.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
                si.lpAttributeList = list;
                let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
                let ok = CreateProcessW(
                    exe.as_ptr(),
                    cmd.as_mut_ptr(),
                    null_mut(),
                    null_mut(),
                    0,
                    EXTENDED_STARTUPINFO_PRESENT | CREATE_NO_WINDOW,
                    null_mut(),
                    null_mut(),
                    &si.StartupInfo,
                    &mut pi,
                );
                DeleteProcThreadAttributeList(list);
                if ok == 0 {
                    return Err(format!("CreateProcessW: {}", last_error()));
                }
                CloseHandle(pi.hThread);
                CloseHandle(pi.hProcess);
                Ok(())
            })();
            CloseHandle(parent);
            result
        }
    }

    pub fn shell_execute(url: &str) -> Result<(), String> {
        let verb = wide("open");
        let file = wide(url);
        let code = unsafe { ShellExecuteW(null_mut(), verb.as_ptr(), file.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
        if code as isize > 32 { Ok(()) } else { Err(format!("код {}", code as isize)) }
    }
}

#[cfg(all(test, windows))]
mod tests {
    /// Ручная проверка: `cargo test --lib shell -- --ignored` откроет сайт в браузере.
    #[test]
    #[ignore]
    fn opens_site_unelevated() {
        super::win::open_unelevated("https://lasthearth.ru/?from=launcher&check=1").unwrap();
    }
}
