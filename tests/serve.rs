use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// A `serve` process on a port the system picked, so the test never collides with a real one.
struct Page {
    child: Child,
    port: u16,
}

impl Page {
    fn start(root: &Path, config: &Path) -> Page {
        let mut child = Command::new(env!("CARGO_BIN_EXE_sleepytoken"))
            .env("SLEEPYTOKEN_HOME", root)
            .env("HOME", root)
            .env("PATH", root)
            .env("NO_COLOR", "1")
            .arg("--config")
            .arg(config)
            .args(["serve", "--port", "0", "--no-open"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        // `serving http://127.0.0.1:41234 · reads … · Ctrl-C stops`
        let port = line
            .split("http://127.0.0.1:")
            .nth(1)
            .and_then(|rest| rest.split_whitespace().next())
            .and_then(|port| port.parse().ok())
            .unwrap_or_else(|| panic!("no port in the start line: {line:?}"));
        Page { child, port }
    }

    fn get(&self, path: &str) -> (u16, String) {
        self.ask(&format!(
            "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n",
            self.port
        ))
    }

    fn ask(&self, request: &str) -> (u16, String) {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        let mut raw = String::new();
        stream.read_to_string(&mut raw).unwrap();
        let status = raw
            .lines()
            .next()
            .and_then(|line| line.split(' ').nth(1))
            .and_then(|code| code.parse().ok())
            .unwrap_or(0);
        let body = raw
            .split_once("\r\n\r\n")
            .map(|(_, b)| b.to_string())
            .unwrap_or_default();
        (status, body)
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn setup() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().to_path_buf();
    let out = root.join("nights");
    let night = out.join("2026-12-08");
    std::fs::create_dir_all(&night).unwrap();
    std::fs::write(
        night.join("events.jsonl"),
        concat!(
            r#"{"t":"2026-12-08T23:00:00+05:30","kind":"start","msg":"night of 2026-12-08"}"#,
            "\n",
            r#"{"t":"2026-12-08T23:10:00+05:30","kind":"agent","agent":"claude","msg":"\u001b[2m42% left\u001b[0m","text":"42% left"}"#,
            "\n"
        ),
    )
    .unwrap();
    std::fs::write(night.join("REPORT.md"), "# Done\n\nmade hello.txt\n").unwrap();
    let config = root.join("config.toml");
    std::fs::write(&config, format!("out = {:?}\n", out.display().to_string())).unwrap();
    (tmp, root, config)
}

fn wait_until_answered(page: &Page, path: &str) -> (u16, String) {
    // The listener is bound before the line is printed, but a loaded machine can still need a
    // moment to reach `accept`.
    let start = Instant::now();
    loop {
        if let Ok(stream) = TcpStream::connect(("127.0.0.1", page.port)) {
            drop(stream);
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "serve never listened"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    page.get(path)
}

#[test]
fn the_page_serves_status_the_night_and_the_report() {
    let (_tmp, root, config) = setup();
    let page = Page::start(&root, &config);

    let (status, html) = wait_until_answered(&page, "/");
    assert_eq!(status, 200, "{html}");
    assert!(html.contains("<title>sleepytoken</title>"), "{html}");
    // Nothing on the page comes from the internet: it has to work with the network off.
    assert!(!html.contains("src=\"http"), "an external script is loaded");

    let (status, body) = page.get("/api/status");
    assert_eq!(status, 200, "{body}");
    let json: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert!(json["agents"].is_array(), "{body}");
    // Compared as a path: Windows writes the same folder with a `\` between the two.
    assert_eq!(
        std::path::Path::new(json["night"].as_str().unwrap()),
        root.join("nights").join("2026-12-08")
    );

    let (status, body) = page.get("/api/night");
    assert_eq!(status, 200, "{body}");
    let json: serde_json::Value = serde_json::from_str(&body).unwrap();
    // No closing event yet, so the night is still going as far as the page can tell.
    assert_eq!(json["running"], true);
    assert_eq!(json["next"], 2);
    // The plain copy of the line is what a page shows, not the escape codes.
    assert_eq!(json["events"][1]["text"], "42% left");

    let (status, body) = page.get("/api/night?after=2");
    assert_eq!(status, 200, "{body}");
    let json: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(json["events"].as_array().unwrap().len(), 0);

    // The night ends: the page says so, and only the new event comes back.
    let log = root.join("nights/2026-12-08/events.jsonl");
    let mut text = std::fs::read_to_string(&log).unwrap();
    text.push_str("{\"t\":\"2026-12-08T07:59:00+05:30\",\"kind\":\"end\",\"msg\":\"1 done\"}\n");
    std::fs::write(&log, text).unwrap();
    let (status, body) = page.get("/api/night?after=2");
    assert_eq!(status, 200, "{body}");
    let json: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(json["running"], false);
    assert_eq!(json["events"].as_array().unwrap().len(), 1);
    assert_eq!(json["events"][0]["kind"], "end");

    // A night named in the query is read under `out`, and a path is refused outright.
    let (status, body) = page.get("/api/report?night=2026-12-08");
    assert_eq!(status, 200, "{body}");
    let (status, _) = page.get("/api/report?night=../2026-12-08");
    assert_eq!(status, 400);
    let (status, _) = page.get("/api/report?night=%2Ftmp");
    assert_eq!(status, 400);

    let (status, body) = page.get("/api/report");
    assert_eq!(status, 200, "{body}");
    let json: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert!(json["report"].as_str().unwrap().contains("made hello.txt"));
}

#[test]
fn a_pin_from_the_page_is_the_pin_the_command_writes() {
    let (_tmp, root, config) = setup();
    let page = Page::start(&root, &config);
    wait_until_answered(&page, "/api/status");

    let body = r#"{"text":"write the release notes"}"#;
    let (status, answer) = page.ask(&format!(
        "POST /api/pin HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        page.port,
        body.len()
    ));
    assert_eq!(status, 200, "{answer}");
    let json: serde_json::Value = serde_json::from_str(&answer).unwrap();
    assert_eq!(json["pinned"], true);
    assert_eq!(json["already"], false);
    let queue = std::fs::read_to_string(root.join("queue.md")).unwrap();
    assert!(queue.contains("- write the release notes"), "{queue}");

    // The same line pinned through the page and through the command is one task, not two.
    let pinned = Command::new(env!("CARGO_BIN_EXE_sleepytoken"))
        .env("SLEEPYTOKEN_HOME", &root)
        .env("HOME", &root)
        .env("NO_COLOR", "1")
        .arg("--config")
        .arg(&config)
        .args(["pin", "write the release notes"])
        .output()
        .unwrap();
    let printed = String::from_utf8_lossy(&pinned.stdout);
    assert!(printed.contains("already pinned"), "{printed}");
    assert!(pinned.status.success());

    // A pin that is not JSON, or is not typed as JSON, is refused: a page from another origin
    // cannot make this one queue work with a form post.
    let (status, _) = page.ask(&format!(
        "POST /api/pin HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Length: 4\r\n\r\nnope",
        page.port
    ));
    assert_eq!(status, 415);
    let (status, _) = page.ask(&format!(
        "POST /api/pin HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: text/plain\r\nContent-Length: 4\r\n\r\nnope",
        page.port
    ));
    assert_eq!(status, 415);
}

#[test]
fn a_slow_client_does_not_hold_up_the_page() {
    let (_tmp, root, config) = setup();
    let page = Page::start(&root, &config);
    wait_until_answered(&page, "/api/status");

    // A client that connects and sends nothing holds its connection open. Every request used to
    // wait for it, because each one was joined before the next was accepted.
    let idle = TcpStream::connect(("127.0.0.1", page.port)).unwrap();
    let start = Instant::now();
    let (status, body) = page.get("/api/status");
    assert_eq!(status, 200, "{body}");
    assert!(
        start.elapsed() < Duration::from_secs(3),
        "the page waited {:?} for a client that sent nothing",
        start.elapsed()
    );
    drop(idle);
}

#[test]
fn only_this_machine_reaches_the_page() {
    let (_tmp, root, config) = setup();
    let page = Page::start(&root, &config);
    wait_until_answered(&page, "/api/status");

    let (status, _) = page.ask(&format!(
        "GET /api/status HTTP/1.1\r\nHost: 127.0.0.1.nip.io:{}\r\n\r\n",
        page.port
    ));
    assert_eq!(status, 403);
    let (status, _) = page.ask("GET /api/status HTTP/1.1\r\nHost: evil.example\r\n\r\n");
    assert_eq!(status, 403);
    let (status, _) = page.get("/nope");
    assert_eq!(status, 404);
}
