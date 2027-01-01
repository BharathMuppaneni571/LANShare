//! "Approve new devices": a device that opens LAN Share for the first time waits until someone at this computer lets it in.
//! Off unless it's turned on in Settings. Browsers are told apart by a random cookie; TVs, which have none, by their address.

use crate::{AppState, St, is_local, now};
use axum::{
    Json,
    extract::{ConnectInfo, Path, Request, State},
    http::{HeaderMap, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, net::{IpAddr, SocketAddr}, sync::Mutex, time::{Duration, Instant}};

/// A device that may come in. Kept in the settings file.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Allowed {
    pub key: String,
    pub name: String,
    pub at: u64, // unix seconds
}

#[derive(Clone)]
pub struct Waiting {
    pub key: String,
    pub name: String,
    pub kind: String, // "phone" | "computer" | "tv"
    pub ip: IpAddr,
    seen: Instant,
}

#[derive(Default)]
pub struct Access {
    waiting: Mutex<Vec<Waiting>>,
    refused: Mutex<HashSet<String>>, // keys and addresses, until LAN Share is started again
}

/// A page asks again every two seconds; one that stopped asking has left. A TV asks only when it's used.
const PATIENCE: Duration = Duration::from_secs(20);
const TV_PATIENCE: Duration = Duration::from_secs(120);
const MAX_WAITING: usize = 20;
const COOKIE: &str = "ls_device";

#[derive(PartialEq, Debug)]
pub enum Answer {
    In,
    Wait,
    Refused,
}

/// The browser's own key, if it has been here before.
pub fn key(h: &HeaderMap) -> Option<String> {
    h.get_all(header::COOKIE).iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split(';'))
        .find_map(|c| c.trim().strip_prefix(COOKIE)?.strip_prefix('=').map(str::to_string))
        .filter(|k| k.len() == 32 && k.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Gives a browser its key. Sent with the page, so a device is known before approval is ever turned on.
pub fn new_cookie() -> (String, String) {
    let key = format!("{:016x}{:016x}", crate::new_token(), crate::new_token());
    (key.clone(), format!("{COOKIE}={key}; Path=/; HttpOnly; SameSite=Strict; Max-Age=31536000"))
}

/// May this device in? If not, it's put on the list that is shown at the computer.
pub fn ask(s: &AppState, key: &str, name: &str, kind: &str, ip: IpAddr) -> Answer {
    {
        let c = s.cfg.lock().unwrap();
        if !c.approve || c.allowed.iter().any(|a| a.key == key) { return Answer::In }
    }
    let refused = s.access.refused.lock().unwrap();
    if refused.contains(key) || refused.contains(&ip.to_string()) { return Answer::Refused }
    drop(refused);
    let mut list = s.access.waiting.lock().unwrap();
    if let Some(w) = list.iter_mut().find(|w| w.key == key) {
        w.seen = Instant::now();
        return Answer::Wait;
    }
    list.retain(still_there);
    if list.len() < MAX_WAITING {
        let name: String = name.trim().chars().filter(|c| !c.is_control()).take(60).collect();
        list.push(Waiting { key: key.into(), name: if name.is_empty() { "A device".into() } else { name }, kind: kind.chars().take(20).collect(), ip, seen: Instant::now() });
        drop(list);
        s.changed();
    }
    Answer::Wait
}

fn still_there(w: &Waiting) -> bool {
    w.seen.elapsed() < if w.kind == "tv" { TV_PATIENCE } else { PATIENCE }
}

/// Who is waiting now, the first one first.
pub fn waiting(s: &AppState) -> Vec<Waiting> {
    let mut list = s.access.waiting.lock().unwrap();
    list.retain(still_there);
    list.clone()
}

/// The answer given at the computer.
pub fn answer(s: &AppState, key: &str, allow: bool) {
    let mut list = s.access.waiting.lock().unwrap();
    let Some(i) = list.iter().position(|w| w.key == key) else { return };
    let w = list.remove(i);
    drop(list);
    if allow {
        let mut c = s.cfg.lock().unwrap();
        c.allowed.push(Allowed { key: w.key, name: w.name, at: now() });
        crate::config::save(&c);
    } else {
        s.access.refused.lock().unwrap().extend([w.key, w.ip.to_string()]);
    }
    s.changed();
}

/// A device that was let in has to ask again, and the page it has open is cut off.
pub fn forget(s: &AppState, key: &str) {
    let mut c = s.cfg.lock().unwrap();
    c.allowed.retain(|a| a.key != key);
    crate::config::save(&c);
    drop(c);
    s.devices.lock().unwrap().retain(|_, d| d.key.as_deref() != Some(key));
    s.peers.lock().unwrap().retain(|_, p| p.key.as_deref() != Some(key));
    s.changed();
}

/// Approval is being turned on or off. Whoever is connected at that moment is let in, so nobody is cut off in the
/// middle of something, and devices that were refused may ask again.
pub fn turned(s: &AppState, on: bool) {
    s.access.refused.lock().unwrap().clear();
    let here: Vec<_> = s.devices.lock().unwrap().values().filter_map(|d| Some((d.key.clone()?, d.name.clone()))).collect();
    let mut c = s.cfg.lock().unwrap();
    if !on || c.approve { return }
    for (key, name) in here {
        if !c.allowed.iter().any(|a| a.key == key) { c.allowed.push(Allowed { key, name, at: now() }) }
    }
}

/// The page itself and the question are open to everyone; the rest only to devices that were let in.
pub async fn gate(State(s): State<St>, ConnectInfo(addr): ConnectInfo<SocketAddr>, req: Request, next: Next) -> Response {
    const OPEN: [&str; 6] = ["/", "/api/login", "/api/join", "/manifest.json", "/icon-192.png", "/icon-512.png"];
    let fine = {
        let c = s.cfg.lock().unwrap();
        let path = req.uri().path();
        !c.approve || OPEN.contains(&path) || path.starts_with("/dlna/") // TVs are asked about in dlna.rs
            || key(req.headers()).is_some_and(|k| c.allowed.iter().any(|a| a.key == k))
    };
    if fine || is_local(&s, addr.ip()) { return next.run(req).await }
    (StatusCode::LOCKED, "This device has to be allowed at the computer running LAN Share first").into_response()
}

#[derive(Deserialize)]
pub struct Join {
    name: String,
    #[serde(default)]
    kind: String,
}

/// "May I come in?", asked by the page until it gets an answer.
pub async fn join(State(s): State<St>, ConnectInfo(addr): ConnectInfo<SocketAddr>, headers: HeaderMap, Json(j): Json<Join>) -> Response {
    if is_local(&s, addr.ip()) { return Json("in").into_response() }
    let (key, cookie) = match key(&headers) {
        Some(k) => (k, None),
        None => { let (k, c) = new_cookie(); (k, Some(c)) }
    };
    let kind = if j.kind == "phone" { "phone" } else { "computer" };
    let said = match ask(&s, &key, &j.name, kind, addr.ip()) { Answer::In => "in", Answer::Wait => "wait", Answer::Refused => "refused" };
    let mut res = Json(said).into_response();
    if let Some(c) = cookie.and_then(|c| c.parse().ok()) { res.headers_mut().insert(header::SET_COOKIE, c); }
    res
}

#[derive(Deserialize)]
pub struct AnswerReq {
    key: String,
    allow: bool,
}

/// The answer from the web page on the computer itself, for running without the app window.
pub async fn answer_web(State(s): State<St>, ConnectInfo(addr): ConnectInfo<SocketAddr>, Json(a): Json<AnswerReq>) -> StatusCode {
    if !is_local(&s, addr.ip()) { return StatusCode::FORBIDDEN }
    answer(&s, &a.key, a.allow);
    StatusCode::NO_CONTENT
}

pub async fn forget_web(State(s): State<St>, ConnectInfo(addr): ConnectInfo<SocketAddr>, Path(key): Path<String>) -> StatusCode {
    if !is_local(&s, addr.ip()) { return StatusCode::FORBIDDEN }
    forget(&s, &key);
    StatusCode::NO_CONTENT
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn asks_once_and_remembers() {
        let s: St = Arc::new(crate::AppState::default());
        let (phone, ip) = ("a".repeat(32), "192.168.0.50".parse().unwrap());
        assert_eq!(ask(&s, &phone, "Phone", "phone", ip), Answer::In, "off unless it's turned on");
        s.cfg.lock().unwrap().approve = true;
        assert_eq!(ask(&s, &phone, "Phone", "phone", ip), Answer::Wait);
        assert_eq!(ask(&s, &phone, "Phone", "phone", ip), Answer::Wait);
        assert_eq!(waiting(&s).len(), 1);

        // refused: the same phone doesn't get around it with a new cookie
        let other = "b".repeat(32);
        ask(&s, &other, "", "phone", "192.168.0.51".parse().unwrap());
        assert_eq!(waiting(&s)[1].name, "A device");
        s.access.refused.lock().unwrap().insert("192.168.0.51".into());
        assert_eq!(ask(&s, &"c".repeat(32), "Phone", "phone", "192.168.0.51".parse().unwrap()), Answer::Refused);
    }

    #[test]
    fn keys_come_from_our_cookie_only() {
        let (k, cookie) = new_cookie();
        let mut h = HeaderMap::new();
        h.insert(header::COOKIE, format!("ls_auth=1; {}", cookie.split(';').next().unwrap()).parse().unwrap());
        assert_eq!(key(&h), Some(k));
        h.insert(header::COOKIE, "ls_device=short".parse().unwrap());
        assert_eq!(key(&h), None);
    }
}
