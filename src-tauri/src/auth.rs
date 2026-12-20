//! Вход по аккаунту Last Hearth — тот же Logto, что и на сайте.
//!
//! Как это выглядит для игрока: «Войти» → открывается браузер со знакомой страницей входа
//! (если на сайте уже вошли — сразу «готово») → браузер показывает «можно вернуться
//! в лаунчер», а лаунчер уже знает, кто вы. Пароль лаунчер не видит вовсе.
//!
//! Устройство (OAuth 2.0 для нативных приложений, RFC 8252):
//! - код авторизации с PKCE (S256), без секрета клиента;
//! - возврат на `http://localhost:47823/callback` — лаунчер на время входа слушает этот порт
//!   на 127.0.0.1 и ::1 (браузер может пойти на localhost по любому из них);
//! - браузер открываем от имени рабочего стола (`shell::open_url`) — обычным, без прав
//!   администратора; не открылся — в окне есть «Открыть снова» и «Скопировать ссылку»;
//! - refresh-токен хранится в `auth.bin`, зашифрованный DPAPI (прочитать может только
//!   этот пользователь Windows), access-токен — только в памяти;
//! - профиль — `GET /v1/users/{sub}` из API сайта.
//!
//! Нужно приложение типа «Native» в Logto (адрес возврата — выше). Его id — в launcher.json
//! (`logtoAppId`) или в `DEFAULT_APP_ID`. Пока id нет, вход в интерфейсе выключен.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::modpack::Profile;

pub const DEFAULT_ENDPOINT: &str = "https://logto.lasthearth.ru";
pub const DEFAULT_API: &str = "https://api.lasthearth.ru";
/// id нативного приложения лаунчера в Logto. Пусто — пока администрация его не завела.
pub const DEFAULT_APP_ID: &str = "lut7pstwacx6cxy27oqj1";
pub const REDIRECT_PORT: u16 = 47823;
const SCOPES: &str = "openid profile offline_access";
const LOGIN_TIMEOUT: Duration = Duration::from_secs(5 * 60);

#[derive(Clone, Debug)]
pub struct AuthConfig {
    pub endpoint: String,
    pub app_id: String,
    /// API сайта: он же аудитория (resource) токена
    pub api: String,
    pub port: u16,
}

impl AuthConfig {
    pub fn load(profile: &Profile) -> AuthConfig {
        let cfg = crate::config::read(profile);
        let get = |k: &str, d: &str| cfg.get(k).and_then(|v| v.as_str()).filter(|s| !s.is_empty()).unwrap_or(d).trim_end_matches('/').to_string();
        AuthConfig {
            endpoint: get("logtoEndpoint", DEFAULT_ENDPOINT),
            app_id: get("logtoAppId", DEFAULT_APP_ID),
            api: get("apiUrl", DEFAULT_API),
            port: REDIRECT_PORT,
        }
    }

    fn redirect_uri(&self) -> String {
        format!("http://localhost:{}/callback", self.port)
    }
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct User {
    pub id: String,
    /// Имя персонажа на сервере, иначе — имя аккаунта
    pub name: String,
    pub account: String,
    pub avatar: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AuthStatus {
    /// Вход подключён (есть id приложения в Logto)
    pub available: bool,
    pub user: Option<User>,
}

#[derive(Deserialize)]
struct Discovery {
    authorization_endpoint: String,
    token_endpoint: String,
    #[serde(default)]
    revocation_endpoint: Option<String>,
}

#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    id_token: Option<String>,
    #[serde(default)]
    expires_in: Option<u64>,
}

#[allow(dead_code)]
struct Session {
    user: User,
    access: String,
    expires: Instant,
}

static SESSION: Mutex<Option<Session>> = Mutex::new(None);
static CANCEL: AtomicBool = AtomicBool::new(false);
/// Ссылка на страницу входа, пока идёт вход: открыть снова или скопировать.
static PENDING_URL: Mutex<Option<String>> = Mutex::new(None);

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(5)))
        .timeout_global(Some(Duration::from_secs(20)))
        .user_agent("LastHearthLauncher/0.1")
        .build()
        .into()
}

fn net_err<E: std::fmt::Display>(e: E) -> String {
    log::warn!("auth: {e}");
    "Не достучались до сервера входа. Проверьте интернет и попробуйте ещё раз".into()
}

fn discover(cfg: &AuthConfig) -> Result<Discovery, String> {
    discover_once(cfg).or_else(|_| discover_once(cfg)).or_else(|_| discover_once(cfg))
}

fn discover_once(cfg: &AuthConfig) -> Result<Discovery, String> {
    agent()
        .get(&format!("{}/oidc/.well-known/openid-configuration", cfg.endpoint))
        .call()
        .map_err(net_err)?
        .body_mut()
        .read_json()
        .map_err(net_err)
}

// ---------- мелочи: случайность, base64url, URL ----------

fn random_token(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).expect("системный генератор случайных чисел");
    b64url(&buf)
}

fn b64url(data: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(data.len() * 4 / 3 + 3);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..=c.len() {
            out.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

fn b64url_decode(s: &str) -> Option<Vec<u8>> {
    let val = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            _ => return None,
        } as u32)
    };
    let bytes: Vec<u8> = s.bytes().filter(|&b| b != b'=').collect();
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
    for c in bytes.chunks(4) {
        let mut n = 0u32;
        for (i, &b) in c.iter().enumerate() {
            n |= val(b)? << (18 - 6 * i);
        }
        for i in 0..c.len().saturating_sub(1) {
            out.push((n >> (16 - 8 * i)) as u8);
        }
    }
    Some(out)
}

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

fn dec(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() => {
                if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                    out.push(v);
                    i += 3;
                    continue;
                }
                out.push(b'%');
            }
            b'+' => out.push(b' '),
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn query_param(query: &str, key: &str) -> Option<String> {
    query.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        (k == key).then(|| dec(v))
    })
}

// ---------- хранение refresh-токена ----------

fn token_file(profile: &Profile) -> std::path::PathBuf {
    profile.root.join("auth.bin")
}

fn save_refresh(profile: &Profile, token: &str) {
    if let Some(blob) = sys::protect(token.as_bytes()) {
        let _ = std::fs::create_dir_all(&profile.root);
        let _ = std::fs::write(token_file(profile), blob);
    }
}

fn load_refresh(profile: &Profile) -> Option<String> {
    let blob = std::fs::read(token_file(profile)).ok()?;
    String::from_utf8(sys::unprotect(&blob)?).ok()
}

// ---------- токены и профиль ----------

/// Кто вошёл: из id_token (пришёл напрямую с сервера входа по TLS — подпись не проверяем,
/// это только для показа), затем уточняем игровое имя в API сайта.
fn user_from(cfg: &AuthConfig, tokens: &Tokens) -> Result<User, String> {
    let claims: serde_json::Value = tokens
        .id_token
        .as_deref()
        .and_then(|t| t.split('.').nth(1))
        .and_then(b64url_decode)
        .and_then(|b| serde_json::from_slice(&b).ok())
        .ok_or("Сервер входа не прислал, кто вы. Попробуйте ещё раз")?;
    let s = |k: &str| claims.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_string();
    let mut user = User {
        id: s("sub"),
        account: if s("username").is_empty() { s("name") } else { s("username") },
        name: if s("name").is_empty() { s("username") } else { s("name") },
        avatar: Some(s("picture")).filter(|p| !p.is_empty()),
    };
    // Профиль на сайте: имя персонажа и аватар. Не вышло — не беда, хватит данных входа.
    if let Ok(mut resp) = agent()
        .get(&format!("{}/v1/users/{}", cfg.api, enc(&user.id)))
        .header("Authorization", &format!("Bearer {}", tokens.access_token))
        .call()
    {
        if let Ok(p) = resp.body_mut().read_json::<serde_json::Value>() {
            let pick = |a: &str, b: &str| p.get(a).or_else(|| p.get(b)).and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(str::to_string);
            if let Some(n) = pick("user_game_name", "userGameName") {
                user.name = n;
            }
            if let Some(n) = pick("user_name", "userName") {
                user.account = n;
            }
            if let Some(a) = p.get("avatar").and_then(|a| a.get("x96")).and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                user.avatar = Some(a.to_string());
            }
        }
    }
    Ok(user)
}

fn remember(profile: &Profile, cfg: &AuthConfig, tokens: Tokens) -> Result<User, String> {
    let user = user_from(cfg, &tokens)?;
    if let Some(r) = &tokens.refresh_token {
        save_refresh(profile, r);
    }
    *SESSION.lock().unwrap() = Some(Session {
        user: user.clone(),
        access: tokens.access_token,
        expires: Instant::now() + Duration::from_secs(tokens.expires_in.unwrap_or(3600).saturating_sub(60)),
    });
    Ok(user)
}

fn refresh(profile: &Profile, cfg: &AuthConfig) -> Result<User, String> {
    let token = load_refresh(profile).ok_or("Вы не вошли")?;
    let d = discover(cfg)?;
    let resp = agent().post(&d.token_endpoint).send_form([
        ("grant_type", "refresh_token"),
        ("refresh_token", token.as_str()),
        ("client_id", cfg.app_id.as_str()),
        ("resource", cfg.api.as_str()),
    ]);
    match resp {
        Ok(mut r) => {
            let t: Tokens = r.body_mut().read_json().map_err(net_err)?;
            remember(profile, cfg, t)
        }
        // Токен отозван или протух — забываем, войти придётся заново
        Err(ureq::Error::StatusCode(400 | 401)) => {
            let _ = std::fs::remove_file(token_file(profile));
            Err("Вход устарел — войдите ещё раз".into())
        }
        Err(e) => Err(net_err(e)),
    }
}

// ---------- для команд ----------

pub fn status(profile: &Profile) -> AuthStatus {
    let cfg = AuthConfig::load(profile);
    let available = !cfg.app_id.is_empty();
    if !available {
        return AuthStatus { available, user: None };
    }
    if let Some(s) = SESSION.lock().unwrap().as_ref() {
        return AuthStatus { available, user: Some(s.user.clone()) };
    }
    // Запуск лаунчера: тихо входим по сохранённому токену
    let user = if token_file(profile).exists() { refresh(profile, &cfg).ok() } else { None };
    AuthStatus { available, user }
}

/// Действующий access-токен для API сайта (обновляется сам).
/// Пригодится для запросов к API от имени игрока (новости, тикеты).
#[allow(dead_code)]
pub fn access_token(profile: &Profile) -> Option<String> {
    {
        let s = SESSION.lock().unwrap();
        if let Some(s) = s.as_ref().filter(|s| s.expires > Instant::now()) {
            return Some(s.access.clone());
        }
    }
    refresh(profile, &AuthConfig::load(profile)).ok()?;
    SESSION.lock().unwrap().as_ref().map(|s| s.access.clone())
}

/// Ссылка на страницу входа, пока лаунчер ждёт ответа браузера.
pub fn pending_url() -> Option<String> {
    PENDING_URL.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Открыть страницу входа ещё раз.
pub fn reopen() -> Result<(), String> {
    let url = pending_url().ok_or("Вход уже закончился")?;
    crate::shell::open_url(&url)
}

pub fn cancel() {
    CANCEL.store(true, Ordering::SeqCst);
}

pub fn login(profile: &Profile) -> Result<User, String> {
    let cfg = AuthConfig::load(profile);
    if cfg.app_id.is_empty() {
        return Err("Вход через лаунчер скоро появится — администрация его ещё подключает".into());
    }
    login_with(profile, &cfg, &|url| open_browser(url))
}

/// Браузер — обычный, без прав администратора (см. `shell`).
fn open_browser(url: &str) -> Result<(), String> {
    crate::shell::open_url(url)
}

pub fn login_with(profile: &Profile, cfg: &AuthConfig, open: &dyn Fn(&str) -> Result<(), String>) -> Result<User, String> {
    CANCEL.store(false, Ordering::SeqCst);
    let d = discover(cfg)?;
    let busy = || format!("Порт {} занят другой программой — закройте её или перезапустите лаунчер", cfg.port);
    let mut listeners = vec![TcpListener::bind(("127.0.0.1", cfg.port)).map_err(|_| busy())?];
    // localhost может открыться и по IPv6; нет IPv6 — хватит и первого
    if let Ok(v6) = TcpListener::bind(("::1", cfg.port)) {
        listeners.push(v6);
    }
    for l in &listeners {
        l.set_nonblocking(true).map_err(|e| e.to_string())?;
    }

    let verifier = random_token(48);
    let challenge = b64url(&Sha256::digest(verifier.as_bytes()));
    let state = random_token(24);
    let url = format!(
        "{}?client_id={}&redirect_uri={}&response_type=code&scope={}&resource={}&code_challenge={}&code_challenge_method=S256&state={}&prompt=consent",
        d.authorization_endpoint,
        enc(&cfg.app_id),
        enc(&cfg.redirect_uri()),
        enc(SCOPES),
        enc(&cfg.api),
        challenge,
        state
    );
    *PENDING_URL.lock().unwrap_or_else(|e| e.into_inner()) = Some(url.clone());
    struct Clear;
    impl Drop for Clear {
        fn drop(&mut self) {
            *PENDING_URL.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
    }
    let _clear = Clear;
    if let Err(e) = open(&url) {
        // окно покажет «Открыть снова» и «Скопировать ссылку» — ждём дальше
        log::warn!("вход: {e}");
    }

    let started = Instant::now();
    let code = loop {
        if CANCEL.load(Ordering::SeqCst) {
            return Err("Вход отменён".into());
        }
        if started.elapsed() > LOGIN_TIMEOUT {
            return Err("Не дождались входа в браузере. Попробуйте ещё раз".into());
        }
        let mut got = None;
        for l in &listeners {
            match l.accept() {
                Ok((stream, _)) => {
                    if let Some(result) = handle_callback(stream, &state) {
                        got = Some(result);
                        break;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(e) => return Err(e.to_string()),
            }
        }
        match got {
            Some(result) => break result?,
            None => std::thread::sleep(Duration::from_millis(100)),
        }
    };

    let mut resp = agent()
        .post(&d.token_endpoint)
        .send_form([
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("redirect_uri", cfg.redirect_uri().as_str()),
            ("client_id", cfg.app_id.as_str()),
            ("code_verifier", verifier.as_str()),
            ("resource", cfg.api.as_str()),
        ])
        .map_err(net_err)?;
    let tokens: Tokens = resp.body_mut().read_json().map_err(net_err)?;
    remember(profile, cfg, tokens)
}

/// Разобрать запрос браузера на /callback и ответить ему страничкой.
/// None — это был не наш запрос (например, favicon), ждём дальше.
fn handle_callback(mut stream: TcpStream, state: &str) -> Option<Result<String, String>> {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut line = String::new();
    BufReader::new(&stream).read_line(&mut line).ok()?;
    let target = line.split_whitespace().nth(1)?;
    let Some(query) = target.strip_prefix("/callback?") else {
        let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        return None;
    };
    let result = if query_param(query, "state").as_deref() != Some(state) {
        Err("Ответ сервера входа не сошёлся с запросом. Попробуйте ещё раз".to_string())
    } else if let Some(code) = query_param(query, "code") {
        Ok(code)
    } else {
        let why = query_param(query, "error").unwrap_or_default();
        Err(if why == "access_denied" { "Вход отменён".into() } else { format!("Сервер входа отказал ({why})") })
    };
    let (title, text) = match &result {
        Ok(_) => ("Готово", "Можно закрыть эту вкладку и вернуться в лаунчер."),
        Err(_) => ("Не получилось", "Вернитесь в лаунчер — там написано, что пошло не так."),
    };
    let html = format!(
        "<!doctype html><html lang=ru><meta charset=utf-8><title>Last Hearth</title>\
<body style=\"margin:0;height:100vh;display:grid;place-items:center;background:#080605;color:#e9dfc9;font:16px/1.6 system-ui,sans-serif\">\
<div style=\"text-align:center\"><div style=\"font-size:13px;letter-spacing:.18em;color:#d6b57a;text-transform:uppercase\">Last Hearth</div>\
<h1 style=\"font-weight:600;margin:12px 0 6px\">{title}</h1><p style=\"margin:0;color:#b7aa92\">{text}</p></div>"
    );
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}",
        html.len()
    );
    Some(result)
}

pub fn logout(profile: &Profile) {
    let cfg = AuthConfig::load(profile);
    if let (Some(token), Ok(d)) = (load_refresh(profile), discover(&cfg)) {
        if let Some(rev) = d.revocation_endpoint {
            let _ = agent().post(&rev).send_form([("token", token.as_str()), ("client_id", cfg.app_id.as_str())]);
        }
    }
    let _ = std::fs::remove_file(token_file(profile));
    *SESSION.lock().unwrap() = None;
}

// ---------- DPAPI ----------

#[cfg(windows)]
mod sys {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB};

    fn run(data: &[u8], protect: bool) -> Option<Vec<u8>> {
        let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
        let ok = unsafe {
            if protect {
                CryptProtectData(&input, std::ptr::null(), std::ptr::null(), std::ptr::null(), std::ptr::null(), 0, &mut out)
            } else {
                CryptUnprotectData(&input, std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), std::ptr::null(), 0, &mut out)
            }
        };
        if ok == 0 || out.pbData.is_null() {
            return None;
        }
        let v = unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec() };
        unsafe { LocalFree(out.pbData as _) };
        Some(v)
    }

    pub fn protect(data: &[u8]) -> Option<Vec<u8>> {
        run(data, true)
    }

    pub fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
        run(data, false)
    }
}

#[cfg(not(windows))]
mod sys {
    pub fn protect(_: &[u8]) -> Option<Vec<u8>> {
        None
    }
    pub fn unprotect(_: &[u8]) -> Option<Vec<u8>> {
        None
    }
}

#[cfg(test)]
mod tests;
