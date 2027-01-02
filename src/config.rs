//! Settings remembered between runs: shared folders, FTP sources, uploads, PIN, port.
//! Stored as JSON in %APPDATA%\LAN Share\config.json (or ~/.config/lanshare on other systems).

use serde::{Deserialize, Serialize};
use std::hash::{Hash, Hasher};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Config {
    pub folders: Vec<PathBuf>,
    pub ftp: Vec<String>, // ftp:// URLs given with --ftp
    pub upload: bool,
    pub pin: String,      // empty = no PIN
    pub port: u16,
    pub inbox: bool,      // accept files sent to "this computer"
    pub delete: bool,     // other devices may delete files (the computer itself always may)
    pub secret: u64,      // salts the PIN cookie so it survives restarts but can't be forged
    pub theme: Theme,     // of the app window
    pub close_quits: bool, // closing the app window stops sharing too
    pub approve: bool,     // a new device waits until it's allowed here
    pub allowed: Vec<crate::access::Allowed>,
    pub tv: bool,          // TVs can play from the shared folders; they can't type a PIN
    pub awake: bool,       // the computer doesn't fall asleep while another device uses it
    pub updates: bool,     // look for a new version now and then
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

impl Default for Config {
    fn default() -> Self {
        Self { folders: vec![], ftp: vec![], upload: false, pin: String::new(), port: 8080, inbox: true, delete: false, secret: crate::new_token(), theme: Theme::System, close_quits: false, approve: false, allowed: vec![], tv: false, awake: true, updates: true }
    }
}

pub fn dir() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join(if cfg!(windows) { "LAN Share" } else { "lanshare" })
}

pub fn load() -> Config {
    std::fs::read_to_string(dir().join("config.json")).ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save(c: &Config) {
    let d = dir();
    let _ = std::fs::create_dir_all(&d);
    #[cfg(unix)] // the PIN is in there: keep other users of this computer out
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700));
    }
    if let Err(e) = std::fs::write(d.join("config.json"), serde_json::to_string_pretty(c).unwrap()) {
        eprintln!("Could not save settings: {e}");
    }
}

impl Config {
    /// Cookie value proving the PIN was entered. Changes when the PIN changes.
    pub fn auth_token(&self) -> String {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (self.secret, &self.pin).hash(&mut h);
        format!("{:016x}{:016x}", h.finish(), self.secret.rotate_left(17) ^ h.finish())
    }
}

/// Where files sent to "this computer" are saved.
pub fn inbox_dir() -> PathBuf {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_default();
    home.join("Downloads").join("LAN Share")
}

// ---- start with the computer ----
// Windows: HKCU Run key, via reg.exe so no extra crate is needed. Linux: a desktop autostart entry. macOS: a launch agent.

const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

/// The file that makes Linux or macOS start LAN Share at login, and what goes in it.
/// None if the program's path has characters that can't be written there safely.
fn autostart_file(home: &std::path::Path, exe: &str, mac: bool) -> Option<(PathBuf, String)> {
    if exe.contains(['"', '`', '$', '\\', '\n']) {
        return None;
    }
    Some(if mac {
        let exe = exe.replace('&', "&amp;").replace('<', "&lt;");
        (home.join("Library/LaunchAgents/lanshare.plist"), format!(r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>Label</key><string>lanshare</string>
<key>ProgramArguments</key><array><string>{exe}</string><string>--tray</string></array>
<key>RunAtLoad</key><true/>
</dict></plist>
"#))
    } else {
        (home.join(".config/autostart/lanshare.desktop"),
         format!("[Desktop Entry]\nType=Application\nName=LAN Share\nExec=\"{}\" --tray\n", exe.replace('%', "%%")))
    })
}

fn this_autostart_file() -> Option<(PathBuf, String)> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    autostart_file(&home, std::env::current_exe().ok()?.to_str()?, cfg!(target_os = "macos"))
}

pub fn autostart_enabled() -> bool {
    if !cfg!(windows) {
        return this_autostart_file().is_some_and(|(p, _)| p.exists());
    }
    crate::command("reg").args(["query", RUN_KEY, "/v", "LAN Share"])
        .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null())
        .status().is_ok_and(|s| s.success())
}

pub fn set_autostart(on: bool) -> bool {
    if !cfg!(windows) {
        let Some((path, text)) = this_autostart_file() else { return false };
        return if on {
            path.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok()) && std::fs::write(&path, text).is_ok()
        } else {
            std::fs::remove_file(&path).is_ok() || !path.exists()
        };
    }
    let Ok(exe) = std::env::current_exe() else { return false };
    let args: Vec<String> = if on {
        vec!["add".into(), RUN_KEY.into(), "/v".into(), "LAN Share".into(), "/t".into(), "REG_SZ".into(), "/d".into(), format!("\"{}\" --tray", exe.display()), "/f".into()]
    } else {
        vec!["delete".into(), RUN_KEY.into(), "/v".into(), "LAN Share".into(), "/f".into()]
    };
    crate::command("reg").args(&args).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null())
        .status().is_ok_and(|s| s.success())
}

/// The system's folder picker, shown on the computer's own screen. Ok(None) if cancelled, Err if there is no picker.
pub fn pick_folder() -> std::io::Result<Option<PathBuf>> {
    // shortcut: PowerShell's built-in dialog instead of a GUI crate
    let script = "Add-Type -AssemblyName System.Windows.Forms; $f = New-Object System.Windows.Forms.FolderBrowserDialog; \
                  $f.Description = 'Choose a folder to share with LAN Share'; $f.ShowNewFolderButton = $false; \
                  $w = New-Object System.Windows.Forms.Form; $w.TopMost = $true; \
                  if ($f.ShowDialog($w) -eq 'OK') { [Console]::OutputEncoding = [Text.Encoding]::UTF8; $f.SelectedPath }";
    let out = if cfg!(windows) {
        crate::command("powershell").args(["-NoProfile", "-STA", "-Command", script]).output()?
    } else if cfg!(target_os = "macos") {
        crate::command("osascript").args(["-e", "POSIX path of (choose folder with prompt \"Choose a folder to share with LAN Share\")"]).output()?
    } else {
        crate::command("zenity").args(["--file-selection", "--directory", "--title=Choose a folder to share with LAN Share"]).output()?
    };
    let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
    Ok((!path.is_empty()).then(|| PathBuf::from(path)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_depends_on_pin_and_secret() {
        let a = Config { pin: "1234".into(), secret: 7, ..Default::default() };
        let b = Config { pin: "1235".into(), ..a.clone() };
        let c = Config { secret: 8, ..a.clone() };
        assert_eq!(a.auth_token(), a.clone().auth_token());
        assert_ne!(a.auth_token(), b.auth_token());
        assert_ne!(a.auth_token(), c.auth_token());
    }

    #[test]
    fn autostart_files() {
        let home = std::path::Path::new("/h");
        let (p, t) = autostart_file(home, "/opt/my apps/100%/lanshare", false).unwrap();
        assert!(p.ends_with(".config/autostart/lanshare.desktop"));
        assert!(t.contains("Exec=\"/opt/my apps/100%%/lanshare\" --tray\n"));
        let (p, t) = autostart_file(home, "/a&b/lanshare", true).unwrap();
        assert!(p.ends_with("Library/LaunchAgents/lanshare.plist"));
        assert!(t.contains("<string>/a&amp;b/lanshare</string><string>--tray</string>"));
        assert!(autostart_file(home, "/x\"; rm/lanshare", false).is_none());
    }

    #[test]
    fn old_config_files_still_load() {
        let c: Config = serde_json::from_str(r#"{"folders":["C:\\x"]}"#).unwrap();
        assert_eq!(c.port, 8080);
        assert!(c.inbox);
        assert!(!c.approve && !c.tv, "both wait to be turned on");
    }
}
