//! FFmpeg-powered extras: thumbnails, movie posters, and live conversion of videos browsers can't play.
//! Everything degrades gracefully when ffmpeg isn't installed: callers just get None / 404.

use axum::{body::{Body, Bytes}, http::header, response::{IntoResponse, Response}};
use std::{
    collections::{HashMap, VecDeque},
    ffi::OsString,
    hash::{Hash, Hasher},
    path::PathBuf,
    process::Stdio,
    sync::{Mutex, OnceLock},
    time::Duration,
};
use tokio::{io::AsyncReadExt, sync::mpsc};
use tokio_stream::wrappers::ReceiverStream;

/// Where ffmpeg reads a file from: a disk path, or this server's own /f/ URL
/// (router and phone shares; that URL supports Range requests, so ffmpeg can seek).
pub enum Source {
    Disk(PathBuf),
    Url(String),
}

impl Source {
    fn arg(&self) -> OsString {
        match self {
            Source::Disk(p) => p.as_os_str().to_owned(),
            Source::Url(u) => u.into(),
        }
    }
}

pub fn available() -> bool {
    static FOUND: OnceLock<bool> = OnceLock::new();
    *FOUND.get_or_init(|| {
        crate::command("ffmpeg").arg("-version").stdout(Stdio::null()).stderr(Stdio::null())
            .status().is_ok_and(|s| s.success())
    })
}

#[derive(Clone, serde::Serialize)]
pub struct Probe {
    pub duration: f64,
    pub video: String, // codec names, "" if none
    pub audio: String,
}

impl Probe {
    /// Can a typical phone/PC browser play this file as-is?
    pub fn browser_ok(&self, file_name: &str) -> bool {
        let ext = file_name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
        ["mp4", "m4v", "webm", "mov"].contains(&ext.as_str())
            && ["h264", "vp8", "vp9", "av1"].contains(&self.video.as_str())
            && (self.audio.is_empty() || ["aac", "mp3", "opus", "vorbis", "flac"].contains(&self.audio.as_str()))
    }
}

/// Duration and codecs, cached per file.
pub async fn probe(src: &Source, key: &str) -> Option<Probe> {
    static CACHE: OnceLock<Mutex<HashMap<String, Probe>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(p) = cache.lock().unwrap().get(key) {
        return Some(p.clone());
    }
    let out = tokio::time::timeout(Duration::from_secs(20), tokio::process::Command::from(crate::command("ffprobe"))
        .args(["-v", "error", "-show_entries", "format=duration:stream=codec_type,codec_name", "-of", "json"])
        .arg(src.arg()).kill_on_drop(true).output()).await.ok()?.ok()?;
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let codec = |kind: &str| v["streams"].as_array().into_iter().flatten()
        .find(|s| s["codec_type"] == kind).and_then(|s| s["codec_name"].as_str()).unwrap_or("").to_string();
    let p = Probe {
        duration: v["format"]["duration"].as_str().and_then(|d| d.parse().ok()).unwrap_or(0.0),
        video: codec("video"),
        audio: codec("audio"),
    };
    cache.lock().unwrap().insert(key.to_string(), p.clone());
    Some(p)
}

fn cache_path(key: &str) -> PathBuf {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut h);
    crate::config::dir().join("thumbs").join(format!("{:016x}.jpg", h.finish()))
}

/// A small JPEG for an image or a frame from a video, made once and then served from the cache.
pub async fn thumbnail(src: Source, key: &str, is_video: bool) -> Option<PathBuf> {
    let out = cache_path(key);
    if out.exists() {
        return Some(out);
    }
    // one ffmpeg at a time: keeps the laptop responsive and the router's few FTP slots free
    static ONE: OnceLock<tokio::sync::Semaphore> = OnceLock::new();
    let _turn = ONE.get_or_init(|| tokio::sync::Semaphore::new(1)).acquire().await.ok()?;
    if out.exists() {
        return Some(out); // made while we waited
    }
    std::fs::create_dir_all(out.parent()?).ok()?;
    let at = if is_video {
        // 10% in skips black intros and studio logos
        probe(&src, key).await.map_or(60.0, |p| (p.duration * 0.1).min(600.0))
    } else {
        0.0
    };
    let tmp = out.with_extension("tmp.jpg");
    for seek in [at, 0.0] {
        let mut ffmpeg = crate::command("ffmpeg");
        ffmpeg.args(["-hide_banner", "-loglevel", "error", "-y"]);
        if seek > 0.0 { ffmpeg.args(["-ss", &format!("{seek:.1}")]); } // FFmpeg finds nothing in a picture when told to seek, even to 0
        let ok = tokio::time::timeout(Duration::from_secs(40), tokio::process::Command::from(ffmpeg)
            .arg("-i").arg(src.arg())
            .args(["-frames:v", "1", "-vf", "scale=360:-2", "-q:v", "5"])
            .arg(&tmp).stdin(Stdio::null()).kill_on_drop(true).status()).await
            .is_ok_and(|s| s.is_ok_and(|s| s.success()));
        if ok && tmp.metadata().is_ok_and(|m| m.len() > 0) {
            std::fs::rename(&tmp, &out).ok()?;
            return Some(out);
        }
    }
    let _ = std::fs::remove_file(&tmp);
    None
}

/// Re-encode on the fly into a fragmented MP4 every browser can play, starting at `start` seconds.
/// H.264 video is copied (almost no CPU); anything else (HEVC, MPEG-4, ...) is converted.
pub fn transcode(src: Source, start: f64, probe: Option<Probe>) -> Response {
    // at most 2 conversions at once; a seek starts a new one, so the oldest is usually abandoned
    static RUNNING: OnceLock<Mutex<VecDeque<tokio::task::AbortHandle>>> = OnceLock::new();
    let copy_video = probe.as_ref().is_some_and(|p| p.video == "h264");
    let mut cmd = tokio::process::Command::from(crate::command("ffmpeg"));
    cmd.args(["-hide_banner", "-loglevel", "error", "-ss", &format!("{start:.2}"), "-i"]).arg(src.arg())
        .args(["-map", "0:v:0", "-map", "0:a:0?", "-sn"]);
    if copy_video {
        cmd.args(["-c:v", "copy"]);
    } else {
        cmd.args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "23", "-pix_fmt", "yuv420p", "-vf", "scale='min(1920,iw)':-2"]);
    }
    cmd.args(["-c:a", "aac", "-ac", "2", "-b:a", "160k", "-movflags", "frag_keyframe+empty_moov+default_base_moof", "-f", "mp4", "pipe:1"])
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true);
    let Ok(mut child) = cmd.spawn() else {
        return (axum::http::StatusCode::SERVICE_UNAVAILABLE, "ffmpeg could not start").into_response();
    };
    let mut out = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel::<Result<Bytes, std::io::Error>>(8);
    let task = tokio::spawn(async move {
        let _child = child; // dropping it (viewer left, seeked, or evicted) kills ffmpeg
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            match out.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => if tx.send(Ok(Bytes::copy_from_slice(&buf[..n]))).await.is_err() { break },
            }
        }
    });
    let mut running = RUNNING.get_or_init(Default::default).lock().unwrap();
    running.retain(|h| !h.is_finished());
    while running.len() >= 2 {
        running.pop_front().unwrap().abort();
    }
    running.push_back(task.abort_handle());
    ([(header::CONTENT_TYPE, "video/mp4"), (header::CACHE_CONTROL, "no-store")], Body::from_stream(ReceiverStream::new(rx))).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_playability() {
        let p = |v: &str, a: &str| Probe { duration: 1.0, video: v.into(), audio: a.into() };
        assert!(p("h264", "aac").browser_ok("a.mp4"));
        assert!(!p("h264", "aac").browser_ok("a.mkv")); // container
        assert!(!p("hevc", "aac").browser_ok("a.mp4"));
        assert!(!p("h264", "ac3").browser_ok("a.mp4")); // plays silent in most browsers
        assert!(p("vp9", "opus").browser_ok("a.webm"));
    }
}
