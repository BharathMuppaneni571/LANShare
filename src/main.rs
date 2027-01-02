//! lanshare: share folders with every device on your local network.
//! Folders given on the command line are served from disk. Browsers can also share
//! folders; their files are relayed through this server while their tab stays open.
//! The computer itself gets an app window (src/window), except in the static Linux build.

#![cfg_attr(windows, windows_subsystem = "windows")] // no console window behind the app

mod access;
mod activity;
#[cfg(not(target_os = "android"))] // the app keeps the phone awake
mod awake;
mod config;
mod discover;
mod dlna;
mod media;
mod resume;
#[cfg(not(any(target_env = "musl", target_os = "android")))]
mod update;
#[cfg(not(any(target_env = "musl", target_os = "android")))]
mod window;

use axum::{
    body::{Body, Bytes},
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        ConnectInfo, DefaultBodyLimit, Path, Query, Request, State,
    },
    http::{header, HeaderMap, StatusCode},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    hash::{BuildHasher, Hasher},
    net::{IpAddr, SocketAddr, UdpSocket},
    path::{Component, Path as FsPath, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex, OnceLock, RwLock,
    },
    time::Duration,
};
use tokio::sync::{mpsc, oneshot};
use tokio_stream::wrappers::ReceiverStream;
use tower::ServiceExt;
use tower_http::services::ServeFile;

type Chunk = Result<Bytes, std::io::Error>;
type Waiter = oneshot::Sender<(String, mpsc::Receiver<Chunk>)>;

struct Peer {
    name: String,
    files: HashMap<String, u64>, // relative path -> size
    key: Option<String>,         // the browser's, see access.rs
    parts: bool,                 // its page can send a part of a file; pages from before 0.1.2 can't
    next: Option<String>,        // where its files will be when this computer goes away: the phone app then serves them itself
    tx: mpsc::UnboundedSender<String>,
}

/// A folder on an FTP server, e.g. a pendrive plugged into the router. Anonymous login only.
struct FtpShare {
    name: String,
    addr: String, // host:port
    root: String, // path on the server, e.g. "/"
    streams: Mutex<std::collections::VecDeque<tokio::task::AbortHandle>>, // open file downloads, oldest first
    listing: Arc<tokio::sync::Semaphore>, // also used by background thumbnail reads, so they never evict a video
}

// Routers typically allow ~5 FTP sessions in total. Keep 2 for folder listings so browsing never
// fails because paused or abandoned (seeked-away) videos hold every session.
const MAX_FTP_STREAMS: usize = 3;
const FTP_LIST_SLOTS: usize = 2;

impl FtpShare {
    fn new(name: String, addr: String, root: String) -> Self {
        Self { name, addr, root, streams: Default::default(), listing: Arc::new(tokio::sync::Semaphore::new(FTP_LIST_SLOTS)) }
    }
}

/// A folder on this computer. Ids are stable while the server runs, so removing one doesn't renumber the rest.
#[derive(Clone)]
struct DiskShare {
    id: u64,
    name: String,
    path: PathBuf,
}

/// A file another device sent to this computer.
#[derive(Clone)]
#[cfg_attr(target_env = "musl", allow(dead_code))] // only the window shows them
struct Received {
    path: PathBuf,
    from: String, // "" if it came before LAN Share was started
    at: u64,      // unix seconds
}
const MAX_RECEIVED: usize = 20;

type Hook = OnceLock<Box<dyn Fn() + Send + Sync>>;

#[derive(Default)]
struct AppState {
    disk: RwLock<Vec<DiskShare>>,
    ftp: RwLock<Vec<Arc<FtpShare>>>,
    cfg: Mutex<config::Config>,
    url: RwLock<String>, // what other devices open, e.g. http://192.168.0.103:8080
    port: u16,
    servers: discover::Seen,
    login_fails: Mutex<HashMap<IpAddr, (u32, std::time::Instant)>>,
    peers: Mutex<BTreeMap<u64, Peer>>,
    pending: Mutex<HashMap<u64, Waiter>>,
    texts: Mutex<std::collections::VecDeque<Text>>,
    devices: Mutex<BTreeMap<u64, Device>>,
    transfers: Mutex<HashMap<u64, Transfer>>,
    received: Mutex<std::collections::VecDeque<Received>>, // newest first
    access: access::Access,
    activity: activity::Activity,
    partials: Mutex<HashMap<String, Arc<resume::Partial>>>,
    #[cfg(not(any(target_env = "musl", target_os = "android")))]
    updates: update::Updates,
    next_id: AtomicU64,
    host_ask: Mutex<Option<(u64, u64)>>, // the phone app that wants to hand over being the host, and the one it asked
    sending: AtomicU64, // files on their way from one device to another
    sent: AtomicU64,    // bytes of those, ever
    window: AtomicU64, // the app window's device id, 0 without one; other devices see "this computer" instead
    on_change: Hook,   // tells the app window to redraw
    on_show: Hook,     // brings the app window to the front
}
type St = Arc<AppState>;

impl AppState {
    fn new(cfg: config::Config) -> Self {
        let url = lan_url(lan_ip(), cfg.port);
        Self { url: RwLock::new(url), port: cfg.port, cfg: Mutex::new(cfg), next_id: AtomicU64::new(1), ..Default::default() }
    }

    fn url(&self) -> String {
        self.url.read().unwrap().clone()
    }

    fn changed(&self) {
        if let Some(f) = self.on_change.get() { f() }
    }

    fn disk(&self, id: u64) -> Option<DiskShare> {
        self.disk.read().unwrap().iter().find(|d| d.id == id).cloned()
    }

    fn ftp(&self, i: u64) -> Option<Arc<FtpShare>> {
        self.ftp.read().unwrap().get(i as usize).cloned()
    }

    fn remove_disk(&self, id: u64) {
        self.disk.write().unwrap().retain(|d| d.id != id);
        self.save_folders();
        self.changed();
    }

    fn add_disk(&self, path: PathBuf) -> Result<DiskShare, String> {
        let p = std::fs::canonicalize(&path).map_err(|e| e.to_string())?;
        if !p.is_dir() {
            return Err("not a folder".into());
        }
        let mut disk = self.disk.write().unwrap();
        if let Some(d) = disk.iter().find(|d| d.path == p) {
            return Ok(d.clone());
        }
        let name = p.file_name().map_or(p.display().to_string(), |n| n.to_string_lossy().into_owned());
        let d = DiskShare { id: self.next_id.fetch_add(1, Ordering::Relaxed), name, path: p };
        disk.push(d.clone());
        drop(disk);
        self.changed();
        Ok(d)
    }

    /// Remember the current folder list for next time.
    fn save_folders(&self) {
        let mut c = self.cfg.lock().unwrap();
        c.folders = self.disk.read().unwrap().iter().map(|d| PathBuf::from(plain(&d.path))).collect();
        config::save(&c);
    }

    fn upload(&self) -> bool {
        self.cfg.lock().unwrap().upload
    }

    fn can_delete(&self, ip: IpAddr) -> bool {
        self.cfg.lock().unwrap().delete || is_local(self, ip)
    }
}

/// A helper program (ffmpeg, reg, clip…) run quietly: tray mode has no console, so without this
/// each one would flash a console window and inherit broken stdin.
pub fn command(prog: &str) -> std::process::Command {
    let mut c = std::process::Command::new(prog);
    c.stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

/// Canonical paths on Windows start with \\?\ ; show and store the form people recognise.
fn plain(p: &FsPath) -> String {
    let s = p.display().to_string();
    s.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(s)
}

fn computer_name() -> String {
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        // Linux and macOS don't export the name to programs; ask `hostname`
        std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).ok()
            .or_else(|| command("hostname").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()))
            .filter(|n| !n.is_empty()).unwrap_or_else(|| "This computer".into())
    }).clone()
}

fn lan_url(ip: Option<IpAddr>, port: u16) -> String {
    format!("http://{}:{port}", ip.map_or("<this-pc-ip>".into(), |i| i.to_string()))
}

/// A note on the shared clipboard. Kept in memory only: gone when the server stops.
#[derive(Serialize, Clone)]
struct Text {
    id: u64,
    from: String,
    text: String,
    at: u64, // unix seconds
}
const MAX_TEXTS: usize = 50;
const MAX_TEXT_CHARS: usize = 20_000;

#[derive(Serialize)]
struct Share {
    id: String,
    name: String,
    kind: &'static str, // "disk" | "ftp" | "device"
    upload: bool,
    delete: bool,
    mine: bool, // from the device that asks
}

#[derive(Serialize, Debug, PartialEq)]
struct Entry {
    name: String,
    dir: bool,
    size: u64,
    modified: u64, // unix seconds, 0 if unknown
}

fn unix(t: std::io::Result<std::time::SystemTime>) -> u64 {
    t.ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs())
}

fn now() -> u64 {
    unix(Ok(std::time::SystemTime::now()))
}

const USAGE: &str = "Usage: lanshare [options] [folder ...]

Folders given here replace the remembered ones. With none, last time's folders are shared.

  --port <number>         port to listen on (default 8080)
  --upload, --no-upload   let other devices upload, or stop them
  --pin <digits>          ask other devices for a PIN (--pin \"\" removes it)
  --ftp <url>             add an FTP folder, e.g. ftp://192.168.0.1/usb
  --forget                forget the remembered folders and FTP servers
  --tray                  run in the background, without showing the window
  --no-window             no app window, only the web page (also used when there is no screen)
  --help, --version";

fn main() {
    #[cfg(windows)] // started from a terminal: print there. From Explorer there is none, and this does nothing
    unsafe { windows_sys::Win32::System::Console::AttachConsole(windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS) };

    let mut cfg = config::load();
    let mut folders = vec![];
    let (mut background, mut windowed, mut updated) = (false, true, false);
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--port" => cfg.port = args.next().and_then(|p| p.parse().ok()).expect("--port needs a number"),
            "--upload" => cfg.upload = true,
            "--no-upload" => cfg.upload = false,
            "--pin" => cfg.pin = args.next().expect("--pin needs digits, e.g. --pin 4321 (--pin \"\" removes it)"),
            "--ftp" => {
                let url = args.next().expect("--ftp needs a URL like ftp://192.168.0.1/");
                assert!(parse_ftp_url(&url).is_some(), "not an ftp:// URL: {url}");
                if !cfg.ftp.contains(&url) {
                    cfg.ftp.push(url);
                }
            }
            "--forget" => {
                cfg.folders.clear();
                cfg.ftp.clear();
            }
            "--tray" => background = true,
            "--no-window" => windowed = false,
            "--updated" => updated = true, // see update.rs
            "--help" | "-h" => return println!("{USAGE}"),
            "--version" | "-V" => return println!("lanshare {}", env!("CARGO_PKG_VERSION")),
            // a mistyped option must not be taken for a folder: that would replace the remembered ones
            _ if a.starts_with('-') => {
                eprintln!("Unknown option {a}\n\n{USAGE}");
                std::process::exit(2);
            }
            _ => folders.push(PathBuf::from(&a)),
        }
    }
    // after an update the old version is still on its way out
    for _ in 0..if updated { 50 } else { 0 } {
        if running(cfg.port).is_none() { break }
        std::thread::sleep(Duration::from_millis(200));
    }
    if let Some(build) = running(cfg.port) {
        if background || !windowed || build == BUILD || !replace(cfg.port) {
            if !background { ask_running(cfg.port, "/api/window", "X-LAN-Share: show", ""); }
            return println!("LAN Share is already running on port {}.", cfg.port);
        }
    }
    // folders on the command line replace the remembered ones; with none, last time's folders are used
    if !folders.is_empty() {
        cfg.folders = folders;
    }
    config::save(&cfg);

    #[cfg(target_os = "android")] // the phone app holds the other end: when it's gone, so is this
    std::thread::spawn(|| {
        let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
        std::process::exit(0);
    });

    let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
    let state = Arc::new(AppState::new(cfg));
    #[cfg(not(any(target_env = "musl", target_os = "android")))]
    if windowed && window::has_screen() {
        // a Linux desktop without the libraries for a window makes the toolkit panic
        let run = std::panic::AssertUnwindSafe(|| window::run(state.clone(), rt.handle().clone(), background, updated));
        match std::panic::catch_unwind(run) {
            Ok(Ok(())) => return,
            Ok(Err(e)) => eprintln!("No app window ({e}). LAN Share goes on without it."),
            Err(_) => eprintln!("No app window. LAN Share goes on without it."),
        }
        rt.block_on(std::future::pending::<()>()); // the server already runs on the runtime's threads
    }
    let _ = (windowed, updated);
    if let Err(e) = rt.block_on(serve(state)) {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

/// Tells two builds apart, also between releases: GitHub Actions gives the commit it builds.
const BUILD: &str = match option_env!("GITHUB_SHA") { Some(commit) => commit, None => env!("CARGO_PKG_VERSION") };

/// Talks to the LAN Share that already runs on this computer. Gives its answer, if that's a 204.
fn ask_running(port: u16, path: &str, header: &str, body: &str) -> Option<String> {
    use std::io::{Read, Write};
    let mut s = std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(500)).ok()?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
    let ask = format!("POST {path} HTTP/1.1\r\nHost: localhost\r\n{header}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    s.write_all(ask.as_bytes()).ok()?;
    let mut answer = String::new();
    let _ = s.take(4096).read_to_string(&mut answer);
    answer.get(9..12).is_some_and(|code| code == "204").then_some(answer)
}

/// The build of the LAN Share that already runs here; empty for 0.1.1, which doesn't say.
fn running(port: u16) -> Option<String> {
    let answer = ask_running(port, "/api/window", "X-LAN-Share: ping", "")?.to_lowercase();
    Some(answer.lines().find_map(|l| l.strip_prefix("x-lan-share-build: ")).unwrap_or_default().to_string())
}

/// Opening another version while one runs would only show the old one again, so offer to change over.
#[cfg(not(any(target_env = "musl", target_os = "android")))]
fn replace(port: u16) -> bool {
    use rfd::{MessageButtons, MessageDialog, MessageDialogResult};
    let yes = window::has_screen() && MessageDialog::new()
        .set_title("LAN Share")
        .set_description("Another version of LAN Share is already running. Close it and open this one?\n\nTransfers that are running now will stop.")
        .set_buttons(MessageButtons::YesNo)
        .show() == MessageDialogResult::Yes;
    yes && take_over(port)
}
#[cfg(any(target_env = "musl", target_os = "android"))]
fn replace(_: u16) -> bool { false }

/// Makes the running one quit, and waits until it's gone.
#[cfg(not(any(target_env = "musl", target_os = "android")))]
fn take_over(port: u16) -> bool {
    ask_running(port, "/api/settings", "Content-Type: application/json", r#"{"quit":true}"#);
    (0..25).any(|_| {
        std::thread::sleep(Duration::from_millis(200));
        running(port).is_none()
    })
}

/// Asked by a second start on this computer. The header keeps web pages out: a browser won't send it across sites.
async fn show_window(State(s): State<St>, ConnectInfo(addr): ConnectInfo<SocketAddr>, headers: HeaderMap) -> Response {
    let Some(ask) = headers.get("x-lan-share").filter(|_| addr.ip().is_loopback()) else { return StatusCode::FORBIDDEN.into_response() };
    if let Some(show) = s.on_show.get().filter(|_| ask == "show") { show() }
    (StatusCode::NO_CONTENT, [("x-lan-share-build", BUILD)]).into_response()
}

/// Keeps the address right when the computer joins another network, and finds a drive plugged into the router.
async fn watch_network(s: St) {
    let mut known = None;
    loop {
        let ip = lan_ip();
        if ip.is_some() && ip != known {
            known = ip;
            *s.url.write().unwrap() = lan_url(ip, s.port);
            s.changed();
            // shortcut: assumes the router is x.x.x.1; use --ftp for anything else
            if let Some(IpAddr::V4(me)) = ip.filter(|_| !cfg!(target_os = "android")) { // a phone shares only what was picked on it
                let [a, b, c, _] = me.octets();
                let router = format!("{a}.{b}.{c}.1");
                let new = s.ftp.read().unwrap().iter().all(|f| !f.addr.starts_with(&format!("{router}:")));
                if new && ftp_connect(&format!("{router}:21"), 1).await.is_some() {
                    println!("Sharing Router storage  (ftp://{router}/)");
                    s.ftp.write().unwrap().push(Arc::new(FtpShare::new(format!("Router storage ({router})"), format!("{router}:21"), "/".into())));
                    s.changed();
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

async fn serve(state: St) -> Result<(), String> {
    let cfg = state.cfg.lock().unwrap().clone();
    let port = cfg.port;
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port)).await
        .map_err(|e| format!("Can't use port {port} ({e}). Is LAN Share already running? Or start with --port 9000"))?;
    for f in &cfg.folders {
        match state.add_disk(f.clone()) {
            Ok(d) => println!("Sharing {}  ({})", d.name, f.display()),
            Err(e) => eprintln!("Skipping {}: {e}", f.display()),
        }
    }
    for f in cfg.ftp.iter().filter_map(|u| parse_ftp_url(u)) {
        println!("Sharing {}  (ftp://{}{})", f.name, f.addr, f.root);
        state.ftp.write().unwrap().push(Arc::new(f));
    }
    if cfg.upload {
        println!("Uploads ON: devices on this network can add files (existing files are never overwritten)");
    }
    if !cfg.pin.is_empty() {
        println!("PIN lock ON: other devices must enter the PIN once");
    }
    if !media::available() {
        println!("FFmpeg not found: posters and playing .mkv/.avi files are off (install FFmpeg to enable them)");
    }
    println!("Settings are saved in {}", config::dir().display());
    tokio::spawn(discover::run(state.clone(), computer_name()));
    tokio::spawn(watch_network(state.clone()));
    tokio::spawn(dlna::run(state.clone()));
    #[cfg(not(target_os = "android"))]
    awake::start(state.clone());

    let url = state.url();
    if let Ok(code) = qrcode::QrCode::new(&url) {
        use qrcode::render::unicode::Dense1x2;
        // light-on-dark so it scans from a dark terminal
        println!("\n{}", code.render::<Dense1x2>().dark_color(Dense1x2::Light).light_color(Dense1x2::Dark).quiet_zone(true).build());
    }
    println!("Scan the code, or open  {url}  on any device in this network (Ctrl+C to stop)");
    axum::serve(listener, router(state).into_make_service_with_connect_info::<SocketAddr>()).await.map_err(|e| e.to_string())
}

fn router(state: St) -> Router {
    Router::new()
        .route("/", get(page))
        .route("/manifest.json", get(manifest))
        .route("/icon-192.png", get(|| async { ([(header::CONTENT_TYPE, "image/png")], &include_bytes!("icon-192.png")[..]) }))
        .route("/icon-512.png", get(|| async { ([(header::CONTENT_TYPE, "image/png")], &include_bytes!("icon-512.png")[..]) }))
        .route("/qr.svg", get(qr_svg))
        .route("/api/login", post(login))
        .route("/api/join", post(access::join))
        .route("/api/access", post(access::answer_web))
        .route("/api/access/{key}", axum::routing::delete(access::forget_web))
        .route("/api/resume", post(resume::start))
        .route("/api/resume/{id}", axum::routing::put(resume::put).layer(DefaultBodyLimit::disable()))
        .route("/api/window", post(show_window))
        .route("/api/settings", get(get_settings).post(set_settings))
        .route("/api/folders", post(add_folder))
        .route("/api/folders/{id}", axum::routing::delete(remove_folder))
        .route("/api/servers", get(servers))
        .route("/api/text", get(texts_since).post(add_text).delete(clear_texts))
        .route("/api/shares", get(shares))
        .route("/api/list/{share}", get(list))
        .route("/api/search/{share}", get(search))
        .route("/api/probe/{share}/{*path}", get(probe_file))
        .route("/thumb/{share}/{*path}", get(thumb))
        .route("/poster/{share}", get(poster))
        .route("/stream/{share}/{*path}", get(stream))
        .route("/zip/{share}", get(zip_dir))
        .route("/up/{share}/{*path}", post(upload_file))
        .route("/api/inbox/{name}", post(inbox_upload))
        .route("/f/{share}/{*path}", get(file).delete(delete_file))
        .route("/ws", get(ws))
        .route("/ws/device", get(device_ws))
        .route("/api/devices", get(devices))
        .route("/api/send", post(send_offer))
        .route("/api/send/{id}/answer", post(send_answer))
        .route("/api/send/{id}/{i}", get(send_pull))
        .route("/api/host", post(host_ask))
        .route("/api/host/answer", post(host_answer))
        .route("/api/moved", post(moved))
        .route("/relay/{id}", post(relay))
        .merge(dlna::routes(state.clone()))
        .layer(middleware::from_fn_with_state(state.clone(), activity::track))
        .layer(middleware::from_fn_with_state(state.clone(), access::gate))
        .layer(middleware::from_fn_with_state(state.clone(), pin_gate))
        .layer(middleware::from_fn(lan_only)) // outermost: runs first
        .with_state(state)
}

/// The page. Gives the browser its key on the way, see access.rs.
async fn page(headers: HeaderMap) -> Response {
    let mut res = ([(header::CACHE_CONTROL, "no-cache")], Html(include_str!("index.html"))).into_response();
    if access::key(&headers).is_none() {
        if let Ok(c) = access::new_cookie().1.parse() { res.headers_mut().insert(header::SET_COOKIE, c); }
    }
    res
}

/// Lets phones "Add to Home screen" as a full-screen app.
async fn manifest() -> Response {
    let m = serde_json::json!({
        "name": "LAN Share", "short_name": "LAN Share", "start_url": "/", "display": "standalone",
        "background_color": "#f5f6fa", "theme_color": "#4f46e5",
        "icons": [
            { "src": "/icon-192.png", "sizes": "192x192", "type": "image/png", "purpose": "any" },
            { "src": "/icon-512.png", "sizes": "512x512", "type": "image/png", "purpose": "any" }
        ]
    });
    ([(header::CONTENT_TYPE, "application/manifest+json")], m.to_string()).into_response()
}

// ---- PIN lock ----

/// The computer running LAN Share is always trusted (settings, no PIN).
fn is_local(s: &AppState, ip: IpAddr) -> bool {
    ip.is_loopback() || s.url.read().unwrap().contains(&format!("//{ip}:"))
}

fn has_cookie(h: &HeaderMap, want: &str) -> bool {
    h.get_all(header::COOKIE).iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split(';')).any(|c| c.trim() == want)
}

async fn pin_gate(State(s): State<St>, ConnectInfo(addr): ConnectInfo<SocketAddr>, req: Request, next: Next) -> Response {
    let token = {
        let c = s.cfg.lock().unwrap();
        (!c.pin.is_empty()).then(|| c.auth_token())
    };
    let Some(token) = token else { return next.run(req).await };
    const OPEN: [&str; 5] = ["/", "/api/login", "/manifest.json", "/icon-192.png", "/icon-512.png"];
    if is_local(&s, addr.ip()) || OPEN.contains(&req.uri().path()) || req.uri().path().starts_with("/dlna/") || has_cookie(req.headers(), &format!("ls_auth={token}")) {
        return next.run(req).await;
    }
    (StatusCode::UNAUTHORIZED, "PIN required").into_response()
}

#[derive(Deserialize)]
struct Login {
    pin: String,
}

async fn login(State(s): State<St>, ConnectInfo(addr): ConnectInfo<SocketAddr>, Json(l): Json<Login>) -> Response {
    let ip = addr.ip();
    let locked = s.login_fails.lock().unwrap().get(&ip).is_some_and(|(n, at)| *n >= 5 && at.elapsed() < Duration::from_secs(60));
    if locked {
        return (StatusCode::TOO_MANY_REQUESTS, "Too many wrong PINs. Wait a minute and try again.").into_response();
    }
    let (ok, token) = {
        let c = s.cfg.lock().unwrap();
        (!c.pin.is_empty() && l.pin == c.pin, c.auth_token())
    };
    if !ok {
        tokio::time::sleep(Duration::from_millis(800)).await; // slows down guessing
        let mut fails = s.login_fails.lock().unwrap();
        let e = fails.entry(ip).or_insert((0, std::time::Instant::now()));
        let n = if e.1.elapsed() > Duration::from_secs(60) { 1 } else { e.0 + 1 };
        *e = (n, std::time::Instant::now());
        return (StatusCode::UNAUTHORIZED, "Wrong PIN").into_response();
    }
    s.login_fails.lock().unwrap().remove(&ip);
    ([(header::SET_COOKIE, format!("ls_auth={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age=31536000"))], "ok").into_response()
}

// ---- settings (changed only from the computer itself) ----

async fn get_settings(State(s): State<St>, ConnectInfo(addr): ConnectInfo<SocketAddr>) -> Json<serde_json::Value> {
    let local = is_local(&s, addr.ip());
    let c = s.cfg.lock().unwrap().clone();
    let mut v = serde_json::json!({ "local": local, "pin": !c.pin.is_empty(), "upload": c.upload, "inbox": c.inbox, "delete": c.delete, "approve": c.approve, "tv": c.tv, "awake": c.awake, "ffmpeg": media::available(), "name": computer_name() });
    if local {
        v["folders"] = s.disk.read().unwrap().iter()
            .map(|d| serde_json::json!({ "id": d.id, "name": d.name, "path": plain(&d.path) }))
            .collect::<Vec<_>>().into();
        v["inbox_dir"] = config::inbox_dir().display().to_string().into();
        v["autostart"] = config::autostart_enabled().into();
        v["windows"] = cfg!(windows).into();
        v["allowed"] = serde_json::json!(c.allowed);
        v["waiting"] = access::waiting(&s).iter().map(|w| serde_json::json!({ "key": w.key, "name": w.name, "kind": w.kind, "ip": w.ip })).collect::<Vec<_>>().into();
        v["version"] = env!("CARGO_PKG_VERSION").into();
    }
    Json(v)
}

#[derive(Deserialize, Default)]
struct SettingsReq {
    upload: Option<bool>,
    pin: Option<String>,
    inbox: Option<bool>,
    delete: Option<bool>,
    approve: Option<bool>,
    tv: Option<bool>,
    awake: Option<bool>,
    autostart: Option<bool>,
    #[serde(default)]
    quit: bool,
}

const LOCAL_ONLY: &str = "Settings can only be changed on the computer running LAN Share";

async fn set_settings(State(s): State<St>, ConnectInfo(addr): ConnectInfo<SocketAddr>, Json(r): Json<SettingsReq>) -> Result<StatusCode, (StatusCode, &'static str)> {
    if !is_local(&s, addr.ip()) {
        return Err((StatusCode::FORBIDDEN, LOCAL_ONLY));
    }
    let quit = r.quit;
    change_settings(&s, r).map_err(|e| (if e == BAD_PIN { StatusCode::BAD_REQUEST } else { StatusCode::INTERNAL_SERVER_ERROR }, e))?;
    if quit {
        tokio::spawn(async {
            tokio::time::sleep(Duration::from_millis(300)).await; // let this answer reach the page
            std::process::exit(0);
        });
    }
    Ok(StatusCode::NO_CONTENT)
}

const BAD_PIN: &str = "The PIN must be 4 to 12 digits";

fn change_settings(s: &AppState, r: SettingsReq) -> Result<(), &'static str> {
    if let Some(p) = &r.pin {
        if !p.is_empty() && (!(4..=12).contains(&p.len()) || !p.chars().all(|c| c.is_ascii_digit())) {
            return Err(BAD_PIN);
        }
    }
    if let Some(on) = r.autostart {
        if !config::set_autostart(on) {
            return Err("Couldn't change the startup setting");
        }
    }
    if let Some(on) = r.approve { access::turned(s, on) }
    let mut c = s.cfg.lock().unwrap();
    if let Some(v) = r.approve { c.approve = v }
    if let Some(v) = r.tv { c.tv = v }
    if let Some(v) = r.awake { c.awake = v }
    if let Some(v) = r.upload { c.upload = v }
    if let Some(v) = r.pin { c.pin = v }
    if let Some(v) = r.inbox { c.inbox = v }
    if let Some(v) = r.delete { c.delete = v }
    config::save(&c);
    drop(c);
    s.changed();
    Ok(())
}

#[derive(Deserialize)]
struct AddFolder {
    #[serde(default)]
    path: String,
}

/// Empty path: show the folder picker on this computer's screen.
async fn add_folder(State(s): State<St>, ConnectInfo(addr): ConnectInfo<SocketAddr>, Json(r): Json<AddFolder>) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    if !is_local(&s, addr.ip()) {
        return Err((StatusCode::FORBIDDEN, LOCAL_ONLY.into()));
    }
    let path = match r.path.trim() {
        "" => match tokio::task::spawn_blocking(config::pick_folder).await {
            Ok(Ok(Some(p))) => p,
            Ok(Ok(None)) => return Ok(Json(serde_json::json!({ "cancelled": true }))),
            _ => return Err((StatusCode::BAD_REQUEST, "No folder picker on this computer. Type the folder's path instead".into())),
        },
        p => PathBuf::from(p),
    };
    let d = s.add_disk(path).map_err(|e| (StatusCode::BAD_REQUEST, e))?;
    s.save_folders();
    println!("Sharing {}  ({})", d.name, plain(&d.path));
    Ok(Json(serde_json::json!({ "id": d.id, "name": d.name })))
}

async fn remove_folder(State(s): State<St>, ConnectInfo(addr): ConnectInfo<SocketAddr>, Path(id): Path<u64>) -> StatusCode {
    if !is_local(&s, addr.ip()) {
        return StatusCode::FORBIDDEN;
    }
    s.remove_disk(id);
    StatusCode::NO_CONTENT
}

async fn servers(State(s): State<St>) -> Json<serde_json::Value> {
    Json(discover::list(&s.servers).into())
}

// ---- media: posters, thumbnails, conversion ----

/// What ffmpeg should read for a file, plus a cache key that stays the same across restarts.
/// Router/phone files are read through this server's own /f/ URL; `background` reads never evict a playing video.
fn media_source(s: &AppState, share: &str, path: &str, background: bool) -> Option<(media::Source, String)> {
    let url = || format!("http://127.0.0.1:{}/f/{share}/{}{}", s.port, path.split('/').map(pct).collect::<Vec<_>>().join("/"), if background { "?bg=1" } else { "" });
    match parse_id(share).ok()? {
        ('d', i) => {
            let d = s.disk(i)?;
            Some((media::Source::Disk(safe_join(&d.path, path)?), format!("{}|{path}", d.path.display())))
        }
        ('f', i) => {
            let f = s.ftp(i)?;
            ftp_path(&f.root, path)?;
            Some((media::Source::Url(url()), format!("ftp://{}{}|{path}", f.addr, f.root)))
        }
        ('p', _) => Some((media::Source::Url(url()), format!("{share}|{path}"))),
        _ => None,
    }
}

fn is_video_name(n: &str) -> bool {
    let n = n.to_ascii_lowercase();
    mime_guess::from_path(&n).first().is_some_and(|m| m.type_() == "video")
        || [".mkv", ".avi", ".wmv", ".flv", ".ts", ".m2ts", ".mts", ".vob", ".divx"].iter().any(|e| n.ends_with(e))
}

async fn jpeg(p: Option<PathBuf>) -> Response {
    match p {
        Some(p) => match tokio::fs::read(p).await {
            Ok(b) => ([(header::CONTENT_TYPE, "image/jpeg"), (header::CACHE_CONTROL, "max-age=604800")], b).into_response(),
            Err(_) => StatusCode::NOT_FOUND.into_response(),
        },
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn thumb(State(s): State<St>, Path((share, path)): Path<(String, String)>) -> Response {
    let Some((src, key)) = media::available().then(|| media_source(&s, &share, &path, true)).flatten() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    jpeg(media::thumbnail(src, &key, is_video_name(&path)).await).await
}

/// Poster for a movie folder: an image called poster/cover/folder, else a frame from the biggest video in it.
async fn poster(State(s): State<St>, Path(share): Path<String>, Query(q): Query<ListQ>) -> Response {
    if !media::available() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Ok(entries) = list_entries(&s, &share, &q.path).await else { return StatusCode::NOT_FOUND.into_response() };
    let is_image = |n: &str| mime_guess::from_path(n).first().is_some_and(|m| m.type_() == "image");
    let named = |n: &str| ["poster", "cover", "folder"].iter().any(|w| n.to_ascii_lowercase().contains(w));
    let pick = entries.iter().find(|e| !e.dir && is_image(&e.name) && named(&e.name))
        .or_else(|| entries.iter().filter(|e| !e.dir && is_video_name(&e.name)).max_by_key(|e| e.size));
    let Some(e) = pick else { return StatusCode::NOT_FOUND.into_response() };
    let dir = q.path.trim_matches('/');
    let file = if dir.is_empty() { e.name.clone() } else { format!("{dir}/{}", e.name) };
    let Some((src, key)) = media_source(&s, &share, &file, true) else { return StatusCode::NOT_FOUND.into_response() };
    jpeg(media::thumbnail(src, &key, is_video_name(&e.name)).await).await
}

async fn probe_file(State(s): State<St>, Path((share, path)): Path<(String, String)>) -> Json<serde_json::Value> {
    let probe = match media::available().then(|| media_source(&s, &share, &path, true)).flatten() {
        Some((src, key)) => media::probe(&src, &key).await,
        None => None,
    };
    let name = path.rsplit('/').next().unwrap_or(&path);
    Json(match probe {
        Some(p) => serde_json::json!({ "ffmpeg": true, "duration": p.duration, "video": p.video, "audio": p.audio, "direct": p.browser_ok(name) }),
        None => serde_json::json!({ "ffmpeg": media::available() }),
    })
}

#[derive(Deserialize)]
struct StreamQ {
    #[serde(default)]
    t: f64,
}

async fn stream(State(s): State<St>, Path((share, path)): Path<(String, String)>, Query(q): Query<StreamQ>) -> Response {
    if !media::available() {
        return (StatusCode::SERVICE_UNAVAILABLE, "FFmpeg is not installed on the computer running LAN Share").into_response();
    }
    let Some((src, key)) = media_source(&s, &share, &path, false) else { return StatusCode::NOT_FOUND.into_response() };
    let probe = media::probe(&src, &key).await;
    media::transcode(src, q.t.max(0.0), probe)
}

/// QR code of the LAN address, for the "Connect a phone" panel.
async fn qr_svg(State(s): State<St>) -> Response {
    match qrcode::QrCode::new(s.url()) {
        Ok(code) => ([(header::CONTENT_TYPE, "image/svg+xml")], code.render::<qrcode::render::svg::Color>().min_dimensions(220, 220).build()).into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

#[derive(Deserialize)]
struct SinceQ {
    #[serde(default)]
    since: u64,
}

async fn texts_since(State(s): State<St>, Query(q): Query<SinceQ>) -> Json<serde_json::Value> {
    let texts: Vec<Text> = s.texts.lock().unwrap().iter().filter(|t| t.id > q.since).cloned().collect();
    let mut next: Vec<String> = s.peers.lock().unwrap().values().filter_map(|p| p.next.clone()).collect();
    next.sort();
    next.dedup();
    Json(serde_json::json!({ "url": s.url(), "texts": texts, "next": next }))
}

#[derive(Deserialize)]
struct NewText {
    from: String,
    text: String,
}

async fn add_text(State(s): State<St>, Json(t): Json<NewText>) -> Result<StatusCode, (StatusCode, &'static str)> {
    post_text(&s, &t.from, &t.text).map(|()| StatusCode::CREATED).map_err(|e| (StatusCode::BAD_REQUEST, e))
}

fn post_text(s: &AppState, from: &str, text: &str) -> Result<(), &'static str> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > MAX_TEXT_CHARS {
        return Err("text must be 1 to 20000 characters");
    }
    let from: String = from.trim().chars().take(60).collect();
    let mut texts = s.texts.lock().unwrap();
    texts.push_back(Text { id: s.next_id.fetch_add(1, Ordering::Relaxed) + 1, from, text: text.to_string(), at: now() });
    while texts.len() > MAX_TEXTS {
        texts.pop_front();
    }
    drop(texts);
    s.changed();
    Ok(())
}

async fn clear_texts(State(s): State<St>) -> StatusCode {
    forget_texts(&s);
    StatusCode::NO_CONTENT
}

fn forget_texts(s: &AppState) {
    s.texts.lock().unwrap().clear();
    s.changed();
}

/// Refuse anything that is not from a private / local address.
async fn lan_only(ConnectInfo(addr): ConnectInfo<SocketAddr>, req: Request, next: Next) -> Response {
    if is_lan(addr.ip()) { next.run(req).await } else { StatusCode::FORBIDDEN.into_response() }
}

fn is_lan(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => v.is_private() || v.is_loopback() || v.is_link_local(),
        IpAddr::V6(v) => v.is_loopback() || v.is_unique_local() || v.is_unicast_link_local(),
    }
}

/// The address other devices reach us at. Connecting a UDP socket sends no packets.
fn lan_ip() -> Option<IpAddr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("8.8.8.8:80").ok()?;
    Some(s.local_addr().ok()?.ip())
}

/// Join a client-supplied relative path onto root, rejecting `..`, absolute paths and drive prefixes.
fn safe_join(root: &FsPath, rel: &str) -> Option<PathBuf> {
    let rel = FsPath::new(rel);
    rel.components().all(|c| matches!(c, Component::Normal(_))).then(|| root.join(rel))
}

/// "d3" -> ('d', 3): disk share 3; "p7" -> peer 7.
fn parse_id(s: &str) -> Result<(char, u64), StatusCode> {
    let kind = s.chars().next().ok_or(StatusCode::NOT_FOUND)?;
    let n = s.get(1..).and_then(|n| n.parse().ok()).ok_or(StatusCode::NOT_FOUND)?;
    Ok((kind, n))
}

async fn shares(State(s): State<St>, ConnectInfo(addr): ConnectInfo<SocketAddr>, headers: HeaderMap) -> Json<Vec<Share>> {
    let mut all = all_shares(&s, s.can_delete(addr.ip()));
    if let Some(key) = access::key(&headers) {
        let peers = s.peers.lock().unwrap();
        for share in &mut all {
            share.mine = parse_id(&share.id).is_ok_and(|(kind, i)| kind == 'p' && peers.get(&i).is_some_and(|p| p.key.as_ref() == Some(&key)));
        }
    }
    Json(all)
}

fn all_shares(s: &AppState, delete: bool) -> Vec<Share> {
    let upload = s.upload();
    let mut v: Vec<Share> = s.disk.read().unwrap().iter()
        .map(|d| Share { id: format!("d{}", d.id), name: d.name.clone(), kind: "disk", upload, delete, mine: false })
        .collect();
    v.extend(s.ftp.read().unwrap().iter().enumerate()
        .map(|(i, f)| Share { id: format!("f{i}"), name: f.name.clone(), kind: "ftp", upload, delete, mine: false }));
    v.extend(s.peers.lock().unwrap().iter()
        .map(|(id, p)| Share { id: format!("p{id}"), name: p.name.clone(), kind: "device", upload: false, delete: false, mine: false }));
    v
}

/// "ftp://host[:port][/path]" -> FtpShare
fn parse_ftp_url(url: &str) -> Option<FtpShare> {
    let rest = url.strip_prefix("ftp://")?;
    let (host, path) = rest.split_once('/').map_or((rest, ""), |(h, p)| (h, p));
    if host.is_empty() {
        return None;
    }
    let addr = if host.contains(':') { host.to_string() } else { format!("{host}:21") };
    let root = format!("/{}", path.trim_matches('/'));
    let name = root.rsplit('/').next().filter(|n| !n.is_empty()).map_or(format!("FTP {host}"), |n| format!("{n} ({host})"));
    Some(FtpShare::new(name, addr, root))
}

/// Anonymous, binary-mode FTP session. Retries, because a router frees a just-closed session a moment later.
async fn ftp_connect(addr: &str, tries: u32) -> Option<suppaftp::tokio::AsyncFtpStream> {
    for attempt in 0..tries {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(400)).await;
        }
        let session = tokio::time::timeout(Duration::from_secs(5), async {
            let mut f = suppaftp::tokio::AsyncFtpStream::connect(addr).await.ok()?;
            f.login("anonymous", "anonymous").await.ok()?;
            f.transfer_type(suppaftp::types::FileType::Binary).await.ok()?;
            Some(f)
        }).await.ok().flatten();
        if session.is_some() {
            return session;
        }
    }
    None
}

/// Client path -> path on the FTP server, rejecting `..` and friends (same rule as disk shares).
fn ftp_path(root: &str, rel: &str) -> Option<String> {
    safe_join(FsPath::new(""), rel)?;
    let rel = rel.trim_matches('/');
    Some(if rel.is_empty() { root.to_string() } else { format!("{}/{rel}", root.trim_end_matches('/')) })
}

async fn ftp_list(share: &FtpShare, rel: &str) -> Result<Vec<Entry>, StatusCode> {
    let path = ftp_path(&share.root, rel).ok_or(StatusCode::BAD_REQUEST)?;
    let _slot = share.listing.acquire().await.map_err(|_| StatusCode::BAD_GATEWAY)?;
    let mut f = ftp_connect(&share.addr, 4).await.ok_or(StatusCode::BAD_GATEWAY)?;
    f.cwd(&path).await.map_err(|_| StatusCode::NOT_FOUND)?; // cwd + bare LIST: some servers choke on spaces in LIST args
    let lines = f.list(None).await.map_err(|_| StatusCode::BAD_GATEWAY)?;
    let _ = f.quit().await;
    Ok(lines.iter()
        .filter_map(|l| l.parse::<suppaftp::list::File>().ok())
        .filter(|e| e.name() != "." && e.name() != "..")
        .map(|e| Entry { name: e.name().to_string(), dir: e.is_directory(), size: e.size() as u64, modified: unix(Ok(e.modified())) })
        .collect())
}

/// "bytes=a-b" / "bytes=a-" / "bytes=-n" -> inclusive (start, end). Anything else -> None (send the whole file).
fn parse_range(h: Option<&str>, total: u64) -> Option<(u64, u64)> {
    if total == 0 {
        return None;
    }
    let (a, b) = h?.strip_prefix("bytes=")?.split_once('-')?;
    let (s, e) = if a.is_empty() {
        (total.saturating_sub(b.parse().ok()?), total - 1)
    } else {
        (a.parse().ok()?, if b.is_empty() { total - 1 } else { b.parse::<u64>().ok()?.min(total - 1) })
    };
    (s <= e).then_some((s, e))
}

/// Stream a file from FTP. Supports a single Range so videos can seek on phones.
async fn ftp_file(share: &FtpShare, rel: &str, headers: &HeaderMap, background: bool) -> Response {
    use tokio::io::AsyncReadExt;
    let Some(path) = ftp_path(&share.root, rel) else { return StatusCode::BAD_REQUEST.into_response() };
    // thumbnails/posters wait for a listing slot; playback makes room by closing stale streams
    let bg_slot = if background { share.listing.clone().acquire_owned().await.ok() } else { None };
    if !background {
        // make room: close the oldest downloads (usually a video the viewer seeked away from)
        let mut open = share.streams.lock().unwrap();
        open.retain(|h| !h.is_finished());
        while open.len() >= MAX_FTP_STREAMS {
            open.pop_front().unwrap().abort();
        }
    }
    let Some(mut f) = ftp_connect(&share.addr, 4).await else { return (StatusCode::BAD_GATEWAY, "router storage not reachable").into_response() };
    let Ok(total) = f.size(&path).await else { return StatusCode::NOT_FOUND.into_response() };
    let total = total as u64;
    let range = parse_range(headers.get(header::RANGE).and_then(|v| v.to_str().ok()), total);
    let (start, end) = range.unwrap_or((0, total.saturating_sub(1)));
    if start > 0 && f.resume_transfer(start as usize).await.is_err() {
        return StatusCode::BAD_GATEWAY.into_response();
    }
    let Ok(mut data) = f.retr_as_stream(&path).await else { return StatusCode::NOT_FOUND.into_response() };
    let len = if total == 0 { 0 } else { end - start + 1 };

    let (tx, rx) = mpsc::channel::<Chunk>(8);
    let task = tokio::spawn(async move {
        let _bg_slot = bg_slot;
        let mut left = len;
        let mut buf = vec![0u8; 64 * 1024];
        while left > 0 {
            let want = buf.len().min(left as usize);
            match data.read(&mut buf[..want]).await {
                Ok(0) => break,
                Ok(n) => {
                    left -= n as u64;
                    if tx.send(Ok(Bytes::copy_from_slice(&buf[..n]))).await.is_err() { break } // viewer left / seeked
                }
                Err(e) => { let _ = tx.send(Err(e)).await; break }
            }
        }
        if left == 0 && end + 1 == total {
            let _ = data.finish().await; // full read: close politely; partial reads just drop the connection
            let _ = f.quit().await;
        }
    });
    if !background {
        share.streams.lock().unwrap().push_back(task.abort_handle());
    }

    let ctype = mime_guess::from_path(&path).first_or_octet_stream().to_string();
    let mut res = Body::from_stream(ReceiverStream::new(rx)).into_response();
    let h = res.headers_mut();
    h.insert(header::CONTENT_TYPE, ctype.parse().unwrap());
    h.insert(header::CONTENT_LENGTH, len.into());
    h.insert(header::ACCEPT_RANGES, "bytes".parse().unwrap());
    if range.is_some() {
        *res.status_mut() = StatusCode::PARTIAL_CONTENT;
        res.headers_mut().insert(header::CONTENT_RANGE, format!("bytes {start}-{end}/{total}").parse().unwrap());
    }
    res
}

/// All files under dir as ("rel/path", full path, size). Symlinked folders are skipped to avoid loops.
fn walk(dir: &FsPath, rel: &str, out: &mut Vec<(String, PathBuf, u64)>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let rel = if rel.is_empty() { name } else { format!("{rel}/{name}") };
        let Ok(t) = e.file_type() else { continue };
        if resume::is_part(&rel) { continue }
        if t.is_dir() {
            walk(&e.path(), &rel, out);
        } else if let Ok(m) = std::fs::metadata(e.path()) {
            if m.is_file() {
                out.push((rel, e.path(), m.len()));
            }
        }
    }
}

#[derive(Deserialize)]
struct SearchQ {
    q: String,
}

/// Files anywhere in the share whose name contains q (case-insensitive). `name` is the path from the share root.
async fn search(State(s): State<St>, Path(share): Path<String>, Query(q): Query<SearchQ>) -> Result<Json<Vec<Entry>>, StatusCode> {
    let needle = q.q.trim().to_lowercase();
    let all: Vec<(String, u64)> = match parse_id(&share)? {
        ('d', i) => {
            let root = s.disk(i).ok_or(StatusCode::NOT_FOUND)?.path;
            let files = tokio::task::spawn_blocking(move || { let mut v = vec![]; walk(&root, "", &mut v); v })
                .await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            files.into_iter().map(|(rel, _, size)| (rel, size)).collect()
        }
        ('p', i) => s.peers.lock().unwrap().get(&i).ok_or(StatusCode::NOT_FOUND)?.files.iter().map(|(k, &v)| (k.clone(), v)).collect(),
        _ => return Err(StatusCode::NOT_FOUND),
    };
    let mut hits: Vec<Entry> = all.into_iter()
        .filter(|(rel, _)| !needle.is_empty() && rel.rsplit('/').next().unwrap_or(rel).to_lowercase().contains(&needle))
        .take(300) // shortcut: first 300 matches only, add paging if shares get huge
        .map(|(name, size)| Entry { name, dir: false, size, modified: 0 })
        .collect();
    hits.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(Json(hits))
}

/// Sends what the zip writer produces to the HTTP response, chunk by chunk (nothing is buffered in full).
struct ChanWriter(mpsc::Sender<Chunk>);
impl std::io::Write for ChanWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.blocking_send(Ok(Bytes::copy_from_slice(buf))).map_err(|_| std::io::ErrorKind::BrokenPipe)?;
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
}

/// Percent-encode for a Content-Disposition filename*.
fn pct(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Stream a disk folder as an uncompressed ZIP (photos/videos don't compress anyway, and it keeps it fast).
async fn zip_dir(State(s): State<St>, Path(share): Path<String>, Query(q): Query<ListQ>) -> Response {
    let Ok(('d', i)) = parse_id(&share) else { return (StatusCode::BAD_REQUEST, "ZIP works only for folders shared from the server").into_response() };
    let Some(DiskShare { name: share_name, path: root, .. }) = s.disk(i) else { return StatusCode::NOT_FOUND.into_response() };
    let Some(dir) = safe_join(&root, &q.path).filter(|d| d.is_dir()) else { return StatusCode::NOT_FOUND.into_response() };
    let name = q.path.trim_matches('/').rsplit('/').next().filter(|n| !n.is_empty()).unwrap_or(&share_name).to_string();

    let (tx, rx) = mpsc::channel(4);
    tokio::task::spawn_blocking(move || {
        use std::io::Write;
        let err_tx = tx.clone();
        let mut files = vec![];
        walk(&dir, "", &mut files);
        let mut z = zip::ZipWriter::new_stream(std::io::BufWriter::with_capacity(1 << 16, ChanWriter(tx)));
        let ok = (|| -> zip::result::ZipResult<()> {
            for (rel, full, size) in files {
                let opts = zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored)
                    .large_file(size >= u32::MAX as u64);
                z.start_file(rel, opts)?;
                std::io::copy(&mut std::fs::File::open(&full)?, &mut z)?;
            }
            z.finish()?.flush()?;
            Ok(())
        })();
        if ok.is_err() {
            // make the download fail visibly instead of ending as a "complete" but broken zip
            let _ = err_tx.blocking_send(Err(std::io::Error::other("zip failed")));
        }
    });
    (
        [(header::CONTENT_TYPE, "application/zip".to_string()),
         (header::CONTENT_DISPOSITION, format!("attachment; filename*=UTF-8''{}.zip", pct(&name)))],
        Body::from_stream(ReceiverStream::new(rx)),
    ).into_response()
}

/// Create a new file at p, or "name (1).ext", "name (2).ext"... if it exists. Never overwrites.
async fn create_unique(p: &FsPath) -> std::io::Result<(tokio::fs::File, PathBuf)> {
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    for n in 0..1000 {
        let cand = if n == 0 { p.to_path_buf() } else { p.with_file_name(format!("{stem} ({n}){ext}")) };
        match tokio::fs::OpenOptions::new().write(true).create_new(true).open(&cand).await {
            Ok(f) => return Ok((f, cand)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::other("too many copies with this name"))
}

#[cfg(not(target_os = "android"))]
fn to_trash(path: &FsPath) -> Result<(), trash::Error> { trash::delete(path) }
#[cfg(target_os = "android")] // the phone app shares no folders in here, so there's nothing to delete
fn to_trash(_: &FsPath) -> Result<(), ()> { Err(()) }

async fn upload_file(State(s): State<St>, Path((share, path)): Path<(String, String)>, body: Body) -> Result<String, (StatusCode, &'static str)> {
    if !s.upload() {
        return Err((StatusCode::FORBIDDEN, "Uploads are off. Turn them on in Settings on the computer running LAN Share"));
    }
    match parse_id(&share) {
        Ok(('d', i)) => {
            let target = s.disk(i).and_then(|d| safe_join(&d.path, &path)).ok_or((StatusCode::BAD_REQUEST, "bad path"))?;
            let saved = save_body(&target, body).await?;
            Ok(saved.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
        }
        Ok(('f', i)) => ftp_upload(&*s.ftp(i).ok_or((StatusCode::NOT_FOUND, "no such share"))?, &path, body).await,
        _ => Err((StatusCode::FORBIDDEN, "Can't upload to a share from another device")),
    }
}

/// Delete a file or folder. On this computer it goes to the Recycle Bin; router storage has none,
/// so there only files and empty folders can be removed.
async fn delete_file(State(s): State<St>, ConnectInfo(addr): ConnectInfo<SocketAddr>, Path((share, path)): Path<(String, String)>) -> Result<StatusCode, (StatusCode, &'static str)> {
    if !s.can_delete(addr.ip()) {
        return Err((StatusCode::FORBIDDEN, "Deleting is off. Turn it on in Settings on the computer running LAN Share"));
    }
    if path.trim_matches('/').is_empty() {
        return Err((StatusCode::BAD_REQUEST, "The shared folder itself can't be deleted from here"));
    }
    match parse_id(&share) {
        Ok(('d', i)) => {
            let target = s.disk(i).and_then(|d| safe_join(&d.path, &path)).ok_or((StatusCode::BAD_REQUEST, "bad path"))?;
            if !target.exists() {
                return Err((StatusCode::NOT_FOUND, "It's already gone"));
            }
            tokio::task::spawn_blocking(move || to_trash(&target)).await.ok().and_then(|r| r.ok())
                .ok_or((StatusCode::INTERNAL_SERVER_ERROR, "Couldn't delete it (is it open in another program?)"))?;
            println!("Moved to Recycle Bin: {path}  (by {})", addr.ip());
        }
        Ok(('f', i)) => {
            let share = s.ftp(i).ok_or((StatusCode::NOT_FOUND, "no such share"))?;
            let full = ftp_path(&share.root, &path).ok_or((StatusCode::BAD_REQUEST, "bad path"))?;
            let (dir, name) = full.rsplit_once('/').filter(|(_, n)| !n.is_empty()).ok_or((StatusCode::BAD_REQUEST, "bad path"))?;
            let _slot = share.listing.acquire().await.map_err(|_| (StatusCode::BAD_GATEWAY, "busy"))?;
            let mut f = ftp_connect(&share.addr, 4).await.ok_or((StatusCode::BAD_GATEWAY, "router storage not reachable"))?;
            // routers refuse DELE with a full path ("read only directory"): step into the folder first, as for uploads
            f.cwd(if dir.is_empty() { "/" } else { dir }).await.map_err(|_| (StatusCode::NOT_FOUND, "folder not found"))?;
            let ok = f.rm(name).await.is_ok() || f.rmdir(name).await.is_ok();
            let _ = f.quit().await;
            if !ok {
                return Err((StatusCode::CONFLICT, "The router refused. Folders must be empty first, and the drive must not be read-only"));
            }
            println!("Deleted from router storage: {path}  (by {})", addr.ip());
        }
        _ => return Err((StatusCode::FORBIDDEN, "Files shared from another device can only be removed on that device")),
    }
    Ok(StatusCode::NO_CONTENT)
}

fn note_received(s: &AppState, path: PathBuf, from: &str) {
    println!("Received {} from {}", path.display(), if from.is_empty() { "a device" } else { from });
    let mut received = s.received.lock().unwrap();
    received.push_front(Received { path, from: from.chars().take(60).collect(), at: now() });
    received.truncate(MAX_RECEIVED);
    drop(received);
    s.changed();
}

/// Files sent to "this computer" from the Nearby devices list land in Downloads\LAN Share.
async fn inbox_upload(State(s): State<St>, Path(name): Path<String>, Query(q): Query<FromQ>, body: Body) -> Result<String, (StatusCode, &'static str)> {
    if !s.cfg.lock().unwrap().inbox {
        return Err((StatusCode::FORBIDDEN, "This computer isn't accepting files"));
    }
    // only the file name; any folders in it are dropped
    let name = FsPath::new(&name).file_name().map(|n| n.to_string_lossy().into_owned()).filter(|n| !n.is_empty())
        .ok_or((StatusCode::BAD_REQUEST, "bad file name"))?;
    let dir = config::inbox_dir();
    tokio::fs::create_dir_all(&dir).await.map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "can't create the LAN Share folder in Downloads"))?;
    let saved = save_body(&dir.join(&name), body).await?;
    note_received(&s, saved.clone(), &q.from);
    Ok(saved.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
}

#[derive(Deserialize)]
struct FromQ {
    #[serde(default)]
    from: String,
}

/// "a.jpg", 2 -> "a (2).jpg"
fn numbered(name: &str, n: u32) -> String {
    if n == 0 {
        return name.to_string();
    }
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => format!("{stem} ({n}).{ext}"),
        _ => format!("{name} ({n})"),
    }
}

/// Upload into router storage. Never overwrites: picks "name (1).ext" if the name is taken.
async fn ftp_upload(share: &FtpShare, rel: &str, body: Body) -> Result<String, (StatusCode, &'static str)> {
    use tokio::io::AsyncWriteExt;
    let full = ftp_path(&share.root, rel).ok_or((StatusCode::BAD_REQUEST, "bad path"))?;
    let (dir, name) = full.rsplit_once('/').filter(|(_, n)| !n.is_empty()).ok_or((StatusCode::BAD_REQUEST, "bad path"))?;
    let _slot = share.listing.acquire().await.map_err(|_| (StatusCode::BAD_GATEWAY, "busy"))?;
    let mut f = ftp_connect(&share.addr, 4).await.ok_or((StatusCode::BAD_GATEWAY, "router storage not reachable"))?;
    f.cwd(if dir.is_empty() { "/" } else { dir }).await.map_err(|_| (StatusCode::NOT_FOUND, "folder not found"))?;
    let mut target = name.to_string();
    for n in 0..1000 {
        target = numbered(name, n);
        if f.size(&target).await.is_err() {
            break; // free name
        }
    }
    let mut data = f.put_with_stream(&target).await
        .map_err(|_| (StatusCode::FORBIDDEN, "The router refused the upload (its storage may be read-only)"))?;
    let mut stream = body.into_data_stream();
    let mut ok = true;
    while let Some(chunk) = stream.next().await {
        if !matches!(chunk, Ok(b) if data.write_all(&b).await.is_ok()) {
            ok = false;
            break;
        }
    }
    let finished = ok && data.finish().await.is_ok();
    if !finished {
        let _ = f.rm(&target).await; // don't leave half-written files on the pendrive
        return Err((StatusCode::INTERNAL_SERVER_ERROR, "upload interrupted"));
    }
    let _ = f.quit().await;
    Ok(target)
}

/// Write a request body to a new file next to `target` (never overwriting). Removes it again if the upload breaks off.
async fn save_body(target: &FsPath, body: Body) -> Result<PathBuf, (StatusCode, &'static str)> {
    use tokio::io::AsyncWriteExt;
    let (mut f, saved) = create_unique(target).await.map_err(|_| (StatusCode::BAD_REQUEST, "cannot create file there"))?;
    let mut stream = body.into_data_stream();
    let mut ok = true;
    while let Some(chunk) = stream.next().await {
        if !matches!(chunk, Ok(b) if f.write_all(&b).await.is_ok()) { ok = false; break }
    }
    ok = ok && f.flush().await.is_ok();
    drop(f);
    if !ok {
        let _ = tokio::fs::remove_file(&saved).await; // don't leave half-written files behind
        return Err((StatusCode::INTERNAL_SERVER_ERROR, "upload interrupted"));
    }
    Ok(saved)
}

#[derive(Deserialize)]
struct ListQ {
    #[serde(default)]
    path: String,
}

async fn list(State(s): State<St>, Path(share): Path<String>, Query(q): Query<ListQ>) -> Result<Json<Vec<Entry>>, StatusCode> {
    let mut out = list_entries(&s, &share, &q.path).await?;
    out.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    Ok(Json(out))
}

async fn list_entries(s: &AppState, share: &str, path: &str) -> Result<Vec<Entry>, StatusCode> {
    Ok(match parse_id(share)? {
        ('d', i) => {
            let root = s.disk(i).ok_or(StatusCode::NOT_FOUND)?.path;
            let dir = safe_join(&root, path).ok_or(StatusCode::BAD_REQUEST)?;
            let mut rd = tokio::fs::read_dir(dir).await.map_err(|_| StatusCode::NOT_FOUND)?;
            let mut v = vec![];
            while let Ok(Some(e)) = rd.next_entry().await {
                let name = e.file_name().to_string_lossy().into_owned();
                let Ok(m) = tokio::fs::metadata(e.path()).await else { continue }; // skip unreadable/broken entries
                if resume::is_part(&name) { continue }
                v.push(Entry { name, dir: m.is_dir(), size: m.len(), modified: unix(m.modified()) });
            }
            v
        }
        ('p', i) => list_peer(&s.peers.lock().unwrap().get(&i).ok_or(StatusCode::NOT_FOUND)?.files, path),
        ('f', i) => ftp_list(&*s.ftp(i).ok_or(StatusCode::NOT_FOUND)?, path).await?,
        _ => return Err(StatusCode::NOT_FOUND),
    })
}

/// A browser shares a flat list of paths; turn it into one folder level.
fn list_peer(files: &HashMap<String, u64>, dir: &str) -> Vec<Entry> {
    let dir = dir.trim_matches('/');
    let prefix = if dir.is_empty() { String::new() } else { format!("{dir}/") };
    let mut seen = HashMap::new();
    for (path, &size) in files {
        let Some(rest) = path.strip_prefix(&prefix) else { continue };
        let (name, dir) = match rest.split_once('/') {
            Some((d, _)) => (d, true),
            None => (rest, false),
        };
        seen.entry(name.to_string()).or_insert(Entry { name: name.to_string(), dir, size: if dir { 0 } else { size }, modified: 0 });
    }
    seen.into_values().collect()
}

async fn file(State(s): State<St>, ConnectInfo(addr): ConnectInfo<SocketAddr>, Path((share, path)): Path<(String, String)>, req: Request) -> Response {
    match parse_id(&share) {
        Ok(('d', i)) => match s.disk(i).and_then(|d| safe_join(&d.path, &path)) {
            Some(p) => ServeFile::new(p).oneshot(req).await.into_response(), // handles Range, so video seeking works
            None => StatusCode::NOT_FOUND.into_response(),
        },
        Ok(('p', i)) => relay_get(&s, i, &path, addr.ip(), req.method(), req.headers()).await,
        Ok(('f', i)) => match s.ftp(i) {
            Some(f) => ftp_file(&f, &path, req.headers(), req.uri().query().is_some_and(|q| q.contains("bg=1"))).await,
            None => StatusCode::NOT_FOUND.into_response(),
        },
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Ask the sharing browser for the file over its websocket, then stream whatever it POSTs to /relay/{id}.
/// Random id, so other LAN devices can't guess it and inject content into someone's download.
fn new_token() -> u64 {
    std::collections::hash_map::RandomState::new().build_hasher().finish()
}

/// Wait (30s max) for the browser we asked to start POSTing to /relay/{token}.
async fn relay_wait(s: &AppState, token: u64, rx: oneshot::Receiver<(String, mpsc::Receiver<Chunk>)>) -> Option<(String, mpsc::Receiver<Chunk>)> {
    let got = tokio::time::timeout(Duration::from_secs(30), rx).await;
    s.pending.lock().unwrap().remove(&token);
    got.ok()?.ok()
}

async fn relay_get(s: &AppState, peer: u64, path: &str, ip: IpAddr, method: &axum::http::Method, headers: &HeaderMap) -> Response {
    let (size, parts) = {
        let peers = s.peers.lock().unwrap();
        let Some((p, &size)) = peers.get(&peer).and_then(|p| Some((p, p.files.get(path)?))) else { return StatusCode::NOT_FOUND.into_response() };
        (size, p.parts)
    };
    // If-Range asks for a part only of an unchanged file, and there is no way to tell
    let wanted = headers.get(header::RANGE).filter(|_| parts && !headers.contains_key(header::IF_RANGE)).and_then(|v| v.to_str().ok());
    let range = parse_range(wanted, size);
    let (from, to) = range.map_or((0, size), |(a, b)| (a, b + 1));

    let (ctype, body) = if method == axum::http::Method::HEAD {
        (mime_guess::from_path(path).first_or_octet_stream().to_string(), Body::empty()) // no need to wake the phone
    } else {
        let id = new_token();
        let (tx, rx) = oneshot::channel();
        let mut ask = serde_json::json!({ "id": id.to_string(), "path": path, "by": activity::name_of(s, ip, headers) }); // the Android app shows who it is
        if range.is_some() { (ask["from"], ask["to"]) = (from.into(), to.into()) }
        s.pending.lock().unwrap().insert(id, tx);
        if let Some(p) = s.peers.lock().unwrap().get(&peer) { let _ = p.tx.send(ask.to_string()); }
        let Some((ctype, chunks)) = relay_wait(s, id, rx).await else {
            return (StatusCode::GATEWAY_TIMEOUT, "The sharing device did not respond. Is its page still open?").into_response();
        };
        (ctype, Body::from_stream(ReceiverStream::new(chunks)))
    };
    let mut res = ([(header::CONTENT_TYPE, ctype), (header::CONTENT_LENGTH, (to - from).to_string())], body).into_response();
    if parts { res.headers_mut().insert(header::ACCEPT_RANGES, header::HeaderValue::from_static("bytes")); }
    if range.is_some() {
        *res.status_mut() = StatusCode::PARTIAL_CONTENT;
        if let Ok(v) = format!("bytes {from}-{}/{size}", to - 1).parse() { res.headers_mut().insert(header::CONTENT_RANGE, v); }
    }
    res
}

async fn relay(State(s): State<St>, Path(id): Path<u64>, headers: HeaderMap, body: Body) -> StatusCode {
    let Some(waiter) = s.pending.lock().unwrap().remove(&id) else { return StatusCode::NOT_FOUND };
    let ctype = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).filter(|v| !v.is_empty())
        .unwrap_or("application/octet-stream").to_string();
    let (tx, rx) = mpsc::channel(8);
    if waiter.send((ctype, rx)).is_err() {
        return StatusCode::GONE;
    }
    let mut stream = body.into_data_stream();
    while let Some(chunk) = stream.next().await {
        if tx.send(chunk.map_err(std::io::Error::other)).await.is_err() {
            break; // downloader went away
        }
    }
    StatusCode::OK
}

#[derive(Deserialize)]
struct WsQ {
    name: String,
    #[serde(default)]
    parts: u8,
    next: Option<String>,
}

async fn ws(State(s): State<St>, ConnectInfo(addr): ConnectInfo<SocketAddr>, Query(mut q): Query<WsQ>, headers: HeaderMap, up: WebSocketUpgrade) -> Response {
    let key = access::key(&headers);
    q.next = q.next.filter(|url| own_address(url, addr.ip()));
    up.on_upgrade(move |sock| peer_session(s, q, key, sock))
}

/// Open pages go to this address by themselves, so a device may only name its own. The app on this phone may name the computer it stands in for.
fn own_address(url: &str, ip: IpAddr) -> bool {
    let Some((host, port)) = url.strip_prefix("http://").and_then(|u| u.rsplit_once(':')) else { return false };
    port.parse::<u16>().is_ok() && host.parse::<std::net::Ipv4Addr>().is_ok_and(|h| ip == h || ip.is_loopback())
}

/// One websocket = one browser share. It lives exactly as long as the connection.
async fn peer_session(s: St, q: WsQ, key: Option<String>, sock: WebSocket) {
    let id = s.next_id.fetch_add(1, Ordering::Relaxed);
    let (tx, rx) = mpsc::unbounded_channel();
    s.peers.lock().unwrap().insert(id, Peer { name: q.name, files: HashMap::new(), key, parts: q.parts == 1, next: q.next, tx });
    pump(sock, rx, |t| {
        if let Ok(files) = serde_json::from_str::<HashMap<String, u64>>(t) {
            if let Some(p) = s.peers.lock().unwrap().get_mut(&id) { p.files = files }
            s.changed();
        }
    }).await;
    s.peers.lock().unwrap().remove(&id);
    s.changed();
}

/// Forward queued messages to the browser and incoming text to on_text, until the socket dies.
/// A sleeping phone often vanishes without closing the socket: ping it, and give up if it stops answering.
async fn pump(mut sock: WebSocket, mut rx: mpsc::UnboundedReceiver<String>, mut on_text: impl FnMut(&str)) {
    let mut ping = tokio::time::interval(Duration::from_secs(15));
    let mut last_heard = tokio::time::Instant::now();
    loop {
        tokio::select! {
            out = rx.recv() => {
                let Some(out) = out else { break }; // the device was shut out
                if sock.send(Message::Text(out.into())).await.is_err() { break }
            }
            _ = ping.tick() => {
                if last_heard.elapsed() > Duration::from_secs(45) || sock.send(Message::Ping(Bytes::new())).await.is_err() { break }
            }
            msg = sock.recv() => match msg.inspect(|_| last_heard = tokio::time::Instant::now()) {
                Some(Ok(Message::Text(t))) => on_text(&t),
                Some(Ok(_)) => {}
                _ => break,
            }
        }
    }
}

// ---- Send to device (LocalSend-style): every open page is a device; files go sender -> server -> receiver ----

struct Device {
    name: String,
    kind: String, // "phone" | "computer"
    key: Option<String>, // the browser's, see access.rs
    ip: Option<IpAddr>,
    host: bool,   // the phone app, which can run LAN Share itself
    hidden: bool, // doesn't take files
    tx: mpsc::UnboundedSender<String>,
}

struct Transfer {
    from: u64,
    to: u64,
    files: Vec<OfferFile>,
    accepted: bool,
}

#[derive(Serialize, Deserialize, Clone)]
struct OfferFile {
    name: String,
    size: u64,
}

#[derive(Deserialize)]
struct DeviceQ {
    name: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    host: u8,
    #[serde(default)]
    hidden: u8,
}

async fn device_ws(State(s): State<St>, ConnectInfo(addr): ConnectInfo<SocketAddr>, Query(q): Query<DeviceQ>, headers: HeaderMap, up: WebSocketUpgrade) -> Response {
    let key = access::key(&headers);
    up.on_upgrade(move |sock| device_session(s, q, key, addr.ip(), sock))
}

async fn device_session(s: St, q: DeviceQ, key: Option<String>, ip: IpAddr, sock: WebSocket) {
    let id = s.next_id.fetch_add(1, Ordering::Relaxed);
    let (tx, rx) = mpsc::unbounded_channel();
    let _ = tx.send(serde_json::json!({ "type": "hello", "id": id, "build": BUILD }).to_string());
    let device = Device { name: q.name.trim().chars().take(60).collect(), kind: q.kind.chars().take(20).collect(), key, ip: Some(ip), host: q.host == 1, hidden: q.hidden == 1, tx };
    s.devices.lock().unwrap().insert(id, device);
    s.changed();
    pump(sock, rx, |_| {}).await;
    s.devices.lock().unwrap().remove(&id);
    s.transfers.lock().unwrap().retain(|_, t| t.from != id && t.to != id);
    s.changed();
}

async fn devices(State(s): State<St>) -> Json<serde_json::Value> {
    let window = s.window.load(Ordering::Relaxed);
    let mut list: Vec<_> = s.devices.lock().unwrap().iter().filter(|(id, _)| **id != window)
        .map(|(id, d)| serde_json::json!({ "id": id, "name": d.name, "kind": d.kind, "host": d.host, "hidden": d.hidden }))
        .collect();
    if s.cfg.lock().unwrap().inbox {
        // id 0 = the computer running LAN Share; files sent to it are saved without needing its page open
        list.insert(0, serde_json::json!({ "id": 0, "name": computer_name(), "kind": "server" }));
    }
    Json(list.into())
}

/// Tell one device something. False if it's gone.
fn notify(s: &AppState, device: u64, msg: serde_json::Value) -> bool {
    s.devices.lock().unwrap().get(&device).is_some_and(|d| d.tx.send(msg.to_string()).is_ok())
}

#[derive(Deserialize)]
struct SendReq {
    from: u64,
    to: u64,
    files: Vec<OfferFile>,
}

/// Sender offers files; the receiver gets an Accept / Decline prompt.
async fn send_offer(State(s): State<St>, Json(r): Json<SendReq>) -> Result<Json<serde_json::Value>, (StatusCode, &'static str)> {
    if r.files.is_empty() || r.files.len() > 1000 {
        return Err((StatusCode::BAD_REQUEST, "send 1 to 1000 files"));
    }
    if s.devices.lock().unwrap().get(&r.to).is_some_and(|d| d.hidden) {
        return Err((StatusCode::FORBIDDEN, "that device isn't accepting files"));
    }
    let from_name = s.devices.lock().unwrap().get(&r.from).map(|d| d.name.clone()).ok_or((StatusCode::BAD_REQUEST, "sender not connected"))?;
    let id = new_token();
    let files = r.files.clone();
    s.transfers.lock().unwrap().insert(id, Transfer { from: r.from, to: r.to, files: r.files, accepted: false });
    if !notify(&s, r.to, serde_json::json!({ "type": "offer", "id": id.to_string(), "from": from_name, "files": files })) {
        s.transfers.lock().unwrap().remove(&id);
        return Err((StatusCode::NOT_FOUND, "that device is no longer online"));
    }
    Ok(Json(serde_json::json!({ "id": id.to_string() })))
}

#[derive(Deserialize)]
struct Answer {
    accept: bool,
}

async fn send_answer(State(s): State<St>, Path(id): Path<u64>, Json(a): Json<Answer>) -> StatusCode {
    let from = {
        let mut transfers = s.transfers.lock().unwrap();
        let Some(t) = transfers.get_mut(&id) else { return StatusCode::NOT_FOUND };
        t.accepted = a.accept;
        let from = t.from;
        if !a.accept {
            transfers.remove(&id);
        }
        from
    };
    notify(&s, from, serde_json::json!({ "type": "answer", "id": id.to_string(), "accept": a.accept }));
    StatusCode::OK
}

/// Receiver downloads file i of an accepted transfer; the sender's page streams it in via /relay.
async fn send_pull(State(s): State<St>, Path((id, i)): Path<(u64, usize)>) -> Response {
    let (from, file) = {
        let transfers = s.transfers.lock().unwrap();
        match transfers.get(&id).filter(|t| t.accepted).and_then(|t| Some((t.from, t.files.get(i)?.clone()))) {
            Some(x) => x,
            None => return StatusCode::NOT_FOUND.into_response(),
        }
    };
    let token = new_token();
    let (tx, rx) = oneshot::channel();
    s.pending.lock().unwrap().insert(token, tx);
    if !notify(&s, from, serde_json::json!({ "type": "pull", "id": id.to_string(), "i": i, "token": token.to_string() })) {
        s.pending.lock().unwrap().remove(&token);
        return (StatusCode::GONE, "The sending device went offline.").into_response();
    }
    let Some((ctype, chunks)) = relay_wait(&s, token, rx).await else {
        return (StatusCode::GATEWAY_TIMEOUT, "The sending device did not respond.").into_response();
    };
    (
        [(header::CONTENT_TYPE, ctype),
         (header::CONTENT_LENGTH, file.size.to_string()),
         (header::CONTENT_DISPOSITION, format!("attachment; filename*=UTF-8''{}", pct(&file.name)))],
        Body::from_stream(Passing::new(s, ReceiverStream::new(chunks))),
    ).into_response()
}

/// Counts what goes from one device to another by way of this computer.
struct Passing<T>(St, T);

impl<T> Passing<T> {
    fn new(s: St, of: T) -> Self {
        s.sending.fetch_add(1, Ordering::Relaxed);
        Self(s, of)
    }
}

impl<T: futures_util::Stream<Item = Chunk> + Unpin> futures_util::Stream for Passing<T> {
    type Item = Chunk;
    fn poll_next(mut self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> std::task::Poll<Option<Chunk>> {
        let next = self.1.poll_next_unpin(cx);
        if let std::task::Poll::Ready(Some(Ok(b))) = &next { self.0.sent.fetch_add(b.len() as u64, Ordering::Relaxed); }
        next
    }
}

impl<T> Drop for Passing<T> {
    fn drop(&mut self) { self.0.sending.fetch_sub(1, Ordering::Relaxed); }
}

// ---- the phone app hands over being the host ----

#[derive(Deserialize)]
struct HostReq {
    from: u64,
    to: u64,
}

/// Another phone with the app is asked whether it wants to be the host. Only the host itself can give that away.
async fn host_ask(State(s): State<St>, ConnectInfo(addr): ConnectInfo<SocketAddr>, Json(r): Json<HostReq>) -> StatusCode {
    if !is_local(&s, addr.ip()) { return StatusCode::FORBIDDEN }
    if !s.devices.lock().unwrap().get(&r.to).is_some_and(|d| d.host) { return StatusCode::NOT_FOUND }
    *s.host_ask.lock().unwrap() = Some((r.from, r.to));
    notify(&s, r.to, serde_json::json!({ "type": "host", "from": computer_name() }));
    StatusCode::NO_CONTENT
}

#[derive(Deserialize)]
struct HostAnswer {
    url: Option<String>, // where its own LAN Share runs now; none if it was declined
}

async fn host_answer(State(s): State<St>, ConnectInfo(addr): ConnectInfo<SocketAddr>, Json(a): Json<HostAnswer>) -> StatusCode {
    let mut ask = s.host_ask.lock().unwrap();
    let asked = ask.filter(|(_, to)| s.devices.lock().unwrap().get(to).is_some_and(|d| d.ip == Some(addr.ip())));
    let Some((from, _)) = asked else { return StatusCode::NOT_FOUND };
    *ask = None;
    drop(ask);
    notify(&s, from, serde_json::json!({ "type": "hosting", "url": a.url.filter(|u| own_address(u, addr.ip())) }));
    StatusCode::NO_CONTENT
}

#[derive(Deserialize)]
struct Moved {
    url: String,
}

/// The host is somewhere else now: every page and app that is open goes there.
async fn moved(State(s): State<St>, ConnectInfo(addr): ConnectInfo<SocketAddr>, Json(m): Json<Moved>) -> StatusCode {
    if !is_local(&s, addr.ip()) { return StatusCode::FORBIDDEN }
    let home = m.url.strip_prefix("http://").and_then(|u| u.parse::<std::net::SocketAddrV4>().ok()).is_some_and(|a| is_lan(IpAddr::V4(*a.ip())));
    if !home { return StatusCode::BAD_REQUEST }
    let all: Vec<u64> = s.devices.lock().unwrap().keys().copied().collect();
    for d in all { notify(&s, d, serde_json::json!({ "type": "moved", "url": m.url })); }
    StatusCode::NO_CONTENT
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn only_the_host_hands_over() {
        let s: St = Arc::new(AppState { url: RwLock::new("http://192.168.0.20:8080".into()), ..Default::default() });
        let from = |ip: &str| ConnectInfo(SocketAddr::new(ip.parse().unwrap(), 5000));
        let device = |id, ip: &str, host| {
            let (tx, rx) = mpsc::unbounded_channel();
            s.devices.lock().unwrap().insert(id, Device { name: "x".into(), kind: "phone".into(), key: None, ip: ip.parse().ok(), host, hidden: false, tx });
            rx
        };
        let (mut a, mut b, _c) = (device(1, "127.0.0.1", true), device(2, "192.168.0.21", true), device(3, "192.168.0.22", false));
        assert_eq!(host_ask(State(s.clone()), from("192.168.0.21"), Json(HostReq { from: 2, to: 1 })).await, StatusCode::FORBIDDEN);
        assert_eq!(host_ask(State(s.clone()), from("127.0.0.1"), Json(HostReq { from: 1, to: 3 })).await, StatusCode::NOT_FOUND, "a browser can't be one");
        assert_eq!(host_ask(State(s.clone()), from("127.0.0.1"), Json(HostReq { from: 1, to: 2 })).await, StatusCode::NO_CONTENT);
        assert!(b.try_recv().unwrap().contains("\"host\""));
        let answer = |ip: &str, url: &str| host_answer(State(s.clone()), from(ip), Json(HostAnswer { url: Some(url.into()) }));
        assert_eq!(answer("192.168.0.22", "http://192.168.0.22:8080").await, StatusCode::NOT_FOUND, "it wasn't asked");
        assert_eq!(answer("192.168.0.21", "http://192.168.0.21:8080").await, StatusCode::NO_CONTENT);
        assert!(a.try_recv().unwrap().contains("http://192.168.0.21:8080"));
        assert_eq!(answer("192.168.0.21", "http://192.168.0.21:8080").await, StatusCode::NOT_FOUND, "only once");

        let go = |ip: &str, url: &str| moved(State(s.clone()), from(ip), Json(Moved { url: url.into() }));
        assert_eq!(go("192.168.0.21", "http://192.168.0.21:8080").await, StatusCode::FORBIDDEN);
        for bad in ["http://8.8.8.8:80", "https://192.168.0.21:8080", "http://192.168.0.21:8080/x", "javascript:alert(1)"] {
            assert_eq!(go("127.0.0.1", bad).await, StatusCode::BAD_REQUEST, "{bad}");
        }
        assert_eq!(go("127.0.0.1", "http://192.168.0.21:8080").await, StatusCode::NO_CONTENT);
        assert!(b.try_recv().unwrap().contains("moved"));
    }

    #[test]
    fn a_device_sends_others_only_to_itself() {
        let phone: IpAddr = "192.168.0.20".parse().unwrap();
        assert!(own_address("http://192.168.0.20:8080", phone));
        for bad in ["http://192.168.0.21:8080", "https://192.168.0.20:8080", "http://192.168.0.20:8080/x", "http://192.168.0.20", "http://evil.example:80", "http://192.168.0.20@evil.example:80", "javascript:alert(1)"] {
            assert!(!own_address(bad, phone), "{bad}");
        }
        // the app talks to its own server, and names the computer
        assert!(own_address("http://192.168.0.21:8080", "127.0.0.1".parse().unwrap()));
        assert!(!own_address("http://evil.example:80", "127.0.0.1".parse().unwrap()));
    }

    #[test]
    fn safe_join_blocks_escapes() {
        let root = FsPath::new("root");
        assert_eq!(safe_join(root, "a/b.txt"), Some(root.join("a/b.txt")));
        assert_eq!(safe_join(root, ""), Some(root.to_path_buf()));
        for bad in ["../x", "a/../../x", "/etc/passwd"] {
            assert_eq!(safe_join(root, bad), None, "{bad}");
        }
        #[cfg(windows)] // elsewhere these are ordinary file names
        for bad in ["C:/Windows", "..\\x"] {
            assert_eq!(safe_join(root, bad), None, "{bad}");
        }
    }

    #[test]
    fn list_peer_groups_folders() {
        let files: HashMap<String, u64> =
            [("a.jpg", 1), ("sub/b.jpg", 2), ("sub/deep/c.jpg", 3)].map(|(k, v)| (k.to_string(), v)).into();
        let mut root = list_peer(&files, "");
        root.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(root, vec![
            Entry { name: "a.jpg".into(), dir: false, size: 1, modified: 0 },
            Entry { name: "sub".into(), dir: true, size: 0, modified: 0 },
        ]);
        let mut sub = list_peer(&files, "sub/");
        sub.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(sub, vec![
            Entry { name: "b.jpg".into(), dir: false, size: 2, modified: 0 },
            Entry { name: "deep".into(), dir: true, size: 0, modified: 0 },
        ]);
    }

    #[tokio::test]
    async fn create_unique_never_overwrites() {
        let dir = std::env::temp_dir().join(format!("lanshare-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("a.jpg");
        std::fs::write(&p, "original").unwrap();
        let (_, second) = create_unique(&p).await.unwrap();
        assert_eq!(second, dir.join("a (1).jpg"));
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "original");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn walk_finds_nested_files() {
        let dir = std::env::temp_dir().join(format!("lanshare-walk-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("x/y")).unwrap();
        std::fs::write(dir.join("x/y/z.txt"), "hi").unwrap();
        let mut v = vec![];
        walk(&dir, "", &mut v);
        assert_eq!(v.iter().map(|(r, _, s)| (r.as_str(), *s)).collect::<Vec<_>>(), [("x/y/z.txt", 2)]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A phone at 192.168.0.50 is blocked until it logs in with the PIN; the computer itself never is.
    #[tokio::test]
    async fn pin_gate_and_login() {
        use axum::http::Request as Req;
        let cfg = config::Config { pin: "4321".into(), ..Default::default() };
        let token = cfg.auth_token();
        let state = Arc::new(AppState { url: RwLock::new("http://192.168.0.103:8080".into()), cfg: Mutex::new(cfg), ..Default::default() });
        let app = Router::new()
            .route("/", get(|| async { "page" }))
            .route("/api/shares", get(|| async { "secret" }))
            .route("/api/login", post(login))
            .layer(middleware::from_fn_with_state(state.clone(), pin_gate))
            .with_state(state);
        let call = |from: &str, path: &str, cookie: Option<String>, body: Option<&str>| {
            let mut r = Req::builder().uri(path).method(if body.is_some() { "POST" } else { "GET" });
            if let Some(c) = cookie { r = r.header(header::COOKIE, c) }
            if body.is_some() { r = r.header(header::CONTENT_TYPE, "application/json") }
            let mut req = r.body(Body::from(body.unwrap_or("").to_string())).unwrap();
            req.extensions_mut().insert(ConnectInfo::<SocketAddr>(from.parse().unwrap()));
            app.clone().oneshot(req)
        };
        let phone = "192.168.0.50:5000";
        assert_eq!(call(phone, "/api/shares", None, None).await.unwrap().status(), StatusCode::UNAUTHORIZED);
        assert_eq!(call(phone, "/", None, None).await.unwrap().status(), StatusCode::OK); // page loads, shows the PIN screen
        assert_eq!(call("127.0.0.1:5000", "/api/shares", None, None).await.unwrap().status(), StatusCode::OK);
        assert_eq!(call("192.168.0.103:5000", "/api/shares", None, None).await.unwrap().status(), StatusCode::OK);
        assert_eq!(call(phone, "/api/login", None, Some(r#"{"pin":"0000"}"#)).await.unwrap().status(), StatusCode::UNAUTHORIZED);
        let ok = call(phone, "/api/login", None, Some(r#"{"pin":"4321"}"#)).await.unwrap();
        let set = ok.headers()[header::SET_COOKIE].to_str().unwrap().to_string();
        assert!(set.starts_with(&format!("ls_auth={token};")) && set.contains("HttpOnly"));
        assert_eq!(call(phone, "/api/shares", Some(format!("ls_auth={token}")), None).await.unwrap().status(), StatusCode::OK);
        assert_eq!(call(phone, "/api/shares", Some("ls_auth=forged".into()), None).await.unwrap().status(), StatusCode::UNAUTHORIZED);
    }

    /// With "Approve new devices" on, a phone gets the page and may ask, and nothing else until it's allowed.
    #[tokio::test]
    async fn new_devices_wait() {
        let state = Arc::new(AppState { url: RwLock::new("http://192.168.0.103:8080".into()), ..Default::default() });
        state.cfg.lock().unwrap().approve = true;
        let app = router(state.clone());
        let call = |from: &str, method: &str, path: &str, cookie: &str| {
            let mut req = Request::builder().method(method).uri(path).header(header::COOKIE, cookie).header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"name":"Phone","kind":"phone"}"#)).unwrap();
            req.extensions_mut().insert(ConnectInfo::<SocketAddr>(from.parse().unwrap()));
            app.clone().oneshot(req)
        };
        let phone = "192.168.0.50:5000";
        let page = call(phone, "GET", "/", "").await.unwrap();
        let cookie = page.headers()[header::SET_COOKIE].to_str().unwrap().split(';').next().unwrap().to_string();
        for (method, path) in [("GET", "/api/shares"), ("GET", "/f/d1/a.txt"), ("POST", "/api/resume"), ("GET", "/api/text"), ("POST", "/api/access"), ("GET", "/api/settings")] {
            assert_eq!(call(phone, method, path, &cookie).await.unwrap().status(), StatusCode::LOCKED, "{path}");
        }
        assert_eq!(call("127.0.0.1:5000", "GET", "/api/shares", "").await.unwrap().status(), StatusCode::OK);
        assert_eq!(call(phone, "POST", "/api/join", &cookie).await.unwrap().status(), StatusCode::OK);
        assert_eq!(access::waiting(&state).iter().map(|w| w.name.as_str()).collect::<Vec<_>>(), ["Phone"]);
        let key = cookie.strip_prefix("ls_device=").unwrap().to_string();
        state.cfg.lock().unwrap().allowed.push(access::Allowed { key, name: "Phone".into(), at: 0 });
        assert_eq!(call(phone, "GET", "/api/shares", &cookie).await.unwrap().status(), StatusCode::OK);
        assert_eq!(call(phone, "POST", "/api/access", &cookie).await.unwrap().status(), StatusCode::UNPROCESSABLE_ENTITY, "no key in it");
    }

    /// 0.1.1 doesn't say which build it is, and something else may use the port.
    #[test]
    fn recognises_the_running_build() {
        let answer = |text: &'static str| {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = l.local_addr().unwrap().port();
            std::thread::spawn(move || {
                use std::io::{Read, Write};
                let (mut s, _) = l.accept().unwrap();
                let _ = s.read(&mut [0; 1024]);
                s.write_all(text.as_bytes()).unwrap();
            });
            running(port)
        };
        assert_eq!(answer("HTTP/1.1 204 No Content\r\nX-LAN-Share-Build: abc123\r\n\r\n").as_deref(), Some("abc123"));
        assert_eq!(answer("HTTP/1.1 204 No Content\r\n\r\n").as_deref(), Some(""));
        assert_eq!(answer("HTTP/1.1 404 Not Found\r\n\r\n"), None);
    }

    /// Only a second start on the same computer may bring the window up, and other devices don't see the window as a device.
    #[tokio::test]
    async fn window_is_private() {
        let state = Arc::new(AppState::default());
        let shown = Arc::new(AtomicU64::new(0));
        let count = shown.clone();
        let _ = state.on_show.set(Box::new(move || { count.fetch_add(1, Ordering::Relaxed); }));
        let call = |from: &str, ask: Option<&'static str>| {
            let headers = ask.map(|a| (header::HeaderName::from_static("x-lan-share"), header::HeaderValue::from_static(a))).into_iter().collect();
            show_window(State(state.clone()), ConnectInfo(from.parse().unwrap()), headers)
        };
        assert_eq!(call("192.168.0.50:5000", Some("show")).await.status(), StatusCode::FORBIDDEN);
        assert_eq!(call("127.0.0.1:5000", None).await.status(), StatusCode::FORBIDDEN);
        assert_eq!(call("127.0.0.1:5000", Some("ping")).await.status(), StatusCode::NO_CONTENT);
        assert_eq!(shown.load(Ordering::Relaxed), 0);
        assert_eq!(call("127.0.0.1:5000", Some("show")).await.status(), StatusCode::NO_CONTENT);
        assert_eq!(shown.load(Ordering::Relaxed), 1);

        for (id, name) in [(7, "window"), (8, "phone")] {
            let (tx, _) = mpsc::unbounded_channel();
            state.devices.lock().unwrap().insert(id, Device { name: name.into(), kind: "computer".into(), key: None, ip: None, host: false, hidden: false, tx });
        }
        state.window.store(7, Ordering::Relaxed);
        let Json(list) = devices(State(state)).await;
        let names: Vec<_> = list.as_array().unwrap().iter().filter(|d| d["id"] != 0).map(|d| d["name"].as_str().unwrap().to_string()).collect();
        assert_eq!(names, ["phone"]);
    }

    #[tokio::test]
    async fn delete_rules() {
        let dir = std::env::temp_dir().join(format!("lanshare-del-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("keep.txt"), "x").unwrap();
        let state = Arc::new(AppState { url: RwLock::new("http://192.168.0.103:8080".into()), next_id: AtomicU64::new(1), ..Default::default() });
        state.add_disk(dir.clone()).unwrap();
        let app = Router::new().route("/f/{share}/{*path}", axum::routing::delete(delete_file)).with_state(state.clone());
        let call = |from: &str, path: &str| {
            let mut req = Request::builder().method("DELETE").uri(path).body(Body::empty()).unwrap();
            req.extensions_mut().insert(ConnectInfo::<SocketAddr>(from.parse().unwrap()));
            app.clone().oneshot(req)
        };
        let phone = "192.168.0.50:5000";
        // off by default for other devices; never the share root, never outside it
        assert_eq!(call(phone, "/f/d1/keep.txt").await.unwrap().status(), StatusCode::FORBIDDEN);
        state.cfg.lock().unwrap().delete = true;
        assert_eq!(call(phone, "/f/d1/..%2Fx").await.unwrap().status(), StatusCode::BAD_REQUEST);
        assert_eq!(call(phone, "/f/d1/missing.txt").await.unwrap().status(), StatusCode::NOT_FOUND);
        assert_eq!(call(phone, "/f/p1/a.txt").await.unwrap().status(), StatusCode::FORBIDDEN);
        assert!(dir.join("keep.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn numbered_names() {
        assert_eq!(numbered("a.jpg", 0), "a.jpg");
        assert_eq!(numbered("a.jpg", 2), "a (2).jpg");
        assert_eq!(numbered("archive.tar.gz", 1), "archive.tar (1).gz");
        assert_eq!(numbered("README", 1), "README (1)");
        assert_eq!(numbered(".env", 1), ".env (1)");
    }

    #[test]
    fn ranges() {
        assert_eq!(parse_range(Some("bytes=0-"), 100), Some((0, 99)));
        assert_eq!(parse_range(Some("bytes=10-19"), 100), Some((10, 19)));
        assert_eq!(parse_range(Some("bytes=90-500"), 100), Some((90, 99)));
        assert_eq!(parse_range(Some("bytes=-10"), 100), Some((90, 99)));
        assert_eq!(parse_range(Some("bytes=0-1,5-6"), 100), None);
        assert_eq!(parse_range(Some("bytes=200-"), 100), None);
        assert_eq!(parse_range(None, 100), None);
        assert_eq!(parse_range(Some("bytes=0-"), 0), None);
    }

    #[test]
    fn ftp_urls_and_paths() {
        let f = parse_ftp_url("ftp://192.168.0.1/volume(sda1)/").unwrap();
        assert_eq!((f.addr.as_str(), f.root.as_str(), f.name.as_str()), ("192.168.0.1:21", "/volume(sda1)", "volume(sda1) (192.168.0.1)"));
        assert_eq!(parse_ftp_url("ftp://nas:2121").unwrap().root, "/");
        assert!(parse_ftp_url("http://x").is_none());
        assert_eq!(ftp_path("/", "Movies/a b.mkv").as_deref(), Some("/Movies/a b.mkv"));
        assert_eq!(ftp_path("/usb", "").as_deref(), Some("/usb"));
        assert_eq!(ftp_path("/usb", "../etc"), None);
    }

    #[test]
    fn lan_check() {
        for ok in ["192.168.1.5", "10.0.0.2", "172.16.4.4", "127.0.0.1", "fe80::1"] {
            assert!(is_lan(ok.parse().unwrap()), "{ok}");
        }
        assert!(!is_lan("8.8.8.8".parse().unwrap()));
    }
}
