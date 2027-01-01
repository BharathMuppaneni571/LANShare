//! What the window needs from the operating system beyond eframe: opening files, the pointer during a drag, looks.

use crate::command;
use eframe::egui::{self, Pos2};
use std::path::Path;

/// Open a file, folder or web address with the program the computer uses for it.
pub fn open(target: &std::ffi::OsStr) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let wide: Vec<u16> = target.encode_wide().chain([0]).collect();
        let verb: Vec<u16> = "open\0".encode_utf16().collect();
        // not `cmd /C start`: a file name can hold & and % signs, which cmd would act on
        let done = unsafe {
            windows_sys::Win32::UI::Shell::ShellExecuteW(
                std::ptr::null_mut(), verb.as_ptr(), wide.as_ptr(), std::ptr::null(), std::ptr::null(),
                windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
            )
        };
        done as isize > 32
    }
    #[cfg(not(windows))]
    run(command(if cfg!(target_os = "macos") { "open" } else { "xdg-open" }).arg(target))
}

/// Show a file in the Explorer, the Finder or the desktop's file manager.
pub fn reveal(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // explorer wants the quotes inside /select,"…", and a file name can't hold a quote on Windows
        run(command("explorer").raw_arg(format!("/select,\"{}\"", crate::plain(path))))
    }
    #[cfg(target_os = "macos")]
    return run(command("open").arg("-R").arg(path));
    #[cfg(all(not(windows), not(target_os = "macos")))]
    open(path.parent().unwrap_or(path).as_os_str())
}

fn run(c: &mut std::process::Command) -> bool {
    match c.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || child.wait()); // so no finished process is left behind
            true
        }
        Err(_) => false,
    }
}

/// What the system's file manager is called.
pub const SHOW_IN: &str = if cfg!(windows) { "Show in Explorer" } else if cfg!(target_os = "macos") { "Show in Finder" } else { "Show in folder" };

/// Can the window tell which device files are dropped on? Otherwise it asks after the drop.
pub const KNOWS_POINTER: bool = cfg!(any(windows, target_os = "macos"));

/// Where the pointer is in the window while files are dragged over it: eframe isn't told then. None where that can't be read.
pub fn drag_position(ctx: &egui::Context) -> Option<Pos2> {
    let window = ctx.input(|i| i.viewport().inner_rect)?;
    let at = pointer(ctx)?;
    Some(at - window.min.to_vec2())
}

#[cfg(windows)]
fn pointer(ctx: &egui::Context) -> Option<Pos2> {
    let mut p = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
    if unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p) } == 0 {
        return None;
    }
    let scale = ctx.pixels_per_point();
    Some(egui::pos2(p.x as f32 / scale, p.y as f32 / scale))
}

#[cfg(target_os = "macos")]
fn pointer(_: &egui::Context) -> Option<Pos2> {
    use objc2_app_kit::{NSEvent, NSScreen};
    let p = NSEvent::mouseLocation(); // from the bottom left of the first screen
    let first = NSScreen::screens(objc2::MainThreadMarker::new()?).firstObject()?;
    Some(egui::pos2(p.x as f32, (first.frame().size.height - p.y) as f32))
}

#[cfg(all(not(windows), not(target_os = "macos")))]
fn pointer(_: &egui::Context) -> Option<Pos2> {
    None
}

/// macOS: hide the app the way Cmd+H does, so a click on its Dock icon brings it back.
#[cfg(target_os = "macos")]
pub fn hide_app() {
    if let Some(m) = objc2::MainThreadMarker::new() {
        objc2_app_kit::NSApplication::sharedApplication(m).hide(None);
    }
}

#[cfg(target_os = "macos")]
pub fn show_app() {
    if let Some(m) = objc2::MainThreadMarker::new() {
        let app = objc2_app_kit::NSApplication::sharedApplication(m);
        app.unhide(None);
        #[allow(deprecated)] // the new call doesn't exist before macOS 14
        app.activateIgnoringOtherApps(true);
    }
}

/// Dark desktop? Only asked on Linux, where eframe can't tell.
pub fn prefers_dark() -> bool {
    setting("org.gnome.desktop.interface", "color-scheme").is_some_and(|v| v.contains("dark"))
}

/// Has the user asked for fewer animations?
pub fn reduces_motion() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION};
        let mut on: i32 = 1;
        unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0) != 0 && on == 0 }
    }
    #[cfg(target_os = "macos")]
    return said(command("defaults").args(["read", "com.apple.universalaccess", "reduceMotion"])).is_some_and(|v| v == "1");
    #[cfg(all(not(windows), not(target_os = "macos")))]
    setting("org.gnome.desktop.interface", "enable-animations").is_some_and(|v| v == "false")
}

fn setting(schema: &str, key: &str) -> Option<String> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    said(command("gsettings").args(["get", schema, key]))
}

fn said(c: &mut std::process::Command) -> Option<String> {
    let out = c.stderr(std::process::Stdio::null()).output().ok().filter(|o| o.status.success())?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}
