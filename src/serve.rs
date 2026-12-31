//! The local page: `sleepytoken serve` answers on 127.0.0.1 only and reads the files the CLI
//! already writes (`queue.md`, `~/sleepytoken/<date>/events.jsonl`, `REPORT.md`, agent usage).
//!
//! It is one small HTTP/1.1 server on `std`, so the page needs no new dependency and no build
//! step, and it answers only requests whose `Host` is this machine: a page loaded from the
//! internet cannot reach it through a DNS name that resolves to 127.0.0.1.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use serde_json::json;

use crate::config::Config;
use crate::events;
use crate::ideas::Candidate;
use crate::ui;
use crate::util;

/// The port the page listens on unless `--port` names another. Nothing else uses it by default.
pub const DEFAULT_PORT: u16 = 7317;

/// The largest request head (request line plus headers) read: a browser sends a few hundred bytes.
const MAX_HEAD: usize = 16 * 1024;
/// The largest body read: a pin is a sentence, so this is room, not a limit anyone meets.
const MAX_BODY: usize = 64 * 1024;
/// Connections served at once. A browser opens a handful; more than this is not the user.
const MAX_CONNECTIONS: usize = 32;
/// How long the mined ideas are reused before the sources are read again.
const IDEAS_TTL: Duration = Duration::from_secs(60);
/// The most ideas one request answers with, and the fewest.
const MAX_IDEAS: usize = 200;

pub(crate) struct Page {
    cfg: Config,
    port: u16,
    /// The ranked ideas and when they were mined: reading every source takes seconds. Kept
    /// whole, so a request that asks for fewer is answered without mining again.
    ideas: Mutex<Option<(Instant, Vec<Candidate>)>>,
}

pub(crate) struct Request {
    pub method: String,
    pub path: String,
    pub query: String,
    pub host: String,
    pub content_type: String,
    pub body: Vec<u8>,
}

pub(crate) struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub allow: Option<&'static str>,
    pub body: String,
}

impl Response {
    fn json(status: u16, value: &serde_json::Value) -> Response {
        Response {
            status,
            content_type: "application/json; charset=utf-8",
            allow: None,
            body: format!("{value}\n"),
        }
    }

    fn text(status: u16, content_type: &'static str, body: impl Into<String>) -> Response {
        Response {
            status,
            content_type,
            allow: None,
            body: body.into(),
        }
    }

    fn error(status: u16, message: &str) -> Response {
        Response::json(status, &json!({ "error": message }))
    }

    fn method_not_allowed(allow: &'static str) -> Response {
        Response {
            status: 405,
            content_type: "application/json; charset=utf-8",
            allow: Some(allow),
            body: format!("{}\n", json!({ "error": format!("use {allow}") })),
        }
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Content Too Large",
        415 => "Unsupported Media Type",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        _ => "Error",
    }
}

/// Serves the page until Ctrl-C. `port` 0 lets the system pick one, which the page then prints.
pub fn run(cfg: Config, port: u16, open: bool) -> Result<()> {
    let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))
        .with_context(|| format!("binding 127.0.0.1:{port}"))?;
    let bound = listener.local_addr()?.port();
    let page = Arc::new(Page {
        cfg,
        port: bound,
        ideas: Mutex::new(None),
    });
    let url = format!("http://127.0.0.1:{bound}");
    ui::step(&format!(
        "serving {url} · reads {} · Ctrl-C stops",
        util::tilde(&page.cfg.out_dir())
    ));
    if open {
        open_page(&url);
    }
    listener.set_nonblocking(true)?;
    let _ = ctrlc::set_handler(crate::runner::request_stop);
    let live = Arc::new(AtomicUsize::new(0));
    while !crate::runner::stopped() {
        match listener.accept() {
            Ok((stream, _)) => {
                if live.load(Ordering::Relaxed) >= MAX_CONNECTIONS {
                    // Refusing beats queueing: the page polls every few seconds and retries.
                    let _ = serve_connection(stream, &page, true);
                    continue;
                }
                struct LiveGuard(Arc<AtomicUsize>);
                impl Drop for LiveGuard {
                    fn drop(&mut self) {
                        self.0.fetch_sub(1, Ordering::Relaxed);
                    }
                }
                live.fetch_add(1, Ordering::Relaxed);
                let page = Arc::clone(&page);
                let guard = LiveGuard(Arc::clone(&live));
                // A thread per connection, joined by nobody: a client that sends nothing for
                // its read timeout must not hold up the page's own polls.
                std::thread::spawn(move || {
                    let _guard = guard;
                    let _ = serve_connection(stream, &page, false);
                });
            }
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(err) => return Err(err).context("accepting on the page"),
        }
    }
    ui::step("stopped the page");
    Ok(())
}

/// Opens the page in the browser the machine has, quietly leaving it to the printed URL when
/// there is none.
fn open_page(url: &str) {
    let mut cmd = if cfg!(target_os = "macos") {
        let mut c = std::process::Command::new("open");
        c.arg(url);
        c
    } else if cfg!(windows) {
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", "start", ""]).arg(url);
        c
    } else {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(url);
        c
    };
    let _ = util::run_capture(&mut cmd, Duration::from_secs(5));
}

fn serve_connection(mut stream: TcpStream, page: &Page, busy: bool) -> std::io::Result<()> {
    stream.set_nonblocking(false)?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    let (response, head_only) = if busy {
        let mut response = Response::error(503, "the page is serving too many requests at once");
        response.status = 429;
        (response, false)
    } else {
        match read_request(&mut stream)? {
            Incoming::Request(req) => {
                let head_only = req.method == "HEAD";
                (route(page, &req), head_only)
            }
            Incoming::Answer(response) => (response, false),
            Incoming::Close => return Ok(()),
        }
    };
    write_response(&mut stream, &response, head_only)
}

fn write_response(stream: &mut TcpStream, r: &Response, head_only: bool) -> std::io::Result<()> {
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n",
        r.status,
        reason(r.status),
        r.content_type,
        r.body.len()
    );
    if let Some(allow) = r.allow {
        head.push_str(&format!("Allow: {allow}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    if !head_only {
        stream.write_all(r.body.as_bytes())?;
    }
    stream.flush()
}

/// What arrived on a connection: a request to route, an answer for a request that cannot be
/// routed, or nothing at all.
enum Incoming {
    Request(Request),
    Answer(Response),
    Close,
}

fn read_request(stream: &mut TcpStream) -> std::io::Result<Incoming> {
    let mut buf: Vec<u8> = Vec::with_capacity(1024);
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        if let Some(end) = find_head_end(&buf) {
            if end > MAX_HEAD {
                return Ok(Incoming::Answer(Response::error(
                    431,
                    "the request head is too large",
                )));
            }
            break end;
        }
        if buf.len() > MAX_HEAD {
            return Ok(Incoming::Answer(Response::error(
                431,
                "the request head is too large",
            )));
        }
        match stream.read(&mut chunk) {
            Ok(0) => return Ok(Incoming::Close),
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(err) => return Err(err),
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let first = lines.next().unwrap_or_default();
    let mut parts = first.split(' ');
    let (Some(method), Some(target), Some(version)) = (parts.next(), parts.next(), parts.next())
    else {
        return Ok(Incoming::Answer(Response::error(
            400,
            "the request line is not `METHOD /path HTTP/1.1`",
        )));
    };
    if !version.starts_with("HTTP/1.") {
        return Ok(Incoming::Answer(Response::error(
            400,
            "only HTTP/1.1 is served",
        )));
    }
    if !matches!(method, "GET" | "HEAD" | "POST") {
        return Ok(Incoming::Answer(Response::method_not_allowed(
            "GET, HEAD, POST",
        )));
    }
    let (path, query) = match target.split_once('?') {
        Some((path, query)) => (path, query),
        None => (target, ""),
    };
    if !path.starts_with('/') {
        return Ok(Incoming::Answer(Response::error(
            400,
            "the path must start with `/`",
        )));
    }
    let mut host = String::new();
    let mut content_type = String::new();
    let mut length: Option<usize> = None;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match name.trim().to_ascii_lowercase().as_str() {
            "host" if host.is_empty() => host = value.to_string(),
            "content-type" if content_type.is_empty() => content_type = value.to_string(),
            "content-length" => match value.parse::<usize>() {
                Ok(n) if n > MAX_BODY => {
                    return Ok(Incoming::Answer(Response::error(
                        413,
                        "the body is too large",
                    )));
                }
                Ok(n) => {
                    if let Some(prev) = length
                        && prev != n
                    {
                        return Ok(Incoming::Answer(Response::error(
                            400,
                            "conflicting Content-Length headers",
                        )));
                    }
                    length = Some(n);
                }
                Err(_) => {
                    return Ok(Incoming::Answer(Response::error(
                        400,
                        "Content-Length is not a number",
                    )));
                }
            },
            _ => {}
        }
    }
    let length = length.unwrap_or(0);
    let mut body = buf[head_end + 4..].to_vec();
    while body.len() < length {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => body.extend_from_slice(&chunk[..n]),
            Err(err) => return Err(err),
        }
    }
    body.truncate(length.min(MAX_BODY));
    Ok(Incoming::Request(Request {
        method: method.to_string(),
        path: path.to_string(),
        query: query.to_string(),
        host,
        content_type,
        body,
    }))
}

fn find_head_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn route(page: &Page, req: &Request) -> Response {
    if !host_answers(&req.host, page.port) {
        return Response::error(403, "serve answers only on 127.0.0.1");
    }
    match req.path.as_str() {
        "/" => get_only(req, "GET, HEAD", || {
            Response::text(200, "text/html; charset=utf-8", page_html())
        }),
        "/api/status" => get_only(req, "GET, HEAD", || status(page)),
        "/api/ideas" => get_only(req, "GET, HEAD", || ideas(page, &req.query)),
        "/api/night" => get_only(req, "GET, HEAD", || night(page, &req.query)),
        "/api/report" => get_only(req, "GET, HEAD", || report(page, &req.query)),
        "/api/pin" => only(req, "POST", || pin(page, req)),
        other => Response::error(404, &format!("no {other}")),
    }
}

fn get_only(req: &Request, allow: &'static str, handle: impl FnOnce() -> Response) -> Response {
    only(req, allow, handle)
}

fn only(req: &Request, allow: &'static str, handle: impl FnOnce() -> Response) -> Response {
    let wanted: Vec<&str> = allow.split(", ").collect();
    if wanted.contains(&req.method.as_str()) {
        handle()
    } else {
        Response::method_not_allowed(allow)
    }
}

/// The `Host` this page answers to. A name that only resolves here, like `127.0.0.1.nip.io`,
/// is refused, so a page on the internet cannot read this one through DNS rebinding.
fn host_answers(host: &str, port: u16) -> bool {
    let host = host.trim();
    let (name, given) = match host.rsplit_once(':') {
        Some((name, given)) if given.chars().all(|c| c.is_ascii_digit()) => (name, Some(given)),
        _ => (host, None),
    };
    if let Some(given) = given
        && given.parse::<u16>().ok() != Some(port)
    {
        return false;
    }
    matches!(name, "127.0.0.1" | "[::1]") || name.eq_ignore_ascii_case("localhost")
}

fn status(page: &Page) -> Response {
    let mut value = crate::status_json(&page.cfg);
    value["night"] = json!(
        crate::latest_night(&page.cfg, None)
            .ok()
            .map(|p| p.display().to_string())
    );
    value["url"] = json!(format!("http://127.0.0.1:{}", page.port));
    Response::json(200, &value)
}

fn ideas(page: &Page, query: &str) -> Response {
    let limit = query_value(query, "limit")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(25)
        .clamp(1, MAX_IDEAS);
    let cached = {
        let guard = page.ideas.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .as_ref()
            .filter(|(at, _)| at.elapsed() < IDEAS_TTL)
            .map(|(_, ranked)| ranked.clone())
    };
    let ranked = match cached {
        Some(ranked) => ranked,
        None => match crate::mine_ranked(&page.cfg, MAX_IDEAS) {
            Ok((ranked, _)) => {
                let mut guard = page.ideas.lock().unwrap_or_else(|e| e.into_inner());
                *guard = Some((Instant::now(), ranked.clone()));
                ranked
            }
            Err(err) => return Response::error(500, &format!("reading the sources: {err:#}")),
        },
    };
    match ideas_json(&ranked, limit) {
        Ok(body) => Response::text(200, "application/json; charset=utf-8", body),
        Err(err) => Response::error(500, &err),
    }
}

/// The ideas a request asked for, out of the whole ranked list the cache keeps.
fn ideas_json(ranked: &[Candidate], limit: usize) -> std::result::Result<String, String> {
    let cut = &ranked[..limit.min(ranked.len())];
    serde_json::to_string_pretty(cut)
        .map(|body| format!("{body}\n"))
        .map_err(|err| format!("writing the ideas: {err}"))
}

/// Tonight's run: the night folder, whether it is still going, and its events from `after` on.
fn night(page: &Page, query: &str) -> Response {
    let after: usize = query_value(query, "after")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let Ok(asked) = night_query(page, query) else {
        return Response::error(400, "night takes a night folder name, like 2026-12-08");
    };
    let Ok(dir) = crate::latest_night(&page.cfg, asked) else {
        return Response::json(
            200,
            &json!({ "night": serde_json::Value::Null, "running": false, "next": 0, "events": [] }),
        );
    };
    let all = events::read(&dir.join("events.jsonl"));
    let running = !all
        .iter()
        .any(|e| matches!(e.kind.as_str(), "end" | "empty"));
    let events: Vec<serde_json::Value> = all
        .iter()
        .skip(after)
        .map(|e| {
            let text = if e.text.is_empty() {
                ui::strip_ansi(&e.msg)
            } else {
                e.text.clone()
            };
            json!({
                "t": e.t.to_rfc3339(),
                "clock": e.t.format("%H:%M").to_string(),
                "kind": e.kind,
                "agent": e.agent,
                "task": e.task,
                "msg": e.msg,
                "text": text,
            })
        })
        .collect();
    Response::json(
        200,
        &json!({
            "night": dir.display().to_string(),
            "name": dir.file_name().map(|n| n.to_string_lossy().into_owned()),
            "running": running,
            "next": all.len(),
            "events": events,
        }),
    )
}

fn report(page: &Page, query: &str) -> Response {
    let Ok(asked) = night_query(page, query) else {
        return Response::error(400, "night takes a night folder name, like 2026-12-08");
    };
    let Ok(dir) = crate::latest_night(&page.cfg, asked) else {
        return Response::error(404, "no night has run yet");
    };
    let path = dir.join("REPORT.md");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Response::error(
            404,
            "this night has no REPORT.md yet (it may still be running)",
        );
    };
    Response::json(200, &crate::report_json(&dir, &text))
}

fn pin(page: &Page, req: &Request) -> Response {
    if !req
        .content_type
        .to_ascii_lowercase()
        .starts_with("application/json")
    {
        return Response::error(415, "send the pin as application/json");
    }
    let Ok(body) = serde_json::from_slice::<serde_json::Value>(&req.body) else {
        return Response::error(400, "the body is not JSON");
    };
    let Some(text) = body.get("text").and_then(|t| t.as_str()) else {
        return Response::error(400, "the body needs a `text`");
    };
    let repo = body.get("repo").and_then(|r| r.as_str());
    let _ = page;
    if crate::night::running_marker().is_file() {
        return Response::error(403, "a night is running: pin from the terminal");
    }
    match crate::pin_from_page(text, repo) {
        Ok(crate::PinOutcome::Added(line)) => Response::json(
            200,
            &json!({ "pinned": true, "already": false, "line": line }),
        ),
        Ok(crate::PinOutcome::Already(line)) => Response::json(
            200,
            &json!({ "pinned": true, "already": true, "line": line }),
        ),
        Err(err) => Response::error(400, &format!("{err:#}")),
    }
}

/// The night a request names: a bare folder name, looked up under `out` and nowhere else, so the
/// page cannot be asked for a `REPORT.md` anywhere on the machine.
fn night_query(page: &Page, query: &str) -> std::result::Result<Option<std::path::PathBuf>, ()> {
    match query_value(query, "night") {
        None => Ok(None),
        Some(name) => {
            let path = std::path::PathBuf::from(&name);
            if !crate::is_bare_night_name(&path) {
                return Err(());
            }
            // Resolved here rather than by `latest_night`, which would take a folder of that name
            // in the folder `serve` was started in.
            Ok(Some(page.cfg.out_dir().join(name)))
        }
    }
}

/// The value of `name` in a query string, percent-decoded just enough for a folder name.
fn query_value(query: &str, name: &str) -> Option<String> {
    query.split('&').find_map(|pair| {
        let (key, value) = match pair.split_once('=') {
            Some((key, value)) => (key, value),
            None => return None,
        };
        (key == name).then(|| percent_decode(value))
    })
}

pub(crate) fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            // Read as bytes: a `%` followed by a multi-byte character is not an escape, and
            // slicing the `str` there would split a character and panic.
            b'%' if i + 2 < bytes.len() => {
                match std::str::from_utf8(&bytes[i + 1..i + 3])
                    .ok()
                    .and_then(|hex| u8::from_str_radix(hex, 16).ok())
                {
                    Some(byte) => {
                        out.push(byte);
                        i += 3;
                    }
                    None => {
                        out.push(b'%');
                        i += 1;
                    }
                }
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn page_html() -> &'static str {
    PAGE
}

const PAGE: &str = r#"<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>sleepytoken</title>
<style>
:root { color-scheme: dark; --ink:#e8e6e1; --dim:#8f8b83; --line:#26251f; --bg:#11100e; --card:#181712; --moon:#f2d49b; --good:#8ed39a; --bad:#e58e8e; }
* { box-sizing: border-box; }
body { margin:0; background:var(--bg); color:var(--ink); font:15px/1.55 ui-sans-serif,-apple-system,"Segoe UI",Roboto,sans-serif; }
main { max-width: 900px; margin: 0 auto; padding: 40px 22px 80px; }
header { display:flex; align-items:baseline; gap:12px; flex-wrap:wrap; border-bottom:1px solid var(--line); padding-bottom:16px; margin-bottom:26px; }
h1 { font-size:19px; margin:0; letter-spacing:.01em; }
h1 span { color:var(--moon); }
.chip { font-size:12px; padding:2px 9px; border:1px solid var(--line); border-radius:99px; color:var(--dim); }
.chip.on { color:var(--moon); border-color:#4a412a; }
.when { color:var(--dim); font-size:13px; margin-left:auto; }
h2 { font-size:13px; text-transform:uppercase; letter-spacing:.09em; color:var(--dim); margin:34px 0 12px; font-weight:600; }
table { width:100%; border-collapse:collapse; font-variant-numeric:tabular-nums; }
td, th { text-align:left; padding:7px 10px 7px 0; border-bottom:1px solid var(--line); font-size:14px; }
th { color:var(--dim); font-weight:500; font-size:12px; text-transform:uppercase; letter-spacing:.06em; }
td.name { font-weight:600; }
td.num { text-align:right; }
.muted { color:var(--dim); }
.ideas { list-style:none; margin:0; padding:0; }
.ideas li { display:flex; gap:12px; align-items:flex-start; padding:9px 0; border-bottom:1px solid var(--line); }
.ideas .text { flex:1; }
.ideas .where { color:var(--dim); font-size:12px; }
button { font:inherit; font-size:12px; color:var(--ink); background:#201e18; border:1px solid var(--line); border-radius:7px; padding:4px 10px; cursor:pointer; }
button:hover { border-color:#4a412a; color:var(--moon); }
button:disabled { opacity:.55; cursor:default; }
#events { font-family: ui-monospace,SFMono-Regular,Menlo,monospace; font-size:12.5px; background:var(--card); border:1px solid var(--line); border-radius:10px; padding:12px 14px; max-height:330px; overflow:auto; }
#events div { white-space:pre-wrap; word-break:break-word; }
#events .t { color:var(--dim); }
pre { background:var(--card); border:1px solid var(--line); border-radius:10px; padding:16px; overflow:auto; font-size:13px; white-space:pre-wrap; }
.empty { color:var(--dim); font-size:14px; }
.toast { position:fixed; bottom:18px; left:50%; transform:translateX(-50%); background:#201e18; border:1px solid #4a412a; color:var(--moon); padding:8px 16px; border-radius:99px; font-size:13px; opacity:0; transition:opacity .2s; pointer-events:none; }
.toast.show { opacity:1; }
a { color: var(--moon); }
</style>
<main>
  <header>
    <h1><span>☾</span> sleepytoken</h1>
    <span class="chip" id="state">…</span>
    <span class="when" id="night">no night yet</span>
  </header>

  <h2>Agents</h2>
  <table>
    <thead><tr><th>Agent</th><th class="num">Left</th><th class="num">Week</th><th>Note</th></tr></thead>
    <tbody id="agents"><tr><td colspan="4" class="empty">Reading…</td></tr></tbody>
  </table>

  <h2>Tonight</h2>
  <div id="events"><div class="empty">Nothing yet. Start a night with <code>sleepytoken run</code>.</div></div>

  <h2>Ideas</h2>
  <ul class="ideas" id="ideas"><li class="empty">Mining your notes and sessions…</li></ul>

  <h2>Morning report</h2>
  <pre id="report" class="empty">No report yet.</pre>
</main>
<div class="toast" id="toast"></div>
<script>
const esc = (s) => String(s ?? '');
let cursor = 0;
let shownNight = null;
let reportState = {};
let pinned = new Set();
const toast = (msg) => {
  const el = document.getElementById('toast');
  el.textContent = msg; el.classList.add('show');
  setTimeout(() => el.classList.remove('show'), 2200);
};
async function getJSON(url) {
  const res = await fetch(url, { cache: 'no-store' });
  if (!res.ok) return { error: res.status };
  return res.json();
}
function percent(value) {
  return (value === null || value === undefined) ? '<span class="muted">—</span>' : Math.round(value) + '%';
}
async function loadStatus() {
  const data = await getJSON('/api/status');
  if (data.error) { document.getElementById('state').textContent = 'unreachable'; return; }
  const body = document.getElementById('agents');
  body.textContent = '';
  for (const agent of data.agents || []) {
    const row = document.createElement('tr');
    const name = document.createElement('td'); name.className = 'name'; name.textContent = agent.name;
    const left = document.createElement('td'); left.className = 'num';
    const week = document.createElement('td'); week.className = 'num';
    const note = document.createElement('td'); note.className = 'muted';
    if (!agent.installed) { note.textContent = agent.note; }
    else if (!agent.enabled) { note.textContent = 'disabled in the config'; }
    else { note.textContent = esc(agent.work ? agent.note : 'ideas only (work = false)'); left.innerHTML = percent(agent.left_percent); week.innerHTML = percent(agent.weekly_left_percent); }
    row.append(name, left, week, note);
    body.append(row);
  }
  if (!(data.agents || []).length) {
    const row = document.createElement('tr');
    const cell = document.createElement('td'); cell.colSpan = 4; cell.className = 'empty';
    cell.textContent = 'No agent found on PATH.';
    row.append(cell); body.append(row);
  }
  if (data.night) document.getElementById('night').textContent = data.night;
  if (data.pinned) document.getElementById('night').title = data.pinned + ' pinned for tonight';
}
async function loadNight() {
  const state = document.getElementById('state');
  let data = await getJSON('/api/night?after=' + cursor);
  if (data.error) { state.textContent = 'unreachable'; state.className = 'chip'; return; }
  if (!data.night) { state.textContent = 'no night yet'; state.className = 'chip'; loadReport(data); return; }
  // A new night starts again at zero, and a night with fewer events so far is a new one too.
  // The answer above was fetched with the old cursor, so it skips the new night's first
  // events: ask again from the start rather than show a tail.
  if (data.night !== shownNight || (data.next || 0) < cursor) {
    shownNight = data.night;
    cursor = 0;
    document.getElementById('events').textContent = '';
    data = await getJSON('/api/night?after=0');
    if (data.error || !data.night) return;
  }
  state.textContent = data.running ? 'night running' : 'last night';
  state.className = data.running ? 'chip on' : 'chip';
  document.getElementById('night').textContent = data.name || data.night;
  loadReport(data);
  const box = document.getElementById('events');
  if (cursor === 0) box.textContent = '';
  const events = data.events || [];
  if (cursor === 0 && !events.length) {
    const row = document.createElement('div'); row.className = 'empty';
    row.textContent = 'Nothing logged in this night yet.';
    box.append(row);
  }
  for (const e of events) {
    const row = document.createElement('div');
    const at = document.createElement('span'); at.className = 't'; at.textContent = ' ' + (e.clock || '') + ' ';
    const who = document.createElement('span');
    who.textContent = (e.agent ? e.agent.padEnd(8) : '') + ' ';
    row.append(at, who, document.createTextNode(e.text || e.msg || ''));
    box.append(row);
  }
  if (events.length) {
    cursor = data.next;
    box.scrollTop = box.scrollHeight;
  }
}
async function loadIdeas() {
  const data = await getJSON('/api/ideas?limit=25');
  const list = document.getElementById('ideas');
  if (data.error) {
    list.textContent = '';
    const row = document.createElement('li'); row.className = 'empty';
    row.textContent = 'Could not read your sources: ' + data.error;
    list.append(row);
    return;
  }
  list.textContent = '';
  if (!data.length) {
    const row = document.createElement('li'); row.className = 'empty';
    row.textContent = 'No ideas found. Add a note, or use an agent with sessions.';
    list.append(row);
    return;
  }
  for (const idea of data) {
    const row = document.createElement('li');
    const text = document.createElement('div'); text.className = 'text';
    const body = document.createElement('div'); body.textContent = idea.text;
    const where = document.createElement('div'); where.className = 'where';
    where.textContent = (idea.sources || []).join(', ') + ' · ×' + idea.mentions + ' · last ' + idea.last_seen;
    text.append(body, where);
    const button = document.createElement('button');
    button.textContent = pinned.has(idea.text) ? 'pinned' : 'pin';
    button.disabled = pinned.has(idea.text);
    button.onclick = async () => {
      const res = await fetch('/api/pin', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ text: idea.text, repo: idea.repo || undefined }),
      });
      const answer = await res.json();
      if (!res.ok) { toast(answer.error || 'could not pin that'); return; }
      pinned.add(idea.text);
      button.textContent = 'pinned'; button.disabled = true;
      toast(answer.already ? 'already pinned for tonight' : 'pinned for tonight');
      loadStatus();
    };
    row.append(text, button);
    list.append(row);
  }
}
async function loadReport({ night, running }) {
  // The final report is written before the end event. Read it then, even if the
  // page already showed a copy from the middle of the night.
  const same = night === reportState.night && running === reportState.running;
  if (same && !reportState.retry) return;
  const request = { night, running, misses: same ? reportState.misses : 0 };
  reportState = request;
  const box = document.getElementById('report');
  box.className = 'empty'; box.textContent = 'No report yet.';
  if (!night) return;
  const data = await getJSON('/api/report').catch(() => null);
  if (request !== reportState) return;
  if (data?.error === 404) {
    // A finished report can be temporarily unreadable. Try two more polls.
    request.misses++;
    request.retry = !running && request.misses < 3;
    return;
  }
  // Retry a busy server or a different night on the next poll.
  if (data?.night !== night) { request.retry = true; return; }
  box.className = '';
  box.textContent = data.report;
}
loadStatus(); loadNight(); loadIdeas();
setInterval(loadNight, 3000);
setInterval(loadStatus, 15000);
</script>
</html>
"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn page() -> Page {
        Page {
            cfg: Config::default(),
            port: DEFAULT_PORT,
            ideas: Mutex::new(None),
        }
    }

    fn request(method: &str, path: &str, query: &str) -> Request {
        Request {
            method: method.into(),
            path: path.into(),
            query: query.into(),
            host: format!("127.0.0.1:{DEFAULT_PORT}"),
            content_type: String::new(),
            body: Vec::new(),
        }
    }

    #[test]
    fn only_this_machine_reaches_the_page() {
        assert!(host_answers("127.0.0.1:7317", 7317));
        assert!(host_answers("localhost:7317", 7317));
        assert!(host_answers("[::1]:7317", 7317));
        // A host that only resolves here is what a rebinding page uses.
        assert!(!host_answers("127.0.0.1.nip.io:7317", 7317));
        assert!(!host_answers("evil.example:7317", 7317));
        assert!(!host_answers("127.0.0.1:8080", 7317));
        assert!(!host_answers("", 7317));
    }

    #[test]
    fn the_page_and_unknown_paths_answer() {
        let page = page();
        let html = route(&page, &request("GET", "/", ""));
        assert_eq!(html.status, 200);
        assert!(html.body.contains("sleepytoken"));
        // Nothing is loaded from the internet: the page lives on 127.0.0.1 only.
        assert!(!html.body.contains("src=\"http"));
        assert!(!html.body.contains("href=\"http"));

        let missing = route(&page, &request("GET", "/nope", ""));
        assert_eq!(missing.status, 404);
        let wrong = route(&page, &request("POST", "/api/status", ""));
        assert_eq!(wrong.status, 405);
        assert_eq!(wrong.allow, Some("GET, HEAD"));
        let head = route(&page, &request("HEAD", "/", ""));
        assert_eq!(head.status, 200);
        let foreign = route(
            &page,
            &Request {
                host: "evil.example".into(),
                ..request("GET", "/api/status", "")
            },
        );
        assert_eq!(foreign.status, 403);
    }

    #[test]
    fn the_night_route_hands_back_only_the_events_after_the_cursor() {
        let root = tempfile::tempdir().unwrap();
        let night = root.path().join("2026-12-08");
        std::fs::create_dir_all(&night).unwrap();
        let mut events = String::new();
        for (kind, msg) in [("start", "started"), ("agent", "claude"), ("end", "bye")] {
            let line = serde_json::json!({
                "t": "2026-12-08T23:00:00+05:30",
                "kind": kind,
                "msg": msg,
            });
            events.push_str(&format!("{line}\n"));
        }
        std::fs::write(night.join("events.jsonl"), events).unwrap();
        let page = Page {
            cfg: Config {
                out: Some(root.path().display().to_string()),
                ..Config::default()
            },
            port: DEFAULT_PORT,
            ideas: Mutex::new(None),
        };
        let all = route(&page, &request("GET", "/api/night", ""));
        assert_eq!(all.status, 200);
        let value: serde_json::Value = serde_json::from_str(&all.body).unwrap();
        assert_eq!(value["running"], false);
        assert_eq!(value["next"], 3);
        assert_eq!(value["events"].as_array().unwrap().len(), 3);

        let tail = route(&page, &request("GET", "/api/night", "after=2"));
        let value: serde_json::Value = serde_json::from_str(&tail.body).unwrap();
        let list = value["events"].as_array().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0]["kind"], "end");

        let none = route(&page, &request("GET", "/api/night", "night=../etc"));
        let value: serde_json::Value = serde_json::from_str(&none.body).unwrap();
        assert!(value["night"].is_null());
    }

    #[test]
    fn a_pin_has_to_arrive_as_json() {
        let page = page();
        let mut req = request("POST", "/api/pin", "");
        req.body = br#"{"text":"write the notes"}"#.to_vec();
        assert_eq!(route(&page, &req).status, 415);
        req.content_type = "application/json".into();
        req.body = b"not json".to_vec();
        assert_eq!(route(&page, &req).status, 400);
        req.body = br#"{"nothing":true}"#.to_vec();
        assert_eq!(route(&page, &req).status, 400);
    }

    #[test]
    fn a_percent_before_a_multi_byte_character_is_not_an_escape() {
        // Slicing the `str` here used to split the character and panic the server.
        assert_eq!(percent_decode("%é"), "%é");
        assert_eq!(percent_decode("a%2Fb"), "a/b");
        assert_eq!(percent_decode("x%zz"), "x%zz");
        assert_eq!(percent_decode("sleepy+nights"), "sleepy nights");
    }

    #[test]
    fn each_request_gets_the_number_of_ideas_it_asked_for() {
        let ranked: Vec<Candidate> = (1..=3)
            .map(|id| Candidate {
                id,
                text: format!("idea {id}"),
                sources: vec!["notes".into()],
                locations: Vec::new(),
                repo: None,
                ended_with: None,
                mentions: 1,
                last_seen: "2026-12-08".into(),
                score: 0.0,
                when: chrono::Local::now(),
            })
            .collect();
        let one: serde_json::Value =
            serde_json::from_str(&ideas_json(&ranked, 1).unwrap()).unwrap();
        assert_eq!(one.as_array().unwrap().len(), 1);
        let all: serde_json::Value =
            serde_json::from_str(&ideas_json(&ranked, MAX_IDEAS).unwrap()).unwrap();
        assert_eq!(all.as_array().unwrap().len(), 3);
    }

    #[test]
    fn a_night_is_a_bare_folder_name_under_out_and_nothing_else() {
        let page = Page {
            cfg: Config {
                out: Some("/tmp/nights".into()),
                ..Config::default()
            },
            port: DEFAULT_PORT,
            ideas: Mutex::new(None),
        };
        assert!(night_query(&page, "").unwrap().is_none());
        assert_eq!(
            night_query(&page, "night=2026-12-08").unwrap(),
            Some(std::path::PathBuf::from("/tmp/nights/2026-12-08"))
        );
        for no in ["night=../etc", "night=%2Fetc", "night=a/b", "night=/tmp"] {
            assert!(night_query(&page, no).is_err(), "{no}");
        }
    }

    #[test]
    fn the_query_is_read_by_name_and_decoded() {
        assert_eq!(
            query_value("after=3&limit=7", "limit").as_deref(),
            Some("7")
        );
        assert_eq!(query_value("night=2026-12-08", "after"), None);
        assert_eq!(
            query_value("night=~/sleepy%20nights", "night").as_deref(),
            Some("~/sleepy nights")
        );
    }

    #[test]
    fn host_accepts_case_insensitive_localhost() {
        assert!(host_answers("LOCALHOST:7317", DEFAULT_PORT));
        assert!(host_answers("Localhost", DEFAULT_PORT));
        assert!(!host_answers("LOCALHOST.evil:7317", DEFAULT_PORT));
    }

    #[test]
    fn conflicting_content_length_and_oversized_head_are_rejected() {
        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))).unwrap();
        let addr = listener.local_addr().unwrap();

        let send = |raw: Vec<u8>| -> u16 {
            let mut client = TcpStream::connect(addr).unwrap();
            client.write_all(&raw).unwrap();
            let (mut server, _) = listener.accept().unwrap();
            match read_request(&mut server).unwrap() {
                Incoming::Answer(resp) => resp.status,
                _ => 200,
            }
        };

        assert_eq!(
            send(b"POST /api/pin HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 0\r\nContent-Length: 5\r\n\r\nhello".to_vec()),
            400
        );
        let mut huge = b"GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Pad: ".to_vec();
        huge.resize(MAX_HEAD + 100, b'a');
        huge.extend_from_slice(b"\r\n\r\n");
        assert_eq!(send(huge), 431);
    }
}
