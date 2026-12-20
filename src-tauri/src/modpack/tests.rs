use std::fs;
use std::path::Path;

use super::*;
use crate::models::{EntryKind, ModEntry, ModState};

fn put(dir: &Path, name: &str, body: &[u8]) -> ManifestMod {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join(name), body).unwrap();
    ManifestMod {
        id: name.trim_end_matches(".zip").into(),
        title: name.into(),
        version: "1.0.0".into(),
        file: name.into(),
        size: body.len() as u64,
        blake3: Some(blake3::hash(body).to_hex().to_string()),
        sha256: None,
        url: name.into(),
        kind: ModKind::Required,
        about: None,
    }
}

fn write_manifest(dir: &Path, mods: Vec<ManifestMod>) -> String {
    let m = Manifest { schema: SCHEMA, game_version: Some("1.22.7".into()), mods };
    let p = dir.join("manifest.json");
    fs::write(&p, serde_json::to_vec(&m).unwrap()).unwrap();
    p.to_string_lossy().into_owned()
}

fn none() -> Choices {
    Choices::new()
}

fn view(profile: &Profile, url: &str, choices: &Choices) -> Vec<ModEntry> {
    let o = overview(profile, Ok(url.to_string()), choices, true);
    assert!(o.error.is_none(), "{:?}", o.error);
    o.mods
}

/// (имя файла, состояние) — по алфавиту
fn states(e: &[ModEntry]) -> Vec<(String, &'static str)> {
    let mut v: Vec<_> = e
        .iter()
        .map(|m| {
            let s = match m.state {
                ModState::Ok => "ok",
                ModState::Update => "update",
                ModState::Remove => "remove",
                ModState::Client => "client",
                ModState::Off => "off",
                ModState::Dup => "dup",
            };
            (m.file.clone(), s)
        })
        .collect();
    v.sort();
    v
}

fn pairs(v: &[(&str, &'static str)]) -> Vec<(String, &'static str)> {
    v.iter().map(|(a, b)| (a.to_string(), *b)).collect()
}

#[test]
fn full_cycle() {
    let tmp = tempfile::tempdir().unwrap();
    let srv = tmp.path().join("srv");
    let profile = Profile::at(tmp.path().join("profile"));

    let a = put(&srv, "a.zip", &vec![1u8; 300_000]);
    let b = put(&srv, "b.zip", b"bbb");
    let url = write_manifest(&srv, vec![a, b]);

    // Мод игрока лежал до лаунчера
    fs::create_dir_all(&profile.mods).unwrap();
    fs::write(profile.mods.join("minimap.zip"), b"mine").unwrap();

    assert_eq!(
        states(&view(&profile, &url, &none())),
        pairs(&[("a.zip", "update"), ("b.zip", "update"), ("minimap.zip", "client")])
    );

    let last = std::cell::Cell::new(0.0f32);
    let after = sync(&profile, &url, &none(), &|p| {
        assert!(p.percent >= last.get(), "прогресс не должен идти назад");
        last.set(p.percent);
    })
    .unwrap();
    assert_eq!(states(&after), pairs(&[("a.zip", "ok"), ("b.zip", "ok"), ("minimap.zip", "client")]));
    assert_eq!(fs::read(profile.mods.join("a.zip")).unwrap().len(), 300_000);
    assert!(after.iter().any(|m| m.file == "minimap.zip" && m.kind == EntryKind::Own));

    // Сервер: b убрали, a обновили, добавили c
    fs::remove_file(srv.join("b.zip")).unwrap();
    let a2 = put(&srv, "a.zip", &vec![2u8; 1000]);
    let c = put(&srv, "c.zip", b"ccc");
    let url = write_manifest(&srv, vec![a2, c]);
    assert_eq!(
        states(&view(&profile, &url, &none())),
        pairs(&[("a.zip", "update"), ("b.zip", "remove"), ("c.zip", "update"), ("minimap.zip", "client")])
    );
    let after = sync(&profile, &url, &none(), &|_| {}).unwrap();
    assert_eq!(states(&after), pairs(&[("a.zip", "ok"), ("c.zip", "ok"), ("minimap.zip", "client")]));
    assert!(!profile.mods.join("b.zip").exists());
    assert!(profile.mods.join("minimap.zip").exists(), "мод игрока не трогаем");

    // Игрок испортил файл — сверка это видит
    fs::write(profile.mods.join("c.zip"), b"xxx").unwrap();
    assert_eq!(states(&view(&profile, &url, &none()))[1], ("c.zip".into(), "update"));
}

#[test]
fn bad_hash_leaves_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let srv = tmp.path().join("srv");
    let profile = Profile::at(tmp.path().join("profile"));
    let mut a = put(&srv, "a.zip", b"real");
    a.blake3 = Some(blake3::hash(b"fake").to_hex().to_string());
    let url = write_manifest(&srv, vec![a]);

    let err = sync(&profile, &url, &none(), &|_| {}).unwrap_err();
    assert!(err.contains("повреждён"), "{err}");
    let left: Vec<_> = fs::read_dir(&profile.mods).unwrap().collect();
    assert!(left.is_empty(), "ни файла, ни .lhpart");
}

#[test]
fn rejects_unsafe_names() {
    for bad in ["../x.zip", "a/b.zip", "C:x.zip", "..", "", "x.zip.lhpart", "con?.zip"] {
        assert!(!safe_file_name(bad), "{bad}");
    }
    assert!(safe_file_name("lhinsignia_1.33.19.zip"));
}

#[test]
fn recommended_and_allowed_mods() {
    let tmp = tempfile::tempdir().unwrap();
    let srv = tmp.path().join("srv");
    let profile = Profile::at(tmp.path().join("profile"));
    let core = put(&srv, "core.zip", b"core");
    let mut opti = put(&srv, "optitime.zip", b"fps");
    opti.kind = ModKind::Recommended;
    let mut map = put(&srv, "map.zip", b"map");
    map.kind = ModKind::Allowed;
    let url = write_manifest(&srv, vec![core, opti, map]);

    // Рекомендованный ставится сам, разрешённый — только по желанию
    let after = sync(&profile, &url, &none(), &|_| {}).unwrap();
    assert_eq!(states(&after), pairs(&[("core.zip", "ok"), ("map.zip", "off"), ("optitime.zip", "ok")]));
    assert!(!profile.mods.join("map.zip").exists());

    // Выключили OptiTime, включили карту
    let pick: Choices = [("optitime".to_string(), false), ("map".to_string(), true)].into();
    assert_eq!(
        states(&view(&profile, &url, &pick)),
        pairs(&[("core.zip", "ok"), ("map.zip", "update"), ("optitime.zip", "off")])
    );
    sync(&profile, &url, &pick, &|_| {}).unwrap();
    assert!(!profile.mods.join("optitime.zip").exists());
    assert!(profile.mods.join("map.zip").exists());

    // Обязательный мод выключить нельзя
    let off_core: Choices = [("core".to_string(), false)].into();
    assert_eq!(states(&view(&profile, &url, &off_core))[0], ("core.zip".into(), "ok"));
}

#[test]
fn own_mods_management() {
    let tmp = tempfile::tempdir().unwrap();
    let srv = tmp.path().join("srv");
    let profile = Profile::at(tmp.path().join("profile"));
    let url = write_manifest(&srv, vec![put(&srv, "core.zip", b"core")]);
    sync(&profile, &url, &none(), &|_| {}).unwrap();

    // Добавили свой мод из любой папки
    let outside = tmp.path().join("Downloads");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("hud.zip"), b"hud").unwrap();
    fs::write(outside.join("readme.txt"), b"txt").unwrap();
    client::add(&profile, &[outside.join("hud.zip").to_string_lossy().into()]).unwrap();
    assert!(client::add(&profile, &[outside.join("readme.txt").to_string_lossy().into()]).is_err());
    assert!(client::add(&profile, &[outside.join("hud.zip").to_string_lossy().into()]).is_err(), "дубль");

    // Выключили — переехал в ModsDisabled, в списке «выключен»
    client::set_enabled(&profile, "hud.zip", false).unwrap();
    assert!(profile.disabled.join("hud.zip").exists());
    assert_eq!(states(&view(&profile, &url, &none())), pairs(&[("core.zip", "ok"), ("hud.zip", "off")]));
    client::set_enabled(&profile, "hud.zip", true).unwrap();
    assert!(profile.mods.join("hud.zip").exists());

    // Мод сервера руками не трогаем
    assert!(client::set_enabled(&profile, "core.zip", false).is_err());
    assert!(client::remove(&profile, "core.zip").is_err());
    assert!(client::set_enabled(&profile, "../core.zip", false).is_err());

    // Без сети — видны хотя бы ваши моды, моды сервера не выдаются за «ваши»
    let o = overview(&profile, Err("нет сети".into()), &none(), true);
    assert_eq!(o.error.as_deref(), Some("нет сети"));
    assert_eq!(states(&o.mods), pairs(&[("hud.zip", "client")]));
}

#[test]
fn reads_modinfo_from_zip() {
    use std::io::Write;
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("m.zip");
    let mut z = zip::ZipWriter::new(fs::File::create(&path).unwrap());
    z.start_file("modinfo.json", zip::write::SimpleFileOptions::default()).unwrap();
    z.write_all("\u{feff}{\"Type\":\"code\",\"Name\":\"Карта\",\"ModID\":\"bettermap\",\"Version\":\"2.1.0\"}".as_bytes()).unwrap();
    z.finish().unwrap();
    assert_eq!(modinfo(&path), Some(("bettermap".into(), "Карта".into(), "2.1.0".into())));
}

/// Настоящий архив мода с modinfo.json.
fn mod_zip(path: &Path, id: &str, version: &str) -> Vec<u8> {
    use std::io::Write;
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut z = zip::ZipWriter::new(fs::File::create(path).unwrap());
    z.start_file("modinfo.json", zip::write::SimpleFileOptions::default()).unwrap();
    z.write_all(format!("{{\"type\":\"code\",\"name\":\"{id}\",\"modid\":\"{id}\",\"version\":\"{version}\"}}").as_bytes()).unwrap();
    z.start_file("assets/x.json", zip::write::SimpleFileOptions::default()).unwrap();
    z.write_all(&[b'x'; 4096]).unwrap();
    z.finish().unwrap();
    fs::read(path).unwrap()
}

/// Мод сервера без хеша и без размера — как приходит с сайта для модов с ModDB.
fn bare(id: &str, version: &str, file: &str) -> ManifestMod {
    ManifestMod {
        id: id.into(),
        title: id.into(),
        version: version.into(),
        file: file.into(),
        size: 0,
        blake3: None,
        sha256: None,
        url: file.into(),
        kind: ModKind::Required,
        about: None,
    }
}

#[test]
fn reads_site_list() {
    let v: serde_json::Value = serde_json::from_str(r#"{"mods":[
        {"id":"lhcore","name":"LH Core","audience":"MOD_AUDIENCE_REQUIRED","side":"MOD_SIDE_BOTH",
         "release":{"version":"0.4.8","game_versions":["1.21.5"],"file_url":"https://cdn/x/lhcore.zip","file_name":"lhcore.zip","file_size":"1234"}},
        {"id":"optitime","name":"OptiTime","audience":"MOD_AUDIENCE_OPTIONAL","note":"Больше кадров",
         "release":{"version":"1.5.21","file_url":"https://mods/o.zip","file_name":"OptiTime-1.5.21.zip","file_size":"0"}},
        {"id":"hudclock","name":"Часы","audience":"MOD_AUDIENCE_OPTIONAL",
         "release":{"version":"2.0","file_url":"https://mods/h.zip","file_name":"../evil.zip"}},
        {"id":"LHCore","name":"Повтор","audience":"MOD_AUDIENCE_REQUIRED",
         "release":{"version":"0.1","file_url":"https://cdn/old.zip","file_name":"old.zip"}},
        {"id":"secret","audience":"MOD_AUDIENCE_HIDDEN","release":{"version":"1","file_name":"s.zip"}},
        {"id":"nover","audience":"MOD_AUDIENCE_OPTIONAL"}
    ]}"#).unwrap();
    let m = site::parse(&v).unwrap();
    m.validate().unwrap();
    let got: Vec<_> = m.mods.iter().map(|x| (x.id.as_str(), x.file.as_str(), x.kind, x.size)).collect();
    assert_eq!(
        got,
        vec![
            ("lhcore", "lhcore.zip", ModKind::Required, 1234),
            ("optitime", "OptiTime-1.5.21.zip", ModKind::Recommended, 0),
            ("hudclock", "hudclock_2.0.zip", ModKind::Allowed, 0),
        ]
    );
    assert_eq!(m.game_version.as_deref(), Some("1.21.5"));
    assert_eq!(m.mods[1].about.as_deref(), Some("Больше кадров"));
    // Обязательный мод без версии — ошибка, а не тихий пропуск
    let bad: serde_json::Value = serde_json::from_str(r#"{"mods":[{"id":"a","name":"A","audience":"MOD_AUDIENCE_REQUIRED"}]}"#).unwrap();
    assert!(site::parse(&bad).is_err());
}

#[test]
fn verifies_without_hash() {
    let tmp = tempfile::tempdir().unwrap();
    let srv = tmp.path().join("srv");
    let profile = Profile::at(tmp.path().join("profile"));
    mod_zip(&srv.join("alpha.zip"), "alpha", "1.0.0");
    let url = write_manifest(&srv, vec![bare("alpha", "1.0.0", "alpha.zip")]);
    sync(&profile, &url, &none(), &|_| {}).unwrap();
    assert_eq!(states(&view(&profile, &url, &none())), pairs(&[("alpha.zip", "ok")]));

    // Файл в Mods подменили — заметим и перекачаем
    mod_zip(&profile.mods.join("alpha.zip"), "alpha", "0.9.0");
    assert_eq!(states(&view(&profile, &url, &none())), pairs(&[("alpha.zip", "update")]));
    sync(&profile, &url, &none(), &|_| {}).unwrap();
    assert_eq!(states(&view(&profile, &url, &none())), pairs(&[("alpha.zip", "ok")]));

    // На сервере лежит не тот мод — в Mods он не попадает
    let url = write_manifest(&srv, vec![bare("alpha", "2.0.0", "alpha.zip")]);
    let err = sync(&profile, &url, &none(), &|_| {}).unwrap_err();
    assert!(err.contains("не тот мод"), "{err}");

    // Битый архив
    fs::write(srv.join("broken.zip"), b"PK\x03\x04 not a zip").unwrap();
    let url = write_manifest(&srv, vec![bare("broken", "1.0.0", "broken.zip")]);
    assert!(sync(&profile, &url, &none(), &|_| {}).is_err());
    assert!(!profile.mods.join("broken.zip").exists());
}

#[test]
fn no_duplicate_mods() {
    let tmp = tempfile::tempdir().unwrap();
    let srv = tmp.path().join("srv");
    let profile = Profile::at(tmp.path().join("profile"));
    mod_zip(&srv.join("carryon-1.9.zip"), "carryon", "1.9.0");
    let url = write_manifest(&srv, vec![bare("carryon", "1.9.0", "carryon-1.9.zip")]);

    // У игрока своя старая копия того же мода под другим именем и две версии своего мода
    mod_zip(&profile.mods.join("CarryOn_old.zip"), "carryon", "1.7.0");
    mod_zip(&profile.mods.join("hud-1.2.zip"), "hud", "1.2.0");
    mod_zip(&profile.mods.join("hud-1.10.zip"), "hud", "1.10.0");
    assert_eq!(
        states(&view(&profile, &url, &none())),
        pairs(&[("CarryOn_old.zip", "dup"), ("carryon-1.9.zip", "update"), ("hud-1.10.zip", "client"), ("hud-1.2.zip", "dup")])
    );

    sync(&profile, &url, &none(), &|_| {}).unwrap();
    assert!(profile.disabled.join("CarryOn_old.zip").exists() && profile.disabled.join("hud-1.2.zip").exists());
    assert_eq!(
        states(&view(&profile, &url, &none())),
        pairs(&[("CarryOn_old.zip", "off"), ("carryon-1.9.zip", "ok"), ("hud-1.10.zip", "client"), ("hud-1.2.zip", "off")])
    );

    // Обратно включить копию не даём
    let e = client::set_enabled(&profile, "CarryOn_old.zip", true).unwrap_err();
    assert!(e.contains("сервер"), "{e}");
    assert!(client::set_enabled(&profile, "hud-1.2.zip", true).unwrap_err().contains("hud-1.10.zip"));

    // Добавить копию серверного мода нельзя; новая версия своего вытесняет старую в выключенные
    let dl = tmp.path().join("Downloads");
    mod_zip(&dl.join("carry.zip"), "carryon", "2.0.0");
    assert!(client::add(&profile, &[dl.join("carry.zip").to_string_lossy().into()]).is_err());
    mod_zip(&dl.join("hud-2.0.zip"), "hud", "2.0.0");
    client::add(&profile, &[dl.join("hud-2.0.zip").to_string_lossy().into()]).unwrap();
    assert!(profile.mods.join("hud-2.0.zip").exists() && !profile.mods.join("hud-1.10.zip").exists());
    assert!(profile.disabled.join("hud-1.10.zip").exists());

    // Без сети серверный мод по-прежнему защищён от копии
    fs::copy(dl.join("carry.zip"), profile.mods.join("carry.zip")).unwrap();
    let o = overview(&profile, Err("нет сети".into()), &none(), true);
    assert!(states(&o.mods).contains(&("carry.zip".into(), "dup")));
}

#[test]
fn works_from_saved_list_when_site_is_down() {
    let tmp = tempfile::tempdir().unwrap();
    let srv = tmp.path().join("srv");
    let profile = Profile::at(tmp.path().join("profile"));
    let url = write_manifest(&srv, vec![put(&srv, "core.zip", b"core")]);
    sync(&profile, &url, &none(), &|_| {}).unwrap();

    // Сайт пропал: сверка и «Играть» идут по сохранённому списку
    fs::remove_file(&url).unwrap();
    let o = overview(&profile, Ok(url.clone()), &none(), true);
    assert!(o.error.is_none(), "{:?}", o.error);
    assert!(o.notice.as_deref().is_some_and(|n| n.contains("Сверили по списку")), "{:?}", o.notice);
    assert_eq!(states(&o.mods), pairs(&[("core.zip", "ok")]));
    sync(&profile, &url, &none(), &|_| {}).unwrap();

    // Мода нет на диске — без сайта не скачать, честно говорим об этом
    fs::remove_file(profile.mods.join("core.zip")).unwrap();
    assert!(sync(&profile, &url, &none(), &|_| {}).unwrap_err().contains("недостающие"));

    // Совсем новый профиль без сохранённого списка — обычная ошибка
    let fresh = Profile::at(tmp.path().join("fresh"));
    assert!(overview(&fresh, Ok(url), &none(), true).error.is_some());
}

#[test]
fn parks_older_copy_of_same_mod_before_launch() {
    let tmp = tempfile::tempdir().unwrap();
    let profile = Profile::at(tmp.path());
    fs::create_dir_all(&profile.mods).unwrap();
    mod_zip(&profile.mods.join("lhcore_0.3.11.zip"), "lhcore", "0.3.11");
    mod_zip(&profile.mods.join("lhcore_0.4.9.zip"), "lhcore", "0.4.9");
    mod_zip(&profile.mods.join("other.zip"), "other", "1.0.0");
    assert_eq!(crate::modpack::park_duplicates(&profile).unwrap(), vec!["lhcore_0.3.11.zip".to_string()]);
    assert!(profile.mods.join("lhcore_0.4.9.zip").is_file());
    assert!(profile.mods.join("other.zip").is_file());
    assert!(profile.disabled.join("lhcore_0.3.11.zip").is_file());
    assert!(crate::modpack::park_duplicates(&profile).unwrap().is_empty());
}
