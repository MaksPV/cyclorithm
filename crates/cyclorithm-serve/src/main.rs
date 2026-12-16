//! `cyclo-serve` — stateless HTTP-сервер над ядром Cyclorithm.
//!
//! - `POST /run` — `{"code": "...", "params": {"start": "...", "end": "...", "libs"?: {...}}}`
//!   → JSON-массив событий (как `events` в выводе `cyclo run`);
//! - `GET /health` → `200 ok`;
//! - ошибка запроса → `400`/`413` `{"error": "..."}`;
//! - ошибка ядра → `422` `{"error": "<текст как в stderr CLI>"}`.
//!
//! Состояния нет: исходник в теле запроса, `use` — через `params.libs`
//! (`{путь: текст}`, пути как в `use`). Конфиг: `CYCLO_PORT` (дефолт 8080).

use cyclorithm_core::api::run_schedule;
use cyclorithm_core::datetime::{format_datetime_tz, parse_cli_datetime_zoned};
use serde_json::{Map, Value};
use tiny_http::{Header, Method, Request, Response, Server};

/// Дефолтный порт сервера.
const DEFAULT_PORT: u16 = 8080;
/// Лимит тела запроса: 8 МиБ (защита от гигантских исходников).
const MAX_BODY: u64 = 8 * 1024 * 1024;

type Reply = (u16, String, bool);

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args == ["--healthcheck"] {
        std::process::exit(healthcheck());
    }
    if !args.is_empty() {
        eprintln!("usage: cyclo-serve [--healthcheck]");
        std::process::exit(2);
    }
    std::process::exit(serve());
}

/// Порт из `CYCLO_PORT` (дефолт 8080).
fn port_from_env() -> Result<u16, String> {
    match std::env::var("CYCLO_PORT") {
        Ok(v) => v
            .parse::<u16>()
            .map_err(|_| format!("invalid CYCLO_PORT '{v}'")),
        Err(std::env::VarError::NotPresent) => Ok(DEFAULT_PORT),
        Err(_) => Err("invalid CYCLO_PORT".to_owned()),
    }
}

/// Проверка для Docker HEALTHCHECK без внешних утилит: GET /health
/// на порт из `CYCLO_PORT`; код 0 — здоров, иначе 1.
fn healthcheck() -> i32 {
    use std::io::{Read, Write};
    let port = match port_from_env() {
        Ok(p) => p,
        Err(_) => return 1,
    };
    let timeout = std::time::Duration::from_secs(2);
    let mut stream = match std::net::TcpStream::connect(("127.0.0.1", port)) {
        Ok(s) => s,
        Err(_) => return 1,
    };
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    if write!(stream, "GET /health HTTP/1.1\r\nConnection: close\r\n\r\n").is_err() {
        return 1;
    }
    let mut buf = [0u8; 64];
    match stream.read(&mut buf) {
        Ok(n) => {
            let head = String::from_utf8_lossy(&buf[..n]);
            if head.starts_with("HTTP/1.1 200") || head.starts_with("HTTP/1.0 200") {
                0
            } else {
                1
            }
        }
        Err(_) => 1,
    }
}

fn serve() -> i32 {
    let port = match port_from_env() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let server = match Server::http(format!("0.0.0.0:{port}")) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("cannot bind 0.0.0.0:{port}: {e}");
            return 1;
        }
    };
    eprintln!("cyclo-serve listening on 0.0.0.0:{port}");
    for request in server.incoming_requests() {
        // Каждый запрос — в своём потоке: долгий расчёт не блокирует /health.
        std::thread::spawn(move || handle_request(request));
    }
    0
}

fn handle_request(mut request: Request) {
    let method = request.method().clone();
    let url = request.url().to_owned();
    let body = read_limited(request.as_reader(), MAX_BODY + 1);
    let (code, text, json) = match body {
        Err(_) => (400, json_error("cannot read body"), true),
        Ok(body) if body.len() as u64 > MAX_BODY => (413, json_error("body too large"), true),
        Ok(body) => route(&method, &url, &body),
    };
    let mut response = Response::from_string(text).with_status_code(code);
    let content_type = if json {
        "application/json"
    } else {
        "text/plain; charset=utf-8"
    };
    response = response.with_header(
        Header::from_bytes("Content-Type", content_type).expect("заголовок обязан собираться"),
    );
    let _ = request.respond(response);
    eprintln!("{method} {url} -> {code}");
}

/// Тело запроса до `max_plus_one` байт (больше — обрезать и вернуть как есть:
/// вызыватель сравнивает длину с лимитом).
fn read_limited(reader: &mut dyn std::io::Read, max_plus_one: u64) -> std::io::Result<Vec<u8>> {
    let mut body = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&buf[..n]);
        if body.len() as u64 > max_plus_one {
            break;
        }
    }
    Ok(body)
}

/// Маршрутизация без сети: (код, тело, тело — JSON?).
fn route(method: &Method, url: &str, body: &[u8]) -> Reply {
    let path = url.split('?').next().unwrap_or(url);
    match (method, path) {
        (Method::Get, "/health") => (200, "ok".to_owned(), false),
        (Method::Post, "/run") => match serde_json::from_slice::<Value>(body) {
            Ok(v) => handle_run(&v),
            Err(_) => (400, json_error("invalid json"), true),
        },
        _ => (404, json_error("not found"), true),
    }
}

fn json_error(message: impl AsRef<str>) -> String {
    serde_json::json!({"error": message.as_ref()}).to_string()
}

fn error_reply(code: u16, message: impl AsRef<str>) -> Reply {
    (code, json_error(message), true)
}

fn now_local() -> (i64, Option<i16>) {
    let now = chrono::Local::now();
    let ms = now.timestamp_millis();
    let mins = now.offset().local_minus_utc() / 60;
    (ms, i16::try_from(mins).ok())
}

/// `libs` из `params` (`{путь: текст}`) в пары для фасада.
fn libs_of(params: &Map<String, Value>) -> Result<Vec<(String, String)>, Reply> {
    match params.get("libs") {
        None => Ok(Vec::new()),
        Some(Value::Object(map)) => {
            let mut libs = Vec::with_capacity(map.len());
            for (k, v) in map {
                match v.as_str() {
                    Some(text) => libs.push((k.clone(), text.to_owned())),
                    None => return Err(error_reply(400, "params.libs values must be strings")),
                }
            }
            Ok(libs)
        }
        Some(_) => Err(error_reply(400, "params.libs must be an object")),
    }
}

fn required_str<'a>(map: &'a Map<String, Value>, key: &str, field: &str) -> Result<&'a str, Reply> {
    match map.get(key) {
        None => Err(error_reply(400, format!("{field} is required"))),
        Some(Value::String(s)) => Ok(s),
        Some(_) => Err(error_reply(400, format!("{field} must be a string"))),
    }
}

fn handle_run(body: &Value) -> Reply {
    let Some(obj) = body.as_object() else {
        return error_reply(400, "body must be an object");
    };
    for key in obj.keys() {
        if key != "code" && key != "params" {
            return error_reply(400, format!("unknown field '{key}'"));
        }
    }
    let code = match required_str(obj, "code", "code") {
        Ok(s) => s,
        Err(e) => return e,
    };
    let params = match obj.get("params") {
        None => return error_reply(400, "params is required"),
        Some(Value::Object(p)) => p,
        Some(_) => return error_reply(400, "params must be an object"),
    };
    for key in params.keys() {
        if !matches!(key.as_str(), "start" | "end" | "libs") {
            return error_reply(400, format!("unknown field 'params.{key}'"));
        }
    }
    let start_raw = match required_str(params, "start", "params.start") {
        Ok(s) => s,
        Err(e) => return e,
    };
    let end_raw = match required_str(params, "end", "params.end") {
        Ok(s) => s,
        Err(e) => return e,
    };
    let libs = match libs_of(params) {
        Ok(libs) => libs,
        Err(e) => return e,
    };
    let refs: Vec<(&str, &str)> = libs
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();

    // Короткие формы дат как в CLI; якорь дельты `end` — старт; битые — 422.
    let (now, now_zone) = now_local();
    let (start_ms, start_zone) = match parse_cli_datetime_zoned(start_raw, now, now_zone) {
        Ok(v) => v,
        Err(e) => return error_reply(422, e.to_string()),
    };
    let (end_ms, end_zone) = match parse_cli_datetime_zoned(end_raw, start_ms, None) {
        Ok(v) => v,
        Err(e) => return error_reply(422, e.to_string()),
    };
    let start_norm = format_datetime_tz(start_ms, start_zone);
    let end_norm = format_datetime_tz(end_ms, end_zone);

    match run_schedule(code, &start_norm, &end_norm, &refs) {
        Ok(text) => match serde_json::from_str::<Value>(&text) {
            Ok(mut value) => match value.get_mut("events").map(Value::take) {
                Some(events) => (200, events.to_string(), true),
                None => error_reply(500, "engine output has no events"),
            },
            Err(_) => error_reply(500, "invalid engine output"),
        },
        Err(diag) => error_reply(422, diag.text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = r#"
schedule "T" {
  point B { actions = [ring]; }
  cycle DAY duration = 24h {
    12h: B.ring();
  }
  root_cycle start_time = "2026-01-01T00:00:00", duration = 24h {
    0h: DAY();
  }
}"#;

    fn post(body: &Value) -> (u16, Value) {
        let bytes = serde_json::to_vec(body).unwrap();
        let (code, text, json) = route(&Method::Post, "/run", &bytes);
        assert!(json);
        let value: Value = serde_json::from_str(&text).unwrap();
        (code, value)
    }

    #[test]
    fn health_and_404() {
        assert_eq!(
            route(&Method::Get, "/health", b""),
            (200, "ok".to_owned(), false)
        );
        assert_eq!(route(&Method::Get, "/run", b"").0, 404);
        assert_eq!(route(&Method::Post, "/health", b"").0, 404);
    }

    #[test]
    fn run_returns_event_array() {
        let (code, json) = post(&serde_json::json!({
            "code": SRC,
            "params": {"start": "2026-01-05", "end": "+2d"}
        }));
        assert_eq!(code, 200);
        let events = json.as_array().expect("ответ — массив событий");
        assert_eq!(events.len(), 2);
        assert_eq!(events[0]["time"], "2026-01-05T12:00:00");
        assert_eq!(events[0]["action"], "ring");
        assert_eq!(events[0]["point"], "B");
        assert_eq!(events[0]["point_attrs"], serde_json::json!({}));
        assert_eq!(events[0]["action_attrs"], serde_json::json!({}));
        assert_eq!(events[1]["time"], "2026-01-06T12:00:00");
    }

    #[test]
    fn empty_window_returns_empty_array() {
        let (code, json) = post(&serde_json::json!({
            "code": SRC,
            "params": {"start": "2026-01-05", "end": "2026-01-05"}
        }));
        assert_eq!(code, 200);
        assert_eq!(json, serde_json::json!([]));
    }

    #[test]
    fn libs_are_resolved_from_request() {
        let src = "use \"lib.cyclo\";\n".to_owned()
            + r#"
schedule "T" {
  point B { actions = [ring]; }
  cycle DAY duration = 24h {
    12h: B.ring();
  }
  root_cycle start_time = "2026-01-01T00:00:00", duration = 24h {
    [early(at)] 0h: DAY();
  }
}"#;
        let (code, json) = post(&serde_json::json!({
            "code": src,
            "params": {
                "start": "2026-01-05T00:00:00+03:00",
                "end": "+1d",
                "libs": {"lib.cyclo": "pred early(at) = hour(at) < 12;"}
            }
        }));
        assert_eq!(code, 200);
        let events = json.as_array().unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["time"], "2026-01-05T12:00:00+03:00");

        let (code, missing) = post(&serde_json::json!({
            "code": src,
            "params": {"start": "2026-01-05", "end": "+1d"}
        }));
        assert_eq!(code, 422);
        assert!(
            missing["error"]
                .as_str()
                .unwrap()
                .contains("cannot-read-import")
        );
    }

    #[test]
    fn engine_error_is_422() {
        let (code, json) = post(&serde_json::json!({
            "code": "schedule \"X\" {}",
            "params": {"start": "2026-01-05", "end": "+1d"}
        }));
        assert_eq!(code, 422);
        assert!(!json["error"].as_str().unwrap().is_empty());

        let (code, json) = post(&serde_json::json!({
            "code": SRC,
            "params": {"start": "вчера", "end": "+1d"}
        }));
        assert_eq!(code, 422);
        assert_eq!(json["error"], "invalid-datetime: invalid datetime 'вчера'");
    }

    #[test]
    fn bad_requests_are_400() {
        let bytes = b"{{{";
        assert_eq!(route(&Method::Post, "/run", bytes).0, 400);
        let bytes = b"[1,2]";
        assert_eq!(route(&Method::Post, "/run", bytes).0, 400);

        for body in [
            serde_json::json!({"params": {"start": "2026-01-05", "end": "+1d"}}),
            serde_json::json!({"code": 1, "params": {"start": "2026-01-05", "end": "+1d"}}),
            serde_json::json!({"code": SRC}),
            serde_json::json!({"code": SRC, "params": "x"}),
            serde_json::json!({"code": SRC, "params": {"start": "2026-01-05"}}),
            serde_json::json!({"code": SRC, "params": {"start": 1, "end": "+1d"}}),
            serde_json::json!({"code": SRC, "params": {"start": "2026-01-05", "end": "+1d", "libs": "x"}}),
            serde_json::json!({"code": SRC, "params": {"start": "2026-01-05", "end": "+1d", "libs": {"a": 1}}}),
            serde_json::json!({"code": SRC, "params": {"start": "2026-01-05", "end": "+1d", "n": 1}}),
            serde_json::json!({"code": SRC, "params": {"start": "2026-01-05", "end": "+1d"}, "strat": "x"}),
        ] {
            let (code, json) = post(&body);
            assert_eq!(code, 400, "для {body}");
            assert!(json["error"].as_str().is_some(), "для {body}");
        }
    }
}
