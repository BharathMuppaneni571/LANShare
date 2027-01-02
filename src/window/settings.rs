//! Settings, in two columns: what other devices may do, and how LAN Share runs on this computer.

use super::{icons::Icon, system, theme::{self, c, Kind, BODY, HEADLINE, R, S, SMALL}, Action, App, Dialog, Msg, PAD};
use crate::{config::{self, Theme}, SettingsReq};
use eframe::egui::{self, pos2, vec2, Id, Key, Rect, Sense, Ui};

impl App {
    pub fn draw_settings(&mut self, ui: &mut Ui, page: Rect) {
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let id = Id::unique("settings height"); // as long as its contents were the last time
            let height = ui.data(|d| d.get_temp(id)).unwrap_or(700.0);
            let (area, _) = ui.allocate_exact_size(vec2(page.width(), height), Sense::hover());
            let top = area.top() - if super::MAC { 0.0 } else { 32.0 };
            let x = area.left() + PAD;
            theme::text(ui.painter(), x, top + 66.0, "Settings", theme::TITLE, S, c().text, 400.0);
            let w = (area.width() - 3.0 * PAD) / 2.0;
            let (left, right) = (self.other_devices(ui, x, top + 100.0, w), self.this_computer(ui, x + w + PAD, top + 100.0, w));
            let needed = left.max(right) + 24.0 - area.top();
            if needed != height {
                ui.data_mut(|d| d.insert_temp(id, needed));
                ui.ctx().request_repaint();
            }
        });
    }

    fn set(&mut self, r: SettingsReq) {
        if let Err(e) = crate::change_settings(&self.b.s, r) { self.say(e) }
    }

    /// Who gets in, and what they may do here.
    fn other_devices(&mut self, ui: &mut Ui, x: f32, y: f32, w: f32) -> f32 {
        let (c, p) = (c(), ui.painter().clone());
        let cfg = self.b.s.cfg.lock().unwrap().clone();
        theme::text(&p, x, y + 14.0, "Who can connect", HEADLINE, S, c.text, w);
        let mut y = y + 32.0;
        let on = !cfg.pin.is_empty();
        let note = Rect::from_min_size(pos2(x, y), vec2(w, 62.0));
        let (bg, fg, title, sub) = if on { (c.ok_soft, c.ok, "PIN is on", "Other devices enter it once.") }
            else if cfg.approve { (c.ok_soft, c.ok, "Only devices you allow", "You can ask for a PIN as well.") }
            else { (c.warn_bg, c.warn, "No PIN set", "Anyone on your Wi-Fi can connect.") };
        theme::rect(&p, note, 12, bg, None);
        theme::text(&p, x + 16.0, y + 26.0, title, BODY, S, fg, w - 32.0);
        theme::text(&p, x + 16.0, y + 45.0, sub, SMALL, R, if fg == c.ok { c.text } else { fg }, w - 32.0);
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
        y += 50.0 + if self.pin.is_some() && !self.pin_error.is_empty() { 14.0 } else { 0.0 };
        if row(ui, x, &mut y, w, "Approve new devices", "A new phone waits until you allow it here", cfg.approve) {
            self.set(SettingsReq { approve: Some(!cfg.approve), ..Default::default() });
            if !cfg.approve { self.say("On. Devices connected now stay allowed.") }
        }
        if cfg.approve {
            let count = self.b.s.cfg.lock().unwrap().allowed.len();
            let label = if count == 1 { "1 allowed device".to_string() } else { format!("{count} allowed devices") };
            if theme::link(ui, x, y + 3.0, false, &label, c.accent_text).clicked() { self.dialog = Some(Dialog::Allowed) }
            y += 22.0;
        }

        y = section(&p, x, y, w, "What they can do here");
        let bin = if cfg!(windows) { "Your files go to the Recycle Bin. On the router's drive it is permanent." } else { "Your files go to the Trash. On the router's drive it is permanent." };
        if row(ui, x, &mut y, w, "Let them upload", "Into your shared folders and the router's drive", cfg.upload) { self.set(SettingsReq { upload: Some(!cfg.upload), ..Default::default() }) }
        if row(ui, x, &mut y, w, "Accept files sent to this computer", "Saved in Downloads, in the LAN Share folder", cfg.inbox) { self.set(SettingsReq { inbox: Some(!cfg.inbox), ..Default::default() }) }
        if row(ui, x, &mut y, w, "Let them delete", bin, cfg.delete) { self.set(SettingsReq { delete: Some(!cfg.delete), ..Default::default() }) }
        let screen = if cfg!(windows) { "While someone watches or downloads. The screen still turns off, except on some laptops on battery." } else { "While someone watches or downloads. The screen still turns off." };
        if row(ui, x, &mut y, w, "Keep this computer awake", screen, cfg.awake) { self.set(SettingsReq { awake: Some(!cfg.awake), ..Default::default() }) }
        y
    }

    fn this_computer(&mut self, ui: &mut Ui, x: f32, y: f32, w: f32) -> f32 {
        let (c, p) = (c(), ui.painter().clone());
        let (theme_now, quits, tv, updates) = { let cfg = self.b.s.cfg.lock().unwrap(); (cfg.theme, cfg.close_quits, cfg.tv, cfg.updates) };
        theme::text(&p, x, y + 14.0, "This computer", HEADLINE, S, c.text, w);
        let mut y = y + 32.0;
        let place = if super::MAC { "Runs quietly in the menu bar" } else { "Runs quietly next to the clock" };
        if row(ui, x, &mut y, w, "Start with the computer", place, self.autostart) {
            let (on, b) = (!self.autostart, self.b.clone());
            self.autostart = on;
            self.b.rt.spawn_blocking(move || if !config::set_autostart(on) {
                b.tell(Msg::Autostart(!on));
                b.tell(Msg::Toast("Couldn't change the startup setting".into()));
            });
        }
        theme::text(&p, x, y + 15.0, "When you close the window", BODY, R, c.text, w);
        if let Some(i) = theme::segmented(ui, Rect::from_min_size(pos2(x, y + 28.0), vec2(w, 34.0)), "When you close the window", &["Keep sharing", "Quit"], usize::from(quits)) { self.keep(|cfg| cfg.close_quits = i == 1) }
        y += 74.0;
        theme::text(&p, x, y + 15.0, "Appearance", BODY, R, c.text, w);
        const THEMES: [Theme; 3] = [Theme::System, Theme::Light, Theme::Dark];
        let now = THEMES.iter().position(|t| *t == theme_now).unwrap_or(0);
        if let Some(i) = theme::segmented(ui, Rect::from_min_size(pos2(x, y + 28.0), vec2(w, 34.0)), "Appearance", &["System", "Light", "Dark"], now) { self.keep(|cfg| cfg.theme = THEMES[i]) }
        y += 74.0;

        y = section(&p, x, y, w, "Videos and TV");
        if row(ui, x, &mut y, w, "Watch on TV", "Smart TVs on your Wi-Fi find shared videos, music and photos. They aren't asked for the PIN.", tv) {
            self.set(SettingsReq { tv: Some(!tv), ..Default::default() });
            if !tv { self.say("On. Look for this computer in your TV's media or source list.") }
        }
        if self.ffmpeg {
            theme::icon(&p, Rect::from_min_size(pos2(x, y + 2.0), vec2(17.0, 17.0)), Icon::Check, c.ok);
            theme::text(&p, x + 24.0, y + 15.0, "FFmpeg found. All videos play.", SMALL, R, c.muted, w - 24.0);
            y += 30.0;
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
            y = code.bottom() + 14.0;
        }

        y = section(&p, x, y, w, concat!("LAN Share ", env!("CARGO_PKG_VERSION")));
        if row(ui, x, &mut y, w, "Look for new versions", "Asks GitHub once a day", updates) { self.keep(|cfg| cfg.updates = !updates) }
        y = self.version(ui, x, y, w);
        let (quit, at) = theme::button_at(ui, x, y, false, "Quit LAN Share", None, Kind::Plain);
        if quit.clicked() {
            self.dialog = Some(Dialog::Confirm { title: "Quit LAN Share?".into(), body: "Other devices lose access until you start it again.".into(), yes: "Quit", action: Action::Quit });
        }
        if theme::link(ui, at.right() + 18.0, y + 20.5, false, "breysonlabs.in", c.accent_text).clicked() { system::open("https://breysonlabs.in/".as_ref()); }
        y + 32.0
    }

    /// Whether there's a newer version, and what to do about it. Returns where the next thing goes.
    fn version(&mut self, ui: &mut Ui, x: f32, y: f32, w: f32) -> f32 {
        use crate::update::{State, INSTALLS};
        let (c, p) = (c(), ui.painter().clone());
        let state = self.b.s.updates.state();
        let (line, color, button, kind) = match &state {
            State::Unknown => (String::new(), c.muted, "Check now", Kind::Plain),
            State::Checking => ("Looking…".to_string(), c.muted, "", Kind::Plain),
            State::Newest => {
                theme::icon(&p, Rect::from_min_size(pos2(x, y + 2.0), vec2(17.0, 17.0)), Icon::Check, c.ok);
                theme::text(&p, x + 24.0, y + 15.0, "This is the newest version.", SMALL, R, c.muted, w - 120.0);
                if theme::link(ui, x + w, y + 15.0, true, "Check again", c.accent_text).clicked() { self.update_clicked(ui.ctx()) }
                return y + 36.0;
            }
            State::Available(r) => (format!("Version {} is available.", r.version), c.accent_text, if INSTALLS { "Update" } else { "Open the download page" }, Kind::Primary),
            State::Downloading(r, part) => (format!("Downloading version {} · {}%", r.version, (part * 100.0) as u32), c.accent_text, "", Kind::Plain),
            State::Installing(r) => (format!("Version {} is in the Mac's installer.", r.version), c.accent_text, "", Kind::Plain),
            State::Ready(_) => ("Restarts when no device is busy.".to_string(), c.ok, "Restart now", Kind::Primary),
            State::Failed(why, r) => (why.clone(), c.err, if r.is_some() { "Try again" } else { "Check again" }, Kind::Plain),
        };
        let mut y = y;
        if !line.is_empty() {
            let g = theme::layout(&p, &line, 13.0, R, color, w, 2);
            let h = g.size().y;
            p.galley(pos2(x, y), g, color);
            y += h + 10.0;
        }
        if let State::Downloading(_, part) = state {
            let bar = Rect::from_min_size(pos2(x, y), vec2(w, 4.0));
            theme::rect(&p, bar, 2, c.strong, None);
            theme::rect(&p, bar.with_max_x(bar.left() + w * part), 2, c.accent, None);
            y += 18.0;
        }
        if button.is_empty() { return y }
        if theme::button_at(ui, x, y, false, button, None, kind).0.clicked() { self.update_clicked(ui.ctx()) }
        y + 42.0
    }

    /// Change a setting of the window itself.
    fn keep(&self, change: impl FnOnce(&mut config::Config)) {
        let mut cfg = self.b.s.cfg.lock().unwrap();
        change(&mut cfg);
        config::save(&cfg);
    }
}

/// The line above a group of settings, and its title.
fn section(p: &egui::Painter, x: f32, y: f32, w: f32, title: &str) -> f32 {
    theme::hairline(p, x, y + 4.0, w);
    theme::text(p, x, y + 36.0, title, HEADLINE, S, c().text, w);
    y + 54.0
}

/// A setting with a switch. Moves `y` below it; true when it was switched.
fn row(ui: &Ui, x: f32, y: &mut f32, w: f32, label: &str, hint: &str, on: bool) -> bool {
    let (c, p) = (c(), ui.painter());
    theme::text(p, x, *y + 15.0, label, BODY, R, c.text, w - 56.0);
    let g = theme::layout(p, hint, SMALL, R, c.muted, w - 56.0, 4);
    let h = g.size().y;
    p.galley(pos2(x, *y + 22.0), g, c.muted);
    let clicked = theme::toggle(ui, x + w, *y + 3.0, label, on);
    *y += 39.0 + h;
    clicked
}
