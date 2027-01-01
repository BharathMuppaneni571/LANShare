//! Uploads that carry on where they stopped. What has arrived is kept in a part file beside the target,
//! whose name depends only on the sender and the file, so this also works after a restart or when the same file is picked again.

use crate::{AppState, St, access, activity::{self, What}, config, create_unique, parse_id, safe_join};
use axum::{
    Json,
    body::Body,
    extract::{ConnectInfo, Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use futures_util::StreamExt;
use serde::Deserialize;
use std::{
    hash::{Hash, Hasher},
    net::SocketAddr,
    path::{Path as FsPath, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{io::AsyncWriteExt, sync::oneshot};

const ENDING: &str = ".lanshare-part";
/// Part files nobody came back for are removed the next time something is uploaded to that folder.
const KEEP: Duration = Duration::from_secs(2 * 24 * 3600);

/// Is this one of our part files? They are left out of listings, searches and ZIPs.
pub fn is_part(name: &str) -> bool {
    name.starts_with('.') && name.ends_with(ENDING)
}

pub struct Partial {
    part: PathBuf,
    target: PathBuf,
    size: u64,
    label: String,        // as in the activity list: "d1/folder/name"
    from: Option<String>, // for the inbox: who sent it
    turn: tokio::sync::Mutex<()>, // one connection writes at a time
    previous: Mutex<Option<oneshot::Sender<()>>>, // dropped to make the connection before this one let go
}

#[derive(Deserialize)]
pub struct Start {
    to: String, // share id, or "inbox"
    path: String,
    size: u64,
    print: String, // tells this file from others with its name: size and date
    #[serde(default)]
    from: String,
}

type Refusal = (StatusCode, &'static str);

/// Where would this go, and how much of it is there already?
pub async fn start(State(s): State<St>, ConnectInfo(addr): ConnectInfo<SocketAddr>, headers: HeaderMap, Json(r): Json<Start>) -> Result<Json<serde_json::Value>, Refusal> {
    let inbox = r.to == "inbox";
    let target = if inbox {
        if !s.cfg.lock().unwrap().inbox { return Err((StatusCode::FORBIDDEN, "This computer isn't accepting files")) }
        let name = FsPath::new(&r.path).file_name().ok_or((StatusCode::BAD_REQUEST, "bad file name"))?;
        let dir = config::inbox_dir();
        tokio::fs::create_dir_all(&dir).await.map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "can't create the LAN Share folder in Downloads"))?;
        dir.join(name)
    } else {
        if !s.upload() { return Err((StatusCode::FORBIDDEN, "Uploads are off. Turn them on in Settings on the computer running LAN Share")) }
        let Ok(('d', i)) = parse_id(&r.to) else { return Err((StatusCode::BAD_REQUEST, "only for folders on this computer")) };
        s.disk(i).and_then(|d| safe_join(&d.path, &r.path)).filter(|p| p.file_name().is_some()).ok_or((StatusCode::BAD_REQUEST, "bad path"))?
    };
    let label = format!("{}/{}", r.to, r.path);
    if activity::is_stopped(&s, addr.ip(), &label) { return Err((StatusCode::FORBIDDEN, activity::WAS_STOPPED)) }

    // the sender is part of the name, so nobody can add to someone else's file
    let mut h = std::hash::DefaultHasher::new();
    (access::key(&headers).unwrap_or_else(|| addr.ip().to_string()), &target, r.size, &r.print).hash(&mut h);
    let id = format!("{:016x}", h.finish());
    let dir = target.parent().ok_or((StatusCode::BAD_REQUEST, "bad path"))?.to_path_buf();
    let part = dir.join(format!(".{id}{ENDING}"));
    tokio::task::spawn_blocking(move || clean(&dir));
    let mut have = tokio::fs::metadata(&part).await.map_or(0, |m| m.len());
    if have > r.size {
        let _ = tokio::fs::remove_file(&part).await;
        have = 0;
    }
    let from = inbox.then(|| r.from.chars().take(60).collect());
    let mut all = s.partials.lock().unwrap();
    all.entry(id.clone()).or_insert_with(|| Arc::new(Partial { part, target, size: r.size, label, from, turn: Default::default(), previous: Default::default() }));
    Ok(Json(serde_json::json!({ "id": id, "have": have })))
}

fn clean(dir: &FsPath) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let old = || e.metadata().ok()?.modified().ok()?.elapsed().ok().map(|t| t > KEEP);
        if is_part(&e.file_name().to_string_lossy()) && old() == Some(true) { let _ = std::fs::remove_file(e.path()); }
    }
}

#[derive(Deserialize)]
pub struct At {
    at: u64,
}

/// The rest of the file, from `at`. 200 with the name once all of it is there; 409 if it has to start somewhere else.
pub async fn put(State(s): State<St>, ConnectInfo(addr): ConnectInfo<SocketAddr>, Path(id): Path<String>, Query(q): Query<At>, headers: HeaderMap, body: Body) -> Response {
    let Some(p) = s.partials.lock().unwrap().get(&id).cloned() else { return StatusCode::NOT_FOUND.into_response() };
    if activity::is_stopped(&s, addr.ip(), &p.label) { return (StatusCode::FORBIDDEN, activity::WAS_STOPPED).into_response() }
    // a phone that changed Wi-Fi comes back while its old connection still looks alive: that one lets go now
    let (mine, mut replaced) = oneshot::channel();
    *p.previous.lock().unwrap() = Some(mine);
    let _turn = p.turn.lock().await;

    let broken = || (StatusCode::INTERNAL_SERVER_ERROR, "upload interrupted").into_response();
    let Ok(mut f) = tokio::fs::OpenOptions::new().create(true).append(true).open(&p.part).await else {
        return (StatusCode::BAD_REQUEST, "cannot create file there").into_response();
    };
    let mut have = f.metadata().await.map_or(0, |m| m.len());
    if have != q.at { return (StatusCode::CONFLICT, "start again from where it is").into_response() }
    let job = activity::begin(&s, addr.ip(), &headers, &p.label, What::Uploading, p.size, have);
    let mut stream = activity::counted(&s, job, body).into_data_stream();
    let whole = loop {
        let chunk = tokio::select! {
            c = stream.next() => c,
            _ = &mut replaced => break false,
        };
        match chunk {
            None => break true,
            Some(Ok(b)) if have + b.len() as u64 <= p.size && f.write_all(&b).await.is_ok() => have += b.len() as u64,
            Some(_) => break false,
        }
    };
    let whole = f.flush().await.is_ok() && whole && have == p.size;
    drop(f);
    if !whole { return broken() }
    match finish(&s, &p).await {
        Ok(name) => { s.partials.lock().unwrap().remove(&id); name.into_response() }
        Err(()) => broken(),
    }
}

/// Gives a complete file its real name. Never over another file.
async fn finish(s: &AppState, p: &Partial) -> Result<String, ()> {
    let (f, saved) = create_unique(&p.target).await.map_err(drop)?;
    drop(f);
    if tokio::fs::rename(&p.part, &saved).await.is_err() {
        let _ = tokio::fs::remove_file(&saved).await;
        return Err(());
    }
    let name = saved.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if let Some(from) = &p.from { crate::note_received(s, saved, from) }
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn carries_on_where_it_stopped() {
        let dir = std::env::temp_dir().join(format!("lanshare-resume-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("film.mkv"), "another film").unwrap();
        let s: St = Arc::new(AppState::default());
        s.cfg.lock().unwrap().upload = true;
        s.disk.write().unwrap().push(crate::DiskShare { id: 1, name: "x".into(), path: dir.clone() });
        let phone = || ConnectInfo("192.168.0.50:5000".parse().unwrap());
        let begin = |s: St| async move {
            let ask = Start { to: "d1".into(), path: "film.mkv".into(), size: 10, print: "1".into(), from: String::new() };
            let Json(v) = start(State(s), phone(), HeaderMap::new(), Json(ask)).await.unwrap();
            (v["id"].as_str().unwrap().to_string(), v["have"].as_u64().unwrap())
        };
        let send = |s: St, id: String, at: u64, body: Body| async move { put(State(s), phone(), Path(id), Query(At { at }), HeaderMap::new(), body).await.status() };

        let (id, have) = begin(s.clone()).await;
        assert_eq!(have, 0);
        let breaks = Body::from_stream(futures_util::stream::iter([Ok("01234".into()), Err::<axum::body::Bytes, _>(std::io::Error::other("Wi-Fi gone"))]));
        assert_eq!(send(s.clone(), id, 0, breaks).await, StatusCode::INTERNAL_SERVER_ERROR);

        // LAN Share was started again meanwhile
        s.partials.lock().unwrap().clear();
        let (id, have) = begin(s.clone()).await;
        assert_eq!(have, 5);
        assert_eq!(send(s.clone(), id.clone(), 3, "3456789".into()).await, StatusCode::CONFLICT);
        assert_eq!(send(s.clone(), id, 5, "56789".into()).await, StatusCode::OK);
        assert_eq!(std::fs::read_to_string(dir.join("film (1).mkv")).unwrap(), "0123456789");
        assert_eq!(std::fs::read_to_string(dir.join("film.mkv")).unwrap(), "another film");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "no part file is left");

        // another device doesn't see it, and never outside the share
        let bad = Start { to: "d1".into(), path: "../x".into(), size: 1, print: "1".into(), from: String::new() };
        assert!(start(State(s.clone()), phone(), HeaderMap::new(), Json(bad)).await.is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
