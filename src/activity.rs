//! What other devices are doing right now: watching, downloading, uploading. Shown in the app window, where it can be stopped.

#![cfg_attr(target_env = "musl", allow(dead_code))] // only the window shows it

use crate::{AppState, St, is_local};
use axum::{
    body::{Body, Bytes},
    extract::{ConnectInfo, Request, State},
    http::{HeaderMap, Method, StatusCode, Uri, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use futures_util::StreamExt;
use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex, atomic::{AtomicBool, AtomicU64, Ordering}},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum What {
    Watching,
    Listening,
    Downloading,
    Uploading,
}

/// One device using one file. A video player opens many connections for one film: they count as one job.
pub struct Job {
    pub id: u64,
    pub what: What,
    pub file: String,
    pub who: String,
    key: (IpAddr, String),
    total: AtomicU64, // 0 if unknown
    done: AtomicU64,
    stop: AtomicBool,
    live: Mutex<Live>,
}

struct Live {
    open: usize, // connections
    last: Instant,
    at: Instant, // speed is measured from here
    from: u64,
    speed: f32,
}

#[derive(Default)]
pub struct Activity {
    jobs: Mutex<Vec<Arc<Job>>>,
    stopped: Mutex<HashMap<(IpAddr, String), Instant>>,
}

/// A stopped device may use that file again after this; a player would otherwise reconnect at once.
const STOPPED: Duration = Duration::from_secs(60);

impl Job {
    /// 0 to 1. None while watching, where only parts of the file are read.
    pub fn part(&self) -> Option<f32> {
        let total = self.total.load(Ordering::Relaxed);
        (total > 0 && matches!(self.what, What::Downloading | What::Uploading)).then(|| (self.done.load(Ordering::Relaxed) as f32 / total as f32).min(1.0))
    }

    /// Bytes per second over the last second or so.
    pub fn speed(&self) -> u64 {
        let mut l = self.live.lock().unwrap();
        let (secs, done) = (l.at.elapsed().as_secs_f32(), self.done.load(Ordering::Relaxed));
        if secs >= 0.8 {
            let now = (done - l.from) as f32 / secs;
            l.speed = if l.speed == 0.0 { now } else { l.speed * 0.4 + now * 0.6 };
            (l.at, l.from) = (Instant::now(), done);
        }
        l.speed as u64
    }

    fn going(&self) -> bool {
        let l = self.live.lock().unwrap();
        // a player reads ahead, then pauses its connection: that's still watching
        let quiet = if matches!(self.what, What::Watching | What::Listening) { 15 } else { 2 };
        !self.stop.load(Ordering::Relaxed) && (l.open > 0 || l.last.elapsed() < Duration::from_secs(quiet))
    }
}

pub fn jobs(s: &AppState) -> Vec<Arc<Job>> {
    let mut list = s.activity.jobs.lock().unwrap();
    list.retain(|j| j.going());
    list.clone()
}

/// Each job's number, and how many bytes it has moved.
#[cfg(not(target_os = "android"))]
pub fn moved(s: &AppState) -> Vec<(u64, u64)> {
    jobs(s).iter().map(|j| (j.id, j.done.load(Ordering::Relaxed))).collect()
}

/// Ends it, and keeps that device off that file for a minute.
pub fn stop(s: &AppState, id: u64) {
    if let Some(j) = s.activity.jobs.lock().unwrap().iter().find(|j| j.id == id) {
        j.stop.store(true, Ordering::Relaxed);
        s.activity.stopped.lock().unwrap().insert(j.key.clone(), Instant::now());
    }
    s.changed();
}

/// What a request is about: the file's path in the share, and what is being done with it. None for everything that isn't worth showing.
fn about(s: &AppState, method: &Method, uri: &Uri, h: &HeaderMap) -> Option<(String, What)> {
    let path = uri.path();
    let rest = |p: &str| path.strip_prefix(p).map(unescape);
    if method == Method::POST || method == Method::PUT {
        return rest("/up/").or_else(|| rest("/api/inbox/")).map(|f| (f, What::Uploading));
    }
    if method != Method::GET { return None }
    if let Some(f) = rest("/stream/") { return Some((f, What::Watching)) }
    if let Some(share) = rest("/zip/") {
        let inside = uri.query().and_then(|q| q.split('&').find_map(|p| p.strip_prefix("path="))).map(|p| unescape(&p.replace('+', " "))).unwrap_or_default();
        let inside = inside.trim_matches('/');
        let name = if inside.is_empty() { crate::parse_id(&share).ok().and_then(|(_, i)| s.disk(i)).map_or("Folder".into(), |d| d.name) } else { inside.to_string() };
        return Some((format!("{share}/{name}.zip"), What::Downloading));
    }
    let f = rest("/f/").or_else(|| rest("/dlna/media/"))?;
    let has = |name, want: &str| h.get(name).and_then(|v| v.to_str().ok()).is_some_and(|v| v.starts_with(want));
    if has(header::ACCEPT, "image/") || has(header::USER_AGENT, "Lavf/") { return None } // a picture on the page; FFmpeg on this computer
    let mime = mime_guess::from_path(&f).first().map(|m| m.type_().as_str().to_string()).unwrap_or_default();
    let plays = h.contains_key(header::RANGE) || path.starts_with("/dlna/"); // downloads ask for the whole file
    let what = match mime.as_str() {
        "image" if path.starts_with("/dlna/") => return None,
        "audio" if plays => What::Listening,
        _ if plays && (mime == "video" || crate::is_video_name(&f)) => What::Watching,
        _ => What::Downloading,
    };
    Some((f, what))
}

pub fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match (b[i], s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(c)) => { out.push(c); i += 3 }
            (c, _) => { out.push(c); i += 1 }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// What a device is called: as it named itself, or as it was let in, or what its player says.
pub fn name_of(s: &AppState, ip: IpAddr, h: &HeaderMap) -> String {
    if is_local(s, ip) { return "This computer".into() }
    let key = crate::access::key(h);
    let devices = s.devices.lock().unwrap();
    let here = devices.values().find(|d| key.is_some() && d.key == key).or_else(|| devices.values().find(|d| d.ip == Some(ip)));
    if let Some(d) = here { return d.name.clone() }
    drop(devices);
    let tv = format!("tv:{ip}");
    let c = s.cfg.lock().unwrap();
    if let Some(a) = c.allowed.iter().find(|a| Some(&a.key) == key.as_ref() || a.key == tv) { return a.name.clone() }
    drop(c);
    crate::dlna::player_name(h).unwrap_or_else(|| ip.to_string())
}

/// Starts a job, or joins the one that's going on.
pub fn begin(s: &St, ip: IpAddr, h: &HeaderMap, file: &str, what: What, total: u64, already: u64) -> Arc<Job> {
    let key = (ip, file.to_string());
    let mut list = s.activity.jobs.lock().unwrap();
    list.retain(|j| j.going());
    if let Some(j) = list.iter().find(|j| j.key == key && j.what == what) {
        let mut l = j.live.lock().unwrap();
        (l.open, l.last) = (l.open + 1, Instant::now());
        if already > 0 { j.done.store(already, Ordering::Relaxed); l.from = already; l.at = Instant::now() }
        drop(l);
        return j.clone();
    }
    let j = Arc::new(Job {
        id: s.next_id.fetch_add(1, Ordering::Relaxed), what, file: file.rsplit('/').next().unwrap_or(file).to_string(), who: name_of(s, ip, h), key,
        total: total.into(), done: already.into(), stop: false.into(),
        live: Mutex::new(Live { open: 1, last: Instant::now(), at: Instant::now(), from: already, speed: 0.0 }),
    });
    list.push(j.clone());
    drop(list);
    s.changed();
    j
}

/// Counts as one open connection of a job for as long as it lives.
struct Open(St, Arc<Job>);

impl Drop for Open {
    fn drop(&mut self) {
        let mut l = self.1.live.lock().unwrap();
        (l.open, l.last) = (l.open.saturating_sub(1), Instant::now());
        drop(l);
        self.0.changed();
    }
}

/// A phone that left the Wi-Fi in the middle of an upload doesn't say goodbye.
const SILENT: Duration = Duration::from_secs(60);

/// The same body, counted, and cut off when the job is stopped or an upload falls silent.
pub fn counted(s: &St, job: Arc<Job>, body: Body) -> Body {
    let open = Open(s.clone(), job);
    let ticks = futures_util::stream::unfold((body.into_data_stream(), open), |(mut stream, open)| async move {
        // also looks up while a paused player takes nothing
        let asked = Instant::now();
        let next: Option<Result<Bytes, std::io::Error>> = loop {
            if open.1.stop.load(Ordering::Relaxed) { break Some(Err(std::io::Error::other("stopped"))) }
            match tokio::time::timeout(Duration::from_millis(500), stream.next()).await {
                Ok(c) => break c.map(|c| c.map_err(std::io::Error::other)),
                Err(_) if open.1.what == What::Uploading && asked.elapsed() > SILENT => break Some(Err(std::io::ErrorKind::TimedOut.into())),
                Err(_) => continue,
            }
        };
        if let Some(Ok(b)) = &next { open.1.done.fetch_add(b.len() as u64, Ordering::Relaxed); }
        next.map(|n| (n, (stream, open)))
    });
    Body::from_stream(ticks)
}

pub fn is_stopped(s: &AppState, ip: IpAddr, file: &str) -> bool {
    let mut stopped = s.activity.stopped.lock().unwrap();
    stopped.retain(|_, at| at.elapsed() < STOPPED);
    stopped.contains_key(&(ip, file.to_string()))
}

pub const WAS_STOPPED: &str = "Stopped at the computer running LAN Share";

pub async fn track(State(s): State<St>, ConnectInfo(addr): ConnectInfo<SocketAddr>, req: Request, next: Next) -> Response {
    let Some((file, what)) = about(&s, req.method(), req.uri(), req.headers()) else { return next.run(req).await };
    let ip = addr.ip();
    if is_stopped(&s, ip, &file) { return (StatusCode::FORBIDDEN, WAS_STOPPED).into_response() }
    let length = |h: &HeaderMap| h.get(header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()?.parse().ok()).unwrap_or(0);
    let headers = req.headers().clone();
    if what == What::Uploading {
        let job = begin(&s, ip, &headers, &file, what, length(&headers), 0);
        let (parts, body) = req.into_parts();
        return next.run(Request::from_parts(parts, counted(&s, job, body))).await;
    }
    let res = next.run(req).await;
    if !res.status().is_success() { return res }
    let job = begin(&s, ip, &headers, &file, what, length(res.headers()), 0);
    let (parts, body) = res.into_parts();
    Response::from_parts(parts, counted(&s, job, body))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(list: &[(&'static str, &str)]) -> HeaderMap {
        list.iter().map(|(k, v)| (header::HeaderName::from_static(k), v.parse().unwrap())).collect()
    }

    #[test]
    fn tells_watching_from_downloading() {
        let s = AppState::default();
        let get = |p: &str, h: &[(&'static str, &str)]| about(&s, &Method::GET, &p.parse().unwrap(), &headers(h)).map(|a| a.1);
        assert_eq!(get("/f/d1/Film%20(2020).mkv", &[("range", "bytes=0-")]), Some(What::Watching));
        assert_eq!(get("/f/d1/Film.mkv", &[]), Some(What::Downloading));
        assert_eq!(get("/f/d1/song.mp3", &[("range", "bytes=0-")]), Some(What::Listening));
        assert_eq!(get("/f/d1/a.jpg", &[("accept", "image/avif,*/*")]), None);
        assert_eq!(get("/f/f0/Film.mkv", &[("user-agent", "Lavf/60.16.100"), ("range", "bytes=0-")]), None);
        assert_eq!(get("/api/list/d1", &[]), None);
        assert_eq!(about(&s, &Method::GET, &"/zip/d1?path=My%20trip".parse().unwrap(), &HeaderMap::new()), Some(("d1/My trip.zip".into(), What::Downloading)));
        assert_eq!(about(&s, &Method::POST, &"/up/d1/a%20b.txt".parse().unwrap(), &HeaderMap::new()), Some(("d1/a b.txt".into(), What::Uploading)));
    }

    #[tokio::test]
    async fn counts_and_stops() {
        let s: St = Arc::new(AppState::default());
        let ip: IpAddr = "192.168.0.50".parse().unwrap();
        let job = begin(&s, ip, &HeaderMap::new(), "d1/big.iso", What::Downloading, 10, 0);
        let body = counted(&s, job.clone(), Body::from_stream(futures_util::stream::iter((0..2).map(|_| Ok::<_, std::io::Error>(Bytes::from_static(b"12345")))).chain(futures_util::stream::pending())));
        let mut stream = body.into_data_stream();
        stream.next().await.unwrap().unwrap();
        assert_eq!((job.part(), job.who.as_str(), jobs(&s).len()), (Some(0.5), "192.168.0.50", 1));
        stream.next().await.unwrap().unwrap();
        stop(&s, job.id);
        assert!(stream.next().await.unwrap().is_err());
        assert!(jobs(&s).is_empty() && is_stopped(&s, ip, "d1/big.iso"));
    }
}
