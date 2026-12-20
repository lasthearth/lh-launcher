//! Чтение манифеста и файлов: по http(s) или с диска (для проверки сборки без сервера).

use std::io::Read;
use std::path::Path;
use std::time::Duration;

use super::manifest::Manifest;

pub fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(5)))
        .timeout_recv_response(Some(Duration::from_secs(20)))
        .timeout_recv_body(Some(Duration::from_secs(15 * 60)))
        .user_agent("LastHearthLauncher/0.1")
        .build()
        .into()
}

pub fn is_http(u: &str) -> bool {
    let l = u.to_ascii_lowercase();
    l.starts_with("http://") || l.starts_with("https://")
}

/// Адрес файла относительно манифеста.
pub fn resolve(base: &str, href: &str) -> String {
    if is_http(href) {
        return href.to_string();
    }
    if is_http(base) {
        let dir = base.rfind('/').map_or(base, |i| &base[..=i]);
        return format!("{dir}{}", encode(href));
    }
    Path::new(base).parent().unwrap_or(Path::new(".")).join(href).to_string_lossy().into_owned()
}

fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/%".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Ссылка, которую примет HTTP-клиент: пробелы и прочие недопустимые знаки — в %XX.
/// В списке модов встречаются ссылки вида `…zip?dl=SheyderMod 2.1.0.zip`.
pub fn tidy_url(u: &str) -> String {
    let mut out = String::with_capacity(u.len());
    for b in u.bytes() {
        if b <= 0x20 || b >= 0x7F || b"\"<>\\^`{|}".contains(&b) {
            out.push_str(&format!("%{b:02X}"));
        } else {
            out.push(b as char);
        }
    }
    out
}

/// Понятная причина, по которой сайт не отдал файл или список.
fn reason(e: &ureq::Error) -> String {
    match e {
        ureq::Error::StatusCode(429) => "Сайт сервера просит подождать — слишком много запросов. Попробуйте через минуту".into(),
        ureq::Error::StatusCode(404) => "На сервере модов нет такого файла. Напишите администрации".into(),
        ureq::Error::StatusCode(c) if *c >= 500 => format!("Сайт сервера сейчас не отвечает (код {c}). Попробуйте чуть позже"),
        ureq::Error::StatusCode(c) => format!("Сервер модов ответил ошибкой (код {c}). Напишите администрации"),
        ureq::Error::Timeout(_) => "Сайт сервера отвечает слишком долго. Попробуйте ещё раз".into(),
        _ => "Не достучались до сервера модов. Проверьте интернет и попробуйте ещё раз".into(),
    }
}

/// Сбой, который проходит сам: связь, тайм-аут, перегрузка сайта.
fn transient(e: &ureq::Error) -> bool {
    !matches!(e, ureq::Error::StatusCode(c) if *c != 429 && *c < 500)
}

pub fn open(agent: &ureq::Agent, url: &str) -> Result<Box<dyn Read + Send>, String> {
    if is_http(url) {
        // Четыре попытки с паузой: зависшее соединение (VPN, сбой сети) или перегрузка сайта
        // не должны останавливать игру. Соединение ждём недолго — см. agent().
        let url = &tidy_url(url);
        let mut wait = Duration::from_millis(400);
        for attempt in 1..=4 {
            match agent.get(url).header("Accept", "application/json").call() {
                Ok(resp) => return Ok(Box::new(resp.into_body().into_reader())),
                Err(e) => {
                    log::warn!("{url} (попытка {attempt}): {e}");
                    if attempt == 4 || !transient(&e) {
                        return Err(reason(&e));
                    }
                    std::thread::sleep(wait);
                    wait *= 3;
                }
            }
        }
        unreachable!()
    } else {
        let f = std::fs::File::open(url).map_err(|e| format!("Не нашли файл {url}: {e}"))?;
        Ok(Box::new(f))
    }
}

pub fn manifest(agent: &ureq::Agent, url: &str) -> Result<Manifest, String> {
    let mut buf = Vec::new();
    open(agent, url)?
        .take(4 << 20)
        .read_to_end(&mut buf)
        .map_err(|_| "Список модов загрузился не до конца. Попробуйте ещё раз".to_string())?;
    let text = buf.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&buf);
    let bad = |e: serde_json::Error| format!("Сервер прислал список модов, который лаунчер не понимает. Напишите администрации ({e})");
    let v: serde_json::Value = serde_json::from_slice(text).map_err(bad)?;
    let m = if super::site::looks_like(&v) { super::site::parse(&v)? } else { serde_json::from_value::<Manifest>(v).map_err(bad)? };
    m.validate()?;
    Ok(m)
}

#[cfg(test)]
mod url_tests {
    #[test]
    fn spaces_in_mod_links_are_encoded() {
        assert_eq!(
            super::tidy_url("https://cdn/x+2.1.0_ab.zip?dl=SheyderMod 2.1.0.zip"),
            "https://cdn/x+2.1.0_ab.zip?dl=SheyderMod%202.1.0.zip"
        );
        assert_eq!(super::tidy_url("https://cdn/a%20b.zip?x=1&y=2"), "https://cdn/a%20b.zip?x=1&y=2");
        assert_eq!(super::tidy_url("https://cdn/мод.zip"), "https://cdn/%D0%BC%D0%BE%D0%B4.zip");
    }
}
