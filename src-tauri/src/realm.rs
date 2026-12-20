//! Мир сервера: онлайн, игровое время, пинг, летопись и события.
//!
//! Всё — публичные запросы к API сайта, без входа: `/v1/serverinfo/totalonline`,
//! `/v1/serverinfo/worldtime`, `/v1/news`, `/v1/events`. Пинг — ICMP-эхо до игрового
//! сервера (`IcmpSendEcho` не требует прав), а не TCP-подключение: тот засорял бы журнал
//! сервера пустыми входами от каждого лаунчера.
//!
//! Летопись и события после удачной загрузки кладутся в `launcher-cache.json` — без сети
//! лаунчер показывает последнее, что видел, с пометкой.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::modpack::Profile;
use crate::models::ServerInfo;

pub const DEFAULT_ADDRESS: &str = "play.lasthearth.ru";
pub const SITE: &str = "https://lasthearth.ru";
const NAME: &str = "Last Hearth";
/// Порт Vintage Story по умолчанию
const GAME_PORT: u16 = 42420;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NewsEntry {
    pub id: String,
    pub title: String,
    pub text: String,
    pub art: Option<String>,
    pub at: String,
    pub url: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EventEntry {
    pub id: String,
    pub title: String,
    pub text: String,
    pub art: Option<String>,
    pub location: String,
    pub starts_at: String,
    pub ends_at: Option<String>,
    pub attendees: u32,
    pub url: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Chronicle {
    pub news: Vec<NewsEntry>,
    pub events: Vec<EventEntry>,
    /// Не достучались — показано сохранённое
    #[serde(default)]
    pub stale: bool,
    #[serde(default)]
    pub error: Option<String>,
}

struct Cfg {
    api: String,
    address: String,
}

fn cfg(profile: &Profile) -> Cfg {
    let c = crate::config::read(profile);
    let get = |k: &str, d: &str| c.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).unwrap_or(d).to_string();
    Cfg { api: get("apiUrl", crate::auth::DEFAULT_API).trim_end_matches('/').to_string(), address: get("serverAddress", DEFAULT_ADDRESS) }
}

/// Адрес, к которому игра подключается.
pub fn address(profile: &Profile) -> String {
    cfg(profile).address
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(4)))
        .timeout_global(Some(Duration::from_secs(10)))
        .user_agent("LastHearthLauncher/0.1")
        .build()
        .into()
}

/// Три попытки: соединение к сайту иногда зависает (VPN, сбой сети) — повтор обычно проходит.
fn get_json(agent: &ureq::Agent, url: &str) -> Result<Value, String> {
    let mut last = Err(String::new());
    for attempt in 0..3 {
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(300 * attempt as u64));
        }
        last = get_json_once(agent, url);
        if last.is_ok() {
            break;
        }
    }
    last
}

fn get_json_once(agent: &ureq::Agent, url: &str) -> Result<Value, String> {
    agent
        .get(url)
        .header("Accept", "application/json")
        .call()
        .map_err(|e| {
            log::warn!("{url}: {e}");
            "Не достучались до сайта сервера".to_string()
        })?
        .into_body()
        .with_config()
        .limit(4 << 20)
        .read_json::<Value>()
        .map_err(|e| {
            log::warn!("{url}: {e}");
            "Сайт ответил непонятно".to_string()
        })
}

fn text(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).map(str::trim).unwrap_or_default().to_string()
}

fn int(v: &Value, k: &str) -> Option<u32> {
    match v.get(k)? {
        Value::Number(n) => n.as_u64().map(|n| n as u32),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

const MONTHS: [(&str, &str); 12] = [
    ("january", "января"),
    ("february", "февраля"),
    ("march", "марта"),
    ("april", "апреля"),
    ("may", "мая"),
    ("june", "июня"),
    ("july", "июля"),
    ("august", "августа"),
    ("september", "сентября"),
    ("october", "октября"),
    ("november", "ноября"),
    ("december", "декабря"),
];

/// «12. May, Year 3, 14:30» → «12 мая, 3 год, 14:30». Непонятное — как есть.
pub fn world_time(raw: &str) -> String {
    let raw = raw.trim();
    let parse = || -> Option<String> {
        let (day, rest) = raw.split_once('.')?;
        let (month, rest) = rest.trim().split_once(',')?;
        let rest = rest.trim().strip_prefix("Year")?.trim();
        let (year, time) = rest.split_once(',')?;
        let day: u32 = day.trim().parse().ok()?;
        let year: u32 = year.trim().parse().ok()?;
        let month = MONTHS.iter().find(|(en, _)| en.eq_ignore_ascii_case(month.trim()))?.1;
        Some(format!("{day} {month}, {year} год, {}", time.trim()))
    };
    parse().unwrap_or_else(|| raw.to_string())
}

/// Markdown и HTML редактора сайта → обычный текст для карточки, не длиннее `max` символов.
pub fn plain(src: &str, max: usize) -> String {
    let mut out = String::with_capacity(src.len().min(max * 2));
    for line in src.lines() {
        let l = line.trim();
        if l.starts_with("![") || l.starts_with("```") || l.is_empty() {
            continue;
        }
        let mut s = String::new();
        let mut chars = l.chars().peekable();
        let mut in_tag = false;
        while let Some(c) = chars.next() {
            match c {
                '<' => in_tag = true,
                '>' if in_tag => in_tag = false,
                _ if in_tag => {}
                // [текст](ссылка) → текст
                ']' if chars.peek() == Some(&'(') => {
                    for c in chars.by_ref() {
                        if c == ')' {
                            break;
                        }
                    }
                }
                '[' | '*' | '_' | '`' | '~' | '|' | '#' => {}
                '>' if s.is_empty() => {}
                _ => s.push(c),
            }
        }
        let s = s.trim().trim_start_matches(['-', '+']).trim();
        if !s.is_empty() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(s);
        }
        if out.chars().count() > max {
            break;
        }
    }
    let collapsed = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= max {
        return collapsed;
    }
    let cut: String = collapsed.chars().take(max).collect();
    let cut = cut.rsplit_once(' ').map_or(cut.as_str(), |(a, _)| a).trim_end_matches([',', '.', ':', ';', '—', '-', ' ']);
    format!("{cut}…")
}

fn image(v: &Value, k: &str) -> Option<String> {
    Some(text(v, k)).filter(|u| u.starts_with("https://"))
}

pub fn parse_news(v: &Value) -> Vec<NewsEntry> {
    v.get("news").and_then(Value::as_array).map_or(vec![], |list| {
        list.iter()
            .filter_map(|n| {
                let id = text(n, "id");
                let title = text(n, "title");
                (!id.is_empty() && !title.is_empty()).then(|| NewsEntry {
                    url: format!("{SITE}/news/{id}"),
                    text: plain(&text(n, "content"), 320),
                    art: image(n, "preview"),
                    at: text(n, "created_at"),
                    id,
                    title,
                })
            })
            .collect()
    })
}

pub fn parse_events(v: &Value) -> Vec<EventEntry> {
    v.get("events").and_then(Value::as_array).map_or(vec![], |list| {
        let mut out: Vec<EventEntry> = list
            .iter()
            .filter_map(|e| {
                let id = text(e, "id");
                let title = text(e, "title");
                let starts_at = text(e, "starts_at");
                (!id.is_empty() && !title.is_empty() && !starts_at.is_empty()).then(|| EventEntry {
                    url: format!("{SITE}/events"),
                    text: plain(&text(e, "description"), 240),
                    art: image(e, "cover"),
                    location: text(e, "location"),
                    ends_at: Some(text(e, "ends_at")).filter(|s| !s.is_empty()),
                    attendees: int(e, "attendee_count").unwrap_or(0),
                    starts_at,
                    id,
                    title,
                })
            })
            .collect();
        // RFC 3339 в UTC сравнивается как строка
        out.sort_by(|a, b| a.starts_at.cmp(&b.starts_at));
        out
    })
}

fn cache_file(profile: &Profile) -> std::path::PathBuf {
    profile.root.join("launcher-cache.json")
}

/// Летопись и ближайшие события. Не вышло — последнее сохранённое.
pub fn chronicle(profile: &Profile) -> Chronicle {
    let c = cfg(profile);
    let agent = agent();
    let (news, events) = std::thread::scope(|s| {
        let n = s.spawn(|| get_json(&agent, &format!("{}/v1/news?page_size=15", c.api)));
        let e = s.spawn(|| get_json(&agent, &format!("{}/v1/events?page_size=10", c.api)));
        (n.join().unwrap_or_else(|_| Err("сбой".into())), e.join().unwrap_or_else(|_| Err("сбой".into())))
    });
    match (news, events) {
        (Ok(n), Ok(e)) => {
            let fresh = Chronicle { news: parse_news(&n), events: parse_events(&e), stale: false, error: None };
            if profile.root.exists() {
                if let Ok(bytes) = serde_json::to_vec(&fresh) {
                    let tmp = profile.root.join("launcher-cache.json.tmp");
                    if std::fs::write(&tmp, bytes).is_ok() {
                        let _ = std::fs::rename(tmp, cache_file(profile));
                    }
                }
            }
            fresh
        }
        (Err(e), _) | (_, Err(e)) => {
            let file = cache_file(profile);
            let mut old: Chronicle = match std::fs::read(&file) {
                Ok(b) => serde_json::from_slice(&b).unwrap_or_else(|err| {
                    log::warn!("летопись: {file:?} не читается: {err}");
                    Chronicle::default()
                }),
                Err(err) => {
                    log::warn!("летопись: нет сохранённой {file:?}: {err}");
                    Chronicle::default()
                }
            };
            old.stale = true;
            old.error = Some(format!("{e} — показываем то, что видели в прошлый раз"));
            old
        }
    }
}

/// Онлайн, время мира и пинг. Чего не узнали — `None`, интерфейс покажет прочерк.
pub fn server_info(profile: &Profile, game_version: Option<String>) -> ServerInfo {
    let c = cfg(profile);
    let agent = agent();
    let (online, time, ping) = std::thread::scope(|s| {
        let o = s.spawn(|| get_json(&agent, &format!("{}/v1/serverinfo/totalonline", c.api)).ok());
        let t = s.spawn(|| get_json(&agent, &format!("{}/v1/serverinfo/worldtime", c.api)).ok());
        let p = s.spawn(|| ping(&c.address));
        (o.join().ok().flatten(), t.join().ok().flatten(), p.join().ok().flatten())
    });
    ServerInfo {
        name: NAME.into(),
        address: c.address.clone(),
        online: online.as_ref().and_then(|v| int(v, "online")),
        max_players: online.as_ref().and_then(|v| int(v, "max_online")).filter(|&m| m > 0),
        ping_ms: ping,
        season: time.map(|v| world_time(&text(&v, "time"))).unwrap_or_default(),
        game_version: game_version.unwrap_or_default(),
    }
}

/// Лучшее из трёх ICMP-эхо, мс. Узел не отвечает на ping — `None`.
pub fn ping(address: &str) -> Option<u32> {
    use std::net::{IpAddr, ToSocketAddrs};
    let host = address.rsplit_once(':').filter(|(_, p)| p.parse::<u16>().is_ok()).map_or(address, |(h, _)| h);
    let ip = (host, GAME_PORT).to_socket_addrs().ok()?.find_map(|a| match a.ip() {
        IpAddr::V4(v4) => Some(v4),
        IpAddr::V6(_) => None,
    })?;
    (0..3).filter_map(|_| sys::echo(ip, Duration::from_millis(1500))).min()
}

#[cfg(windows)]
mod sys {
    use std::net::Ipv4Addr;
    use std::time::Duration;

    use windows_sys::Win32::NetworkManagement::IpHelper::{IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho, ICMP_ECHO_REPLY};

    pub fn echo(ip: Ipv4Addr, timeout: Duration) -> Option<u32> {
        unsafe {
            let h = IcmpCreateFile();
            if h.is_null() || h as isize == -1 {
                return None;
            }
            let data = *b"lasthearth";
            let mut reply = vec![0u8; std::mem::size_of::<ICMP_ECHO_REPLY>() + data.len() + 8 + 64];
            let n = IcmpSendEcho(
                h,
                u32::from_ne_bytes(ip.octets()),
                data.as_ptr().cast(),
                data.len() as u16,
                std::ptr::null(),
                reply.as_mut_ptr().cast(),
                reply.len() as u32,
                timeout.as_millis() as u32,
            );
            IcmpCloseHandle(h);
            if n == 0 {
                return None;
            }
            let r = &*(reply.as_ptr() as *const ICMP_ECHO_REPLY);
            (r.Status == 0).then_some(r.RoundTripTime.max(1))
        }
    }
}

#[cfg(not(windows))]
mod sys {
    pub fn echo(_: std::net::Ipv4Addr, _: std::time::Duration) -> Option<u32> {
        None
    }
}

/// Открыть страницу сайта сервера в браузере (через explorer — без прав администратора).
pub fn open(url: &str) -> Result<(), String> {
    let ok = [SITE, "https://docs.lasthearth.ru", "https://discord.com/invite/"]
        .iter()
        .any(|p| url == *p || url.starts_with(&format!("{}/", p.trim_end_matches('/'))));
    if !ok {
        return Err("Эту ссылку лаунчер не открывает".into());
    }
    crate::shell::open_url(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_world_time() {
        assert_eq!(world_time("12. May, Year 3, 14:30"), "12 мая, 3 год, 14:30");
        assert_eq!(world_time("что-то другое"), "что-то другое");
    }

    #[test]
    fn markdown_to_plain() {
        let md = "# Сделка\n\n![](https://x/y.png)\nПодойдите к **игроку** и [откройте окно](https://a).\n- пункт <b>жирный</b>\n||спойлер||";
        assert_eq!(plain(md, 500), "Сделка Подойдите к игроку и откройте окно. пункт жирный спойлер");
        let long = "слово ".repeat(100);
        let p = plain(&long, 30);
        assert!(p.ends_with('…') && p.chars().count() <= 31, "{p}");
    }

    #[test]
    fn parses_site_lists() {
        let v: Value = serde_json::from_str(r#"{"news":[{"id":"n1","title":"Сады","content":"**Клумбы**","preview":"https://cdn/p.webp","created_at":"2026-12-12T10:00:00Z"},{"id":"","title":"x"}]}"#).unwrap();
        let n = parse_news(&v);
        assert_eq!(n.len(), 1);
        assert_eq!((n[0].text.as_str(), n[0].art.as_deref(), n[0].url.as_str()), ("Клумбы", Some("https://cdn/p.webp"), "https://lasthearth.ru/news/n1"));
        let v: Value = serde_json::from_str(r#"{"events":[
            {"id":"b","title":"Ярмарка","starts_at":"2026-12-21T16:00:00Z","attendee_count":7,"cover":"data:image/png;base64,AA"},
            {"id":"a","title":"Турнир","starts_at":"2026-12-20T16:00:00Z","location":"Площадь"}]}"#).unwrap();
        let e = parse_events(&v);
        assert_eq!(e.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!((e[1].attendees, e[1].art.is_none()), (7, true));
    }

    #[test]
    fn pings_localhost() {
        assert!(ping("127.0.0.1").is_some());
        assert!(ping("127.0.0.1:42420").is_some());
        assert_eq!(ping("нет-такого-узла.invalid"), None);
    }

    #[test]
    fn only_own_links_open() {
        assert!(open("https://evil.example/").is_err());
        assert!(open("https://lasthearth.ru.evil.example/").is_err());
    }
}
