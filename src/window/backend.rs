//! Work the window hands to the server's own functions, off the drawing thread: sending files, folder listings, pictures.

use super::Msg;
use crate::{media, Device, OfferFile, SendReq, St};
use axum::{body::{Body, Bytes}, extract::{ConnectInfo, Path as UrlPath, Query, Request, State}, http::{HeaderMap, StatusCode}, Json};
use eframe::egui::{self, ColorImage};
use std::{
    collections::HashMap,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    sync::{atomic::{AtomicU64, Ordering}, mpsc::Sender, Arc, Mutex},
    time::Instant,
};
use tokio::{io::AsyncReadExt, runtime::Handle, sync::{mpsc, Semaphore}};

/// Requests from the window come from this computer.
const ME: ConnectInfo<SocketAddr> = ConnectInfo(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));

#[derive(Clone)]
pub struct Backend {
    pub s: St,
    pub rt: Handle,
    pub ctx: egui::Context,
    pub tx: Sender<Msg>,
    pub sends: Sends,
    me: u64,                 // the window's own device id
    decoding: Arc<Semaphore>, // pictures read at the same time
}

/// Files on their way to other devices, by transfer id.
pub type Sends = Arc<Mutex<HashMap<u64, Outgoing>>>;

pub struct Outgoing {
    pub to: u64,
    pub name: String, // of the device
    pub files: Vec<(PathBuf, u64)>,
    pub total: u64,
    pub sent: Arc<AtomicU64>,
    pub done: usize,
    pub state: SendState,
    pub changed: Instant,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum SendState {
    Waiting,
    Sending,
    Sent,
    Declined,
    Failed,
}

impl Backend {
    pub fn new(s: St, rt: Handle, ctx: egui::Context, tx: Sender<Msg>) -> Self {
        let me = s.next_id.fetch_add(1, Ordering::Relaxed);
        let (device_tx, inbox) = mpsc::unbounded_channel();
        s.window.store(me, Ordering::Relaxed);
        s.devices.lock().unwrap().insert(me, Device { name: crate::computer_name(), kind: "computer".into(), key: None, ip: None, host: false, hidden: false, tx: device_tx });
        let b = Self { s, rt, ctx, tx, sends: Default::default(), me, decoding: Arc::new(Semaphore::new(3)) };
        b.rt.spawn(b.clone().answer(inbox));
        b
    }

    pub fn tell(&self, m: Msg) {
        let _ = self.tx.send(m);
        self.ctx.request_repaint();
    }

    fn toast(&self, text: impl Into<String>) {
        self.tell(Msg::Toast(text.into()));
    }

    /// Offer files to a device. It is asked first; then it fetches them one by one.
    pub fn send(&self, to: u64, name: String, paths: Vec<PathBuf>) {
        let b = self.clone();
        self.rt.spawn(async move {
            let files = tokio::task::spawn_blocking(move || files_in(&paths)).await.unwrap_or_default();
            if files.is_empty() {
                return b.toast("There are no files in there to send.");
            }
            let offer = files.iter().map(|(p, size)| OfferFile { name: file_name(p), size: *size }).collect();
            let many = files.len() > 1000;
            match crate::send_offer(State(b.s.clone()), Json(SendReq { from: b.me, to, files: offer })).await {
                Ok(Json(v)) => {
                    let id = v["id"].as_str().and_then(|i| i.parse().ok()).unwrap_or(0);
                    let total = files.iter().map(|f| f.1).sum();
                    let mut sends = b.sends.lock().unwrap();
                    sends.retain(|_, o| o.to != to || o.state == SendState::Sending || o.state == SendState::Waiting);
                    sends.insert(id, Outgoing { to, name, files, total, sent: Default::default(), done: 0, state: SendState::Waiting, changed: Instant::now() });
                    drop(sends);
                    b.ctx.request_repaint();
                }
                Err(_) if many => b.toast("That's more than 1000 files. Share the folder instead."),
                Err(_) => b.toast(format!("Couldn't reach {name}. Is its page still open?")),
            }
        });
    }

    /// What other devices say to this window: accepted, declined, or "give me file i now".
    async fn answer(self, mut inbox: mpsc::UnboundedReceiver<String>) {
        while let Some(m) = inbox.recv().await {
            let Ok(m) = serde_json::from_str::<serde_json::Value>(&m) else { continue };
            let Some(id) = m["id"].as_str().and_then(|i| i.parse::<u64>().ok()) else { continue };
            match m["type"].as_str() {
                Some("answer") => self.set_state(id, if m["accept"] == true { SendState::Sending } else { SendState::Declined }),
                Some("pull") => {
                    let file = self.sends.lock().unwrap().get(&id)
                        .and_then(|o| Some((o.files.get(m["i"].as_u64()? as usize)?.clone(), o.sent.clone())));
                    let token = m["token"].as_str().and_then(|t| t.parse().ok());
                    if let (Some(((path, size), sent)), Some(token)) = (file, token) {
                        let b = self.clone();
                        self.rt.spawn(async move { b.give(id, token, path, size, sent).await });
                    }
                }
                _ => {}
            }
        }
    }

    fn set_state(&self, id: u64, state: SendState) {
        if let Some(o) = self.sends.lock().unwrap().get_mut(&id) {
            o.state = state;
            o.changed = Instant::now();
            if state == SendState::Declined { self.tell(Msg::SendEnded(format!("{} declined", o.name))) }
        }
        self.ctx.request_repaint();
    }

    async fn give(&self, id: u64, token: u64, path: PathBuf, size: u64, sent: Arc<AtomicU64>) {
        let before = sent.load(Ordering::Relaxed);
        let whole = match tokio::fs::File::open(&path).await {
            Ok(f) => {
                let counted = futures_util::StreamExt::inspect(chunks(f), {
                    let sent = sent.clone();
                    move |c| if let Ok(c) = c { sent.fetch_add(c.len() as u64, Ordering::Relaxed); }
                });
                let mut headers = HeaderMap::new();
                if let Ok(kind) = mime_guess::from_path(&path).first_or_octet_stream().as_ref().parse() {
                    headers.insert(axum::http::header::CONTENT_TYPE, kind);
                }
                let ok = crate::relay(State(self.s.clone()), UrlPath(token), headers, Body::from_stream(counted)).await == StatusCode::OK;
                // devices fetch one file after the other, so what was added since is this file
                ok && sent.load(Ordering::Relaxed) - before >= size
            }
            Err(_) => false,
        };
        let mut sends = self.sends.lock().unwrap();
        let Some(o) = sends.get_mut(&id) else { return };
        if whole { o.done += 1 }
        if !whole { o.state = SendState::Failed } else if o.done >= o.files.len() { o.state = SendState::Sent }
        o.changed = Instant::now();
        match o.state {
            SendState::Sent => self.tell(Msg::SendEnded(format!("Sent {} to {}", count_of(o.files.len(), "file"), o.name))),
            SendState::Failed => self.tell(Msg::SendEnded(format!("Sending to {} failed", o.name))),
            _ => {}
        }
        if o.state == SendState::Sent {
            self.s.transfers.lock().unwrap().remove(&id);
        }
        drop(sends);
        self.ctx.request_repaint();
    }

    pub fn list(&self, seq: u64, share: String, path: String) {
        let b = self.clone();
        self.rt.spawn(async move {
            let r = crate::list(State(b.s.clone()), UrlPath(share), Query(crate::ListQ { path })).await;
            b.tell(Msg::Listed(seq, r.map(|Json(v)| v)));
        });
    }

    pub fn search(&self, seq: u64, share: String, q: String) {
        let b = self.clone();
        self.rt.spawn(async move {
            let r = crate::search(State(b.s.clone()), UrlPath(share), Query(crate::SearchQ { q })).await;
            b.tell(Msg::Listed(seq, r.map(|Json(v)| v)));
        });
    }

    /// A small picture of a file, or a movie folder's poster. Photos on this computer are read here, the rest needs FFmpeg.
    pub fn thumb(&self, key: String, share: String, path: String, folder: bool) {
        let b = self.clone();
        self.rt.spawn(async move {
            let local = (!folder && is_photo(&path)).then(|| b.local(&share, &path)).flatten();
            let mut pic = None;
            if let Some(p) = local {
                let _turn = b.decoding.acquire().await;
                pic = tokio::task::spawn_blocking(move || read_picture(&std::fs::read(p).ok()?, 480)).await.ok().flatten();
            }
            if pic.is_none() && media::available() {
                let res = if folder {
                    crate::poster(State(b.s.clone()), UrlPath(share), Query(crate::ListQ { path })).await
                } else {
                    crate::thumb(State(b.s.clone()), UrlPath((share, path))).await
                };
                if res.status() == StatusCode::OK {
                    if let Ok(bytes) = axum::body::to_bytes(res.into_body(), 8 << 20).await {
                        pic = tokio::task::spawn_blocking(move || read_picture(&bytes, 480)).await.ok().flatten();
                    }
                }
            }
            b.tell(Msg::Picture(key, pic));
        });
    }

    /// A small picture of a photo anywhere on this computer.
    pub fn picture_of(&self, key: String, path: PathBuf) {
        let b = self.clone();
        self.rt.spawn(async move {
            let pic = tokio::task::spawn_blocking(move || read_picture(&std::fs::read(path).ok()?, 160)).await.ok().flatten();
            b.tell(Msg::Picture(key, pic));
        });
    }

    /// The whole photo, for the viewer.
    pub fn photo(&self, key: String, share: String, path: String) {
        let b = self.clone();
        self.rt.spawn(async move {
            let bytes = match b.local(&share, &path) {
                Some(p) => tokio::fs::read(p).await.ok(),
                None => {
                    let res = crate::file(State(b.s.clone()), ME, UrlPath((share, path)), Request::new(Body::empty())).await;
                    if res.status().is_success() { axum::body::to_bytes(res.into_body(), 200 << 20).await.ok().map(|b| b.to_vec()) } else { None }
                }
            };
            let pic = tokio::task::spawn_blocking(move || read_picture(&bytes?, 2560)).await.ok().flatten();
            b.tell(Msg::Picture(key, pic));
        });
    }

    pub fn details(&self, key: String, share: String, path: String) {
        let b = self.clone();
        self.rt.spawn(async move {
            let text = if is_photo(&path) {
                let p = b.local(&share, &path);
                tokio::task::spawn_blocking(move || image::image_dimensions(p?).ok()).await.ok().flatten().map(|(w, h)| format!("{w} × {h}"))
            } else if let Some((src, k)) = media::available().then(|| crate::media_source(&b.s, &share, &path, true)).flatten() {
                media::probe(&src, &k).await.filter(|p| p.duration > 0.0).map(|p| length(p.duration))
            } else {
                None
            };
            b.tell(Msg::Details(key, text.unwrap_or_default()));
        });
    }

    pub fn delete(&self, share: String, path: String) {
        let b = self.clone();
        self.rt.spawn(async move {
            let name = path.rsplit('/').next().unwrap_or_default().to_string();
            match crate::delete_file(State(b.s.clone()), ME, UrlPath((share, path))).await {
                Ok(_) => b.toast(format!("Deleted {name}")),
                Err((_, e)) => b.toast(e),
            }
            b.tell(Msg::Relist);
        });
    }

    /// Copy files from this computer into a shared folder or onto the router's drive. Nothing is overwritten.
    pub fn add(&self, share: String, dir: String, paths: Vec<PathBuf>) {
        let b = self.clone();
        self.rt.spawn(async move {
            let files = tokio::task::spawn_blocking(move || files_in(&paths)).await.unwrap_or_default();
            let count = files.len();
            let mut failed = None;
            for (n, (path, _)) in files.into_iter().enumerate() {
                let name = file_name(&path);
                b.toast(format!("Copying {} of {count} · {name}", n + 1));
                let rel = if dir.is_empty() { name } else { format!("{dir}/{name}") };
                if let Err(e) = b.add_one(&share, &rel, &path).await { failed = Some(e) }
            }
            b.toast(match failed {
                Some(e) => format!("Not everything was copied: {e}"),
                None => format!("Added {}", count_of(count, "file")),
            });
            b.tell(Msg::Relist);
        });
    }

    async fn add_one(&self, share: &str, rel: &str, path: &Path) -> Result<(), &'static str> {
        let body = Body::from_stream(chunks(tokio::fs::File::open(path).await.map_err(|_| "a file can't be read")?));
        match crate::parse_id(share) {
            Ok(('d', i)) => {
                let target = self.s.disk(i).and_then(|d| crate::safe_join(&d.path, rel)).ok_or("the folder is gone")?;
                crate::save_body(&target, body).await.map(drop).map_err(|e| e.1)
            }
            Ok(('f', i)) => crate::ftp_upload(&*self.s.ftp(i).ok_or("the drive is gone")?, rel, body).await.map(drop).map_err(|e| e.1),
            _ => Err("files can't be added there"),
        }
    }

    /// Save a file from the router or a phone in Downloads/LAN Share.
    pub fn save(&self, share: String, path: String) {
        let b = self.clone();
        self.rt.spawn(async move {
            let name = path.rsplit('/').next().unwrap_or_default().to_string();
            b.toast(format!("Saving {name}…"));
            let dir = crate::config::inbox_dir();
            let _ = tokio::fs::create_dir_all(&dir).await;
            let res = crate::file(State(b.s.clone()), ME, UrlPath((share, path)), Request::new(Body::empty())).await;
            let saved = if res.status().is_success() { crate::save_body(&dir.join(&name), res.into_body()).await.ok() } else { None };
            b.toast(match saved {
                Some(p) => format!("Saved {} in Downloads", file_name(&p)),
                None => format!("Couldn't save {name}"),
            });
        });
    }

    /// The file itself, if the share is a folder on this computer.
    pub fn local(&self, share: &str, path: &str) -> Option<PathBuf> {
        match crate::parse_id(share).ok()? {
            ('d', i) => crate::safe_join(&self.s.disk(i)?.path, path),
            _ => None,
        }
    }
}

fn chunks(f: tokio::fs::File) -> impl futures_util::Stream<Item = std::io::Result<Bytes>> + Send + 'static {
    futures_util::stream::try_unfold((f, vec![0u8; 256 * 1024]), |(mut f, mut buf)| async move {
        let n = f.read(&mut buf).await?;
        Ok((n > 0).then(|| (Bytes::copy_from_slice(&buf[..n]), (f, buf))))
    })
}

/// The files themselves, and everything inside folders.
fn files_in(paths: &[PathBuf]) -> Vec<(PathBuf, u64)> {
    let mut out = vec![];
    for p in paths {
        match std::fs::metadata(p) {
            Ok(m) if m.is_dir() => {
                let mut inside = vec![];
                crate::walk(p, "", &mut inside);
                out.extend(inside.into_iter().map(|(_, full, size)| (full, size)));
            }
            Ok(m) => out.push((p.clone(), m.len())),
            Err(_) => {}
        }
    }
    out
}

/// Decode and shrink to `max` pixels on the longer side, turned the way the camera was held.
fn read_picture(bytes: &[u8], max: u32) -> Option<ColorImage> {
    use image::{DynamicImage, ImageDecoder, ImageReader};
    let mut reader = ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(1 << 30);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let turned = decoder.orientation().ok();
    let mut img = DynamicImage::from_decoder(decoder).ok()?;
    if img.width().max(img.height()) > max {
        img = if max > 1000 { img.resize(max, max, image::imageops::FilterType::Triangle) } else { img.thumbnail(max, max) };
    }
    if let Some(o) = turned { img.apply_orientation(o) }
    let rgba = img.into_rgba8();
    Some(ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], &rgba))
}

// ---- names and numbers, as on the web page ----

pub fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

pub fn count_of(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

pub fn size(n: u64) -> String {
    let f = n as f64;
    match n {
        0..1024 => format!("{n} B"),
        1024..1_048_576 => format!("{:.1} KB", f / 1024.0),
        1_048_576..1_073_741_824 => format!("{:.1} MB", f / 1_048_576.0),
        _ => format!("{:.2} GB", f / 1_073_741_824.0),
    }
}

fn length(secs: f64) -> String {
    let m = (secs / 60.0).round() as u64;
    match (m / 60, m % 60) {
        (0, 0) => format!("{} s", secs.round()),
        (0, m) => format!("{m} min"),
        (h, m) => format!("{h} h {m:02} min"),
    }
}

pub fn ago(at: u64) -> String {
    match crate::now().saturating_sub(at) {
        0..60 => "just now".into(),
        d @ 60..3600 => format!("{} min ago", d / 60),
        d @ 3600..86400 => format!("{} h ago", d / 3600),
        d => count_of((d / 86400) as usize, "day") + " ago",
    }
}

/// "12 Dec 2026", in UTC (a day off near midnight is fine for a file date).
pub fn date(at: u64) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    // days to a civil date, after Howard Hinnant's algorithm
    let z = (at / 86400) as i64 + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    format!("{d} {} {}", MONTHS[m as usize - 1], yoe + era * 400 + i64::from(m <= 2))
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum FileKind {
    Image,
    Video,
    Audio,
    Document,
    Other,
}

pub fn kind(name: &str) -> FileKind {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "avif" | "svg" | "heic" | "heif" => FileKind::Image,
        "mp3" | "m4a" | "aac" | "wav" | "ogg" | "opus" | "flac" => FileKind::Audio,
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "rtf" | "txt" | "md" | "csv" | "epub" => FileKind::Document,
        _ if crate::is_video_name(name) => FileKind::Video,
        _ => FileKind::Other,
    }
}

/// A photo this program reads by itself.
pub fn is_photo(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    [".jpg", ".jpeg", ".png", ".gif", ".webp", ".bmp"].iter().any(|e| n.ends_with(e))
}

/// "The Matrix (1999) 1080p BluRay.mkv" -> ("The Matrix", "1999"). None when the name has no year.
pub fn movie(name: &str) -> Option<(String, String)> {
    let b = name.as_bytes();
    for i in 1..b.len().saturating_sub(3) {
        let year = &b[i..i + 4];
        let after = b.get(i + 4);
        if !(year.starts_with(b"19") || year.starts_with(b"20")) || !year.iter().all(u8::is_ascii_digit) || after.is_some_and(|c| c.is_ascii_digit() || *c == b'p') {
            continue;
        }
        if !b" ._-[(".contains(&b[i - 1]) { continue }
        let title = name[..i].trim_end_matches([' ', '.', '_', '-', '[', '(']).replace(['.', '_'], " ");
        if !title.trim().is_empty() {
            return Some((title.trim().to_string(), name[i..i + 4].to_string()));
        }
    }
    None
}

/// Names as people sort them: "Photo 2" before "Photo 10".
pub fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering::Equal;
    let (a, b) = (a.to_lowercase(), b.to_lowercase());
    let (mut x, mut y) = (a.as_str(), b.as_str());
    while let (Some(p), Some(q)) = (x.chars().next(), y.chars().next()) {
        if p.is_ascii_digit() && q.is_ascii_digit() {
            let run = |s: &str| s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
            let (n, m) = (run(x), run(y));
            let (u, v) = (x[..n].trim_start_matches('0'), y[..m].trim_start_matches('0'));
            let o = u.len().cmp(&v.len()).then_with(|| u.cmp(v));
            if o != Equal { return o }
            (x, y) = (&x[n..], &y[m..]);
        } else {
            if p != q { return p.cmp(&q) }
            (x, y) = (&x[p.len_utf8()..], &y[q.len_utf8()..]);
        }
    }
    x.len().cmp(&y.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(date(0), "1 Jan 1970");
        assert_eq!(date(1_798_816_000), "1 Jan 2027");
        assert_eq!(date(1_709_164_800), "29 Feb 2024");
    }

    #[test]
    fn movies() {
        assert_eq!(movie("The.Matrix.1999.1080p.BluRay.mkv"), Some(("The Matrix".into(), "1999".into())));
        assert_eq!(movie("Night Train (2021).mkv"), Some(("Night Train".into(), "2021".into())));
        assert_eq!(movie("1917 (2019).mp4"), Some(("1917".into(), "2019".into())));
        assert_eq!(movie("holiday 1080p.mp4"), None);
        assert_eq!(movie("IMG_20240101.jpg"), None);
        assert_eq!(movie("తెలుగు సినిమా (2018).mp4"), Some(("తెలుగు సినిమా".into(), "2018".into())));
    }

    #[test]
    fn natural_order() {
        let mut v = vec!["b", "Photo 10", "photo 2", "a", "Photo 010b"];
        v.sort_by(|a, b| natural(a, b));
        assert_eq!(v, ["a", "b", "photo 2", "Photo 10", "Photo 010b"]);
    }

    #[test]
    fn sizes_and_times() {
        assert_eq!((size(900), size(4_404_019), size(4_080_218_931)), ("900 B".into(), "4.2 MB".into(), "3.80 GB".into()));
        assert_eq!((length(7440.0), length(20.0), length(185.0)), ("2 h 04 min".into(), "20 s".into(), "3 min".into()));
    }

    /// The window offers a file, a phone accepts and fetches it: the bytes arrive and the tile says "sent".
    #[tokio::test]
    async fn sends_a_file_to_a_device() {
        let dir = std::env::temp_dir().join(format!("lanshare-send-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let data: Vec<u8> = (0..700_000u32).map(|i| i as u8).collect();
        std::fs::write(dir.join("sub/a.bin"), &data).unwrap();
        let s: St = Arc::new(crate::AppState::new(Default::default()));
        let (tx, _rx) = std::sync::mpsc::channel();
        let b = Backend::new(s.clone(), Handle::current(), Default::default(), tx);
        let (phone_tx, mut phone) = mpsc::unbounded_channel();
        s.devices.lock().unwrap().insert(900, Device { name: "Phone".into(), kind: "phone".into(), key: None, ip: None, host: false, hidden: false, tx: phone_tx });
        // phones never see the window as a second copy of this computer
        let Json(seen) = crate::devices(State(s.clone())).await;
        assert!(seen.as_array().unwrap().iter().all(|d| d["id"] != b.me));

        b.send(900, "Phone".into(), vec![dir.clone()]);
        let offer: serde_json::Value = serde_json::from_str(&phone.recv().await.unwrap()).unwrap();
        assert_eq!((offer["type"].as_str(), offer["files"][0]["name"].as_str()), (Some("offer"), Some("a.bin")));
        let id: u64 = offer["id"].as_str().unwrap().parse().unwrap();
        for _ in 0..100 { // the offer can arrive before send() has noted it
            if b.sends.lock().unwrap().contains_key(&id) { break }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        crate::send_answer(State(s.clone()), UrlPath(id), Json(crate::Answer { accept: true })).await;
        let res = crate::send_pull(State(s.clone()), UrlPath((id, 0))).await;
        let got = axum::body::to_bytes(res.into_body(), 1 << 20).await.unwrap();
        assert!(got == data);
        for _ in 0..100 {
            if b.sends.lock().unwrap()[&id].state == SendState::Sent { break }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert_eq!(b.sends.lock().unwrap()[&id].state, SendState::Sent);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
