// В релизе не открывать консольное окно в Windows. НЕ УДАЛЯТЬ.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    lh_launcher_lib::run();
}
