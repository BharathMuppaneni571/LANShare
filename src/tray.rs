//! Windows tray icon: open the app, copy the phone address, start with Windows, quit.

use tray_icon::{
    menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem},
    Icon, TrayIconBuilder,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{DispatchMessageW, GetMessageW, TranslateMessage, MSG};

/// Runs on the main thread until Quit. The server runs on its own thread meanwhile.
pub fn run(lan_url: String, local_url: String) {
    let open = MenuItem::new("Open LAN Share", true, None);
    let copy = MenuItem::new("Copy address for phones", true, None);
    let auto = CheckMenuItem::new("Start with Windows", true, crate::config::autostart_enabled(), None);
    let quit = MenuItem::new("Quit", true, None);
    let menu = Menu::new();
    let _ = menu.append_items(&[&open, &copy, &PredefinedMenuItem::separator(), &auto, &PredefinedMenuItem::separator(), &quit]);
    let _tray = match TrayIconBuilder::new().with_menu(Box::new(menu)).with_tooltip(format!("LAN Share · {lan_url}")).with_icon(icon()).build() {
        Ok(t) => t,
        Err(e) => {
            eprintln!("No tray icon ({e}); the server keeps running.");
            loop { std::thread::park() }
        }
    };
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    // menu clicks are delivered through the normal Win32 message loop
    while unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        while let Ok(ev) = MenuEvent::receiver().try_recv() {
            if ev.id == *open.id() {
                let _ = crate::command("cmd").args(["/C", "start", "", &local_url]).spawn();
            } else if ev.id == *copy.id() {
                copy_to_clipboard(&lan_url);
            } else if ev.id == *auto.id() {
                let on = auto.is_checked(); // already toggled by the click
                if !crate::config::set_autostart(on) {
                    auto.set_checked(!on);
                }
            } else if ev.id == *quit.id() {
                std::process::exit(0);
            }
        }
    }
}

fn copy_to_clipboard(text: &str) {
    use std::io::Write;
    if let Ok(mut clip) = crate::command("clip").stdin(std::process::Stdio::piped()).spawn() {
        let _ = clip.stdin.take().map(|mut i| i.write_all(text.as_bytes()));
        let _ = clip.wait();
    }
}

/// 32x32 app icon drawn in code: indigo rounded square with a white "signal" mark.
fn icon() -> Icon {
    const N: i32 = 32;
    let mut px = vec![0u8; (N * N * 4) as usize];
    for y in 0..N {
        for x in 0..N {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            // rounded square, radius 7
            let (dx, dy) = ((fx - 16.0).abs() - 9.0, (fy - 16.0).abs() - 9.0);
            let inside = dx.max(0.0).hypot(dy.max(0.0)) <= 7.0;
            if !inside {
                continue;
            }
            // arcs centred low in the square, upper half only
            let r = (fx - 16.0).hypot(fy - 23.0);
            let upper = fy < 23.0 && (fx - 16.0).abs() < (23.0 - fy) * 1.3;
            let white = r < 2.2 || (upper && ((6.0..8.2).contains(&r) || (11.0..13.2).contains(&r)));
            let i = ((y * N + x) * 4) as usize;
            px[i..i + 4].copy_from_slice(if white { &[255, 255, 255, 255] } else { &[79, 70, 229, 255] });
        }
    }
    Icon::from_rgba(px, N as u32, N as u32).expect("valid icon")
}
