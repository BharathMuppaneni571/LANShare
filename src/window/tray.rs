//! The icon next to the clock (in the menu bar on a Mac): open the window, copy the phone address, quit.

use tray_icon::{menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem}, Icon, TrayIcon, TrayIconBuilder};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Command {
    Open,
    CopyAddress,
    Quit,
}

pub struct Tray {
    _icon: TrayIcon, // removed from the screen when this is dropped
}

impl Tray {
    /// Call on the main thread. `on` may run on any thread.
    pub fn new(on: impl Fn(Command) + Send + Sync + Clone + 'static) -> Result<Self, String> {
        let items = [("Open LAN Share", Command::Open), ("Copy address for phones", Command::CopyAddress), ("Quit", Command::Quit)]
            .map(|(label, command)| (MenuItem::new(label, true, None), command));
        let menu = Menu::new();
        menu.append_items(&[&items[0].0, &items[1].0, &PredefinedMenuItem::separator(), &items[2].0]).map_err(|e| e.to_string())?;
        let ids: Vec<(MenuId, Command)> = items.iter().map(|(i, c)| (i.id().clone(), *c)).collect();
        let icon = TrayIconBuilder::new().with_menu(Box::new(menu)).with_tooltip("LAN Share").with_icon(picture())
            .with_menu_on_left_click(cfg!(target_os = "macos")) // elsewhere a click opens the window
            .build().map_err(|e| e.to_string())?;
        let click = on.clone();
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
            if let Some((_, command)) = ids.iter().find(|(id, _)| id == e.id()) { on(*command) }
        })));
        if !cfg!(target_os = "macos") {
            tray_icon::TrayIconEvent::set_event_handler(Some(move |e| {
                use tray_icon::{MouseButton, MouseButtonState, TrayIconEvent};
                if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e { click(Command::Open) }
            }));
        }
        Ok(Self { _icon: icon })
    }
}

/// 32x32 app icon drawn in code: indigo rounded square with a white "signal" mark.
fn picture() -> Icon {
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
