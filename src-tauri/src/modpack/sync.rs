//! Сверка папки Mods со списком сборки и загрузка недостающего.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::io::{self, BufWriter, Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use super::fetch;
use super::local::{self, Installed, LocalItem, Profile, State, Verified, PART_EXT};
use super::manifest::{Manifest, ManifestMod, ModKind};
use crate::models::{EntryKind, ModEntry, ModState, Overview, SyncProgress};

const WORKERS: usize = 4;
const MB: f32 = 1024.0 * 1024.0;
/// Сколько считать за мод, чей размер сервер не назвал, — только для полоски прогресса
const GUESS: u64 = 8 << 20;
/// Больше этого мод без указанного размера быть не может — защита от бесконечной загрузки
const MAX_UNKNOWN: u64 = 2 << 30;
/// Сколько держим список сборки в памяти между переключениями в интерфейсе
const MANIFEST_TTL: Duration = Duration::from_secs(60);

/// Выбор игрока по необязательным модам: id → включён ли.
pub type Choices = HashMap<String, bool>;

/// Ставится ли мод сборки: обязательные — всегда, рекомендованные — пока не выключили,
/// разрешённые — только если игрок сам включил.
pub fn is_enabled(m: &ManifestMod, choices: &Choices) -> bool {
    match m.kind {
        ModKind::Required => true,
        ModKind::Recommended => choices.get(&m.id).copied().unwrap_or(true),
        ModKind::Allowed => choices.get(&m.id).copied().unwrap_or(false),
    }
}

#[derive(Default)]
pub struct Plan {
    pub entries: Vec<ModEntry>,
    pub downloads: Vec<ManifestMod>,
    pub removals: Vec<String>,
    /// Дубли в Mods: уедут в ModsDisabled, чтобы игра не загрузила мод дважды
    pub parks: Vec<String>,
}

/// Что именно ждём от файла: поменялось — сверяем заново.
fn expect_of(m: &ManifestMod) -> String {
    format!(
        "{}|{}|{}|{}|{}",
        m.id.to_lowercase(),
        m.version,
        m.size,
        m.blake3.as_deref().unwrap_or(""),
        m.sha256.as_deref().unwrap_or("")
    )
}

/// Версии из modinfo и с сайта пишут по-разному: «v1.2.0» и «1.2.0» — одно и то же.
fn same_version(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.trim().trim_start_matches(['v', 'V']).to_lowercase();
    a.trim().is_empty() || b.trim().is_empty() || norm(a) == norm(b)
}

/// Числа версии по порядку: «1.10.2-rc3» → [1, 10, 2, 3]. Для выбора новой из двух.
fn version_key(v: &str) -> Vec<u64> {
    v.split(|c: char| !c.is_ascii_digit()).filter(|p| !p.is_empty()).map(|p| p.parse().unwrap_or(u64::MAX)).collect()
}

/// Без хеша: архив цел, а внутри тот самый мод той самой версии.
fn content_ok(m: &ManifestMod, path: &Path) -> bool {
    if !m.file.to_lowercase().ends_with(".zip") {
        return true;
    }
    match local::inspect_zip(path) {
        Err(()) => false,
        Ok(None) => true,
        Ok(Some((id, _, version))) => id.eq_ignore_ascii_case(&m.id) && same_version(&version, &m.version),
    }
}

fn sha256_file(path: &Path) -> io::Result<String> {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    let mut f = fs::File::open(path)?;
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex(&h.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Совпадает ли файл из Mods с модом сервера. Сверенное запоминаем: в следующий раз
/// хватит blake3 из кеша (он пересчитывается, только если файл правили).
fn matches(m: &ManifestMod, dir: &Path, it: &LocalItem, state: &mut State) -> bool {
    if it.is_dir || (m.size > 0 && it.size != m.size) {
        return false;
    }
    let Ok(b3) = state.hash(dir, &it.name) else { return false };
    let expect = expect_of(m);
    if state.verified.get(&it.name).is_some_and(|v| v.expect == expect && v.blake3 == b3) {
        return true;
    }
    let path = dir.join(&it.name);
    let ok = match (&m.blake3, &m.sha256) {
        (Some(h), _) => b3.eq_ignore_ascii_case(h),
        (None, Some(h)) => sha256_file(&path).is_ok_and(|x| x.eq_ignore_ascii_case(h)),
        (None, None) => content_ok(m, &path),
    };
    if ok {
        state.verified.insert(it.name.clone(), Verified { expect, blake3: b3 });
    }
    ok
}

fn entry(m: &ManifestMod, state: ModState) -> ModEntry {
    ModEntry {
        title: m.title.clone(),
        id: m.id.clone(),
        version: m.version.clone(),
        size_bytes: m.size,
        state,
        kind: match m.kind {
            ModKind::Required => EntryKind::Required,
            ModKind::Recommended => EntryKind::Recommended,
            ModKind::Allowed => EntryKind::Allowed,
        },
        file: m.file.clone(),
        about: m.about.clone(),
    }
}

fn own(dir: &Path, it: &LocalItem, state: ModState) -> ModEntry {
    let (id, title, version) = local::modinfo(&dir.join(&it.name)).unwrap_or_else(|| {
        let stem = if it.is_dir {
            it.name.clone()
        } else {
            Path::new(&it.name).file_stem().map_or(it.name.clone(), |s| s.to_string_lossy().into_owned())
        };
        (String::new(), stem, String::new())
    });
    ModEntry {
        title,
        id,
        version,
        size_bytes: it.size,
        state,
        kind: EntryKind::Own,
        file: it.name.clone(),
        about: None,
    }
}

/// Что совпадает, что скачать, что убрать. Без списка сборки (нет сети) — только моды игрока.
/// Чужие файлы (не ставившиеся лаунчером) — «ваши», их не удаляем. Но мод, который уже
/// даёт сервер, или вторую версию своего мода в Mods не оставляем: игра загрузила бы
/// оба — такие уезжают в ModsDisabled (`parks`).
pub fn plan(manifest: Option<&Manifest>, profile: &Profile, state: &mut State, choices: &Choices) -> io::Result<Plan> {
    let local = local::scan(&profile.mods)?;
    let parked = local::scan(&profile.disabled)?;
    let list: &[ManifestMod] = manifest.map_or(&[], |m| &m.mods);

    let on_disk: HashMap<String, &LocalItem> = local.iter().map(|it| (it.name.to_lowercase(), it)).collect();
    let wanted: HashSet<String> =
        list.iter().filter(|m| is_enabled(m, choices)).map(|m| m.file.to_lowercase()).collect();
    let known: HashSet<String> = list.iter().map(|m| m.file.to_lowercase()).collect();
    let installed: HashMap<String, Installed> =
        state.installed.iter().map(|(k, v)| (k.to_lowercase(), v.clone())).collect();

    // modid → название мода сервера, который игра и так получит
    let mut taken: HashMap<String, String> =
        list.iter().filter(|m| is_enabled(m, choices)).map(|m| (m.id.to_lowercase(), m.title.clone())).collect();
    if manifest.is_none() {
        for (file, inst) in &installed {
            if on_disk.contains_key(file) && !inst.id.is_empty() {
                taken.insert(inst.id.to_lowercase(), inst.title.clone());
            }
        }
    }

    let mut p = Plan::default();
    for m in list {
        if !is_enabled(m, choices) {
            p.entries.push(entry(m, ModState::Off));
            continue;
        }
        let ok = on_disk.get(&m.file.to_lowercase()).is_some_and(|it| matches(m, &profile.mods, it, state));
        p.entries.push(entry(m, if ok { ModState::Ok } else { ModState::Update }));
        if !ok {
            p.downloads.push(m.clone());
        }
    }
    let mut mine: Vec<ModEntry> = Vec::new();
    for it in &local {
        let key = it.name.to_lowercase();
        if wanted.contains(&key) {
            continue;
        }
        match installed.get(&key) {
            // Нет сети: файл поставил лаунчер, а свериться не с чем — не показываем как «ваш»
            Some(_) if manifest.is_none() => {}
            // Выключенный мод сборки: строка «выключен» уже есть, файл просто убираем
            Some(_) if !it.is_dir && known.contains(&key) => p.removals.push(it.name.clone()),
            Some(inst) if !it.is_dir => {
                p.entries.push(ModEntry {
                    title: inst.title.clone(),
                    id: inst.id.clone(),
                    version: inst.version.clone(),
                    size_bytes: it.size,
                    state: ModState::Remove,
                    kind: EntryKind::Required,
                    file: it.name.clone(),
                    about: None,
                });
                p.removals.push(it.name.clone());
            }
            _ => {
                let mut e = own(&profile.mods, it, ModState::Client);
                match taken.get(&e.id.to_lowercase()).filter(|_| !e.id.is_empty()) {
                    Some(title) => {
                        e.state = ModState::Dup;
                        e.about = Some(format!("Этот мод уже ставит сервер («{title}»). Копию уберём в выключенные, чтобы игра не загрузила его дважды"));
                        p.parks.push(e.file.clone());
                        p.entries.push(e);
                    }
                    None => mine.push(e),
                }
            }
        }
    }
    // Две версии одного своего мода: оставляем новую
    let mut best: HashMap<String, usize> = HashMap::new();
    for (i, e) in mine.iter().enumerate() {
        if e.id.is_empty() {
            continue;
        }
        let slot = best.entry(e.id.to_lowercase()).or_insert(i);
        if version_key(&e.version) > version_key(&mine[*slot].version) {
            *slot = i;
        }
    }
    for i in 0..mine.len() {
        let id = mine[i].id.to_lowercase();
        if let Some(&keep) = best.get(&id).filter(|&&k| k != i) {
            let (file, version) = (mine[keep].file.clone(), mine[keep].version.clone());
            let e = &mut mine[i];
            e.state = ModState::Dup;
            e.about = Some(format!("Вторая версия мода: оставляем {version} ({file}), эту уберём в выключенные"));
            p.parks.push(e.file.clone());
        }
    }
    p.entries.extend(mine);
    for it in &parked {
        p.entries.push(own(&profile.disabled, it, ModState::Off));
    }
    Ok(p)
}

static MANIFEST_CACHE: Mutex<Option<(Instant, String, Manifest)>> = Mutex::new(None);

/// Последний полученный список модов — на случай, когда сайт не отвечает.
#[derive(serde::Serialize, serde::Deserialize)]
struct Saved {
    url: String,
    /// Секунды Unix
    at: u64,
    manifest: Manifest,
}

fn saved_file(profile: &Profile) -> std::path::PathBuf {
    profile.root.join("launcher-mods.json")
}

fn now_s() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn save_list(profile: &Profile, url: &str, m: &Manifest) {
    if !profile.root.exists() {
        return;
    }
    let saved = Saved { url: url.to_string(), at: now_s(), manifest: m.clone() };
    if let Ok(bytes) = serde_json::to_vec(&saved) {
        let tmp = profile.root.join("launcher-mods.json.tmp");
        if fs::write(&tmp, bytes).is_ok() {
            let _ = fs::rename(tmp, saved_file(profile));
        }
    }
}

/// Сохранённый список для того же адреса и пояснение «от какого он времени».
fn saved_list(profile: &Profile, url: &str) -> Option<(Manifest, String)> {
    let s: Saved = serde_json::from_slice(&fs::read(saved_file(profile)).ok()?).ok()?;
    if s.url != url || s.manifest.validate().is_err() {
        return None;
    }
    let ago = now_s().saturating_sub(s.at) / 60;
    let when = match ago {
        0 => "только что".to_string(),
        m if m < 60 => format!("{m} мин назад"),
        m if m < 48 * 60 => format!("{} ч назад", m / 60),
        m => format!("{} дн назад", m / 60 / 24),
    };
    Some((s.manifest, when))
}

/// Версия игры на сервере из последнего полученного списка модов.
pub fn known_game_version() -> Option<String> {
    MANIFEST_CACHE.lock().unwrap().as_ref().and_then(|(_, _, m)| m.game_version.clone())
}

fn cached_manifest(profile: &Profile, url: &str) -> Result<Manifest, String> {
    if let Some((at, u, m)) = MANIFEST_CACHE.lock().unwrap().as_ref() {
        if u == url && at.elapsed() < MANIFEST_TTL {
            return Ok(m.clone());
        }
    }
    let m = fetch::manifest(&fetch::agent(), url)?;
    *MANIFEST_CACHE.lock().unwrap() = Some((Instant::now(), url.to_string(), m.clone()));
    save_list(profile, url, &m);
    Ok(m)
}

/// Сверка без загрузок — для списка модов. Список сборки берём из кеша на минуту,
/// если `fresh` не просит свежий. Без сети отдаём хотя бы моды игрока и текст ошибки.
pub fn overview(profile: &Profile, url: Result<String, String>, choices: &Choices, fresh: bool) -> Overview {
    let mut notice = None;
    let manifest = url.and_then(|u| {
        if fresh {
            *MANIFEST_CACHE.lock().unwrap() = None;
        }
        cached_manifest(profile, &u).or_else(|e| match saved_list(profile, &u) {
            // Сайт не ответил — сверяемся по последнему полученному списку
            Some((m, when)) => {
                notice = Some(format!("{e}. Сверили по списку модов, полученному {when}"));
                Ok(m)
            }
            None => Err(e),
        })
    });
    let mut state = State::load(profile);
    let (m, error) = match manifest {
        Ok(m) => (Some(m), None),
        Err(e) => (None, Some(e)),
    };
    match plan(m.as_ref(), profile, &mut state, choices) {
        Ok(p) => {
            if profile.root.exists() {
                let _ = state.save(profile);
            }
            Overview { mods: p.entries, error, notice, game_version: m.and_then(|m| m.game_version) }
        }
        Err(e) => Overview { mods: vec![], error: Some(io_err(e)), notice: None, game_version: None },
    }
}

/// Полная сверка: скачать недостающее (до 4 потоков, с проверкой), убрать дубли и лишнее своё.
pub fn sync(
    profile: &Profile,
    url: &str,
    choices: &Choices,
    emit: &dyn Fn(SyncProgress),
) -> Result<Vec<ModEntry>, String> {
    let say = |percent: f32, step: &str, speed: f32| {
        emit(SyncProgress { percent, step: step.into(), speed_mbps: speed, done: false })
    };

    say(1.0, "получаем список модов сервера", 0.0);
    fs::create_dir_all(&profile.mods).map_err(io_err)?;
    local::clean_parts(&profile.mods);
    let agent = fetch::agent();
    let (manifest, offline) = match fetch::manifest(&agent, url) {
        Ok(m) => {
            *MANIFEST_CACHE.lock().unwrap() = Some((Instant::now(), url.to_string(), m.clone()));
            save_list(profile, url, &m);
            (m, None)
        }
        // Сайт не ответил: если по сохранённому списку всё уже на месте — играть можно
        Err(e) => match saved_list(profile, url) {
            Some((m, _)) => (m, Some(e)),
            None => return Err(e),
        },
    };

    say(4.0, "сверяем файлы", 0.0);
    let mut state = State::load(profile);
    let plan = plan(Some(&manifest), profile, &mut state, choices).map_err(io_err)?;
    if let (Some(e), false) = (&offline, plan.downloads.is_empty()) {
        return Err(format!("{e}. Без этого не скачать недостающие моды"));
    }

    // Старое убираем до загрузки: оборвётся скачивание — двух версий одного мода в Mods всё равно не будет
    if !plan.parks.is_empty() {
        say(5.0, "убираем вторые копии модов", 0.0);
        fs::create_dir_all(&profile.disabled).map_err(io_err)?;
        for name in &plan.parks {
            let to = profile.disabled.join(local::free_name(&profile.disabled, name));
            match fs::rename(profile.mods.join(name), to) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(_) => return Err(format!("Не получилось убрать лишнюю копию {name}. Если игра открыта, закройте её и попробуйте снова")),
            }
        }
    }

    if !plan.removals.is_empty() {
        say(6.0, "убираем лишнее", 0.0);
        for name in &plan.removals {
            match fs::remove_file(profile.mods.join(name)) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(_) => return Err(format!("Не получилось убрать старый мод {name}. Если игра открыта, закройте её и попробуйте снова")),
            }
        }
    }

    download_all(&agent, url, &profile.mods, &plan.downloads, &mut state, &say)?;

    say(98.0, "последняя проверка", 0.0);
    state.installed = manifest
        .mods
        .iter()
        .filter(|m| is_enabled(m, choices))
        .map(|m| (m.file.clone(), Installed { id: m.id.clone(), title: m.title.clone(), version: m.version.clone() }))
        .collect();
    let fin = self::plan(Some(&manifest), profile, &mut state, choices).map_err(io_err)?;
    if let Some(m) = fin.downloads.first() {
        return Err(format!("«{}» скачался, но не совпал с файлом на сервере. Попробуйте ещё раз", m.title));
    }
    state.cache.retain(|k, _| profile.mods.join(k).is_file());
    let keep: HashSet<String> = state.installed.keys().cloned().collect();
    state.verified.retain(|k, _| keep.contains(k));
    state.save(profile).map_err(io_err)?;

    emit(SyncProgress { percent: 100.0, step: "готово".into(), speed_mbps: 0.0, done: true });
    Ok(fin.entries)
}

fn download_all(
    agent: &ureq::Agent,
    base: &str,
    dir: &Path,
    list: &[ManifestMod],
    state: &mut State,
    say: &dyn Fn(f32, &str, f32),
) -> Result<(), String> {
    if list.is_empty() {
        return Ok(());
    }
    if let Some(m) = list.iter().find(|m| m.url.trim().is_empty()) {
        return Err(format!("Для «{}» сервер пока не дал ссылку на скачивание. Напишите администрации", m.title));
    }
    let total = list.iter().map(|m| if m.size > 0 { m.size } else { GUESS }).sum::<u64>().max(1);
    let done = Mutex::new(Vec::<(String, Verified)>::new());
    let queue = Mutex::new(list.iter().collect::<VecDeque<_>>());
    let got = AtomicU64::new(0);
    let stop = AtomicBool::new(false);
    let failed = Mutex::new(None::<String>);
    let current = Mutex::new(String::new());
    let workers = list.len().min(WORKERS);
    let live = AtomicUsize::new(workers);

    thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                while !stop.load(Ordering::Relaxed) {
                    let Some(m) = queue.lock().unwrap().pop_front() else { break };
                    *current.lock().unwrap() = format!("Качаем «{}»", m.title);
                    match download_one(agent, &fetch::resolve(base, &m.url), dir, m, &got, &stop) {
                        Ok(b3) => done.lock().unwrap().push((m.file.clone(), Verified { expect: expect_of(m), blake3: b3 })),
                        Err(e) => {
                            stop.store(true, Ordering::Relaxed);
                            failed.lock().unwrap().get_or_insert(e);
                            break;
                        }
                    }
                }
                live.fetch_sub(1, Ordering::SeqCst);
            });
        }
        let (mut mark, mut mark_bytes, mut speed) = (Instant::now(), 0u64, 0.0f32);
        while live.load(Ordering::SeqCst) > 0 {
            thread::sleep(Duration::from_millis(120));
            let now = got.load(Ordering::Relaxed);
            let dt = mark.elapsed().as_secs_f32();
            if dt >= 0.5 {
                let inst = (now - mark_bytes) as f32 / dt / MB;
                speed = if speed == 0.0 { inst } else { speed * 0.6 + inst * 0.4 };
                (mark, mark_bytes) = (Instant::now(), now);
            }
            let step = current.lock().unwrap().clone();
            say(5.0 + 90.0 * (now.min(total) as f32 / total as f32), &step, speed);
        }
    });

    if let Some(e) = failed.into_inner().unwrap() {
        return Err(e);
    }
    for (file, v) in done.into_inner().unwrap() {
        state.remember(dir, &file, &v.blake3);
        state.verified.insert(file, v);
    }
    Ok(())
}

fn download_one(
    agent: &ureq::Agent,
    url: &str,
    dir: &Path,
    m: &ManifestMod,
    got: &AtomicU64,
    stop: &AtomicBool,
) -> Result<String, String> {
    let part = dir.join(format!("{}.{PART_EXT}", m.file));
    let limit = if m.size > 0 { m.size } else { MAX_UNKNOWN };
    let res = (|| -> Result<String, String> {
        let mut src = fetch::open(agent, url)?;
        let file = fs::File::create(&part).map_err(|e| format!("{}: {e}", m.title))?;
        let mut out = BufWriter::with_capacity(256 * 1024, file);
        let mut hasher = blake3::Hasher::new();
        let mut sha = m.sha256.as_ref().filter(|_| m.blake3.is_none()).map(|_| <sha2::Sha256 as sha2::Digest>::new());
        let mut buf = vec![0u8; 64 * 1024];
        let mut written = 0u64;
        loop {
            if stop.load(Ordering::Relaxed) {
                return Err("остановлено".into());
            }
            let n = src.read(&mut buf).map_err(|_| format!("«{}» не докачался — оборвалась связь. Попробуйте ещё раз", m.title))?;
            if n == 0 {
                break;
            }
            written += n as u64;
            if written > limit {
                return Err(format!("«{}» оказался больше, чем должен. Попробуйте позже или напишите администрации", m.title));
            }
            hasher.update(&buf[..n]);
            if let Some(h) = sha.as_mut() {
                sha2::Digest::update(h, &buf[..n]);
            }
            out.write_all(&buf[..n]).map_err(|e| format!("{}: {e}", m.title))?;
            got.fetch_add(n as u64, Ordering::Relaxed);
        }
        out.into_inner().map_err(|e| format!("{}: {e}", m.title))?.sync_all().map_err(|e| format!("{}: {e}", m.title))?;
        if m.size > 0 && written != m.size {
            return Err(format!("«{}» докачался не до конца. Попробуйте ещё раз", m.title));
        }
        let b3 = hasher.finalize().to_hex().to_string();
        let broken = || format!("«{}» повреждён при загрузке. Попробуйте ещё раз", m.title);
        let sha = sha.map(|h| hex(&sha2::Digest::finalize(h)));
        match (&m.blake3, &sha) {
            (Some(h), _) if !b3.eq_ignore_ascii_case(h) => return Err(broken()),
            (None, Some(got)) if !m.sha256.as_deref().is_some_and(|x| x.eq_ignore_ascii_case(got)) => return Err(broken()),
            (None, None) if !content_ok(m, &part) => {
                return Err(format!("«{}» скачался, но внутри не тот мод или архив битый. Попробуйте ещё раз или напишите администрации", m.title));
            }
            _ => {}
        }
        fs::rename(&part, dir.join(&m.file)).map_err(|_| format!("Не получилось положить «{}» в папку модов. Если игра открыта, закройте её и попробуйте снова", m.title))?;
        Ok(b3)
    })();
    if res.is_err() {
        let _ = fs::remove_file(&part);
    }
    res
}

fn io_err(e: io::Error) -> String {
    format!("Не получилось прочитать или записать файлы модов: {e}")
}

/// Перед запуском: две версии одного мода (один modid) в Mods — игра выключит обе и всё,
/// что от них зависит. Оставляем новую, остальные — в ModsDisabled (не удаляем).
/// Возвращает имена убранных файлов.
pub fn park_duplicates(profile: &Profile) -> Result<Vec<String>, String> {
    let mut by_id: HashMap<String, Vec<(String, String, u64)>> = HashMap::new();
    for it in local::scan(&profile.mods).map_err(io_err)? {
        let path = profile.mods.join(&it.name);
        let Some((id, _, version)) = local::modinfo(&path) else { continue };
        let mtime = fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        by_id.entry(id.to_lowercase()).or_default().push((it.name, version, mtime));
    }
    let mut parked = Vec::new();
    for (_, mut copies) in by_id.into_iter().filter(|(_, v)| v.len() > 1) {
        copies.sort_by(|a, b| version_key(&b.1).cmp(&version_key(&a.1)).then(b.2.cmp(&a.2)));
        for (name, _, _) in copies.into_iter().skip(1) {
            fs::create_dir_all(&profile.disabled).map_err(io_err)?;
            let to = profile.disabled.join(local::free_name(&profile.disabled, &name));
            fs::rename(profile.mods.join(&name), to)
                .map_err(|_| format!("Не получилось убрать вторую копию мода {name}. Закройте игру и попробуйте снова"))?;
            parked.push(name);
        }
    }
    parked.sort();
    Ok(parked)
}
