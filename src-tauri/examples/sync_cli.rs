//! Сверка из консоли (для проверки без окна):
//! LH_MANIFEST_URL=... LH_PROFILE_DIR=... cargo run --example sync_cli [-- --dry]

use lh_launcher_lib::modpack::{self, Profile};

fn main() {
    let profile = Profile::default_location().unwrap();
    let url = modpack::manifest_url(&profile).unwrap();
    let dry = std::env::args().any(|a| a == "--dry");
    let choices = modpack::choices(&profile);
    let res = if dry {
        let o = modpack::overview(&profile, Ok(url.clone()), &choices, true);
        o.error.map_or(Ok(o.mods), Err)
    } else {
        modpack::sync(&profile, &url, &choices, &|p| eprintln!("{:5.1}%  {:6.1} МБ/с  {}", p.percent, p.speed_mbps, p.step))
    };
    match res {
        Ok(list) => {
            for m in list {
                println!("{:8?} {:12?} {:<28} {:<10} {}", m.state, m.kind, m.title, m.version, m.size_bytes);
            }
        }
        Err(e) => {
            eprintln!("ОШИБКА: {e}");
            std::process::exit(1);
        }
    }
}
