//! The app window on the computer that runs LAN Share, drawn with egui like CopyThat. Phones keep using the web page.
//! Closing the window leaves LAN Share running next to the clock, unless the user chose otherwise in Settings.

mod backend;
mod clipboard;
mod files;
mod home;
mod icons;
mod settings;
mod system;
mod theme;
mod tray;

use crate::{config::Theme, St};
use axum::http::StatusCode;
use backend::Backend;
use eframe::egui::{self, pos2, vec2, Color32, ColorImage, CursorIcon, Id, Key, Pos2, Rect, ResizeDirection, Sense, TextureHandle, TextureOptions, Ui, UiBuilder, UserAttentionType, ViewportCommand};
use icons::Icon;
use std::{collections::HashMap, path::PathBuf, sync::{atomic::Ordering, mpsc::{channel, Receiver}}, time::{Duration, Instant}};
use theme::{c, Kind, BODY, HEADLINE, LABEL, R, S, SMALL};

const SIDEBAR: f32 = 216.0;
const PAD: f32 = 28.0;
const SIZE: [f32; 2] = [1040.0, 700.0];
/// macOS keeps its own buttons at the top left; elsewhere the window draws them at the top right.
const MAC: bool = cfg!(target_os = "macos");

enum Msg {
    Show,
    Tray(tray::Command),
    Toast(String),
    SendEnded(String), // Home shows it on the device itself
    Listed(u64, Result<Vec<crate::Entry>, StatusCode>),
    Relist,
    Picture(String, Option<ColorImage>),
    Details(String, String),
    Picked(Pick, Vec<PathBuf>),
    ServerStopped(String),
    Started { autostart: bool, ffmpeg: bool, dark: bool },
    Autostart(bool),
}

/// What the files or folders picked in the system's dialog are for.
enum Pick {
    Share,
    Send(u64, String),
    Add(String, String), // share, folder in it
}

enum Dialog {
    Confirm { title: String, body: String, yes: &'static str, action: Action },
    ChooseDevice(Vec<PathBuf>),
    Allowed, // the devices that were let in
}

#[derive(Clone)]
enum Action {
    Delete(String, String), // share, path
    ClearNotes,
    Quit,
    Update(crate::update::Release),
}

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Home,
    Files,
    Clipboard,
    Settings,
}
const SCREENS: [(Screen, Icon, &str); 4] = [
    (Screen::Home, Icon::Home, "Home"), (Screen::Files, Icon::Folder, "Files"), (Screen::Clipboard, Icon::Clipboard, "Clipboard"), (Screen::Settings, Icon::Gear, "Settings"),
];

struct App {
    b: Backend,
    rx: Receiver<Msg>,
    tray: Option<tray::Tray>,
    screen: Screen,
    since: f64, // when this screen was opened
    visible: bool,
    drawn: u32, // frames so far; eframe shows the window after the first one, whatever was asked
    files: files::Files,
    note: String,
    notes_seen: u64,
    pin: Option<String>, // being typed
    pin_error: &'static str,
    toast: Option<Toast>,
    dialog: Option<Dialog>,
    dialog_since: Option<Instant>,
    pictures: Pictures,
    qr: Option<(String, TextureHandle)>,
    dragged: Vec<PathBuf>, // files held over the window
    drag_at: Option<Pos2>,
    recent: Option<(Instant, Vec<crate::Received>)>, // the list on Home; looking whether the files still exist takes the disk
    received: Option<crate::Received>, // the last one seen, to notice new ones
    autostart: bool,
    ffmpeg: bool,
    system_dark: bool, // Linux only
    stopped: Option<String>, // why the server isn't running
    waiting: usize, // devices that were waiting for a yes when last looked
}

struct Toast {
    text: String,
    at: Instant,
    undo: Option<PathBuf>, // share this folder again
}

/// Pictures by file, made on first use. None while one is being made or when there is none.
#[derive(Default)]
struct Pictures {
    all: HashMap<String, (Option<Picture>, u64)>, // with when it was last shown, in asks
    asks: u64,
}

#[derive(Clone)]
struct Picture {
    tex: TextureHandle,
    since: Instant,
}

impl Pictures {
    /// The picture for `key`, calling `make` the first time.
    fn get(&mut self, key: &str, make: impl FnOnce(String)) -> Option<Picture> {
        self.asks += 1;
        if let Some((pic, used)) = self.all.get_mut(key) {
            *used = self.asks;
            return pic.clone();
        }
        if self.all.len() > 800 {
            // forget the half that hasn't been on screen for longest
            let mut used: Vec<u64> = self.all.values().map(|v| v.1).collect();
            let (_, middle, _) = used.select_nth_unstable(400);
            let middle = *middle;
            self.all.retain(|_, v| v.1 > middle);
        }
        self.all.insert(key.to_string(), (None, self.asks));
        make(key.to_string());
        None
    }
}

pub fn has_screen() -> bool {
    !cfg!(target_os = "linux") || ["DISPLAY", "WAYLAND_DISPLAY"].iter().any(|v| std::env::var_os(v).is_some_and(|s| !s.is_empty()))
}

/// Runs on the main thread until LAN Share quits; the server runs on `rt`. An error means no window could be made.
pub fn run(s: St, rt: tokio::runtime::Handle, hidden: bool, updated: bool) -> Result<(), String> {
    let (tx, rx) = channel();
    let server = {
        let (s, tx) = (s.clone(), tx.clone());
        rt.spawn(async move {
            if let Err(e) = crate::serve(s.clone()).await {
                eprintln!("{e}");
                let _ = tx.send(Msg::ServerStopped(e));
                s.changed();
            }
        })
    };
    crate::update::watch(s.clone());
    let icon = image::load_from_memory(include_bytes!("../icon-192.png")).map(|i| i.into_rgba8()).expect("own icon");
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("LAN Share").with_app_id("lanshare")
        .with_inner_size(SIZE).with_min_inner_size([860.0, 600.0])
        .with_icon(egui::IconData { width: icon.width(), height: icon.height(), rgba: icon.into_raw() });
    viewport = if MAC {
        viewport.with_fullsize_content_view(true).with_titlebar_shown(false).with_title_shown(false)
    } else {
        viewport.with_decorations(false)
    };
    if hidden && cfg!(windows) {
        viewport = viewport.with_position([-32000.0, -32000.0]).with_active(false); // eframe shows it for one frame
    }
    let options = eframe::NativeOptions { viewport, centered: !hidden, ..Default::default() };
    let result = eframe::run_native("LAN Share", options, Box::new(move |cc| Ok(Box::new(App::new(cc, s, rt, tx, rx, hidden, updated)))));
    if result.is_ok() { server.abort() }
    result.map_err(|e| e.to_string())
}

impl App {
    fn new(cc: &eframe::CreationContext, s: St, rt: tokio::runtime::Handle, tx: std::sync::mpsc::Sender<Msg>, rx: Receiver<Msg>, hidden: bool, updated: bool) -> Self {
        let ctx = cc.egui_ctx.clone();
        theme::install_fonts(&ctx);
        let b = Backend::new(s, rt, ctx.clone(), tx);
        let redraw = ctx.clone();
        let _ = b.s.on_change.set(Box::new(move || redraw.request_repaint()));
        let show = b.clone();
        let _ = b.s.on_show.set(Box::new(move || show.tell(Msg::Show)));
        let menu = b.clone();
        let tray = tray::Tray::new(move |c| menu.tell(Msg::Tray(c))).inspect_err(|e| eprintln!("No tray icon ({e})")).ok();

        // asking the system takes a moment, so not before the first frame
        let ask = b.clone();
        std::thread::spawn(move || {
            theme::set_calm(system::reduces_motion());
            let started = Msg::Started { autostart: crate::config::autostart_enabled(), ffmpeg: crate::media::available(), dark: system::prefers_dark() };
            let mut before = received_before();
            let mut list = ask.s.received.lock().unwrap();
            list.extend(before.drain(..));
            drop(list);
            ask.tell(started);
        });
        let mut app = Self {
            b, rx, tray, screen: Screen::Home, since: f64::NEG_INFINITY, visible: !hidden, drawn: 0, files: Default::default(),
            note: String::new(), notes_seen: 0, pin: None, pin_error: "", toast: None, dialog: None, dialog_since: None, recent: None, pictures: Default::default(), qr: None,
            dragged: vec![], drag_at: None, received: None, autostart: false, ffmpeg: true, system_dark: false, stopped: None, waiting: 0,
        };
        if updated { app.say(concat!("LAN Share is now version ", env!("CARGO_PKG_VERSION"))) }
        app
    }

    fn handle(&mut self, ctx: &egui::Context, m: Msg) {
        match m {
            Msg::Show | Msg::Tray(tray::Command::Open) => self.show(ctx),
            Msg::Tray(tray::Command::CopyAddress) => ctx.copy_text(self.b.s.url()),
            Msg::Tray(tray::Command::Quit) => self.quit(),
            Msg::Toast(t) => self.say(t),
            Msg::SendEnded(t) => if self.screen != Screen::Home { self.say(t) },
            Msg::Listed(seq, r) => self.files.listed(seq, r),
            Msg::Relist => self.files.load(&self.b),
            Msg::Picture(key, pic) => {
                let pic = pic.map(|p| Picture { tex: ctx.load_texture(&key, p, TextureOptions { mipmap_mode: None, ..TextureOptions::LINEAR }), since: Instant::now() });
                if let Some(slot) = self.pictures.all.get_mut(&key) { slot.0 = pic } // or it was forgotten meanwhile
            }
            Msg::Details(key, text) => { self.files.details.insert(key, text); }
            Msg::Picked(what, paths) => match what {
                Pick::Share => self.share(&paths),
                Pick::Send(to, name) => self.b.send(to, name, paths),
                Pick::Add(share, dir) => self.b.add(share, dir, paths),
            },
            Msg::ServerStopped(e) => self.stopped = Some(e),
            Msg::Started { autostart, ffmpeg, dark } => (self.autostart, self.ffmpeg, self.system_dark) = (autostart, ffmpeg, dark),
            Msg::Autostart(on) => self.autostart = on,
        }
    }

    fn say(&mut self, text: impl Into<String>) {
        self.toast = Some(Toast { text: text.into(), at: Instant::now(), undo: None });
    }

    fn open(&mut self, ctx: &egui::Context, screen: Screen) {
        if self.screen != screen {
            (self.screen, self.since) = (screen, ctx.input(|i| i.time));
        }
    }

    fn show(&mut self, ctx: &egui::Context) {
        if !self.visible && cfg!(windows) {
            // a window started next to the clock waits off the screen
            if let Some(m) = ctx.input(|i| i.viewport().monitor_size).filter(|_| ctx.input(|i| i.viewport().outer_rect).is_none_or(|r| r.min.x < -10000.0)) {
                ctx.send_viewport_cmd(ViewportCommand::OuterPosition(((m - vec2(SIZE[0], SIZE[1])) / 2.0).max(vec2(0.0, 0.0)).to_pos2()));
            }
        }
        self.visible = true;
        #[cfg(target_os = "macos")]
        system::show_app();
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        ctx.request_repaint();
    }

    fn hide(&mut self, ctx: &egui::Context) {
        if self.tray.is_none() {
            return ctx.send_viewport_cmd(ViewportCommand::Minimized(true)); // no other way back to it
        }
        self.visible = false;
        #[cfg(target_os = "macos")]
        system::hide_app();
        #[cfg(not(target_os = "macos"))]
        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
    }

    fn quit(&mut self) {
        self.tray = None; // takes the icon off the screen; Windows would leave it there until the pointer passes
        std::process::exit(0);
    }

    fn act(&mut self, a: Action) {
        match a {
            Action::Delete(share, path) => {
                self.files.viewer = None;
                self.b.delete(share, path);
            }
            Action::ClearNotes => crate::forget_texts(&self.b.s),
            Action::Quit => self.quit(),
            Action::Update(r) => crate::update::install(&self.b.s, r),
        }
    }

    /// The system's own dialog for files or folders.
    fn pick(&self, frame: &eframe::Frame, what: Pick) {
        let dialog = rfd::AsyncFileDialog::new().set_parent(frame);
        let b = self.b.clone();
        let paths = |v: Option<Vec<rfd::FileHandle>>| v.unwrap_or_default().iter().map(|f| f.path().to_path_buf()).collect::<Vec<_>>();
        // the dialog is made here, on the main thread, and waited for elsewhere
        match what {
            Pick::Share => {
                let f = dialog.set_title("Choose folders to share").pick_folders();
                self.b.rt.spawn(async move { b.tell(Msg::Picked(what, paths(f.await))) });
            }
            _ => {
                let f = dialog.set_title("Choose files").pick_files();
                self.b.rt.spawn(async move { b.tell(Msg::Picked(what, paths(f.await))) });
            }
        }
    }

    fn share(&mut self, folders: &[PathBuf]) {
        let mut added = vec![];
        for f in folders {
            match self.b.s.add_disk(f.clone()) {
                Ok(d) => added.push(d.name),
                Err(e) => return self.say(format!("Can't share {}: {e}", f.display())),
            }
        }
        if !added.is_empty() {
            self.b.s.save_folders();
            self.say(format!("Now sharing {}", added.join(", ")));
        }
    }

    fn stop_sharing(&mut self, id: u64) {
        let Some(d) = self.b.s.disk(id) else { return };
        self.b.s.remove_disk(id);
        if self.files.place.as_ref().is_some_and(|p| p.id == format!("d{id}")) { self.files.place = None }
        self.toast = Some(Toast { text: format!("Stopped sharing {}", d.name), at: Instant::now(), undo: Some(d.path) });
    }

    /// Other devices, without this computer.
    fn devices(&self) -> Vec<(u64, String, bool)> {
        let me = self.b.s.window.load(Ordering::Relaxed);
        self.b.s.devices.lock().unwrap().iter().filter(|(id, d)| **id != me && !d.hidden).map(|(id, d)| (*id, d.name.clone(), d.kind == "phone")).collect()
    }

    fn unread(&self) -> usize {
        let me = crate::computer_name();
        self.b.s.texts.lock().unwrap().iter().filter(|t| t.id > self.notes_seen && t.from != me).count()
    }

    /// Files dropped on the window: on a device they're sent, in a folder they're added, and folders are shared.
    fn dropped(&mut self, paths: Vec<PathBuf>, target: Option<(u64, String)>) {
        if let Some((id, name)) = target {
            return self.b.send(id, name, paths);
        }
        if self.screen == Screen::Files {
            if let Some(p) = self.files.place.clone().filter(|p| p.kind != "device") {
                return self.b.add(p.id, p.path, paths);
            }
        }
        if paths.iter().all(|p| p.is_dir()) {
            return self.share(&paths);
        }
        self.dialog = Some(Dialog::ChooseDevice(paths));
    }

    // ---- drawing ----

    fn sidebar(&mut self, ui: &mut Ui, full: Rect) {
        let (c, p) = (c(), ui.painter().clone());
        let side = full.with_max_x(full.left() + SIDEBAR);
        p.rect_filled(side, 0.0, c.card);
        p.vline(side.right(), side.y_range(), egui::Stroke::new(1.0, c.border));
        let top = side.top() + if MAC { 24.0 } else { 0.0 };
        let logo = Rect::from_min_size(pos2(side.left() + 20.0, top + 20.0), vec2(34.0, 34.0));
        theme::rect(&p, logo, 10, theme::LOGO, None);
        theme::icon(&p, logo.shrink(7.0), Icon::Wifi, Color32::WHITE);
        theme::text(&p, logo.right() + 10.0, top + 42.5, "LAN Share", 15.5, S, c.text, 120.0);

        let row = |i: f32| Rect::from_min_size(pos2(side.left() + 12.0, top + 82.0 + i * 42.0), vec2(SIDEBAR - 24.0, 36.0));
        let picked = SCREENS.iter().position(|s| s.0 == self.screen).unwrap_or(0);
        theme::rect(&p, row(theme::nav_position(ui.ctx(), picked)), 11, if c.dark { c.hover } else { c.surface }, (!c.dark).then_some(c.border));
        let (unread, waiting) = (self.unread(), crate::access::waiting(&self.b.s).len());
        for (i, (screen, icon, label)) in SCREENS.into_iter().enumerate() {
            let (r, on) = (row(i as f32), i == picked);
            let resp = theme::click(ui, r, Id::unique(("nav", i)), label, 11);
            theme::icon(&p, Rect::from_min_size(r.min + vec2(12.0, 9.0), vec2(18.0, 18.0)), icon, if on { c.accent_text } else if resp.hovered() { c.text } else { c.muted });
            theme::text(&p, r.left() + 40.0, r.top() + 23.0, label, BODY, if on { S } else { R }, c.text, 100.0);
            let count = match screen { Screen::Clipboard => unread, Screen::Home => waiting, _ => 0 };
            if count > 0 && !on {
                let label = count.min(99).to_string();
                let w = (theme::width(&p, &label, 11.5, S) + 11.0).max(20.0);
                let badge = Rect::from_min_size(pos2(r.right() - 12.0 - w, r.top() + 9.0), vec2(w, 18.0));
                theme::rect(&p, badge, 9, c.accent, None);
                theme::text_center(&p, badge.center().x, badge.top() + 13.0, &label, 11.5, S, c.on_accent, w);
            }
            if resp.clicked() {
                if screen == Screen::Files && on { self.files.go(&self.b, None) } // again: back to all shares
                self.open(ui.ctx(), screen);
            }
        }

        self.update_pill(ui, Rect::from_min_size(pos2(side.left() + 12.0, side.bottom() - 124.0), vec2(SIDEBAR - 24.0, 40.0)));

        let (dot, title, sub) = if self.stopped.is_some() {
            (c.err, "Not sharing", String::new())
        } else if let Some(a) = self.address() {
            (c.ok, "Sharing on this Wi-Fi", a)
        } else {
            (c.warn, "No network", "Join a Wi-Fi to share".into())
        };
        let (x, y) = (side.left() + 30.0, side.bottom());
        p.circle_filled(pos2(x, y - 50.0), 4.0, dot);
        theme::text(&p, x + 14.0, y - 46.0, title, 13.0, S, c.text, 160.0);
        theme::text(&p, x + 14.0, y - 27.0, &sub, SMALL, R, c.muted, 160.0);
    }

    /// A new version, above the line that says whether LAN Share is sharing.
    fn update_pill(&mut self, ui: &Ui, r: Rect) {
        use crate::update::State;
        let (c, p) = (c(), ui.painter());
        let (label, part) = match self.b.s.updates.state() {
            State::Available(_) => ("Update available".to_string(), None),
            State::Downloading(_, part) => ("Updating…".to_string(), Some(part)),
            State::Installing(_) => ("Finish the installer".to_string(), None),
            State::Ready(_) => ("Restarting soon".to_string(), None),
            State::Failed(_, Some(_)) => ("Update didn't work".to_string(), None), // why is in Settings
            _ => return,
        };
        let resp = theme::click(ui, r, Id::unique("update"), &label, 12);
        theme::rect(p, r, 12, c.soft, None);
        if let Some(part) = part { theme::rect(&p.with_clip_rect(r.with_max_x(r.left() + r.width() * part)), r, 12, c.accent.gamma_multiply(0.18), None) }
        theme::icon(p, Rect::from_min_size(r.min + vec2(12.0, 11.0), vec2(18.0, 18.0)), Icon::Refresh, c.accent_text);
        theme::text(p, r.left() + 40.0, r.top() + 25.0, &label, LABEL, S, c.accent_text, r.width() - 52.0);
        if resp.clicked() {
            if let State::Failed(..) = self.b.s.updates.state() { self.open(ui.ctx(), Screen::Settings) } else { self.update_clicked(ui.ctx()) }
        }
    }

    /// From the sidebar or Settings.
    fn update_clicked(&mut self, ctx: &egui::Context) {
        use crate::update::{State, INSTALLS, RELEASE_PAGE};
        match self.b.s.updates.state() {
            State::Available(r) | State::Failed(_, Some(r)) if INSTALLS => {
                let how = if MAC { "The Mac's installer opens when it's downloaded. LAN Share restarts by itself once you've gone through it." } else { "LAN Share downloads it and restarts by itself. Phones reconnect on their own." };
                self.dialog = Some(Dialog::Confirm { title: format!("Update to {}?", r.version), body: how.into(), yes: "Update", action: Action::Update(r) });
            }
            State::Available(_) => { system::open(RELEASE_PAGE.as_ref()); }
            State::Ready(_) => self.start_new_version(ctx),
            State::Downloading(..) | State::Installing(_) | State::Checking => self.open(ctx, Screen::Settings),
            _ => {
                let s = self.b.s.clone();
                std::thread::spawn(move || crate::update::look(&s, true));
            }
        }
    }

    fn start_new_version(&mut self, _: &egui::Context) {
        if crate::update::start_again(!self.visible) { self.quit() }
        self.say("Couldn't start the new version. Quit LAN Share and open it again.");
    }

    /// "192.168.0.103:8080", or None without a network.
    fn address(&self) -> Option<String> {
        let url = self.b.s.url();
        url.strip_prefix("http://").filter(|a| !a.starts_with('<')).map(str::to_string)
    }

    /// The strip at the top moves the window; outside macOS the window buttons and edges are drawn here too.
    fn frame_controls(&mut self, ui: &mut Ui, full: Rect) {
        let ctx = ui.ctx().clone();
        let strip = ui.interact(full.with_max_y(full.top() + 40.0), Id::unique("title bar"), Sense::click_and_drag());
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        if strip.double_clicked() {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
        } else if strip.drag_started_by(egui::PointerButton::Primary) {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if MAC {
            return;
        }
        if !maximized {
            use ResizeDirection::*;
            const E: f32 = 5.0;
            let m = full.shrink(E);
            for (dir, r, cursor) in [
                (North, Rect::from_x_y_ranges(m.x_range(), full.top()..=m.top()), CursorIcon::ResizeNorth),
                (South, Rect::from_x_y_ranges(m.x_range(), m.bottom()..=full.bottom()), CursorIcon::ResizeSouth),
                (West, Rect::from_x_y_ranges(full.left()..=m.left(), m.y_range()), CursorIcon::ResizeWest),
                (East, Rect::from_x_y_ranges(m.right()..=full.right(), m.y_range()), CursorIcon::ResizeEast),
                (NorthWest, Rect::from_min_max(full.min, m.min), CursorIcon::ResizeNorthWest),
                (SouthEast, Rect::from_min_max(m.max, full.max), CursorIcon::ResizeSouthEast),
                (NorthEast, Rect::from_min_max(pos2(m.right(), full.top()), pos2(full.right(), m.top())), CursorIcon::ResizeNorthEast),
                (SouthWest, Rect::from_min_max(pos2(full.left(), m.bottom()), pos2(m.left(), full.bottom())), CursorIcon::ResizeSouthWest),
            ] {
                let resp = ui.interact(r, Id::unique(("edge", dir as u8)), Sense::drag()).on_hover_cursor(cursor);
                if resp.drag_started_by(egui::PointerButton::Primary) { ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir)) }
            }
        }
        let c = c();
        for (i, label) in ["Close", if maximized { "Restore" } else { "Maximize" }, "Minimize"].into_iter().enumerate() {
            let r = Rect::from_min_size(pos2(full.right() - 46.0 * (i + 1) as f32, full.top()), vec2(46.0, 32.0));
            let resp = ui.interact(r, Id::unique(("caption", i)), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
            let close = i == 0 && resp.hovered();
            if resp.hovered() { ui.painter().rect_filled(r, 0.0, if close { Color32::from_rgb(0xC4, 0x2B, 0x1C) } else { c.hover }); }
            let line = egui::Stroke::new(1.0, if close { Color32::WHITE } else { c.text });
            let (p, m) = (ui.painter(), r.center());
            match i {
                0 => {
                    p.line_segment([m - vec2(5.0, 5.0), m + vec2(5.0, 5.0)], line);
                    p.line_segment([m + vec2(-5.0, 5.0), m + vec2(5.0, -5.0)], line);
                }
                1 if maximized => {
                    p.rect_stroke(Rect::from_center_size(m + vec2(-1.0, 1.0), vec2(8.0, 8.0)), 0.0, line, egui::StrokeKind::Inside);
                    p.line([pos2(m.x - 2.5, m.y - 5.0), pos2(m.x + 5.0, m.y - 5.0), pos2(m.x + 5.0, m.y + 2.5)].to_vec(), line);
                }
                1 => { p.rect_stroke(Rect::from_center_size(m, vec2(10.0, 10.0)), 0.0, line, egui::StrokeKind::Inside); }
                _ => { p.hline(m.x - 5.0..=m.x + 5.0, m.y, line); }
            }
            if resp.clicked() {
                ctx.send_viewport_cmd(match i { 0 => ViewportCommand::Close, 1 => ViewportCommand::Maximized(!maximized), _ => ViewportCommand::Minimized(true) });
            }
        }
        if cfg!(target_os = "linux") && !maximized {
            ui.painter().rect_stroke(full, 0.0, egui::Stroke::new(1.0, c.strong), egui::StrokeKind::Inside); // no system shadow there
        }
    }

    fn draw_toast(&mut self, ui: &mut Ui, full: Rect) {
        let Some(t) = &self.toast else { return };
        let stay = Duration::from_millis(if t.undo.is_some() { 7000 } else { 3500 });
        let Some(left) = stay.checked_sub(t.at.elapsed()) else { return self.toast = None };
        ui.ctx().request_repaint_after(left.saturating_sub(Duration::from_millis(180)));
        let c = c();
        // it rises into place, and fades away at the end
        let shown = theme::ramp(ui.ctx(), t.at, 0.25);
        let gone = (left.as_secs_f32() / 0.18).min(1.0);
        if gone < 1.0 { ui.ctx().request_repaint() }
        let mid = (full.left() + SIDEBAR + full.right()) / 2.0;
        let (text, undo) = (t.text.clone(), t.undo.clone());
        let g = theme::layout(ui.painter(), &text, LABEL, R, c.on_ink, 460.0, 2);
        let size = g.size() + vec2(36.0 + if undo.is_some() { 64.0 } else { 0.0 }, 22.0);
        let r = Rect::from_min_size(pos2(mid - size.x / 2.0, full.bottom() - 24.0 - size.y + (1.0 - shown) * 14.0), size);
        // the area is no larger than the toast, or it would swallow clicks beside it
        egui::Area::new(Id::unique("toast")).order(egui::Order::Tooltip).fixed_pos(r.min).constrain(false).show(ui.ctx(), |ui| {
            ui.multiply_opacity(shown * gone);
            ui.painter().add(theme::shadow().as_shape(r, 18));
            theme::rect(ui.painter(), r, 18, c.ink, None);
            ui.painter().galley(r.min + vec2(18.0, 11.0), g, c.on_ink);
            if let Some(path) = undo {
                let u = Rect::from_min_max(pos2(r.right() - 66.0, r.top() + 4.0), r.max - vec2(6.0, 4.0));
                if theme::click(ui, u, Id::unique("undo"), "Undo", 12).clicked() {
                    self.toast = None;
                    self.share(&[path]);
                } else {
                    theme::text_center(ui.painter(), u.center().x, u.center().y + 4.5, "Undo", LABEL, S, if c.dark { theme::LOGO } else { Color32::from_rgb(0xA5, 0xA6, 0xFA) }, 60.0);
                }
            }
            ui.allocate_rect(r, Sense::hover());
        });
    }

    fn draw_dialog(&mut self, ui: &mut Ui) {
        let Some(d) = self.dialog.take() else { return self.dialog_since = None };
        let shown = theme::ramp(ui.ctx(), *self.dialog_since.get_or_insert_with(Instant::now), 0.2);
        let c = c();
        let mut keep = true;
        let mut chosen = None;
        let frame = egui::Frame::new().fill(c.surface).stroke(egui::Stroke::new(1.0, c.strong)).corner_radius(18).shadow(theme::shadow());
        let scrim = Color32::from_black_alpha(if c.dark { 130 } else { 70 }).gamma_multiply(shown);
        let modal = egui::Modal::new(Id::unique("dialog")).frame(frame).backdrop_color(scrim).show(ui.ctx(), |ui| { ui.multiply_opacity(shown); match &d {
            Dialog::Confirm { title, body, yes, action } => {
                let text = theme::layout(ui.painter(), body, 13.0, R, c.muted, 352.0, 6);
                let (r, _) = ui.allocate_exact_size(vec2(400.0, text.size().y + 126.0), Sense::hover());
                theme::text(ui.painter(), r.left() + 24.0, r.top() + 37.0, title, HEADLINE, S, c.text, 352.0);
                ui.painter().galley(r.min + vec2(24.0, 50.0), text, c.muted);
                let (go, at) = theme::button_at(ui, r.right() - 20.0, r.bottom() - 52.0, true, yes, None, if matches!(action, Action::Quit | Action::Update(_)) { Kind::Primary } else { Kind::Danger });
                let (no, _) = theme::button_at(ui, at.left() - 8.0, r.bottom() - 52.0, true, "Cancel", None, Kind::Plain);
                let yes = go.clicked() || !no.has_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
                if yes { chosen = Some(action.clone()) }
                keep = !yes && !no.clicked();
            }
            Dialog::ChooseDevice(paths) => {
                let devices = self.devices();
                let rows = devices.len().clamp(1, 6) as f32;
                let (r, _) = ui.allocate_exact_size(vec2(380.0, 74.0 + rows * 58.0), Sense::hover());
                let what = if paths.len() == 1 { backend::file_name(&paths[0]) } else { backend::count_of(paths.len(), "file") };
                theme::text(ui.painter(), r.left() + 24.0, r.top() + 37.0, &format!("Send {what} to"), HEADLINE, S, c.text, 290.0);
                if theme::icon_button(ui, pos2(r.right() - 32.0, r.top() + 32.0), Icon::Close, "Close").clicked() { keep = false }
                if devices.is_empty() {
                    let g = theme::layout(ui.painter(), "No other device is connected. Scan the code on Home with a phone, and it shows up here.", 13.0, R, c.muted, 332.0, 3);
                    ui.painter().galley(r.min + vec2(24.0, 60.0), g, c.muted);
                }
                for (i, (id, name, phone)) in devices.iter().take(6).enumerate() {
                    let row = Rect::from_min_size(pos2(r.left() + 12.0, r.top() + 60.0 + i as f32 * 58.0), vec2(356.0, 54.0));
                    let resp = theme::click(ui, row, Id::unique(("to", id)), name, 12);
                    if resp.hovered() { theme::rect(ui.painter(), row, 12, c.hover, None) }
                    theme::tile(ui.painter(), Rect::from_min_size(row.min + vec2(12.0, 8.0), vec2(38.0, 38.0)), if *phone { Icon::Phone } else { Icon::Laptop }, true);
                    theme::text(ui.painter(), row.left() + 62.0, row.center().y + 5.0, name, BODY, S, c.text, 240.0);
                    theme::icon(ui.painter(), Rect::from_center_size(pos2(row.right() - 24.0, row.center().y), vec2(17.0, 17.0)), Icon::Send, c.accent_text);
                    if resp.clicked() {
                        self.b.send(*id, name.clone(), paths.clone());
                        keep = false;
                    }
                }
            }
            Dialog::Allowed => {
                let all = self.b.s.cfg.lock().unwrap().allowed.clone();
                let shown = all.len().clamp(1, 6) as f32;
                let (r, _) = ui.allocate_exact_size(vec2(400.0, 96.0 + shown * 54.0), Sense::hover());
                theme::text(ui.painter(), r.left() + 24.0, r.top() + 37.0, "Allowed devices", HEADLINE, S, c.text, 290.0);
                theme::text(ui.painter(), r.left() + 24.0, r.top() + 57.0, "A removed device has to ask again.", SMALL, R, c.muted, 330.0);
                if theme::icon_button(ui, pos2(r.right() - 32.0, r.top() + 32.0), Icon::Close, "Close").clicked() { keep = false }
                if all.is_empty() { theme::text(ui.painter(), r.left() + 24.0, r.top() + 104.0, "No device has been allowed yet.", 13.0, R, c.muted, 330.0); }
                let list = Rect::from_min_size(pos2(r.left() + 12.0, r.top() + 74.0), vec2(376.0, shown * 54.0));
                let mut ui = ui.new_child(UiBuilder::new().max_rect(list));
                egui::ScrollArea::vertical().auto_shrink(false).show(&mut ui, |ui| {
                    for a in all.iter().rev() {
                        let (row, _) = ui.allocate_exact_size(vec2(376.0, 54.0 - ui.spacing().item_spacing.y), Sense::hover());
                        theme::tile(ui.painter(), Rect::from_min_size(row.min + vec2(12.0, 6.0), vec2(38.0, 38.0)), if a.key.starts_with("tv:") { Icon::Tv } else { Icon::Phone }, true);
                        theme::text(ui.painter(), row.left() + 62.0, row.top() + 21.0, &a.name, BODY, S, c.text, 220.0);
                        theme::text(ui.painter(), row.left() + 62.0, row.top() + 39.0, &format!("Allowed {}", backend::ago(a.at)), SMALL, R, c.muted, 220.0);
                        if theme::button_at(ui, row.right() - 12.0, row.top() + 9.0, true, "Remove", None, Kind::Plain).0.clicked() { crate::access::forget(&self.b.s, &a.key) }
                    }
                });
            }
        }});
        if keep && !modal.should_close() { self.dialog = Some(d) }
        if let Some(a) = chosen { self.act(a) }
    }

    fn draw_stopped(&mut self, ui: &mut Ui, area: Rect, why: &str) {
        let port = self.b.s.port;
        let busy = why.starts_with("Can't use port");
        let hint = if busy { format!("Another program on this computer uses port {port}. LAN Share can move to a free one, and the address for phones changes with it.") } else { why.to_string() };
        theme::empty(ui, area, Icon::Wifi, "LAN Share can't start sharing", &hint);
        if !busy { return }
        let r = Rect::from_center_size(area.center() + vec2(0.0, 122.0), vec2(160.0, 34.0));
        if theme::button(ui, r, "Use a free port", None, Kind::Primary).clicked() {
            let free = (port.saturating_add(1)..=port.saturating_add(50)).find(|p| std::net::TcpListener::bind(("0.0.0.0", *p)).is_ok());
            let Some(free) = free else { return self.say("No free port nearby. Start LAN Share with --port and a number.") };
            let mut cfg = self.b.s.cfg.lock().unwrap();
            cfg.port = free;
            crate::config::save(&cfg);
            drop(cfg);
            if std::env::current_exe().is_ok_and(|exe| std::process::Command::new(exe).spawn().is_ok()) { self.quit() }
        }
    }
}

/// A one-line text field without a frame of its own.
fn field(ui: &mut Ui, r: Rect, id: Id, text: &mut String, hint: &str) -> egui::Response {
    let edit = egui::TextEdit::singleline(text).id(id).frame(egui::Frame::NONE).margin(egui::Margin::ZERO).font(theme::font(LABEL, R))
        .hint_text(hint).desired_width(r.width()).align(egui::Align2::LEFT_CENTER);
    ui.put(r, edit)
}

/// The newest files already in Downloads/LAN Share, so the list isn't empty after a restart.
fn received_before() -> Vec<crate::Received> {
    let Ok(dir) = std::fs::read_dir(crate::config::inbox_dir()) else { return vec![] };
    let mut all: Vec<_> = dir.flatten().filter_map(|e| {
        let m = e.metadata().ok().filter(|m| m.is_file())?;
        (!e.file_name().to_string_lossy().starts_with('.') && e.file_name() != "desktop.ini")
            .then(|| crate::Received { path: e.path(), from: String::new(), at: crate::unix(m.modified()) })
    }).collect();
    all.sort_by_key(|r| std::cmp::Reverse(r.at));
    all.truncate(10);
    all
}

impl eframe::App for App {
    /// Runs also while the window is hidden.
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        while let Ok(m) = self.rx.try_recv() {
            self.handle(ctx, m);
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            if self.b.s.cfg.lock().unwrap().close_quits || self.stopped.is_some() {
                self.quit();
            }
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.hide(ctx);
        }
        if !self.visible && (1..4).contains(&self.drawn) {
            self.drawn += 1;
            self.hide(ctx); // started in the background, and eframe has just shown it
        }
        // the new version is in place: start it once nobody is in the middle of something
        if let crate::update::State::Ready(_) = self.b.s.updates.state() {
            let busy = !crate::activity::jobs(&self.b.s).is_empty() || self.b.sends.lock().unwrap().values().any(|o| o.state == backend::SendState::Sending) || self.dialog.is_some();
            if busy { ctx.request_repaint_after(Duration::from_secs(1)) } else { self.start_new_version(ctx) }
        }
        // a new device asks to come in: show it
        let asking = crate::access::waiting(&self.b.s);
        let waiting = asking.len();
        if waiting > self.waiting {
            if self.screen != Screen::Home { self.say(format!("{} wants to connect. Answer on Home.", asking[waiting - 1].name)) }
            if !self.visible {
                self.show(ctx);
                self.open(ctx, Screen::Home);
            } else if !ctx.input(|i| i.focused) {
                ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(UserAttentionType::Critical));
            }
        }
        self.waiting = waiting;
        if waiting > 0 { ctx.request_repaint_after(Duration::from_secs(2)) } // it may leave again
        // a file arrived: say so, and blink in the taskbar if the window isn't in front
        let newest = self.b.s.received.lock().unwrap().front().filter(|r| !r.from.is_empty()).cloned();
        if let Some(r) = newest.filter(|r| self.received.as_ref().is_none_or(|seen| (seen.at, &seen.path) != (r.at, &r.path))) {
            self.say(format!("Received {} from {}", backend::file_name(&r.path), r.from));
            if !ctx.input(|i| i.focused) { ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(UserAttentionType::Informational)) }
            (self.received, self.recent) = (Some(r), None);
        }
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.drawn = self.drawn.saturating_add(1);
        let dark = match self.b.s.cfg.lock().unwrap().theme {
            Theme::Light => false,
            Theme::Dark => true,
            Theme::System => ctx.input(|i| i.raw.system_theme).map_or(self.system_dark, |t| t == egui::Theme::Dark),
        };
        if self.drawn == 1 || dark != c().dark { theme::apply(&ctx, dark) }

        // files held over the window or let go
        let (held, let_go) = ctx.input(|i| (
            i.raw.hovered_files.iter().filter_map(|f| f.path.clone()).collect::<Vec<_>>(),
            i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect::<Vec<_>>(),
        ));
        self.drag_at = None;
        if !held.is_empty() || !let_go.is_empty() {
            self.drag_at = system::drag_position(&ctx);
            ctx.request_repaint_after(Duration::from_millis(30));
        }
        self.dragged = held;

        let full = ui.max_rect();
        let c = c();
        ui.painter().rect_filled(full, 0.0, c.surface);
        if self.files.viewer.is_some() && self.dialog.is_none() {
            self.draw_viewer(ui, full);
            self.draw_toast(ui, full);
            return;
        }
        let page = full.with_min_x(full.left() + SIDEBAR + 1.0);
        self.frame_controls(ui, full); // first, so everything drawn later is on top of the strip that moves the window
        self.sidebar(ui, full);

        let mut target = None;
        let settle = theme::settle(&ctx, self.since);
        let builder = UiBuilder::new().max_rect(page.with_min_y(page.top() + if MAC { 0.0 } else { 32.0 })).id_salt(self.screen as u8);
        ui.scope_builder(builder, |ui| {
            ui.set_clip_rect(page);
            ui.multiply_opacity(0.35 + 0.65 * settle);
            if let Some(why) = self.stopped.clone().filter(|_| self.screen != Screen::Settings) {
                return self.draw_stopped(ui, page, &why);
            }
            match self.screen {
                Screen::Home => target = self.draw_home(ui, page, frame),
                Screen::Files => self.draw_files(ui, page, frame),
                Screen::Clipboard => self.draw_clipboard(ui, page),
                Screen::Settings => self.draw_settings(ui, page),
            }
        });
        if !let_go.is_empty() { self.dropped(let_go, target) }
        self.draw_dialog(ui);
        self.draw_toast(ui, full);

        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::W)) { self.hide(&ctx) }
        for (i, key) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4].into_iter().enumerate() {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, key)) { self.open(&ctx, SCREENS[i].0) }
        }
        let busy = self.b.sends.lock().unwrap().values().any(|o| o.state == backend::SendState::Sending);
        let active = self.screen == Screen::Home && !crate::activity::jobs(&self.b.s).is_empty();
        ctx.request_repaint_after(if busy { Duration::from_millis(100) } else if active { Duration::from_millis(250) } else { Duration::from_secs(5) }); // "2 min ago", computers that left
    }

    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        c().surface.to_normalized_gamma_f32()
    }
}
