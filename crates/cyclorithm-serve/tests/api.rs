//! Сквозной тест сервера по loopback: бинарь на свободном порту,
//! HTTP вручную по TCP (без клиентских зависимостей).

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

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

/// Запущенный сервер; на drop — kill.
struct Server {
    child: Child,
    port: u16,
}

impl Server {
    fn spawn() -> Self {
        let port = free_port();
        let child = Command::new(env!("CARGO_BIN_EXE_cyclo-serve"))
            .env("CYCLO_PORT", port.to_string())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("сервер обязан запускаться");
        let server = Self { child, port };
        // Ждём /health (до 10 c).
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Ok((code, _)) = http(port, "GET /health HTTP/1.1\r\nConnection: close\r\n\r\n")
                && code == 200
            {
                return server;
            }
            if Instant::now() > deadline {
                panic!("сервер не поднялся за 10 c");
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn free_port() -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("свободный порт");
    listener.local_addr().unwrap().port()
}

/// Сырой HTTP-запрос → (код, тело). `Connection: close`, чтобы сервер
/// закрыл соединение и чтение дошло до конца.
fn http(port: u16, head: &str) -> std::io::Result<(u16, String)> {
    http_body(port, head, b"")
}

fn http_body(port: u16, head: &str, body: &[u8]) -> std::io::Result<(u16, String)> {
    let mut s = TcpStream::connect(("127.0.0.1", port))?;
    write!(
        s,
        "{head}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    s.write_all(body)?;
    let mut buf = Vec::new();
    s.read_to_end(&mut buf)?;
    let text = String::from_utf8(buf).expect("ответ — UTF-8");
    let mut parts = text.splitn(2, "\r\n\r\n");
    let status = parts
        .next()
        .expect("статус")
        .lines()
        .next()
        .expect("строка");
    let code: u16 = status
        .split_whitespace()
        .nth(1)
        .expect("код")
        .parse()
        .expect("число");
    Ok((code, parts.next().unwrap_or("").to_owned()))
}

fn post(server: &Server, body: &serde_json::Value) -> (u16, serde_json::Value) {
    let bytes = serde_json::to_vec(body).unwrap();
    let (code, text) = http_body(server.port, "POST /run HTTP/1.1", &bytes).expect("запрос");
    let json: serde_json::Value = serde_json::from_str(&text).expect("тело — JSON");
    (code, json)
}

fn post_raw(server: &Server, body: &[u8]) -> (u16, serde_json::Value) {
    let (code, text) = http_body(server.port, "POST /run HTTP/1.1", body).expect("запрос");
    let json: serde_json::Value = serde_json::from_str(&text).expect("тело — JSON");
    (code, json)
}

#[test]
fn api_end_to_end() {
    let server = Server::spawn();

    // health.
    assert_eq!(
        http(
            server.port,
            "GET /health HTTP/1.1\r\nConnection: close\r\n\r\n"
        )
        .expect("запрос"),
        (200, "ok".to_owned())
    );

    // healthcheck для Docker.
    let status = Command::new(env!("CARGO_BIN_EXE_cyclo-serve"))
        .arg("--healthcheck")
        .env("CYCLO_PORT", server.port.to_string())
        .status()
        .expect("healthcheck");
    assert!(status.success());

    // run: ответ — массив событий.
    let (code, json) = post(
        &server,
        &serde_json::json!({
            "code": SRC,
            "params": {"start": "2026-01-05", "end": "+2d"}
        }),
    );
    assert_eq!(code, 200);
    let events = json.as_array().expect("массив событий");
    let times: Vec<&str> = events.iter().map(|e| e["time"].as_str().unwrap()).collect();
    assert_eq!(times, vec!["2026-01-05T12:00:00", "2026-01-06T12:00:00"]);

    // libs: use резолвится из памяти.
    let src =
        "use \"lib.cyclo\";\n".to_owned() + &SRC.replace("0h: DAY();", "[early(at)] 0h: DAY();");
    let (code, json) = post(
        &server,
        &serde_json::json!({
            "code": src,
            "params": {
                "start": "2026-01-05T00:00:00",
                "end": "+1d",
                "libs": {"lib.cyclo": "pred early(at) = hour(at) < 12;"}
            }
        }),
    );
    assert_eq!(code, 200);
    assert_eq!(json.as_array().unwrap().len(), 1);

    // Ошибка движка — 422 с текстом.
    let (code, json) = post(
        &server,
        &serde_json::json!({
            "code": "schedule \"X\" {}",
            "params": {"start": "2026-01-05", "end": "+1d"}
        }),
    );
    assert_eq!(code, 422);
    assert!(!json["error"].as_str().unwrap().is_empty());

    // Битый JSON и кривая структура — 400.
    let (code, json) = post_raw(&server, b"{{{");
    assert_eq!(code, 400);
    assert_eq!(json["error"], "invalid json");
    let (code, json) = post(
        &server,
        &serde_json::json!({"code": SRC, "params": {"start": "2026-01-05"}}),
    );
    assert_eq!(code, 400);
    assert_eq!(json["error"], "params.end is required");

    // Мимо — 404.
    assert_eq!(
        http(
            server.port,
            "GET /nope HTTP/1.1\r\nConnection: close\r\n\r\n"
        )
        .expect("запрос")
        .0,
        404
    );
}

#[test]
fn body_limit_is_413() {
    let server = Server::spawn();
    let big = vec![b' '; 8 * 1024 * 1024 + 1];
    let (code, text) = http_body(server.port, "POST /run HTTP/1.1", &big).expect("запрос");
    assert_eq!(code, 413);
    let json: serde_json::Value = serde_json::from_str(&text).expect("JSON");
    assert_eq!(json["error"], "body too large");
}
