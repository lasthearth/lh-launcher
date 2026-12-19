//! Релизная сборка просит права администратора: без них Windows не даёт
//! почистить свой кеш памяти (standby), а это главное средство от фризов.
//! Отладочная — без прав, чтобы `tauri dev` и тесты запускались из обычной консоли.

fn main() {
    let release = std::env::var("PROFILE").as_deref() == Ok("release");
    let level = if release { "requireAdministrator" } else { "asInvoker" };
    println!("cargo:rerun-if-changed=windows-app.manifest");
    let manifest = include_str!("windows-app.manifest").replace("LEVEL", level);
    let windows = tauri_build::WindowsAttributes::new().app_manifest(manifest);
    tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows)).expect("tauri-build");
}
