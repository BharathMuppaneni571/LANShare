//! Home: what is shared, who is there, and how to connect a phone.

use super::{backend::{self, SendState}, icons::Icon, system, theme::{self, c, Kind, BODY, HEADLINE, LABEL, R, S, SMALL}, App, Pick, Screen, PAD};
use eframe::egui::{self, pos2, vec2, ColorImage, Id, Rect, Stroke, StrokeKind, TextureOptions, Ui};
use std::{path::Path, sync::atomic::Ordering, time::Duration};

const SIDE: f32 = 248.0; // the column with the code
const TILE: f32 = 124.0;
const ROW: f32 = 62.0;

impl App {
    /// Returns the device that files are held over.
    pub fn draw_home(&mut self, ui: &mut Ui, page: Rect, frame: &eframe::Frame) -> Option<(u64, String)> {
        let devices = self.devices();
        let shares = crate::all_shares(&self.b.s, true);
        let others = crate::discover::recent(&self.b.s.servers);
        let wide = page.width() - 2.0 * PAD - SIDE - 24.0;
        let columns = ((wide + 10.0) / 156.0).floor().clamp(2.0, 5.0);
        let device_rows = (devices.len() as f32 / columns).ceil().max(1.0);

        // heights first: the page scrolls as one piece
        let tiles_h = if devices.is_empty() { 76.0 } else { device_rows * (TILE + 10.0) - 10.0 };
        let folders_h = shares.len().max(1) as f32 * ROW + 8.0;
        let others_h = if others.is_empty() { 0.0 } else { 54.0 + others.len() as f32 * ROW + 8.0 };
        let height = (146.0 + tiles_h + 58.0 + folders_h + others_h + 24.0).max(112.0 + 324.0 + 36.0 + 200.0) - 32.0;

        let mut target = None;
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let (area, _) = ui.allocate_exact_size(vec2(page.width(), height), egui::Sense::hover());
            let top = area.top() - if super::MAC { 0.0 } else { 32.0 }; // the baselines below count from the window's top
            let (x, c, p) = (area.left() + PAD, c(), ui.painter().clone());

            let own = shares.iter().filter(|s| s.kind != "device").count();
            let locked = !self.b.s.cfg.lock().unwrap().pin.is_empty();
            let (title, sub) = match own {
                0 => ("Nothing shared yet".to_string(), "Add a folder, and every phone and computer on this Wi-Fi can open it."),
                n => (format!("Sharing {}", backend::count_of(n, "folder")), if locked { "Anyone on this Wi-Fi with the PIN can open them in a browser." } else { "Anyone on this Wi-Fi can open them in a browser." }),
            };
            theme::text(&p, x, top + 66.0, &title, theme::TITLE, S, c.text, wide);
            theme::text(&p, x, top + 89.0, sub, LABEL, R, c.muted, wide + SIDE);

            // nearby devices
            let mut y = top + 130.0;
            let dragging = !self.dragged.is_empty();
            let folders = dragging && self.dragged.iter().all(|f| f.is_dir());
            theme::text(&p, x, y, "Nearby devices", HEADLINE, S, c.text, wide);
            if !devices.is_empty() {
                let (hint, color, weight) = if dragging { (if system::KNOWS_POINTER { "Drop on a device to send" } else { "Drop to send" }, c.accent_text, S) } else { (if system::KNOWS_POINTER { "Drop files on a device to send them" } else { "Click a device to send it files" }, c.muted, R) };
                theme::text_right(&p, x + wide, y, hint, SMALL, weight, color);
            }
            y += 16.0;
            if devices.is_empty() {
                let r = Rect::from_min_size(pos2(x, y), vec2(wide, tiles_h));
                theme::rect(&p, r, 14, c.card, None);
                theme::tile(&p, Rect::from_min_size(r.min + vec2(16.0, 18.0), vec2(40.0, 40.0)), Icon::Phone, true);
                theme::text(&p, x + 70.0, y + 34.0, "No devices yet", BODY, S, c.text, wide - 90.0);
                theme::text(&p, x + 70.0, y + 53.0, "Scan the code with a phone, and it shows up here.", SMALL, R, c.muted, wide - 80.0);
            }
            let w = (wide - 10.0 * (columns - 1.0)) / columns;
            for (i, (id, name, phone)) in devices.iter().enumerate() {
                let (col, row) = (i % columns as usize, i / columns as usize);
                let r = Rect::from_min_size(pos2(x + col as f32 * (w + 10.0), y + row as f32 * (TILE + 10.0)), vec2(w, TILE));
                let over = self.drag_at.is_some_and(|q| r.contains(q) && ui.clip_rect().contains(q));
                if over { target = Some((*id, name.clone())) }
                let held = dragging && over;
                if self.device(ui, r, *id, name, *phone, dragging, held) { self.pick(frame, Pick::Send(*id, name.clone())) }
            }

            // shared folders
            y += tiles_h + 38.0;
            theme::text(&p, x, y, "Shared folders", HEADLINE, S, c.text, wide);
            if theme::button_at(ui, x + wide, y - 22.0, true, "Add folder", Some(Icon::Plus), Kind::Primary).0.clicked() { self.pick(frame, Pick::Share) }
            y += 20.0;
            let list = Rect::from_min_size(pos2(x, y), vec2(wide, folders_h));
            theme::rect(&p, list, 14, c.surface, Some(c.border));
            if shares.is_empty() {
                theme::text_center(&p, list.center().x, list.center().y + 5.0, "Add a folder, or drop one here.", 13.0, R, c.muted, wide);
            }
            for (i, s) in shares.iter().enumerate() {
                let r = Rect::from_min_size(pos2(x + 4.0, y + 4.0 + i as f32 * ROW), vec2(wide - 8.0, ROW));
                let (icon, sub) = match s.kind {
                    "disk" => (Icon::Folder, crate::parse_id(&s.id).ok().and_then(|(_, i)| self.b.s.disk(i)).map(|d| crate::plain(&d.path)).unwrap_or_default()),
                    "ftp" => (Icon::Router, "Drive on your network".to_string()),
                    _ => (Icon::Phone, "Shared from that device while its page is open".to_string()),
                };
                let (open, stop) = self.folder(ui, r, icon, &s.name, &sub, s.kind == "disk");
                if open {
                    self.files.go(&self.b, Some(super::files::Place::root(s)));
                    self.open(ui.ctx(), Screen::Files);
                }
                if stop && let Ok((_, id)) = crate::parse_id(&s.id) { self.stop_sharing(id) }
            }
            if folders && target.is_none() {
                p.rect_filled(list, 14.0, c.soft);
                p.rect_stroke(list, 14.0, Stroke::new(2.0, c.accent), StrokeKind::Inside);
                theme::text_center(&p, list.center().x, list.center().y + 5.0, "Drop to share", HEADLINE, S, c.accent_text, wide);
            }
            y += folders_h;

            // other computers that run LAN Share
            if !others.is_empty() {
                y += 38.0;
                theme::text(&p, x, y, "Other LAN Share computers", HEADLINE, S, c.text, wide);
                y += 16.0;
                theme::rect(&p, Rect::from_min_size(pos2(x, y), vec2(wide, others.len() as f32 * ROW + 8.0)), 14, c.surface, Some(c.border));
                for (i, (url, name)) in others.iter().enumerate() {
                    let r = Rect::from_min_size(pos2(x + 4.0, y + 4.0 + i as f32 * ROW), vec2(wide - 8.0, ROW));
                    let resp = theme::click(ui, r.shrink2(vec2(0.0, 1.0)), Id::unique(("other", url)), name, 11).on_hover_text("Open in the browser");
                    theme::hover_rect(ui, &resp, r.shrink2(vec2(0.0, 1.0)), 11);
                    theme::tile(&p, Rect::from_min_size(r.min + vec2(12.0, 12.0), vec2(38.0, 38.0)), Icon::Laptop, false);
                    theme::text(&p, r.left() + 62.0, r.top() + 27.0, name, BODY, S, c.text, wide - 120.0);
                    theme::text(&p, r.left() + 62.0, r.top() + 46.0, url.trim_start_matches("http://"), SMALL, R, c.muted, wide - 120.0);
                    theme::icon(&p, Rect::from_center_size(pos2(r.right() - 20.0, r.center().y), vec2(17.0, 17.0)), Icon::Right, c.muted);
                    if resp.clicked() { system::open(url.as_ref()); } // the server lists only http://<the sender's own address>:<port>
                }
            }
            self.connect(ui, pos2(area.right() - PAD - SIDE, top + 112.0));
            self.received_list(ui, pos2(area.right() - PAD - SIDE, top + 472.0));
        });
        target
    }

    /// One device. While files go there it shows how far they are. True when it was clicked.
    fn device(&self, ui: &Ui, r: Rect, id: u64, name: &str, phone: bool, dragging: bool, held: bool) -> bool {
        let (c, p) = (c(), ui.painter());
        let resp = theme::click(ui, r, Id::unique(("device", id)), &format!("Send files to {name}"), 14);
        let (fill, edge) = match (held, dragging) {
            (true, _) => (c.soft, Some(Stroke::new(2.0, c.accent))),
            (_, true) => (c.surface, Some(Stroke::new(1.0, c.strong))),
            _ => (c.card.lerp_to_gamma(c.hover, theme::hover(ui, &resp)), None),
        };
        p.rect(r, 14.0, fill, edge.unwrap_or(Stroke::NONE), StrokeKind::Inside);
        theme::tile(p, Rect::from_min_size(r.min + vec2(14.0, 16.0), vec2(40.0, 40.0)), if phone { Icon::Phone } else { Icon::Laptop }, true);
        if resp.hovered() && !dragging {
            theme::icon(p, Rect::from_center_size(pos2(r.right() - 24.0, r.top() + 28.0), vec2(17.0, 17.0)), Icon::Send, c.accent_text);
        }
        let (x, w) = (r.left() + 14.0, r.width() - 28.0);
        theme::text(p, x, r.top() + 84.0, name, BODY, S, c.text, w);
        let mut state = None;
        let sends = self.b.sends.lock().unwrap();
        // the newest transfer to it; finished ones are shown for a while
        if let Some(o) = sends.values().filter(|o| o.to == id).max_by_key(|o| o.changed) {
            let files = backend::count_of(o.files.len(), "file");
            let part = o.sent.load(Ordering::Relaxed) as f32 / o.total.max(1) as f32;
            let recent = o.changed.elapsed() < Duration::from_secs(6);
            state = match o.state {
                SendState::Waiting => Some(("Waiting for a yes…".to_string(), c.muted, None)),
                SendState::Sending => Some((format!("Sending {files}"), c.accent_text, Some(part.min(1.0)))),
                SendState::Sent if recent => Some((format!("Sent {files}"), c.ok, None)),
                SendState::Declined if recent => Some(("Declined".to_string(), c.muted, None)),
                SendState::Failed if recent => Some(("Sending failed".to_string(), c.err, None)),
                _ => None,
            };
        }
        drop(sends);
        let (line, color, part) = match state {
            _ if held => (format!("Send {}", backend::count_of(self.dragged.len(), "file")), c.accent_text, None),
            Some(s) => s,
            None => (if phone { "Phone" } else { "Computer" }.to_string(), c.muted, None),
        };
        theme::text(p, x, r.top() + 104.0, &line, SMALL, if color == c.muted { R } else { S }, color, w);
        if let Some(part) = part {
            let bar = Rect::from_min_size(pos2(x, r.top() + 112.0), vec2(w, 4.0));
            theme::rect(p, bar, 2, c.strong, None);
            theme::rect(p, bar.with_max_x(bar.left() + w * part), 2, c.accent, None);
        }
        resp.clicked()
    }

    /// (open it, stop sharing it)
    fn folder(&self, ui: &Ui, r: Rect, icon: Icon, name: &str, sub: &str, own: bool) -> (bool, bool) {
        let (c, p) = (c(), ui.painter());
        let row = r.shrink2(vec2(0.0, 1.0));
        let resp = theme::click(ui, row, Id::unique(("folder", name, sub)), name, 11);
        let over = ui.rect_contains_pointer(row) && self.dialog.is_none();
        if over { theme::rect(p, row, 11, c.hover, None) }
        theme::tile(p, Rect::from_min_size(r.min + vec2(12.0, 12.0), vec2(38.0, 38.0)), icon, false);
        let room = r.width() - 62.0 - if over { 130.0 } else { 56.0 };
        theme::text(p, r.left() + 62.0, r.top() + 27.0, name, BODY, S, c.text, room);
        theme::text(p, r.left() + 62.0, r.top() + 46.0, sub, SMALL, R, c.muted, room);
        let stop = own && theme::icon_button(ui, pos2(r.right() - 26.0, r.center().y), Icon::Close, &format!("Stop sharing {name}")).clicked();
        let open = over && theme::button(ui, Rect::from_min_size(pos2(r.right() - if own { 114.0 } else { 78.0 }, r.center().y - 16.0), vec2(66.0, 32.0)), "Open", None, Kind::Plain).clicked();
        ((open || resp.clicked()) && !stop, stop)
    }

    fn connect(&mut self, ui: &Ui, at: egui::Pos2) {
        let (c, p) = (c(), ui.painter());
        let card = Rect::from_min_size(at, vec2(SIDE, 324.0));
        theme::rect(p, card, 16, c.card, None);
        let Some(address) = self.address() else {
            return theme::empty(ui, card.shrink(16.0), Icon::Wifi, "No network", "Join a Wi-Fi, and the code for phones shows up here.");
        };
        let url = self.b.s.url();
        if self.qr.as_ref().is_none_or(|(u, _)| *u != url) {
            self.qr = qrcode::QrCode::new(&url).ok().map(|code| {
                let n = code.width();
                let dots = code.to_colors().iter().map(|d| if *d == qrcode::Color::Dark { egui::Color32::from_gray(17) } else { egui::Color32::WHITE }).collect();
                (url.clone(), ui.ctx().load_texture("qr", ColorImage::new([n, n], dots), TextureOptions::NEAREST))
            });
        }
        let white = Rect::from_center_size(pos2(card.center().x, at.y + 112.0), vec2(180.0, 180.0));
        p.rect_filled(white, 12.0, egui::Color32::WHITE);
        if let Some((_, tex)) = &self.qr {
            // whole pixels per dot keep the code sharp
            let dot = (162.0 * ui.ctx().pixels_per_point() / tex.size()[0] as f32).floor() / ui.ctx().pixels_per_point();
            let r = Rect::from_center_size(white.center(), vec2(1.0, 1.0) * dot * tex.size()[0] as f32);
            p.image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), egui::Color32::WHITE);
        }
        theme::text_center(p, card.center().x, at.y + 230.0, "Scan to connect a phone", BODY, S, c.text, SIDE - 20.0);
        theme::text_center(p, card.center().x, at.y + 249.0, "No app needed on the phone", SMALL, R, c.muted, SIDE - 20.0);
        let field = Rect::from_min_size(at + vec2(16.0, 268.0), vec2(SIDE - 32.0, 38.0));
        theme::rect(p, field, 19, c.surface, Some(c.strong));
        theme::text(p, field.left() + 16.0, field.center().y + 5.0, &address, LABEL, R, c.text, SIDE - 90.0);
        if theme::icon_button(ui, pos2(field.right() - 20.0, field.center().y), Icon::Copy, "Copy the address").clicked() {
            ui.ctx().copy_text(url);
            self.say("Address copied");
        }
    }

    fn received_list(&mut self, ui: &Ui, at: egui::Pos2) {
        let (c, p) = (c(), ui.painter());
        theme::text(p, at.x, at.y, "Received", HEADLINE, S, c.text, 120.0);
        if self.recent.as_ref().is_none_or(|(at, _)| at.elapsed() > Duration::from_secs(2)) {
            let all: Vec<_> = self.b.s.received.lock().unwrap().iter().cloned().collect();
            self.recent = Some((std::time::Instant::now(), all.into_iter().filter(|r| r.path.exists()).take(3).collect()));
        }
        let list = self.recent.as_ref().map_or(vec![], |r| r.1.clone());
        let accepts = self.b.s.cfg.lock().unwrap().inbox;
        if list.is_empty() {
            let hint = if accepts { "Files that phones send to this computer show up here." } else { "This computer doesn't accept files. Turn it on in Settings." };
            let g = theme::layout(p, hint, SMALL, R, c.muted, SIDE, 2);
            p.galley(at + vec2(0.0, 14.0), g, c.muted);
            return;
        }
        if theme::link(ui, at.x + SIDE, at.y, true, "Show folder", c.accent_text).clicked() { system::open(crate::config::inbox_dir().as_os_str()); }
        for (i, f) in list.iter().enumerate() {
            let y = at.y + 16.0 + i as f32 * 54.0;
            let name = backend::file_name(&f.path);
            let row = Rect::from_min_size(pos2(at.x - 6.0, y - 5.0), vec2(SIDE + 12.0, 50.0));
            let resp = theme::click(ui, row, Id::unique(("received", &f.path)), &name, 11).on_hover_text(system::SHOW_IN);
            theme::hover_rect(ui, &resp, row, 11);
            let pic = Rect::from_min_size(pos2(at.x, y), vec2(40.0, 40.0));
            match self.received_picture(&f.path) {
                Some(tex) => theme::cover(p, pic, 9, &tex),
                None => theme::tile(p, pic, super::files::icon_for(&name), false),
            }
            theme::text(p, at.x + 52.0, y + 17.0, &name, LABEL, S, c.text, SIDE - 56.0);
            let when = backend::ago(f.at);
            theme::text(p, at.x + 52.0, y + 34.0, &if f.from.is_empty() { when } else { format!("{} · {when}", f.from) }, SMALL, R, c.muted, SIDE - 56.0);
            if resp.clicked() { system::reveal(&f.path); }
        }
    }

    fn received_picture(&mut self, path: &Path) -> Option<super::Picture> {
        let name = path.to_string_lossy();
        if !backend::is_photo(&name) { return None }
        let (b, path) = (self.b.clone(), path.to_path_buf());
        self.pictures.get(&format!("received|{name}"), |key| b.picture_of(key, path))
    }
}
