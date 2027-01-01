//! New versions: looks at this project's releases on GitHub, downloads the right file, checks it, puts it in place and
//! starts again. On a Mac the system's installer puts it in place; Linux packages come from the release page.

use crate::{AppState, St};
use sha2::{Digest, Sha256};
use std::{io::{Read, Write}, path::{Path, PathBuf}, sync::{Mutex, OnceLock}, time::Duration};

const RELEASES: &str = "https://api.github.com/repos/BharathMuppaneni571/LANShare/releases/latest";
pub const RELEASE_PAGE: &str = "https://github.com/BharathMuppaneni571/LANShare/releases/latest";
/// A .deb is installed by the system, so a program there can't replace itself. Builds for developers can, for trying this out.
pub const INSTALLS: bool = cfg!(any(windows, target_os = "macos", debug_assertions));
/// Given to the new version: it waits until the old one has let go of the port.
pub const RESTARTED: &str = "--updated";
const LARGEST: u64 = 300 * 1024 * 1024;
const ONCE_A_DAY: Duration = Duration::from_secs(24 * 3600);

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    url: String,
    name: String,
    sha256: String,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub enum State {
    #[default]
    Unknown,
    Checking,
    Newest,
    Available(Release),
    Downloading(Release, f32),
    /// The Mac's installer is open.
    Installing(Release),
    /// In place. Starts as soon as no device is in the middle of something.
    Ready(Release),
    Failed(String, Option<Release>),
}

#[derive(Default)]
pub struct Updates(Mutex<State>);

impl Updates {
    pub fn state(&self) -> State {
        self.0.lock().unwrap().clone()
    }
}

fn set(s: &AppState, state: State) {
    *s.updates.0.lock().unwrap() = state;
    s.changed();
}

/// This program's file. Asked for once, at the start: after an update the system may name the file that was moved away.
fn this_program() -> Option<&'static PathBuf> {
    static EXE: OnceLock<Option<PathBuf>> = OnceLock::new();
    EXE.get_or_init(|| std::env::current_exe().ok()).as_ref()
}

/// Looks for a new version soon after the start and then once a day, if that's on in Settings.
pub fn watch(s: St) {
    this_program();
    std::thread::spawn(move || {
        remove_old();
        std::thread::sleep(Duration::from_secs(10));
        loop {
            if s.cfg.lock().unwrap().updates { look(&s, false) }
            std::thread::sleep(ONCE_A_DAY);
        }
    });
}

/// `asked`: someone pressed the button, so they also hear when it didn't work.
pub fn look(s: &St, asked: bool) {
    if matches!(s.updates.state(), State::Checking | State::Downloading(..) | State::Installing(_) | State::Ready(_)) { return }
    let before = s.updates.state();
    if asked { set(s, State::Checking) }
    set(s, match newest() {
        Ok(Some(r)) => State::Available(r),
        Ok(None) => State::Newest,
        Err(e) => {
            eprintln!("Couldn't look for a new version: {e}");
            if asked { State::Failed("Couldn't reach GitHub. Is this computer online?".into(), None) } else { before }
        }
    });
}

/// Like a browser, trusts what the system trusts: virus scanners and company networks add their own certificates.
fn agent() -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig};
    ureq::Agent::config_builder()
        .tls_config(TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build())
        .https_only(!cfg!(debug_assertions))
        .timeout_connect(Some(Duration::from_secs(15)))
        .user_agent("LANShare")
        .build().new_agent()
}

fn newest() -> Result<Option<Release>, String> {
    #[cfg(debug_assertions)] // builds for developers can be pointed at a practice server
    let from = std::env::var("LANSHARE_RELEASES").unwrap_or(RELEASES.into());
    #[cfg(not(debug_assertions))]
    let from = RELEASES;
    let text = match agent().get(from).header("Accept", "application/vnd.github+json").call() {
        Ok(mut r) => r.body_mut().read_to_string().map_err(|e| e.to_string())?,
        Err(ureq::Error::StatusCode(404)) => return Ok(None), // nothing released yet
        Err(e) => return Err(e.to_string()),
    };
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    pick(&v, env!("CARGO_PKG_VERSION"), FILE)
}

/// The download for this computer, as release.yml names it.
const FILE: &str = if cfg!(windows) { "lanshare-windows-x64.exe" }
    else if cfg!(all(target_os = "macos", target_arch = "aarch64")) { "lanshare-macos-apple-silicon.pkg" }
    else if cfg!(target_os = "macos") { "lanshare-macos-intel.pkg" }
    else { "lanshare-linux-x64.deb" };

fn pick(v: &serde_json::Value, current: &str, file: &str) -> Result<Option<Release>, String> {
    let version = v["tag_name"].as_str().ok_or("the release has no name")?.trim_start_matches('v').to_string();
    if !is_newer(&version, current) { return Ok(None) }
    // a release whose builds aren't all there yet counts as none
    let Some(a) = v["assets"].as_array().and_then(|all| all.iter().find(|a| a["name"] == file)) else { return Ok(None) };
    let sha256 = a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).ok_or("the release has no checksum")?.to_lowercase();
    let url = a["browser_download_url"].as_str().ok_or("the release has no download")?.to_string();
    Ok(Some(Release { version, url, name: file.into(), sha256 }))
}

fn is_newer(new: &str, current: &str) -> bool {
    let parts = |s: &str| s.split('.').map(|n| n.parse::<u32>().ok()).collect::<Option<Vec<_>>>().filter(|v| v.len() == 3);
    matches!((parts(new), parts(current)), (Some(n), Some(c)) if n > c)
}

/// Downloads and installs in the background; see `State` for how far it is.
pub fn install(s: &St, r: Release) {
    set(s, State::Downloading(r.clone(), 0.0));
    let s = s.clone();
    std::thread::spawn(move || {
        let done = (|| {
            let exe = this_program().ok_or("LAN Share's own file wasn't found")?;
            if cfg!(target_os = "macos") {
                let pkg = std::env::temp_dir().join(&r.name);
                download(&s, &r, &pkg)?;
                let before = stamp(exe);
                crate::command("open").arg(&pkg).status().ok().filter(|s| s.success()).ok_or("the installer didn't open")?;
                set(&s, State::Installing(r.clone()));
                // the installer is the user's to go through; once it has replaced this program, the new one starts
                for _ in 0..900 {
                    std::thread::sleep(Duration::from_secs(2));
                    if stamp(exe).is_some_and(|now| Some(now) != before) { return Ok(()) }
                }
                Err("the installer wasn't finished".to_string())
            } else {
                let new = exe.with_file_name("lanshare_new.exe");
                download(&s, &r, &new)?;
                replace(exe, &new)
            }
        })();
        set(&s, match done {
            Ok(()) => State::Ready(r),
            Err(e) => State::Failed(format!("The update didn't work: {e}."), Some(r)),
        });
    });
}

fn stamp(exe: &Path) -> Option<(u64, std::time::SystemTime)> {
    let m = std::fs::metadata(exe).ok()?;
    Some((m.len(), m.modified().ok()?))
}

/// Fetches the file to `to`. Nothing stays there unless it's exactly the file that was released.
fn download(s: &AppState, r: &Release, to: &Path) -> Result<(), String> {
    let got = (|| {
        let res = agent().get(&r.url).call().map_err(|e| e.to_string())?;
        let size: u64 = res.headers().get("content-length").and_then(|v| v.to_str().ok()?.parse().ok()).unwrap_or(0);
        let mut body = res.into_body().into_with_config().limit(LARGEST).reader();
        let mut file = std::fs::File::create(to).map_err(|_| "LAN Share's own folder can't be written to")?;
        let (mut hash, mut buf, mut done, mut told) = (Sha256::new(), vec![0u8; 1 << 16], 0u64, 0u64);
        loop {
            let n = body.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 { break }
            file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            hash.update(&buf[..n]);
            done += n as u64;
            if size > 0 && done * 100 / size > told {
                told = done * 100 / size;
                set(s, State::Downloading(r.clone(), done as f32 / size as f32));
            }
        }
        file.sync_all().map_err(|e| e.to_string())?;
        let sum: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if sum == r.sha256 { Ok(()) } else { Err("the download arrived damaged".to_string()) }
    })();
    if got.is_err() { let _ = std::fs::remove_file(to); }
    got
}

fn old(exe: &Path) -> PathBuf {
    exe.with_file_name("lanshare_old.exe")
}

/// Windows won't overwrite a program that's running, but it can be renamed.
fn replace(exe: &Path, new: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(new, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    }
    let away = old(exe);
    let _ = std::fs::remove_file(&away);
    std::fs::rename(exe, &away).map_err(|e| e.to_string())?;
    std::fs::rename(new, exe).map_err(|e| {
        let _ = std::fs::rename(&away, exe);
        let _ = std::fs::remove_file(new);
        e.to_string()
    })
}

/// What an update left behind. The old program may take a moment to end.
fn remove_old() {
    let Some(old) = this_program().map(|e| old(e)).filter(|o| INSTALLS && o.exists()) else { return };
    for _ in 0..20 {
        if std::fs::remove_file(&old).is_ok() { return }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// Starts the new version; the caller then quits. `hidden`: it stays next to the clock, as this one is now.
pub fn start_again(hidden: bool) -> bool {
    let Some(exe) = this_program() else { return false };
    let mut c = std::process::Command::new(exe);
    c.arg(RESTARTED);
    if hidden { c.arg("--tray"); }
    c.spawn().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_newer_versions_count() {
        assert!(is_newer("0.1.2", "0.1.1") && is_newer("0.2.0", "0.1.9") && is_newer("0.1.10", "0.1.9"));
        assert!(!is_newer("0.1.1", "0.1.1") && !is_newer("0.1.0", "0.1.1") && !is_newer("1.0", "0.1.1") && !is_newer("1.0.0-beta", "0.1.1"));
    }

    #[test]
    fn needs_the_right_file_with_a_checksum() {
        let v = |digest: serde_json::Value| serde_json::json!({ "tag_name": "v0.2.0", "assets": [
            { "name": "lanshare-windows-x64-licenses.txt", "browser_download_url": "https://x/l" },
            { "name": "lanshare-windows-x64.exe", "browser_download_url": "https://x/e", "digest": digest }] });
        let file = "lanshare-windows-x64.exe";
        let r = pick(&v("sha256:AB".into()), "0.1.1", file).unwrap().unwrap();
        assert_eq!((r.version.as_str(), r.url.as_str(), r.sha256.as_str()), ("0.2.0", "https://x/e", "ab"));
        assert!(pick(&v(serde_json::Value::Null), "0.1.1", file).is_err());
        assert_eq!(pick(&v("sha256:ab".into()), "0.2.0", file), Ok(None));
        assert_eq!(pick(&v("sha256:ab".into()), "0.1.1", "lanshare-macos-intel.pkg"), Ok(None));
    }

    /// A practice server on this computer stands in for GitHub.
    #[test]
    fn a_damaged_download_is_thrown_away() {
        let dir = std::env::temp_dir().join(format!("lanshare-update-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", server.local_addr().unwrap());
        std::thread::spawn(move || for c in server.incoming().flatten() {
            let mut c = c;
            let _ = c.read(&mut [0u8; 2048]);
            let _ = c.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\nabc");
        });
        let s = AppState::default();
        let mut r = Release { version: "9.9.9".into(), url, name: "x".into(), sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into() };
        let (exe, new) = (dir.join("lanshare.exe"), dir.join("lanshare_new.exe"));
        std::fs::write(&exe, "old program").unwrap();
        download(&s, &r, &new).unwrap();
        replace(&exe, &new).unwrap();
        assert_eq!((std::fs::read_to_string(&exe).unwrap().as_str(), std::fs::read_to_string(old(&exe)).unwrap().as_str(), new.exists()), ("abc", "old program", false));
        r.sha256 = "00".repeat(32);
        assert!(download(&s, &r, &new).unwrap_err().contains("damaged"));
        assert!(!new.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
