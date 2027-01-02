//! "Watch on TV": shows the shared folders in the media list of TVs and players on the network (DLNA / UPnP AV).
//! Off unless it's turned on in Settings, because a TV can't type the PIN. Only videos, music and photos are offered,
//! from folders on this computer and from what phones and other computers share, never documents, and nothing can be changed.

use crate::{AppState, DiskShare, Peer, St, access, activity::unescape, is_local, is_video_name, media, pct, safe_join};
use axum::{
    Router,
    body::Body,
    extract::{ConnectInfo, Path, Request, State},
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{any, get, post},
};
use std::{
    hash::{Hash, Hasher},
    net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4},
    time::Duration,
};
use tower::ServiceExt;

const GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);
const PORT: u16 = 1900;
const SERVER_TYPE: &str = "urn:schemas-upnp-org:device:MediaServer:1";
const DIRECTORY: &str = "urn:schemas-upnp-org:service:ContentDirectory:1";
const CONNECTIONS: &str = "urn:schemas-upnp-org:service:ConnectionManager:1";
const SOFTWARE: &str = concat!("LANShare/", env!("CARGO_PKG_VERSION"), " UPnP/1.0 DLNADOC/1.50");

// ---- being found (SSDP) ----

/// Stays the same between runs, so a TV recognises this computer.
fn uuid(s: &AppState) -> String {
    let secret = s.cfg.lock().unwrap().secret;
    let part = |salt: &str| { let mut h = std::hash::DefaultHasher::new(); (salt, secret).hash(&mut h); h.finish() };
    let (a, b) = (part("tv-a"), part("tv-b"));
    format!("uuid:{:08x}-{:04x}-4{:03x}-8{:03x}-{:012x}", a >> 32, a >> 16 & 0xffff, a & 0xfff, b >> 48 & 0xfff, b & 0xffff_ffff_ffff)
}

/// The names a TV may search for, each with its full name.
fn names(s: &AppState) -> Vec<(String, String)> {
    let id = uuid(s);
    std::iter::once((id.clone(), id.clone()))
        .chain(["upnp:rootdevice", SERVER_TYPE, DIRECTORY, CONNECTIONS].map(|n| (n.to_string(), format!("{id}::{n}"))))
        .collect()
}

pub async fn run(s: St) {
    loop {
        let ip = crate::lan_ip();
        if let (true, Some(IpAddr::V4(ip))) = (on(&s), ip) {
            match open(ip) {
                Ok(sock) => announce(&s, &sock, ip).await,
                Err(e) => { eprintln!("TVs can't find this computer: {e}"); tokio::time::sleep(Duration::from_secs(30)).await }
            }
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

fn on(s: &AppState) -> bool {
    s.cfg.lock().unwrap().tv
}

/// The port is shared with the system's own discovery, so it has to be opened for sharing.
fn open(ip: Ipv4Addr) -> std::io::Result<tokio::net::UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let sock = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    sock.set_reuse_address(true)?;
    #[cfg(target_os = "macos")]
    sock.set_reuse_port(true)?;
    sock.set_nonblocking(true)?;
    sock.bind(&SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, PORT).into())?;
    sock.join_multicast_v4(&GROUP, &ip)?;
    sock.set_multicast_if_v4(&ip)?;
    sock.set_multicast_ttl_v4(2)?;
    tokio::net::UdpSocket::from_std(sock.into())
}

/// Says hello, answers searches, and says goodbye once it's turned off or the network changes.
async fn announce(s: &St, sock: &tokio::net::UdpSocket, ip: Ipv4Addr) {
    let tell = async |hello: bool| {
        for (name, full) in names(s) {
            let more = if hello { format!("CACHE-CONTROL: max-age=1800\r\nLOCATION: {}/dlna/device.xml\r\nSERVER: {SOFTWARE}\r\nNTS: ssdp:alive", s.url()) } else { "NTS: ssdp:byebye".into() };
            let _ = sock.send_to(format!("NOTIFY * HTTP/1.1\r\nHOST: {GROUP}:{PORT}\r\nNT: {name}\r\nUSN: {full}\r\n{more}\r\n\r\n").as_bytes(), (GROUP, PORT)).await;
        }
    };
    let mut hello = tokio::time::interval(Duration::from_secs(60));
    let mut look = tokio::time::interval(Duration::from_secs(2));
    let mut buf = [0u8; 2048];
    loop {
        tokio::select! {
            _ = hello.tick() => tell(true).await,
            _ = look.tick() => if !on(s) || crate::lan_ip() != Some(ip.into()) { break },
            got = sock.recv_from(&mut buf) => {
                let Ok((n, from)) = got else { continue }; // Windows reports an answer nobody took as an error
                if !crate::is_lan(from.ip()) { continue }
                let Some(wanted) = searched(&buf[..n]) else { continue };
                for (name, full) in names(s).into_iter().filter(|(n, _)| wanted == "ssdp:all" || wanted == *n) {
                    let answer = format!("HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age=1800\r\nEXT:\r\nLOCATION: {}/dlna/device.xml\r\nSERVER: {SOFTWARE}\r\nST: {name}\r\nUSN: {full}\r\nCONTENT-LENGTH: 0\r\n\r\n", s.url());
                    let _ = sock.send_to(answer.as_bytes(), from).await;
                }
            }
        }
    }
    tell(false).await;
}

/// What a search asks for, if the packet is one.
fn searched(packet: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(packet).ok()?;
    let mut lines = text.lines();
    if !lines.next()?.starts_with("M-SEARCH * ") { return None }
    lines.filter_map(|l| l.split_once(':')).find(|(k, _)| k.trim().eq_ignore_ascii_case("st")).map(|(_, v)| v.trim().to_string())
}

// ---- the TV's questions (HTTP) ----

pub fn routes(state: St) -> Router<St> {
    Router::new()
        .route("/dlna/device.xml", get(|State(s): State<St>| async move { xml(device(&s)) }))
        .route("/dlna/directory.xml", get(|| async { xml(service(&DIRECTORY_ACTIONS)) }))
        .route("/dlna/connections.xml", get(|| async { xml(service(&CONNECTION_ACTIONS)) }))
        .route("/dlna/directory", post(directory))
        .route("/dlna/connections", post(connections))
        .route("/dlna/events", any(events))
        .route("/dlna/media/{share}/{*path}", get(play))
        .route("/dlna/thumb/{share}/{*path}", get(thumb))
        .layer(middleware::from_fn_with_state(state, gate))
}

/// These addresses work without the PIN, so they don't exist while the switch is off.
async fn gate(State(s): State<St>, req: Request, next: Next) -> Response {
    if on(&s) { next.run(req).await } else { StatusCode::NOT_FOUND.into_response() }
}

/// With "Approve new devices" on, a TV is asked about like any other device.
fn let_in(s: &St, ip: IpAddr, h: &HeaderMap) -> bool {
    is_local(s, ip) || access::ask(s, &format!("tv:{ip}"), &player_name(h).unwrap_or_else(|| format!("A TV or player ({ip})")), "tv", ip) == access::Answer::In
}

/// What a TV or player calls itself, as far as that's any use to a person.
pub fn player_name(h: &HeaderMap) -> Option<String> {
    let said = ["x-av-client-info", "user-agent", "friendlyname.dlna.org"].iter()
        .filter_map(|n| h.get(*n)?.to_str().ok()).collect::<Vec<_>>().join(" ").to_ascii_lowercase();
    [("samsung", "Samsung TV"), ("sec_hhp", "Samsung TV"), ("webos", "LG TV"), ("lge", "LG TV"), ("bravia", "Sony TV"), ("playstation", "PlayStation"), ("xbox", "Xbox"),
     ("philips", "Philips TV"), ("panasonic", "Panasonic TV"), ("hisense", "Hisense TV"), ("roku", "Roku"), ("vlc", "VLC"), ("kodi", "Kodi"), ("bubbleupnp", "BubbleUPnP")]
        .iter().find(|(word, _)| said.contains(word)).map(|(_, name)| name.to_string())
}

fn xml(body: String) -> Response {
    ([(header::CONTENT_TYPE, "text/xml; charset=\"utf-8\""), (header::SERVER, SOFTWARE)], format!("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n{body}")).into_response()
}

fn esc(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).collect::<String>()
        .replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn device(s: &AppState) -> String {
    let service = |kind: &str, id: &str, path: &str| format!("<service><serviceType>{kind}</serviceType><serviceId>urn:upnp-org:serviceId:{id}</serviceId>\
        <SCPDURL>/dlna/{path}.xml</SCPDURL><controlURL>/dlna/{path}</controlURL><eventSubURL>/dlna/events</eventSubURL></service>");
    format!("<root xmlns=\"urn:schemas-upnp-org:device-1-0\" xmlns:dlna=\"urn:schemas-dlna-org:device-1-0\"><specVersion><major>1</major><minor>0</minor></specVersion>\
        <device><deviceType>{SERVER_TYPE}</deviceType><friendlyName>{}: LAN Share</friendlyName><manufacturer>BreysonLabs</manufacturer><modelName>LAN Share</modelName>\
        <modelNumber>{}</modelNumber><UDN>{}</UDN><dlna:X_DLNADOC>DMS-1.50</dlna:X_DLNADOC>\
        <iconList><icon><mimetype>image/png</mimetype><width>192</width><height>192</height><depth>32</depth><url>/icon-192.png</url></icon></iconList>\
        <serviceList>{}{}</serviceList></device></root>",
        esc(&crate::computer_name()), env!("CARGO_PKG_VERSION"), uuid(s), service(DIRECTORY, "ContentDirectory", "directory"), service(CONNECTIONS, "ConnectionManager", "connections"))
}

/// An action: its name, and its arguments with their type. ">" marks what the TV sends, "<" what it gets back.
type Action = (&'static str, &'static [(&'static str, &'static str)]);

const DIRECTORY_ACTIONS: [Action; 4] = [
    ("Browse", &[(">ObjectID", "string"), (">BrowseFlag", "string"), (">Filter", "string"), (">StartingIndex", "ui4"), (">RequestedCount", "ui4"), (">SortCriteria", "string"),
        ("<Result", "string"), ("<NumberReturned", "ui4"), ("<TotalMatches", "ui4"), ("<UpdateID", "ui4")]),
    ("GetSearchCapabilities", &[("<SearchCaps", "string")]),
    ("GetSortCapabilities", &[("<SortCaps", "string")]),
    ("GetSystemUpdateID", &[("<Id", "ui4")]),
];

const CONNECTION_ACTIONS: [Action; 3] = [
    ("GetProtocolInfo", &[("<Source", "string"), ("<Sink", "string")]),
    ("GetCurrentConnectionIDs", &[("<ConnectionIDs", "string")]),
    ("GetCurrentConnectionInfo", &[(">ConnectionID", "i4"), ("<RcsID", "i4"), ("<AVTransportID", "i4"), ("<ProtocolInfo", "string"), ("<PeerConnectionManager", "string"),
        ("<PeerConnectionID", "i4"), ("<Direction", "string"), ("<Status", "string")]),
];

fn service(actions: &[Action]) -> String {
    let mut vars = std::collections::BTreeMap::new();
    let list: String = actions.iter().map(|(name, args)| {
        let args: String = args.iter().map(|(arg, kind)| {
            let (way, arg) = (if arg.starts_with('>') { "in" } else { "out" }, &arg[1..]);
            vars.insert(arg, kind);
            format!("<argument><name>{arg}</name><direction>{way}</direction><relatedStateVariable>A_ARG_TYPE_{arg}</relatedStateVariable></argument>")
        }).collect();
        format!("<action><name>{name}</name><argumentList>{args}</argumentList></action>")
    }).collect();
    let vars: String = vars.iter().map(|(n, kind)| format!("<stateVariable sendEvents=\"no\"><name>A_ARG_TYPE_{n}</name><dataType>{kind}</dataType></stateVariable>")).collect();
    format!("<scpd xmlns=\"urn:schemas-upnp-org:service-1-0\"><specVersion><major>1</major><minor>0</minor></specVersion><actionList>{list}</actionList><serviceStateTable>{vars}</serviceStateTable></scpd>")
}

/// Some TVs insist on subscribing to changes. They are told yes; there is nothing to report.
async fn events(State(s): State<St>) -> Response {
    ([(HeaderName::from_static("sid"), uuid(&s)), (HeaderName::from_static("timeout"), "Second-1800".into())], "").into_response()
}

fn action(h: &HeaderMap) -> String {
    h.get("soapaction").and_then(|v| v.to_str().ok()).and_then(|v| v.trim_matches('"').split_once('#')).map(|(_, a)| a.to_string()).unwrap_or_default()
}

fn answer(kind: &str, action: &str, values: &[(&str, String)]) -> Response {
    let values: String = values.iter().map(|(k, v)| format!("<{k}>{}</{k}>", esc(v))).collect();
    let mut r = xml(format!("<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body>\
        <u:{action}Response xmlns:u=\"{kind}\">{values}</u:{action}Response></s:Body></s:Envelope>"));
    r.headers_mut().insert("ext", HeaderValue::from_static(""));
    r
}

fn refuse(code: u32, why: &str) -> Response {
    let r = xml(format!("<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body><s:Fault><faultcode>s:Client</faultcode>\
        <faultstring>UPnPError</faultstring><detail><UPnPError xmlns=\"urn:schemas-upnp-org:control-1-0\"><errorCode>{code}</errorCode><errorDescription>{why}</errorDescription></UPnPError></detail></s:Fault></s:Body></s:Envelope>"));
    (StatusCode::INTERNAL_SERVER_ERROR, r).into_response()
}

async fn connections(h: HeaderMap) -> Response {
    let a = action(&h);
    let source = ["video/mp4", "video/x-matroska", "video/x-msvideo", "video/mpeg", "video/webm", "video/quicktime", "audio/mpeg", "audio/mp4", "audio/flac", "audio/x-wav", "audio/ogg", "image/jpeg", "image/png"]
        .map(|m| format!("http-get:*:{m}:*")).join(",");
    match a.as_str() {
        "GetProtocolInfo" => answer(CONNECTIONS, &a, &[("Source", source), ("Sink", String::new())]),
        "GetCurrentConnectionIDs" => answer(CONNECTIONS, &a, &[("ConnectionIDs", "0".into())]),
        "GetCurrentConnectionInfo" => answer(CONNECTIONS, &a, &[("RcsID", "-1".into()), ("AVTransportID", "-1".into()), ("ProtocolInfo", String::new()),
            ("PeerConnectionManager", String::new()), ("PeerConnectionID", "-1".into()), ("Direction", "Output".into()), ("Status", "OK".into())]),
        _ => refuse(401, "Invalid Action"),
    }
}

/// The text between <name …> and </name>.
fn argument(body: &str, name: &str) -> Option<String> {
    let from = body.find(&format!("<{name}"))?;
    let rest = &body[from..];
    let open = rest.find('>')?;
    if rest[..open].ends_with('/') { return Some(String::new()) }
    let value = &rest[open + 1..open + rest[open..].find(&format!("</{name}>"))?];
    Some(value.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&"))
}

async fn directory(State(s): State<St>, ConnectInfo(addr): ConnectInfo<SocketAddr>, h: HeaderMap, body: String) -> Response {
    let a = action(&h);
    match a.as_str() {
        "GetSearchCapabilities" => return answer(DIRECTORY, &a, &[("SearchCaps", String::new())]),
        "GetSortCapabilities" => return answer(DIRECTORY, &a, &[("SortCaps", String::new())]),
        "GetSystemUpdateID" => return answer(DIRECTORY, &a, &[("Id", crate::now().to_string())]),
        "Browse" => {}
        _ => return refuse(401, "Invalid Action"),
    }
    let id = argument(&body, "ObjectID").unwrap_or_else(|| "0".into());
    let itself = argument(&body, "BrowseFlag").as_deref() == Some("BrowseMetadata");
    let number = |name| argument(&body, name).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0);
    let (from, count) = (number("StartingIndex"), number("RequestedCount"));

    let all = if !let_in(&s, addr.ip(), &h) {
        vec![Object::folder("wait", "0", "Allow this TV on the computer, then open this again")]
    } else {
        let s = s.clone();
        let found = tokio::task::spawn_blocking(move || if itself { itself_only(&s, &id).map(|o| vec![o]) } else { children(&s, &id) }).await;
        match found { Ok(Some(all)) => all, _ => return refuse(701, "No such object") }
    };
    let part: Vec<_> = all.iter().skip(from).take(if count == 0 { usize::MAX } else { count }).collect();
    let url = s.url();
    let list: String = part.iter().map(|o| o.didl(&url)).collect();
    let result = format!("<DIDL-Lite xmlns=\"urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:upnp=\"urn:schemas-upnp-org:metadata-1-0/upnp/\" \
        xmlns:dlna=\"urn:schemas-dlna-org:metadata-1-0/\" xmlns:sec=\"http://www.sec.co.kr/\">{list}</DIDL-Lite>");
    answer(DIRECTORY, &a, &[("Result", result), ("NumberReturned", part.len().to_string()), ("TotalMatches", all.len().to_string()), ("UpdateID", crate::now().to_string())])
}

/// A folder or file as a TV sees it. Its id is the share and the path in it, as in web addresses: "d1/Films/Big%20film.mkv".
struct Object {
    id: String,
    parent: String,
    title: String,
    file: Option<(String, u64, bool)>, // type, size, has subtitles beside it
}

impl Object {
    fn folder(id: &str, parent: &str, title: &str) -> Self {
        Self { id: id.into(), parent: parent.into(), title: title.into(), file: None }
    }

    fn file(id: &str, parent: &str, name: &str, size: u64, subtitles: impl Fn() -> bool) -> Option<Self> {
        let mime = media_type(name)?;
        let subtitles = mime.starts_with("video") && subtitles();
        let title = name.rsplit_once('.').map_or(name, |(stem, _)| stem).to_string();
        Some(Self { id: id.into(), parent: parent.into(), title, file: Some((mime, size, subtitles)) })
    }

    fn didl(&self, url: &str) -> String {
        let (id, parent, title) = (esc(&self.id), esc(&self.parent), esc(&self.title));
        let Some((mime, size, subtitles)) = &self.file else {
            return format!("<container id=\"{id}\" parentID=\"{parent}\" restricted=\"1\"><dc:title>{title}</dc:title><upnp:class>object.container.storageFolder</upnp:class></container>");
        };
        let class = match mime.split('/').next() { Some("audio") => "audioItem.musicTrack", Some("image") => "imageItem.photo", _ => "videoItem" };
        let picture = if media::available() && self.id.starts_with('d') && !mime.starts_with("audio") { format!("<upnp:albumArtURI>{url}/dlna/thumb/{id}</upnp:albumArtURI>") } else { String::new() };
        let words = if *subtitles { let srt = esc(&subtitle_of(&self.id)); format!("<res protocolInfo=\"http-get:*:text/srt:*\">{url}/dlna/media/{srt}</res><sec:CaptionInfoEx sec:type=\"srt\">{url}/dlna/media/{srt}</sec:CaptionInfoEx>") } else { String::new() };
        format!("<item id=\"{id}\" parentID=\"{parent}\" restricted=\"1\"><dc:title>{title}</dc:title><upnp:class>object.item.{class}</upnp:class>{picture}\
            <res protocolInfo=\"http-get:*:{mime}:{}\" size=\"{size}\">{url}/dlna/media/{id}</res>{words}</item>", features(mime))
    }
}

/// "The file can be read from any byte on": without it many TVs can't skip ahead.
fn features(mime: &str) -> &'static str {
    if mime.starts_with("image") { "DLNA.ORG_OP=01;DLNA.ORG_CI=0;DLNA.ORG_FLAGS=00D00000000000000000000000000000" }
    else { "DLNA.ORG_OP=01;DLNA.ORG_CI=0;DLNA.ORG_FLAGS=01700000000000000000000000000000" }
}

fn subtitle_of(path: &str) -> String {
    format!("{}.srt", path.rsplit_once('.').map_or(path, |(stem, _)| stem))
}

/// The type of a file that a TV can show; None for everything else, which is never offered.
fn media_type(name: &str) -> Option<String> {
    if name.starts_with('.') { return None }
    let lower = name.to_ascii_lowercase();
    if let Some((_, mime)) = [(".ts", "video/mp2t"), (".m2ts", "video/mp2t"), (".mts", "video/mp2t"), (".vob", "video/mpeg"), (".divx", "video/x-msvideo")].iter().find(|(e, _)| lower.ends_with(e)) {
        return Some(mime.to_string());
    }
    let mime = mime_guess::from_path(&lower).first().map(|m| m.essence_str().to_string());
    mime.filter(|m| ["video/", "audio/", "image/"].iter().any(|k| m.starts_with(k))).or_else(|| is_video_name(&lower).then(|| "video/mpeg".into()))
}

/// The share and the path an id stands for.
fn locate(s: &AppState, id: &str) -> Option<(DiskShare, String)> {
    let (share, rest) = id.split_once('/').unwrap_or((id, ""));
    let Ok(('d', i)) = crate::parse_id(share) else { return None };
    Some((s.disk(i)?, unescape(rest)))
}

/// The same for what a browser shares.
fn locate_peer(id: &str) -> Option<(u64, String)> {
    let (share, rest) = id.split_once('/').unwrap_or((id, ""));
    let Ok(('p', i)) = crate::parse_id(share) else { return None };
    Some((i, unescape(rest)))
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn parent_of(id: &str) -> &str {
    id.rsplit_once('/').map_or("0", |(p, _)| p)
}

fn children(s: &AppState, id: &str) -> Option<Vec<Object>> {
    if id == "0" {
        let mut list: Vec<_> = s.disk.read().unwrap().iter().map(|d| Object::folder(&format!("d{}", d.id), "0", &d.name)).collect();
        // what phones and other computers share right now, unless a TV would only find an empty folder
        let shows = |p: &Peer| p.files.keys().any(|f| media_type(file_name(f)).is_some());
        list.extend(s.peers.lock().unwrap().iter().filter(|(_, p)| shows(p)).map(|(i, p)| Object::folder(&format!("p{i}"), "0", &p.name)));
        return Some(list);
    }
    let mut list = vec![];
    if let Some((peer, path)) = locate_peer(id) {
        let peers = s.peers.lock().unwrap();
        let files = &peers.get(&peer)?.files;
        for e in crate::list_peer(files, &path) {
            let at = format!("{id}/{}", pct(&e.name));
            if e.dir { list.push(Object::folder(&at, id, &e.name)) }
            else if let Some(o) = Object::file(&at, id, &e.name, e.size, || files.contains_key(&subtitle_of(&format!("{path}/{}", e.name)).trim_start_matches('/').to_string())) { list.push(o) }
        }
        list.sort_by_cached_key(|o| (o.file.is_some(), o.title.to_lowercase()));
        return Some(list);
    }
    let (share, path) = locate(s, id)?;
    for e in std::fs::read_dir(safe_join(&share.path, &path)?).ok()?.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Ok(m) = std::fs::metadata(e.path()) else { continue };
        if let Some(o) = object(&format!("{id}/{}", pct(&name)), id, &name, &e.path(), &m) { list.push(o) }
    }
    list.sort_by_cached_key(|o| (o.file.is_some(), o.title.to_lowercase()));
    Some(list)
}

fn itself_only(s: &AppState, id: &str) -> Option<Object> {
    if id == "0" { return Some(Object::folder("0", "-1", "LAN Share")) }
    if let Some((_, path)) = locate_peer(id) {
        let parent = if path.is_empty() { "0" } else { parent_of(id) };
        return children(s, parent)?.into_iter().find(|o| o.id == id);
    }
    let (share, path) = locate(s, id)?;
    if path.is_empty() { return Some(Object::folder(id, "0", &share.name)) }
    let full = safe_join(&share.path, &path)?;
    let m = std::fs::metadata(&full).ok()?;
    object(id, parent_of(id), path.rsplit('/').next()?, &full, &m)
}

fn object(id: &str, parent: &str, name: &str, full: &std::path::Path, m: &std::fs::Metadata) -> Option<Object> {
    if name.starts_with('.') { return None }
    if m.is_dir() { return Some(Object::folder(id, parent, name)) }
    Object::file(id, parent, name, m.len(), || full.with_extension("srt").is_file())
}

/// Only media files, and the subtitles of a film.
async fn play(State(s): State<St>, ConnectInfo(addr): ConnectInfo<SocketAddr>, Path((share, path)): Path<(String, String)>, req: Request) -> Response {
    let Some(mime) = media_type(file_name(&path)).or_else(|| path.ends_with(".srt").then(|| "text/srt".into())) else { return StatusCode::NOT_FOUND.into_response() };
    if !let_in(&s, addr.ip(), req.headers()) { return StatusCode::FORBIDDEN.into_response() }
    let asks_subtitles = req.headers().contains_key("getcaptioninfo.sec") && mime.starts_with("video");
    let (mut res, subtitles) = match crate::parse_id(&share) {
        Ok(('d', i)) => {
            let Some(full) = s.disk(i).and_then(|d| safe_join(&d.path, &path)) else { return StatusCode::NOT_FOUND.into_response() };
            let subtitles = full.with_extension("srt").is_file();
            (tower_http::services::ServeFile::new(full).oneshot(req).await.into_response().map(Body::new), subtitles)
        }
        Ok(('p', i)) => {
            let subtitles = s.peers.lock().unwrap().get(&i).is_some_and(|p| p.files.contains_key(&subtitle_of(&path)));
            (crate::relay_get(&s, i, &path, addr.ip(), req.method(), req.headers()).await, subtitles)
        }
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    if res.status().is_client_error() || res.status().is_server_error() { return res }
    let h = res.headers_mut();
    if let Ok(v) = mime.parse() { h.insert(header::CONTENT_TYPE, v); }
    h.insert("transfermode.dlna.org", HeaderValue::from_static(if mime.starts_with("image") { "Interactive" } else { "Streaming" }));
    h.insert("contentfeatures.dlna.org", HeaderValue::from_static(features(&mime)));
    if asks_subtitles && subtitles {
        let srt = subtitle_of(&format!("{share}/{}", path.split('/').map(pct).collect::<Vec<_>>().join("/")));
        if let Ok(v) = format!("{}/dlna/media/{srt}", s.url()).parse() { h.insert("captioninfo.sec", v); }
    }
    res
}

async fn thumb(State(s): State<St>, ConnectInfo(addr): ConnectInfo<SocketAddr>, Path((share, path)): Path<(String, String)>, h: HeaderMap) -> Response {
    if !matches!(crate::parse_id(&share), Ok(('d', _))) || media_type(path.rsplit('/').next().unwrap_or("")).is_none() { return StatusCode::NOT_FOUND.into_response() }
    if !let_in(&s, addr.ip(), &h) { return StatusCode::FORBIDDEN.into_response() }
    crate::thumb(State(s), Path((share, path))).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn answers_only_searches() {
        assert_eq!(searched(b"M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nST: ssdp:all\r\n\r\n").as_deref(), Some("ssdp:all"));
        assert_eq!(searched(b"NOTIFY * HTTP/1.1\r\nNT: upnp:rootdevice\r\n\r\n"), None);
    }

    #[test]
    fn reads_arguments() {
        let body = "<u:Browse><ObjectID dt:dt=\"string\">d1/A &amp; B</ObjectID><Filter/><StartingIndex>5</StartingIndex></u:Browse>";
        assert_eq!(argument(body, "ObjectID").as_deref(), Some("d1/A & B"));
        assert_eq!(argument(body, "Filter").as_deref(), Some(""));
        assert_eq!(argument(body, "RequestedCount"), None);
    }

    #[tokio::test]
    async fn offers_what_a_phone_shares() {
        let s: St = Arc::new(AppState::default());
        let (tx, mut asked) = tokio::sync::mpsc::unbounded_channel();
        let peer = |name: &str, files: &[(&str, u64)], tx| Peer { name: name.into(), files: files.iter().map(|(k, v)| (k.to_string(), *v)).collect(), key: None, parts: true, next: None, tx };
        s.peers.lock().unwrap().insert(5, peer("Phone", &[("Trip/A film.mkv", 100), ("Trip/A film.srt", 1), ("tax.pdf", 1)], tx.clone()));
        s.peers.lock().unwrap().insert(6, peer("Papers", &[("tax.pdf", 1)], tx));
        let titles = |id: &str| children(&s, id).unwrap().into_iter().map(|o| (o.id, o.title)).collect::<Vec<_>>();
        assert_eq!(titles("0"), [("p5".into(), "Phone".into())]);
        assert_eq!(titles("p5"), [("p5/Trip".into(), "Trip".into())]);
        let film = itself_only(&s, "p5/Trip/A%20film.mkv").unwrap();
        assert_eq!((film.parent.as_str(), film.file.clone()), ("p5/Trip", Some(("video/x-matroska".into(), 100, true))));
        assert!(children(&s, "p7").is_none());

        // the phone is asked for just the part that the TV wants
        let (on_tv, state) = (HeaderMap::from_iter([(header::RANGE, HeaderValue::from_static("bytes=40-")), (header::USER_AGENT, HeaderValue::from_static("SEC_HHP_TV/1.0"))]), s.clone());
        let tv = "192.168.0.60".parse().unwrap();
        let answer = tokio::spawn(async move { crate::relay_get(&state, 5, "Trip/A film.mkv", tv, &axum::http::Method::GET, &on_tv).await });
        let ask: serde_json::Value = serde_json::from_str(&asked.recv().await.unwrap()).unwrap();
        assert_eq!((&ask["path"], &ask["from"], &ask["to"]), (&"Trip/A film.mkv".into(), &40.into(), &100.into()));
        assert_eq!(ask["by"], "Samsung TV");
        let token = ask["id"].as_str().unwrap().parse().unwrap();
        tokio::spawn(crate::relay(State(s.clone()), Path(token), HeaderMap::new(), Body::from(vec![7u8; 60])));
        let r = answer.await.unwrap();
        assert_eq!((r.status(), &r.headers()[header::CONTENT_RANGE]), (StatusCode::PARTIAL_CONTENT, &HeaderValue::from_static("bytes 40-99/100")));
        assert_eq!(axum::body::to_bytes(r.into_body(), 1000).await.unwrap().len(), 60);
    }

    #[tokio::test]
    async fn offers_media_and_nothing_else() {
        let dir = std::env::temp_dir().join(format!("lanshare-tv-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Films & more")).unwrap();
        for f in ["Films & more/A film.mkv", "Films & more/A film.srt", "tax.pdf", "b.JPG", ".hidden.mp4"] { std::fs::write(dir.join(f), "0123456789").unwrap() }
        let s: St = Arc::new(AppState::default());
        let d = s.add_disk(dir.clone()).unwrap();
        let root = format!("d{}", d.id);
        let list = children(&s, &root).unwrap();
        assert_eq!(list.iter().map(|o| o.title.as_str()).collect::<Vec<_>>(), ["Films & more", "b"]);
        let films = children(&s, &list[0].id).unwrap();
        assert_eq!((films.len(), films[0].file.clone()), (1, Some(("video/x-matroska".into(), 10, true))));
        assert!(films[0].didl("http://x").contains("Films%20%26%20more/A%20film.mkv</res>"));
        assert!(children(&s, &format!("{root}/..%2F..")).is_none());

        let get = |path: &str, ip: &str| {
            let app: Router = routes(s.clone()).with_state(s.clone());
            let mut r = Request::builder().uri(path).header("range", "bytes=2-4").body(Body::empty()).unwrap();
            r.extensions_mut().insert(ConnectInfo::<SocketAddr>(ip.parse().unwrap()));
            async move { app.oneshot(r).await.unwrap() }
        };
        let (film, tv) = (format!("/dlna/media/{}", films[0].id), "192.168.0.60:1");
        assert_eq!(get(&film, tv).await.status(), StatusCode::NOT_FOUND, "off");
        s.cfg.lock().unwrap().tv = true;
        let r = get(&film, tv).await;
        assert_eq!((r.status(), &r.headers()["content-type"]), (StatusCode::PARTIAL_CONTENT, &HeaderValue::from_static("video/x-matroska")));
        assert_eq!(get(&format!("/dlna/media/{root}/tax.pdf"), tv).await.status(), StatusCode::NOT_FOUND);
        s.cfg.lock().unwrap().approve = true;
        assert_eq!(get(&film, tv).await.status(), StatusCode::FORBIDDEN);
        assert_eq!(access::waiting(&s)[0].kind, "tv");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
