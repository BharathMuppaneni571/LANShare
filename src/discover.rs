//! Find other LAN Share servers: each one broadcasts its address on the LAN every few seconds.

use std::{collections::HashMap, sync::Mutex, time::{Duration, Instant}};

pub const PORT: u16 = 45454;

/// url -> (computer name, last heard)
pub type Seen = Mutex<HashMap<String, (String, Instant)>>;

fn listen() -> std::io::Result<tokio::net::UdpSocket> {
    let sock = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::DGRAM, None)?;
    #[cfg(unix)] // on a phone, the app listens on the same port
    sock.set_reuse_address(true)?;
    sock.set_nonblocking(true)?;
    sock.bind(&std::net::SocketAddr::from(([0, 0, 0, 0], PORT)).into())?;
    tokio::net::UdpSocket::from_std(sock.into())
}

pub async fn run(s: crate::St, name: String) {
    let Ok(sock) = listen() else {
        eprintln!("Server discovery off: UDP port {PORT} is busy");
        return;
    };
    let _ = sock.set_broadcast(true);
    let mut tick = tokio::time::interval(Duration::from_secs(5));
    let mut buf = [0u8; 1024];
    loop {
        tokio::select! {
            _ = tick.tick() => { // the address is read each time: a laptop changes networks
                let hello = serde_json::json!({ "lanshare": 1, "name": name, "url": s.url() }).to_string();
                // Windows doesn't always route 255.255.255.255 the way we want; the subnet broadcast
                // (shortcut: assumes a /24 network, as home routers use) reaches the LAN reliably.
                let subnet = match crate::lan_ip() {
                    Some(std::net::IpAddr::V4(ip)) => { let [a, b, c, _] = ip.octets(); format!("{a}.{b}.{c}.255") }
                    _ => "255.255.255.255".into(),
                };
                for to in [subnet.as_str(), "255.255.255.255"] {
                    let _ = sock.send_to(hello.as_bytes(), (to, PORT)).await;
                }
            }
            Ok((n, from)) = sock.recv_from(&mut buf) => {
                if let Some((url, name)) = parse_hello(&buf[..n], from) {
                    if url != s.url() && s.servers.lock().unwrap().insert(url, (name, Instant::now())).is_none() {
                        s.changed();
                    }
                }
            }
        }
    }
}

/// Accept only announcements whose URL points at the machine that sent them, so nobody can
/// advertise a link to somewhere else.
fn parse_hello(data: &[u8], from: std::net::SocketAddr) -> Option<(String, String)> {
    if !crate::is_lan(from.ip()) {
        return None;
    }
    let v: serde_json::Value = serde_json::from_slice(data).ok()?;
    let url = v["url"].as_str()?;
    let port: u16 = url.strip_prefix(&format!("http://{}:", from.ip()))?.parse().ok()?;
    (v["lanshare"] == 1).then(|| (format!("http://{}:{port}", from.ip()), v["name"].as_str().unwrap_or("LAN Share").chars().take(60).collect()))
}

/// Servers heard from in the last 20 seconds, as (url, name).
pub fn recent(seen: &Seen) -> Vec<(String, String)> {
    let mut seen = seen.lock().unwrap();
    seen.retain(|_, (_, at)| at.elapsed() < Duration::from_secs(20));
    let mut list: Vec<_> = seen.iter().map(|(url, (name, _))| (url.clone(), name.clone())).collect();
    list.sort(); // a map's order changes from run to run
    list
}

pub fn list(seen: &Seen) -> Vec<serde_json::Value> {
    recent(seen).into_iter().map(|(url, name)| serde_json::json!({ "url": url, "name": name })).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hello_must_point_at_sender() {
        let from: std::net::SocketAddr = "192.168.0.50:45454".parse().unwrap();
        let ok = br#"{"lanshare":1,"name":"Den PC","url":"http://192.168.0.50:8080"}"#;
        assert_eq!(parse_hello(ok, from), Some(("http://192.168.0.50:8080".into(), "Den PC".into())));
        let spoof = br#"{"lanshare":1,"name":"x","url":"http://evil.example:80"}"#;
        assert_eq!(parse_hello(spoof, from), None);
        let other_ip = br#"{"lanshare":1,"name":"x","url":"http://192.168.0.9:8080"}"#;
        assert_eq!(parse_hello(other_ip, from), None);
        assert_eq!(parse_hello(ok, "8.8.8.8:1".parse().unwrap()), None);
    }
}
