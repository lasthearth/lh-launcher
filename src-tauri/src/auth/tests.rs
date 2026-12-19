//! Вход целиком на поддельном сервере входа (настоящий Logto не трогаем).

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use super::*;

#[test]
fn base64url_roundtrip() {
    for data in [&b""[..], b"f", b"fo", b"foo", b"foob", b"\xff\xfe\x00 hello"] {
        assert_eq!(b64url_decode(&b64url(data)).unwrap(), data);
    }
    // RFC 7636, приложение B
    let v = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
    assert_eq!(b64url(&Sha256::digest(v.as_bytes())), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    assert_eq!(dec("a%20b+c%2Fd"), "a b c/d");
}

#[cfg(windows)]
#[test]
fn dpapi_roundtrip() {
    let blob = sys::protect(b"refresh-123").unwrap();
    assert_ne!(blob, b"refresh-123");
    assert_eq!(sys::unprotect(&blob).unwrap(), b"refresh-123");
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

fn form(body: &str) -> HashMap<String, String> {
    body.split('&').filter_map(|kv| kv.split_once('=')).map(|(k, v)| (k.to_string(), dec(v))).collect()
}

fn fake_id_token(sub: &str) -> String {
    let payload = serde_json::json!({ "sub": sub, "username": "ingvar", "name": "Ingvar" });
    format!("{}.{}.sig", b64url(b"{\"alg\":\"none\"}"), b64url(payload.to_string().as_bytes()))
}

/// Сервер входа + API: discovery, token (code и refresh), revocation, /v1/users/{id}.
fn fake_server(challenge: Arc<Mutex<String>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let b = base.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut r = BufReader::new(stream.try_clone().unwrap());
            let mut first = String::new();
            r.read_line(&mut first).unwrap();
            let mut len = 0usize;
            let mut auth = String::new();
            loop {
                let mut h = String::new();
                r.read_line(&mut h).unwrap();
                if h.trim().is_empty() {
                    break;
                }
                let lower = h.to_ascii_lowercase();
                if let Some(v) = lower.strip_prefix("content-length:") {
                    len = v.trim().parse().unwrap();
                }
                if lower.starts_with("authorization:") {
                    auth = h.trim().to_string();
                }
            }
            let mut body = vec![0u8; len];
            r.read_exact(&mut body).unwrap();
            let body = String::from_utf8(body).unwrap();
            let path = first.split_whitespace().nth(1).unwrap().to_string();

            let (code, json) = if path == "/oidc/.well-known/openid-configuration" {
                (200, serde_json::json!({
                    "authorization_endpoint": format!("{b}/oidc/auth"),
                    "token_endpoint": format!("{b}/oidc/token"),
                    "revocation_endpoint": format!("{b}/oidc/token/revocation"),
                }))
            } else if path == "/oidc/token" {
                let f = form(&body);
                assert_eq!(f["client_id"], "launcher-app");
                assert_eq!(f["resource"], b, "токен — для API сайта");
                match f["grant_type"].as_str() {
                    "authorization_code" => {
                        assert_eq!(f["code"], "good-code");
                        let expect = challenge.lock().unwrap().clone();
                        assert_eq!(b64url(&Sha256::digest(f["code_verifier"].as_bytes())), expect, "PKCE");
                        (200, serde_json::json!({ "access_token": "acc-1", "refresh_token": "ref-1", "id_token": fake_id_token("u42"), "expires_in": 3600 }))
                    }
                    "refresh_token" if f["refresh_token"] == "ref-1" => {
                        (200, serde_json::json!({ "access_token": "acc-2", "refresh_token": "ref-2", "id_token": fake_id_token("u42"), "expires_in": 3600 }))
                    }
                    _ => (400, serde_json::json!({ "error": "invalid_grant" })),
                }
            } else if path == "/oidc/token/revocation" {
                (200, serde_json::json!({}))
            } else if path == "/v1/users/u42" {
                assert!(auth.ends_with("acc-1") || auth.ends_with("acc-2"), "{auth}");
                (200, serde_json::json!({ "user_id": "u42", "user_game_name": "Ингвар Рыжий", "user_name": "ingvar", "avatar": { "x96": "https://img/x96.webp" } }))
            } else {
                (404, serde_json::json!({}))
            };
            let text = json.to_string();
            let mut s = stream;
            let _ = write!(s, "HTTP/1.1 {code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}", text.len());
        }
    });
    base
}

#[test]
fn login_refresh_logout() {
    let challenge = Arc::new(Mutex::new(String::new()));
    let base = fake_server(challenge.clone());
    let tmp = tempfile::tempdir().unwrap();
    let profile = Profile::at(tmp.path());
    crate::config::update(&profile, |c| {
        c["logtoEndpoint"] = serde_json::json!(base);
        c["apiUrl"] = serde_json::json!(base);
        c["logtoAppId"] = serde_json::json!("launcher-app");
    })
    .unwrap();
    let mut cfg = AuthConfig::load(&profile);
    cfg.port = free_port();

    // «Браузер»: запоминает PKCE-вызов и возвращается на адрес лаунчера с кодом
    let ch = challenge.clone();
    let user = login_with(&profile, &cfg, &move |url: &str| {
        let q = url.split_once('?').unwrap().1;
        assert_eq!(query_param(q, "code_challenge_method").as_deref(), Some("S256"));
        assert!(query_param(q, "scope").unwrap().contains("offline_access"));
        *ch.lock().unwrap() = query_param(q, "code_challenge").unwrap();
        let back = format!("{}?code=good-code&state={}", query_param(q, "redirect_uri").unwrap(), query_param(q, "state").unwrap());
        std::thread::spawn(move || {
            // Сначала лишний запрос, как favicon у браузера, — лаунчер его пропускает
            let _ = ureq::get(&back.replace("/callback?", "/favicon.ico?")).call();
            let page = ureq::get(&back).call().unwrap().body_mut().read_to_string().unwrap();
            assert!(page.contains("Готово"));
        });
        Ok(())
    })
    .unwrap();
    assert_eq!(user, User { id: "u42".into(), name: "Ингвар Рыжий".into(), account: "ingvar".into(), avatar: Some("https://img/x96.webp".into()) });
    assert!(token_file(&profile).exists());
    assert!(!std::fs::read(token_file(&profile)).unwrap().windows(5).any(|w| w == b"ref-1"), "токен на диске — только зашифрованный");

    // Новый запуск лаунчера: сессии в памяти нет, тихо входим по сохранённому токену
    *SESSION.lock().unwrap() = None;
    let st = status(&profile);
    assert!(st.available);
    assert_eq!(st.user.unwrap().name, "Ингвар Рыжий");
    assert_eq!(access_token(&profile).as_deref(), Some("acc-2"));

    // Чужой state — отказ
    *SESSION.lock().unwrap() = None;
    cfg.port = free_port();
    let err = login_with(&profile, &cfg, &move |url: &str| {
        let q = url.split_once('?').unwrap().1;
        let back = format!("{}?code=good-code&state=forged", query_param(q, "redirect_uri").unwrap());
        std::thread::spawn(move || {
            let _ = ureq::get(&back).call();
        });
        Ok(())
    })
    .unwrap_err();
    assert!(err.contains("не сошёлся"), "{err}");

    logout(&profile);
    assert!(!token_file(&profile).exists());
    assert!(status(&profile).user.is_none());
}
