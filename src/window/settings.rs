//! Settings, in two columns: what other devices may do, and how LAN Share runs on this computer.

use super::{icons::Icon, system, theme::{self, c, Kind, BODY, HEADLINE, R, S, SMALL}, Action, App, Dialog, Msg, PAD};
use crate::{config::{self, Theme}, SettingsReq};
use eframe::egui::{self, pos2, vec2, Id, Key, Rect, Sense, Ui};

impl App {
    pub fn draw_settings(&mut self, ui: &mut Ui, page: Rect) {
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let (area, _) = ui.allocate_exact_size(vec2(page.width(), 610.0), Sense::hover());
            let top = area.top() - if super::MAC { 0.0 } else { 32.0 };
            let x = area.left() + PAD;
            theme::text(ui.painter(), x, top + 66.0, "Settings", theme::TITLE, S, c().text, 400.0);
            let w = (area.width() - 3.0 * PAD) / 2.0;
            self.other_devices(ui, x, top + 100.0, w);
            self.this_computer(ui, x + w + PAD, top + 100.0, w);
        });
    }

    fn set(&mut self, r: SettingsReq) {
        if let Err(e) = crate::change_settings(&self.b.s, r) { self.say(e) }
    }

    fn other_devices(&mut self, ui: &mut Ui, x: f32, y: f32, w: f32) {
        let (c, p) = (c(), ui.painter().clone());
        let cfg = self.b.s.cfg.lock().unwrap().clone();
        theme::text(&p, x, y + 14.0, "Other devices", HEADLINE, S, c.text, w);
        let bin = if cfg!(windows) { "Your files go to the Recycle Bin." } else { "Your files go to the Trash." };
        let mut y = y + 32.0;
        if row(ui, x, &mut y, w, "Let them upload", &["Into your shared folders and the router's drive"], cfg.upload) { self.set(SettingsReq { upload: Some(!cfg.upload), ..Default::default() }) }
        if row(ui, x, &mut y, w, "Accept files sent to this computer", &["Saved in Downloads, in the LAN Share folder"], cfg.inbox) { self.set(SettingsReq { inbox: Some(!cfg.inbox), ..Default::default() }) }
        if row(ui, x, &mut y, w, "Let them delete", &[bin, "On the router's drive it is permanent."], cfg.delete) { self.set(SettingsReq { delete: Some(!cfg.delete), ..Default::default() }) }

        y += 8.0;
        theme::hairline(&p, x, y, w);
        y += 18.0;
        theme::text(&p, x, y + 14.0, "PIN lock", HEADLINE, S, c.text, w);
        y += 32.0;
        let on = !cfg.pin.is_empty();
        let note = Rect::from_min_size(pos2(x, y), vec2(w, 62.0));
        let (bg, fg, title, sub) = if on { (c.ok_soft, c.ok, "PIN is on", "Other devices enter it once. You never do.") } else { (c.warn_bg, c.warn, "No PIN set", "Anyone on your Wi-Fi can open LAN Share.") };
        theme::rect(&p, note, 12, bg, None);
        theme::text(&p, x + 16.0, y + 26.0, title, BODY, S, fg, w - 32.0);
        theme::text(&p, x + 16.0, y + 45.0, sub, SMALL, R, if on { c.text } else { fg }, w - 32.0);
        y += 76.0;
        if let Some(mut pin) = self.pin.take() {
            let id = Id::unique("pin");
            let r = Rect::from_min_size(pos2(x, y), vec2(150.0, 34.0));
            let focused = ui.memory(|m| m.has_focus(id));
            theme::rect(&p, r, 17, c.surface, Some(if focused { c.accent } else { c.active }));
            super::field(ui, r.shrink2(vec2(12.0, 0.0)), id, &mut pin, "4 to 12 digits");
            pin.retain(|ch| ch.is_ascii_digit());
            pin.truncate(12);
            let save = theme::button(ui, Rect::from_min_size(pos2(x + 158.0, y + 1.0), vec2(70.0, 32.0)), "Save", None, Kind::Primary).clicked() || ui.input(|i| i.key_pressed(Key::Enter));
            let cancel = theme::button(ui, Rect::from_min_size(pos2(x + 236.0, y + 1.0), vec2(80.0, 32.0)), "Cancel", None, Kind::Plain).clicked() || ui.input(|i| i.key_pressed(Key::Escape));
            if save && (4..=12).contains(&pin.len()) {
                self.set(SettingsReq { pin: Some(pin), ..Default::default() });
                self.say("PIN set. Other devices are asked for it now.");
            } else if !cancel {
                if save {
                    self.pin_error = crate::BAD_PIN;
                    ui.memory_mut(|m| m.request_focus(id)); // Enter took it away
                }
                self.pin = Some(pin);
            }
            if !self.pin_error.is_empty() { theme::text(&p, x + 2.0, y + 52.0, self.pin_error, SMALL, R, c.err, w); }
        } else {
            let (set, at) = theme::button_at(ui, x, y, false, if on { "Change PIN" } else { "Set PIN" }, None, Kind::Plain);
            if set.clicked() {
                (self.pin, self.pin_error) = (Some(String::new()), "");
                ui.memory_mut(|m| m.request_focus(Id::unique("pin")));
            }
            if on && theme::button_at(ui, at.right() + 8.0, y, false, "Remove", None, Kind::Plain).0.clicked() {
                self.set(SettingsReq { pin: Some(String::new()), ..Default::default() });
                self.say("PIN removed");
            }
        }
        y += 54.0 + if self.pin.is_some() && !self.pin_error.is_empty() { 14.0 } else { 0.0 };
        theme::hairline(&p, x, y, w);
        y += 18.0;
        theme::text(&p, x, y + 14.0, "Video support", HEADLINE, S, c.text, w);
        y += 28.0;
        if self.ffmpeg {
            theme::icon(&p, Rect::from_min_size(pos2(x, y + 2.0), vec2(17.0, 17.0)), Icon::Check, c.ok);
            theme::text(&p, x + 24.0, y + 15.0, "FFmpeg found. Every video plays in the browser.", 13.0, R, c.muted, w - 24.0);
        } else {
            let how = if cfg!(windows) { "winget install ffmpeg" } else if cfg!(target_os = "macos") { "brew install ffmpeg" } else { "sudo apt install ffmpeg" };
            let g = theme::layout(&p, "FFmpeg isn't installed, so videos have no pictures and some don't play in a browser. Install it, then start LAN Share again:", SMALL, R, c.muted, w, 3);
            let code = Rect::from_min_size(pos2(x, y + g.size().y + 10.0), vec2(w, 34.0));
            p.galley(pos2(x, y), g, c.muted);
            theme::rect(&p, code, 10, c.card, None);
            p.text(code.left_center() + vec2(14.0, 0.0), egui::Align2::LEFT_CENTER, how, egui::FontId::monospace(12.5), c.text);
            if theme::icon_button(ui, pos2(code.right() - 20.0, code.center().y), Icon::Copy, "Copy the command").clicked() {
                ui.ctx().copy_text(how.into());
                self.say("Copied");
            }
        }
    }

    fn this_computer(&mut self, ui: &mut Ui, x: f32, y: f32, w: f32) {
        let (c, p) = (c(), ui.painter().clone());
        let (theme_now, quits) = { let cfg = self.b.s.cfg.lock().unwrap(); (cfg.theme, cfg.close_quits) };
        theme::text(&p, x, y + 14.0, "This computer", HEADLINE, S, c.text, w);
        let mut y = y + 32.0;
        let place = if super::MAC { "Runs quietly in the menu bar" } else { "Runs quietly next to the clock" };
        if row(ui, x, &mut y, w, "Start with the computer", &[place], self.autostart) {
            let (on, b) = (!self.autostart, self.b.clone());
            self.autostart = on;
            self.b.rt.spawn_blocking(move || if !config::set_autostart(on) {
                b.tell(Msg::Autostart(!on));
                b.tell(Msg::Toast("Couldn't change the startup setting".into()));
            });
        }
        theme::text(&p, x, y + 15.0, "When you close the window", BODY, R, c.text, w);
        if let Some(i) = theme::segmented(ui, Rect::from_min_size(pos2(x, y + 28.0), vec2(w, 34.0)), "When you close the window", &["Keep sharing", "Quit"], usize::from(quits)) { self.keep(|cfg| cfg.close_quits = i == 1) }
        y += 78.0;
        theme::text(&p, x, y + 4.0, if quits { "Phones lose access when you close it." } else { "Phones stay connected while it keeps sharing." }, SMALL, R, c.muted, w);
        y += 26.0;
        theme::hairline(&p, x, y, w);
        y += 18.0;
        theme::text(&p, x, y + 14.0, "Appearance", HEADLINE, S, c.text, w);
        y += 30.0;
        const THEMES: [Theme; 3] = [Theme::System, Theme::Light, Theme::Dark];
        let now = THEMES.iter().position(|t| *t == theme_now).unwrap_or(0);
        if let Some(i) = theme::segmented(ui, Rect::from_min_size(pos2(x, y), vec2(w, 34.0)), "Appearance", &["System", "Light", "Dark"], now) { self.keep(|cfg| cfg.theme = THEMES[i]) }
        y += 58.0;
        theme::hairline(&p, x, y, w);
        y += 18.0;
        theme::text(&p, x, y + 14.0, "About", HEADLINE, S, c.text, w);
        theme::text(&p, x, y + 38.0, concat!("LAN Share ", env!("CARGO_PKG_VERSION"), " · MIT licence"), 13.0, R, c.muted, w);
        if theme::link(ui, x, y + 58.0, false, "breysonlabs.in", c.accent_text).clicked() { system::open("https://breysonlabs.in/".as_ref()); }
        if theme::button_at(ui, x, y + 76.0, false, "Quit LAN Share", None, Kind::Plain).0.clicked() {
            self.dialog = Some(Dialog::Confirm { title: "Quit LAN Share?".into(), body: "Other devices lose access until you start it again.".into(), yes: "Quit", action: Action::Quit });
        }
    }

    /// Change a setting of the window itself.
    fn keep(&self, change: impl FnOnce(&mut config::Config)) {
        let mut cfg = self.b.s.cfg.lock().unwrap();
        change(&mut cfg);
        config::save(&cfg);
    }
}

/// A setting with a switch. Moves `y` below it; true when it was switched.
fn row(ui: &Ui, x: f32, y: &mut f32, w: f32, label: &str, hints: &[&str], on: bool) -> bool {
    let (c, p) = (c(), ui.painter());
    theme::text(p, x, *y + 15.0, label, BODY, R, c.text, w - 56.0);
    for (i, h) in hints.iter().enumerate() {
        theme::text(p, x, *y + 34.0 + i as f32 * 17.0, h, SMALL, R, c.muted, w - 56.0);
    }
    let clicked = theme::toggle(ui, x + w, *y + 3.0, label, on);
    *y += 38.0 + hints.len() as f32 * 17.0;
    clicked
}
