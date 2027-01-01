//! Files: every share, browsed as a grid or a list, with details and actions beside it and a photo viewer.

use super::{backend::{self, Backend, FileKind}, icons::Icon, system, theme::{self, c, Kind, BODY, HEADLINE, LABEL, R, S, SMALL}, Action, App, Dialog, Pick, PAD};
use crate::{Entry, Share};
use axum::http::StatusCode;
use eframe::egui::{self, pos2, vec2, Color32, Id, Key, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder};
use std::{collections::HashMap, path::Path, time::{Duration, Instant, SystemTime}};

const PANEL: f32 = 264.0;
const NARROW: f32 = 650.0; // of the page: the search field moves up
const GAP: f32 = 12.0;

#[derive(Clone, PartialEq)]
pub struct Place {
    pub id: String,
    pub name: String,
    pub kind: &'static str, // "disk" | "ftp" | "device"
    pub path: String,       // folder in the share, "" for the share itself
}

impl Place {
    pub fn root(s: &Share) -> Self {
        Self { id: s.id.clone(), name: s.name.clone(), kind: s.kind, path: String::new() }
    }

    fn at(&self, path: String) -> Self {
        Self { path, ..self.clone() }
    }

    fn up(&self) -> Option<Self> {
        (!self.path.is_empty()).then(|| self.at(self.path.rsplit_once('/').map_or(String::new(), |(d, _)| d.to_string())))
    }

    fn join(&self, name: &str) -> String {
        if self.path.is_empty() { name.to_string() } else { format!("{}/{name}", self.path) }
    }
}

#[derive(Default, PartialEq)]
enum Status {
    #[default]
    Loading,
    Ready,
    Failed(&'static str),
}

#[derive(Default, Clone, Copy, PartialEq)]
enum Filter {
    #[default]
    All,
    Only(FileKind),
}
const FILTERS: [(&str, Filter); 5] = [
    ("All", Filter::All), ("Photos", Filter::Only(FileKind::Image)), ("Videos", Filter::Only(FileKind::Video)),
    ("Music", Filter::Only(FileKind::Audio)), ("Documents", Filter::Only(FileKind::Document)),
];

#[derive(Default, Clone, Copy, PartialEq)]
enum Sort {
    #[default]
    Name,
    Newest,
    Largest,
}

#[derive(Default)]
pub struct Files {
    pub place: Option<Place>,
    pub viewer: Option<String>, // full path of the photo shown
    pub details: HashMap<String, String>, // "4032 × 3024", "2 h 04 min"
    entries: Vec<Entry>,
    shown: Vec<usize>, // entries after filter and sort
    movies: bool,      // mostly "Title (Year)" names: posters
    pictures: bool,    // mostly photos and videos
    status: Status,
    seq: u64, // only the latest listing may be drawn
    query: String,
    typed: Option<Instant>, // search starts a moment after the last key
    searched: bool,         // entries are search results: names are paths from the share's root
    filter: Filter,
    sort: Sort,
    grid: Option<bool>, // None: pictures and movies as a grid, the rest as a list
    picked: Option<String>, // full path
    reveal: bool,           // bring the picked file into view
    columns: usize,
    scrolled: f32,
    seen: Option<SystemTime>, // when the folder on disk last changed
    checked: Option<Instant>,
}

impl Files {
    pub fn go(&mut self, b: &Backend, place: Option<Place>) {
        self.place = place;
        (self.picked, self.viewer, self.searched, self.typed) = (None, None, false, None);
        self.query.clear();
        self.entries.clear();
        self.shown.clear();
        self.status = Status::Loading;
        self.load(b);
    }

    pub fn load(&mut self, b: &Backend) {
        let Some(p) = &self.place else { return };
        self.seq += 1;
        let q = self.query.trim();
        self.searched = !q.is_empty();
        if self.searched {
            b.search(self.seq, p.id.clone(), q.to_string());
        } else {
            b.list(self.seq, p.id.clone(), p.path.clone());
            self.seen = b.local(&p.id, &p.path).and_then(|d| d.metadata().ok()?.modified().ok());
        }
    }

    pub fn listed(&mut self, seq: u64, r: Result<Vec<Entry>, StatusCode>) {
        if seq != self.seq { return }
        match r {
            Ok(e) => (self.entries, self.status) = (e, Status::Ready),
            Err(StatusCode::NOT_FOUND) => self.status = Status::Failed("This folder isn't there any more."),
            Err(_) => self.status = Status::Failed("The router or the device may be busy."),
        }
        self.arrange();
    }

    fn arrange(&mut self) {
        let e = &self.entries;
        self.shown = (0..e.len()).filter(|&i| match self.filter {
            Filter::All => true,
            Filter::Only(k) => e[i].dir || backend::kind(&e[i].name) == k,
        }).collect();
        let by_name = |a: usize, b: usize| backend::natural(&e[a].name, &e[b].name);
        self.shown.sort_by(|&a, &b| e[b].dir.cmp(&e[a].dir).then_with(|| match self.sort {
            Sort::Name => by_name(a, b),
            Sort::Newest => e[b].modified.cmp(&e[a].modified).then_with(|| by_name(a, b)),
            Sort::Largest => e[b].size.cmp(&e[a].size).then_with(|| by_name(a, b)),
        }));
        let of = |f: &dyn Fn(&Entry) -> bool| self.shown.iter().filter(|&&i| f(&e[i])).count();
        let movies = of(&|e| (e.dir || backend::kind(&e.name) == FileKind::Video) && backend::movie(&e.name).is_some());
        let pictures = of(&|e| !e.dir && matches!(backend::kind(&e.name), FileKind::Image | FileKind::Video));
        (self.movies, self.pictures) = (movies >= 2 && movies * 2 >= self.shown.len(), pictures * 2 > self.shown.len());
        if self.picked.as_ref().is_some_and(|p| !self.shown.iter().any(|&i| self.full(i) == *p)) { self.picked = None }
    }

    /// Path from the share's root.
    fn full(&self, i: usize) -> String {
        let name = &self.entries[i].name;
        match &self.place {
            Some(p) if !self.searched => p.join(name),
            _ => name.clone(),
        }
    }

    fn position(&self, full: &str) -> Option<usize> {
        self.shown.iter().position(|&i| self.full(i) == full)
    }

    fn as_grid(&self) -> bool {
        self.grid.unwrap_or(self.pictures || self.movies)
    }

    fn step(&mut self, by: isize) {
        if self.shown.is_empty() { return }
        let at = self.picked.as_ref().and_then(|p| self.position(p));
        let next = at.map_or(0, |a| (a as isize + by).clamp(0, self.shown.len() as isize - 1) as usize);
        self.picked = Some(self.full(self.shown[next]));
        self.reveal = true;
    }
}

pub fn icon_for(name: &str) -> Icon {
    match backend::kind(name) {
        FileKind::Image => Icon::Image,
        FileKind::Video => Icon::Video,
        FileKind::Audio => Icon::Audio,
        _ => Icon::File,
    }
}

impl App {
    pub fn draw_files(&mut self, ui: &mut Ui, page: Rect, frame: &eframe::Frame) {
        let Some(place) = self.files.place.clone() else { return self.all_shares(ui, page) };
        if place.kind == "device" && !crate::all_shares(&self.b.s, true).iter().any(|s| s.id == place.id) {
            self.say(format!("{} isn't shared any more", place.name));
            return self.files.go(&self.b.clone(), None);
        }
        self.keep_fresh(ui, &place);
        let (x, right, top) = (page.left() + PAD, page.right() - PAD, page.top());
        let button = if place.kind == "device" { 0.0 } else { 130.0 };
        let search = if right - x < NARROW && place.kind != "ftp" { 200.0 } else { 0.0 }; // see `toolbar`
        self.crumbs(ui, &place, x, top + 66.0, right - x - button - search);
        if place.kind != "device" && theme::button_at(ui, right, top + 44.0, true, "Add files", Some(Icon::Plus), Kind::Plain).0.clicked() {
            self.pick(frame, Pick::Add(place.id.clone(), place.path.clone()));
        }
        self.toolbar(ui, &place, x, right, top + 92.0);

        let body = Rect::from_min_max(pos2(x, top + 146.0), pos2(right, page.bottom()));
        let list = body.with_max_x(right - PANEL - 20.0);
        let panel = Rect::from_min_max(pos2(right - PANEL, body.top()), pos2(right, page.bottom() - PAD));
        match self.files.status {
            Status::Failed(why) => {
                theme::empty(ui, list, Icon::Folder, "Couldn't open this folder", why);
                if theme::button(ui, Rect::from_center_size(list.center() + vec2(0.0, 80.0), vec2(110.0, 32.0)), "Try again", None, Kind::Plain).clicked() { self.files.load(&self.b) }
            }
            Status::Loading if self.files.entries.is_empty() => { ui.put(Rect::from_center_size(list.center(), vec2(28.0, 28.0)), egui::Spinner::new().color(c().muted).size(24.0)); }
            _ if self.files.shown.is_empty() => {
                let (title, hint) = if self.files.searched { ("Nothing found", "No file in this share has that in its name.") }
                    else if self.files.entries.is_empty() { ("This folder is empty", if place.kind == "device" { "" } else { "Drop files here to add them." }) }
                    else { ("Nothing of that kind here", "Pick All to see everything in this folder.") };
                theme::empty(ui, list, if self.files.searched { Icon::Search } else { Icon::Folder }, title, hint);
            }
            _ if self.files.as_grid() => self.grid(ui, list, &place),
            _ => self.list(ui, list, &place),
        }
        self.panel(ui, panel, &place);
        self.keys(ui, &place);

        if !self.dragged.is_empty() && place.kind != "device" {
            let c = c();
            let r = body.with_max_y(page.bottom() - PAD);
            ui.painter().rect(r, 16.0, c.soft.gamma_multiply(0.94), Stroke::new(2.0, c.accent), StrokeKind::Inside);
            let to = place.path.rsplit('/').next().filter(|n| !n.is_empty()).unwrap_or(&place.name);
            theme::text_center(ui.painter(), r.center().x, r.center().y + 6.0, &format!("Drop to copy into {to}"), 17.0, S, c.accent_text, r.width() - 40.0);
        }
    }

    /// Pick up files that phones added to the folder on screen, and start a typed search.
    fn keep_fresh(&mut self, ui: &Ui, place: &Place) {
        let f = &mut self.files;
        if let Some(t) = f.typed {
            match Duration::from_millis(250).checked_sub(t.elapsed()) {
                Some(wait) => ui.ctx().request_repaint_after(wait),
                None => {
                    f.typed = None;
                    f.load(&self.b);
                }
            }
        }
        if f.searched || f.checked.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) { return }
        f.checked = Some(Instant::now());
        ui.ctx().request_repaint_after(Duration::from_millis(2050));
        let now = self.b.local(&place.id, &place.path).and_then(|d| d.metadata().ok()?.modified().ok());
        if now.is_some() && now != f.seen { f.load(&self.b) }
    }

    fn all_shares(&mut self, ui: &mut Ui, page: Rect) {
        let c = c();
        let shares = crate::all_shares(&self.b.s, true);
        theme::text(ui.painter(), page.left() + PAD, page.top() + 66.0, "All shares", theme::TITLE, S, c.text, 400.0);
        theme::text(ui.painter(), page.left() + PAD, page.top() + 89.0, "Folders on this computer, drives on your network, and what other devices share.", LABEL, R, c.muted, page.width() - 2.0 * PAD);
        let area = Rect::from_min_max(page.min + vec2(PAD, 116.0), page.max);
        if shares.is_empty() {
            return theme::empty(ui, area, Icon::Folder, "Nothing shared yet", "Add a folder on Home, and you can browse it here.");
        }
        let mut open = None;
        ui.scope_builder(UiBuilder::new().max_rect(area), |ui| egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let wide = area.width() - PAD;
            let columns = (wide / 250.0).floor().max(1.0);
            let w = (wide - GAP * (columns - 1.0)) / columns;
            let (r, _) = ui.allocate_exact_size(vec2(wide, (shares.len() as f32 / columns).ceil() * (76.0 + GAP) + PAD), Sense::hover());
            for (i, s) in shares.iter().enumerate() {
                let (col, row) = (i % columns as usize, i / columns as usize);
                let card = Rect::from_min_size(r.min + vec2(col as f32 * (w + GAP), row as f32 * (76.0 + GAP)), vec2(w, 76.0));
                let resp = theme::click(ui, card, Id::unique(("share", &s.id)), &s.name, 14);
                theme::rect(ui.painter(), card, 14, c.surface.lerp_to_gamma(c.hover, theme::hover(ui, &resp)), Some(c.border));
                let (icon, sub) = match s.kind { "disk" => (Icon::Folder, "On this computer"), "ftp" => (Icon::Router, "Drive on your network"), _ => (Icon::Phone, "Shared from a device") };
                theme::tile(ui.painter(), Rect::from_min_size(card.min + vec2(16.0, 18.0), vec2(40.0, 40.0)), icon, s.kind == "device");
                theme::text(ui.painter(), card.left() + 70.0, card.top() + 35.0, &s.name, BODY, S, c.text, w - 86.0);
                theme::text(ui.painter(), card.left() + 70.0, card.top() + 54.0, sub, SMALL, R, c.muted, w - 86.0);
                if resp.clicked() { open = Some(Place::root(s)) }
            }
        }));
        if open.is_some() { self.files.go(&self.b, open) }
    }

    fn crumbs(&mut self, ui: &Ui, place: &Place, x: f32, y: f32, room: f32) {
        let (c, p) = (c(), ui.painter());
        let mut steps = vec![("All shares".to_string(), None), (place.name.clone(), Some(place.at(String::new())))];
        let mut acc = String::new();
        for part in place.path.split('/').filter(|s| !s.is_empty()) {
            acc = if acc.is_empty() { part.to_string() } else { format!("{acc}/{part}") };
            steps.push((part.to_string(), Some(place.at(acc.clone()))));
        }
        let (last, _) = steps.pop().unwrap();
        // the folders in between are left out when they don't fit
        let length = |s: &[(String, Option<Place>)]| s.iter().map(|(n, _)| theme::width(p, n, BODY, R).min(160.0) + 28.0).sum::<f32>();
        let mut cut = false;
        while steps.len() > 1 && length(&steps) > room * 0.6 {
            steps.remove(1);
            cut = true;
        }
        let mut x = x;
        let start = x;
        for (i, (name, to)) in steps.iter().enumerate() {
            let w = theme::width(p, name, BODY, R).min(160.0);
            let hit = Rect::from_min_max(pos2(x - 4.0, y - 18.0), pos2(x + w + 4.0, y + 8.0));
            let resp = theme::click(ui, hit, Id::unique(("crumb", i, name)), name, 8);
            theme::text(p, x, y, name, BODY, R, if resp.hovered() { c.accent_text } else { c.muted }, 160.0);
            if resp.clicked() { return self.files.go(&self.b.clone(), to.clone()) }
            x += w + 6.0;
            theme::icon(p, Rect::from_center_size(pos2(x + 8.0, y - 5.0), vec2(14.0, 14.0)), Icon::Right, c.muted);
            x += 22.0;
            if i == 0 && cut { x = theme::text(p, x, y, "…", BODY, R, c.muted, 20.0).right() + 8.0 }
        }
        theme::text(p, x, y, &last, 20.0, S, c.text, start + room - x);
    }

    fn toolbar(&mut self, ui: &mut Ui, place: &Place, x: f32, right: f32, y: f32) {
        let c = c();
        let p = ui.painter().clone();
        let mut at = x;
        for (label, filter) in FILTERS {
            let on = self.files.filter == filter;
            let w = theme::width(&p, label, LABEL, if on { S } else { R }) + 26.0;
            let r = Rect::from_min_size(pos2(at, y), vec2(w, 30.0));
            let resp = theme::click(ui, r, Id::unique(("filter", label)), label, 15);
            theme::rect(&p, r, 15, if on { c.ink } else { c.surface.lerp_to_gamma(c.hover, theme::hover(ui, &resp)) }, (!on).then_some(c.strong));
            theme::text(&p, at + 13.0, y + 20.0, label, LABEL, if on { S } else { R }, if on { c.on_ink } else { c.text }, w);
            if resp.clicked() {
                self.files.filter = filter;
                self.files.arrange();
            }
            at += w + 8.0;
        }

        // list or grid
        let grid = self.files.as_grid();
        let r = Rect::from_min_size(pos2(right - 34.0, y - 2.0), vec2(34.0, 34.0));
        let resp = theme::click(ui, r, Id::unique("view"), if grid { "Show as list" } else { "Show as grid" }, 17);
        theme::rect(&p, r, 17, c.surface.lerp_to_gamma(c.hover, theme::hover(ui, &resp)), Some(c.strong));
        theme::icon(&p, Rect::from_center_size(r.center(), vec2(16.0, 16.0)), if grid { Icon::List } else { Icon::Grid }, c.text);
        if resp.on_hover_text(if grid { "Show as list" } else { "Show as grid" }).clicked() { self.files.grid = Some(!grid) }

        // sorting
        let label = match self.files.sort { Sort::Name => "Name", Sort::Newest => "Newest", Sort::Largest => "Largest" };
        let r = Rect::from_min_size(pos2(right - 142.0, y - 2.0), vec2(100.0, 34.0));
        let resp = theme::click(ui, r, Id::unique("sort"), &format!("Sort by: {label}"), 17);
        theme::rect(&p, r, 17, c.surface.lerp_to_gamma(c.hover, theme::hover(ui, &resp)), Some(c.strong));
        theme::text(&p, r.left() + 16.0, r.center().y + 5.0, label, LABEL, R, c.text, 60.0);
        theme::icon(&p, Rect::from_center_size(pos2(r.right() - 18.0, r.center().y), vec2(14.0, 14.0)), Icon::Down, c.muted);
        egui::Popup::menu(&resp).gap(4.0).show(|ui| {
            ui.set_min_width(130.0);
            for (name, sort) in [("Name", Sort::Name), ("Newest", Sort::Newest), ("Largest", Sort::Largest)] {
                let (row, resp) = ui.allocate_exact_size(vec2(130.0, 30.0), Sense::click());
                if resp.hovered() { theme::rect(ui.painter(), row, 7, c.hover, None) }
                theme::text(ui.painter(), row.left() + 10.0, row.center().y + 5.0, name, LABEL, R, c.text, 90.0);
                if self.files.sort == sort { theme::icon(ui.painter(), Rect::from_center_size(pos2(row.right() - 14.0, row.center().y), vec2(14.0, 14.0)), Icon::Check, c.accent_text) }
                if resp.clicked() {
                    self.files.sort = sort;
                    self.files.arrange();
                    ui.close();
                }
            }
        });

        // search; on a router's drive it would have to read every folder over the network
        if place.kind == "ftp" { return }
        let r = if right - x < NARROW {
            // no room beside the filters: next to the title instead
            Rect::from_min_size(pos2(right - if place.kind == "device" { 190.0 } else { 312.0 }, y - 49.0), vec2(190.0, 34.0))
        } else {
            Rect::from_min_max(pos2((right - 150.0 - 210.0).max(at + 8.0), y - 2.0), pos2(right - 150.0, y + 32.0))
        };
        let id = Id::unique("search");
        let focused = ui.memory(|m| m.has_focus(id));
        theme::rect(&p, r, 17, if focused { c.surface } else { c.hover }, focused.then_some(c.accent));
        theme::icon(&p, Rect::from_center_size(pos2(r.left() + 20.0, r.center().y), vec2(16.0, 16.0)), Icon::Search, c.muted);
        let hint = format!("Search {}", place.name);
        let field = Rect::from_min_max(pos2(r.left() + 34.0, r.top()), pos2(r.right() - 12.0, r.bottom()));
        let resp = super::field(ui, field, id, &mut self.files.query, &hint);
        if resp.changed() { self.files.typed = Some(Instant::now()) }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::F)) { resp.request_focus() }
    }

    fn grid(&mut self, ui: &mut Ui, area: Rect, place: &Place) {
        let movies = self.files.movies;
        let columns = ((area.width() + GAP) / if movies { 158.0 } else { 164.0 }).round().max(2.0);
        let w = ((area.width() - GAP * (columns - 1.0)) / columns).floor();
        let (h, text) = if movies { ((w * 1.34).floor(), 52.0) } else { ((w * 0.72).floor(), 42.0) };
        let columns = columns as usize;
        self.files.columns = columns;
        let rows = self.files.shown.len().div_ceil(columns);
        let mut acts = vec![];
        ui.scope_builder(UiBuilder::new().max_rect(area.expand2(vec2(5.0, 5.0)).with_max_y(area.bottom())), |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let mut scroll = egui::ScrollArea::vertical().id_salt(("grid", &place.id, &place.path)).auto_shrink(false);
            if let Some(y) = self.offset(self.files.scrolled, columns, h + text, ui.max_rect().height()) { scroll = scroll.vertical_scroll_offset(y) }
            self.files.scrolled = scroll.show_viewport(ui, |ui, view| {
                let (all, _) = ui.allocate_exact_size(vec2(area.width() + 10.0, rows as f32 * (h + text) + 24.0), Sense::hover());
                let origin = all.min + vec2(5.0, 5.0);
                let first = (view.top() / (h + text)).floor().max(0.0) as usize;
                let last = ((view.bottom() / (h + text)).ceil() as usize).min(rows);
                for n in first * columns..(last * columns).min(self.files.shown.len()) {
                    let at = origin + vec2((n % columns) as f32 * (w + GAP), (n / columns) as f32 * (h + text));
                    let r = Rect::from_min_size(at, vec2(w, h));
                    if let Some(a) = self.cell(ui, r, place, n, movies, text) { acts.push(a) }
                }
            }).state.clamped_offset().y;
        });
        for (full, open) in acts { self.clicked(place, full, open) }
    }

    /// One picture with its name. Returns (path, double click).
    fn cell(&mut self, ui: &Ui, r: Rect, place: &Place, n: usize, movies: bool, text: f32) -> Option<(String, bool)> {
        let (c, p) = (c(), ui.painter());
        let i = self.files.shown[n];
        let full = self.files.full(i);
        let e = &self.files.entries[i];
        let (modified, name, dir, size) = (e.modified, e.name.rsplit('/').next().unwrap_or(&e.name).to_string(), e.dir, e.size);
        let on = self.files.picked.as_ref() == Some(&full);
        let resp = theme::click(ui, r.with_max_y(r.bottom() + text - 8.0), Id::unique(("cell", &full)), &name, 12);
        match self.picture(place, &full, modified, dir, movies) {
            Some(tex) => theme::cover(p, r, 11, &tex),
            None => {
                theme::rect(p, r, 11, c.soft, None);
                theme::icon(p, Rect::from_center_size(r.center(), vec2(36.0, 36.0)), if dir { Icon::Folder } else { icon_for(&name) }, c.accent_text);
            }
        }
        let over = theme::hover(ui, &resp);
        if over > 0.0 && !on { p.rect_stroke(r, 11.0, Stroke::new(1.5, c.active.gamma_multiply(over)), StrokeKind::Inside); }
        if on { p.rect_stroke(r.expand(4.0), 14.0, Stroke::new(2.5, c.accent), StrokeKind::Inside); }
        let film = movies.then(|| backend::movie(&name)).flatten();
        let weight = if on { S } else { R };
        theme::text(p, r.left() + 2.0, r.bottom() + 20.0, film.as_ref().map_or(&name, |f| &f.0), LABEL, weight, c.text, r.width() - 4.0);
        if let Some((_, year)) = film {
            let sub = if dir { year } else { format!("{year} · {}", backend::size(size)) };
            theme::text(p, r.left() + 2.0, r.bottom() + 37.0, &sub, SMALL, R, c.muted, r.width() - 4.0);
        }
        (resp.clicked() || resp.double_clicked()).then(|| (full, resp.double_clicked()))
    }

    fn list(&mut self, ui: &mut Ui, area: Rect, place: &Place) {
        const H: f32 = 56.0;
        let c = c();
        self.files.columns = 1;
        let mut acts = vec![];
        ui.scope_builder(UiBuilder::new().max_rect(area.expand2(vec2(8.0, 0.0))), |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let mut scroll = egui::ScrollArea::vertical().id_salt(("list", &place.id, &place.path, self.files.searched)).auto_shrink(false);
            if let Some(y) = self.offset(self.files.scrolled, 1, H, ui.max_rect().height()) { scroll = scroll.vertical_scroll_offset(y) }
            self.files.scrolled = scroll.show_rows(ui, H, self.files.shown.len(), |ui, rows| {
                for n in rows {
                    let (r, _) = ui.allocate_exact_size(vec2(area.width() + 16.0, H), Sense::hover());
                    let i = self.files.shown[n];
                    let full = self.files.full(i);
                    let e = &self.files.entries[i];
                    let (folder, name) = e.name.rsplit_once('/').map_or(("", e.name.as_str()), |(d, n)| (d, n));
                    let (name, dir, modified) = (name.to_string(), e.dir, e.modified);
                    let mut sub = if dir { "Folder".to_string() } else { backend::size(e.size) };
                    if !dir && e.modified > 0 { sub = format!("{sub} · {}", backend::date(e.modified)) }
                    if !folder.is_empty() { sub = format!("{folder} · {sub}") }
                    let on = self.files.picked.as_ref() == Some(&full);
                    let row = r.shrink2(vec2(0.0, 1.0));
                    let resp = theme::click(ui, row, Id::unique(("row", &full)), &name, 11);
                    if on { theme::rect(ui.painter(), row, 11, c.soft, None) } else { theme::hover_rect(ui, &resp, row, 11) }
                    let pic = Rect::from_min_size(r.min + vec2(8.0, 8.0), vec2(40.0, 40.0));
                    match (!dir).then(|| self.picture(place, &full, modified, false, false)).flatten() {
                        Some(tex) => theme::cover(ui.painter(), pic, 9, &tex),
                        None => theme::tile(ui.painter(), pic, if dir { Icon::Folder } else { icon_for(&name) }, false),
                    }
                    theme::text(ui.painter(), r.left() + 60.0, r.top() + 25.0, &name, BODY, if on { S } else { R }, c.text, area.width() - 70.0);
                    theme::text(ui.painter(), r.left() + 60.0, r.top() + 43.0, &sub, SMALL, R, c.muted, area.width() - 70.0);
                    if resp.clicked() || resp.double_clicked() { acts.push((full, resp.double_clicked())) }
                }
            }).state.clamped_offset().y;
        });
        for (full, open) in acts { self.clicked(place, full, open) }
    }

    /// After a move with the arrow keys: where to scroll so that the picked file is in view.
    fn offset(&mut self, now: f32, columns: usize, row: f32, height: f32) -> Option<f32> {
        if !std::mem::take(&mut self.files.reveal) { return None }
        let top = (self.files.position(self.files.picked.as_ref()?)? / columns) as f32 * row;
        Some(if top < now { top } else { (top + row + 16.0 - height).max(now) })
    }

    fn clicked(&mut self, place: &Place, full: String, open: bool) {
        self.files.picked = Some(full.clone());
        if open { self.open_file(place, &full) }
    }

    /// Double click or Enter.
    fn open_file(&mut self, place: &Place, full: &str) {
        let Some(e) = self.files.position(full).map(|n| &self.files.entries[self.files.shown[n]]) else { return };
        if e.dir { return self.files.go(&self.b.clone(), Some(place.at(full.to_string()))) }
        let local = self.b.local(&place.id, full);
        match (backend::kind(full), local) {
            (FileKind::Image, _) if backend::is_photo(full) => self.files.viewer = Some(full.to_string()),
            (FileKind::Other, Some(p)) => { system::reveal(&p); } // could be a program: not started by a double click here
            (_, Some(p)) => self.launch(&p),
            (FileKind::Video | FileKind::Audio, None) => self.play_in_browser(place, full),
            (_, None) => self.b.save(place.id.clone(), full.to_string()),
        }
    }

    fn launch(&mut self, p: &Path) {
        if !system::open(std::ffi::OsStr::new(&crate::plain(p))) { self.say("No program on this computer opens this file") }
    }

    /// The web page converts what a browser can't play, shows subtitles and remembers where you stopped.
    fn play_in_browser(&mut self, place: &Place, full: &str) {
        let path: Vec<_> = full.split('/').map(crate::pct).collect();
        system::open(format!("http://localhost:{}/#play={}/{}", self.b.s.port, place.id, path.join("/")).as_ref());
    }

    /// A small picture, if this file gets one: as on the web page, never for files on phones, which would be fetched whole.
    fn picture(&mut self, place: &Place, full: &str, modified: u64, dir: bool, movies: bool) -> Option<super::Picture> {
        if place.kind == "device" { return None }
        let wanted = if dir { movies && self.ffmpeg && backend::movie(full.rsplit('/').next().unwrap_or(full)).is_some() } else {
            match backend::kind(full) {
                FileKind::Image => self.ffmpeg || (place.kind == "disk" && backend::is_photo(full)),
                FileKind::Video => self.ffmpeg,
                _ => false,
            }
        };
        if !wanted { return None }
        let b = self.b.clone();
        self.pictures.get(&format!("{}|{full}|{modified}", place.id), |key| b.thumb(key, place.id.clone(), full.to_string(), dir))
    }

    /// What is picked and what can be done with it; the folder itself when nothing is.
    fn panel(&mut self, ui: &mut Ui, r: Rect, place: &Place) {
        let c = c();
        let p = ui.painter().clone();
        theme::rect(&p, r, 16, c.card, None);
        let inner = r.shrink(14.0);
        let item = self.files.picked.clone().and_then(|full| {
            let e = &self.files.entries[self.files.shown[self.files.position(&full)?]];
            Some((full, e.dir, e.size, e.modified))
        });
        let (full, dir, size, modified) = match item {
            Some((full, dir, size, modified)) => (full, dir, size, modified),
            None => return self.folder_panel(ui, inner, place),
        };
        let name = full.rsplit('/').next().unwrap_or(&full).to_string();
        let kind = backend::kind(&name);
        let local = self.b.local(&place.id, &full);

        // what can be done, from the bottom up
        enum Do { Open, Play, Launch, Browser, Save, Send, Reveal, Delete }
        let mut acts: Vec<(Do, &str, Icon, Kind)> = vec![];
        match (dir, kind, &local) {
            (true, ..) => acts.push((Do::Open, "Open", Icon::Folder, Kind::Primary)),
            (_, FileKind::Image, _) if backend::is_photo(&name) => acts.push((Do::Open, "Open", Icon::Image, Kind::Primary)),
            (_, FileKind::Video, Some(_)) => {
                acts.push((Do::Play, "Play", Icon::Play, Kind::Primary));
                acts.push((Do::Browser, "Play in browser", Icon::Globe, Kind::Plain));
            }
            (_, FileKind::Audio, Some(_)) => acts.push((Do::Play, "Play", Icon::Play, Kind::Primary)),
            (_, FileKind::Video | FileKind::Audio, None) => acts.push((Do::Browser, "Play in browser", Icon::Globe, Kind::Primary)),
            (_, FileKind::Document | FileKind::Image, Some(_)) => acts.push((Do::Launch, "Open", Icon::File, Kind::Primary)),
            _ => {}
        }
        if local.is_some() {
            acts.push((Do::Send, "Send to a device", Icon::Send, Kind::Plain));
            acts.push((Do::Reveal, system::SHOW_IN, Icon::Folder, Kind::Plain));
        } else if !dir {
            acts.push((Do::Save, "Save to Downloads", Icon::Download, if acts.is_empty() { Kind::Primary } else { Kind::Plain }));
        }
        if place.kind != "device" { acts.push((Do::Delete, "Delete", Icon::Trash, Kind::Danger)) }
        let first = inner.bottom() - acts.len() as f32 * 42.0 + 6.0;

        // picture, name, facts; a small window leaves the picture less room
        let shown = self.picture(place, &full, modified, dir, dir);
        let poster = shown.as_ref().map(|t| t.tex.aspect_ratio()).filter(|a| *a < 0.9); // upright: shown whole, not cropped
        let h = (if poster.is_some() { 230.0f32 } else if kind == FileKind::Video { 138.0 } else { 172.0 }).min(first - inner.top() - 110.0);
        let mut y = inner.top();
        if h > 60.0 {
            let pic = Rect::from_min_size(inner.min, vec2(inner.width(), h));
            match shown {
                Some(tex) => {
                    if let Some(a) = poster {
                        theme::rect(&p, pic, 11, c.hover, None);
                        theme::cover(&p, Rect::from_center_size(pic.center(), vec2(h * a, h)), 11, &tex);
                    } else {
                        theme::cover(&p, pic, 11, &tex);
                    }
                    if kind == FileKind::Video && !dir {
                        p.circle_filled(pic.center(), 24.0, Color32::from_black_alpha(130));
                        p.add(egui::Shape::convex_polygon([vec2(-7.0, -11.0), vec2(12.0, 0.0), vec2(-7.0, 11.0)].map(|v| pic.center() + v).to_vec(), Color32::WHITE, Stroke::NONE));
                    }
                }
                None => {
                    theme::rect(&p, pic, 11, c.soft, None);
                    theme::icon(&p, Rect::from_center_size(pic.center(), vec2(44.0, 44.0)), if dir { Icon::Folder } else { icon_for(&name) }, c.accent_text);
                }
            }
            y = pic.bottom() + 14.0;
        }
        let g = theme::layout(&p, &name, HEADLINE, S, c.text, inner.width() - 4.0, 2);
        p.galley(pos2(inner.left() + 2.0, y), g.clone(), c.text);
        y += g.size().y + 18.0;
        let key = format!("{}|{full}|{modified}", place.id);
        if !self.files.details.contains_key(&key) && !dir && place.kind != "device" {
            self.files.details.insert(key.clone(), String::new());
            self.b.details(key.clone(), place.id.clone(), full.clone());
        }
        let extra = self.files.details.get(&key).filter(|d| !d.is_empty());
        let facts = match (dir, extra) { (true, _) => "Folder".to_string(), (_, None) => backend::size(size), (_, Some(e)) => format!("{} · {e}", backend::size(size)) };
        theme::text(&p, inner.left() + 2.0, y, &facts, SMALL, R, c.muted, inner.width());
        if modified > 0 { theme::text(&p, inner.left() + 2.0, y + 18.0, &backend::date(modified), SMALL, R, c.muted, inner.width()); }

        for (i, (act, label, icon, look)) in acts.into_iter().enumerate() {
            let b = Rect::from_min_size(pos2(inner.left(), first + i as f32 * 42.0), vec2(inner.width(), 36.0));
            if !theme::button(ui, b, label, Some(icon), look).clicked() { continue }
            match (act, &local) {
                (Do::Open, _) => self.open_file(place, &full),
                (Do::Play | Do::Launch, Some(p)) => self.launch(p),
                (Do::Browser, _) => self.play_in_browser(place, &full),
                (Do::Save, _) => self.b.save(place.id.clone(), full.clone()),
                (Do::Send, Some(p)) => self.dialog = Some(Dialog::ChooseDevice(vec![p.clone()])),
                (Do::Reveal, Some(p)) => { system::reveal(p); }
                (Do::Delete, _) => self.ask_delete(place, &full, dir),
                _ => {}
            }
        }
    }

    fn folder_panel(&mut self, ui: &Ui, r: Rect, place: &Place) {
        let (c, p) = (c(), ui.painter());
        let name = place.path.rsplit('/').next().filter(|n| !n.is_empty()).unwrap_or(&place.name);
        theme::tile(p, Rect::from_min_size(r.min, vec2(52.0, 52.0)), if place.kind == "ftp" { Icon::Router } else { Icon::Folder }, false);
        let g = theme::layout(p, name, HEADLINE, S, c.text, r.width(), 2);
        p.galley(r.min + vec2(2.0, 66.0), g.clone(), c.text);
        let (dirs, files) = self.files.entries.iter().fold((0, 0), |(d, f), e| if e.dir { (d + 1, f) } else { (d, f + 1) });
        let total: u64 = self.files.entries.iter().map(|e| e.size * u64::from(!e.dir)).sum();
        let y = r.top() + 66.0 + g.size().y + 18.0;
        if self.files.status == Status::Ready && !self.files.searched {
            let mut parts = vec![];
            if dirs > 0 { parts.push(backend::count_of(dirs, "folder")) }
            if files > 0 { parts.push(backend::count_of(files, "file")) }
            theme::text(p, r.left() + 2.0, y, &parts.join(", "), SMALL, R, c.muted, r.width());
            if total > 0 { theme::text(p, r.left() + 2.0, y + 18.0, &backend::size(total), SMALL, R, c.muted, r.width()); }
        }
        let hint = theme::layout(p, "Pick a file to see what you can do with it. Double-click opens it.", SMALL, R, c.muted, r.width() - 4.0, 3);
        p.galley(pos2(r.left() + 2.0, y + 40.0), hint, c.muted);
        if let Some(dir) = self.b.local(&place.id, &place.path) {
            let b = Rect::from_min_size(pos2(r.left(), r.bottom() - 36.0), vec2(r.width(), 36.0));
            if theme::button(ui, b, system::SHOW_IN, Some(Icon::Folder), Kind::Plain).clicked() { self.launch(&dir) }
        }
    }

    fn ask_delete(&mut self, place: &Place, full: &str, dir: bool) {
        let name = full.rsplit('/').next().unwrap_or(full);
        let bin = if cfg!(windows) { "Recycle Bin" } else { "Trash" };
        let body = match (place.kind, dir) {
            ("ftp", _) => "This is permanent: a drive on the router has no Recycle Bin.".to_string(),
            (_, true) => format!("The folder and everything in it go to the {bin}."),
            _ => format!("It goes to the {bin}."),
        };
        self.dialog = Some(Dialog::Confirm { title: format!("Delete {name}?"), body, yes: "Delete", action: Action::Delete(place.id.clone(), full.to_string()) });
    }

    fn keys(&mut self, ui: &Ui, place: &Place) {
        if self.dialog.is_some() || ui.ctx().egui_wants_keyboard_input() { return }
        let hit = |k| ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k));
        let columns = self.files.columns.max(1) as isize;
        for (key, by) in [(Key::ArrowDown, columns), (Key::ArrowUp, -columns), (Key::ArrowRight, 1), (Key::ArrowLeft, -1)] {
            if hit(key) { self.files.step(by) }
        }
        if hit(Key::Backspace) || ui.input(|i| i.pointer.button_clicked(egui::PointerButton::Extra1)) { return self.files.go(&self.b.clone(), place.up()) }
        if hit(Key::F5) { self.files.load(&self.b) }
        let Some(full) = self.files.picked.clone() else { return };
        if hit(Key::Enter) { return self.open_file(place, &full) }
        if hit(Key::Escape) { self.files.picked = None }
        if hit(Key::Delete) && place.kind != "device" {
            let dir = self.files.position(&full).is_some_and(|n| self.files.entries[self.files.shown[n]].dir);
            self.ask_delete(place, &full, dir);
        }
    }

    /// One photo over the whole window; arrows step through the folder.
    pub fn draw_viewer(&mut self, ui: &mut Ui, full: Rect) {
        let (Some(place), Some(path)) = (self.files.place.clone(), self.files.viewer.clone()) else { return self.files.viewer = None };
        let photos: Vec<String> = self.files.shown.iter().map(|&i| self.files.full(i)).filter(|f| backend::is_photo(f)).collect();
        let Some(at) = photos.iter().position(|f| *f == path) else { return self.files.viewer = None };
        ui.painter().rect_filled(full, 0.0, Color32::BLACK);
        let strip = ui.interact(full.with_max_y(full.top() + 56.0), Id::unique("viewer bar"), Sense::drag());
        if strip.drag_started() { ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag) }

        // the photos on both sides are read ahead, so the next one is there at once
        let mut whole = None;
        for n in [at, at + 1, at.wrapping_sub(1)] {
            let Some(f) = photos.get(n) else { continue };
            let b = self.b.clone();
            let pic = self.pictures.get(&format!("whole|{}|{f}", place.id), |key| b.photo(key, place.id.clone(), f.clone()));
            if n == at { whole = pic }
        }
        let modified = self.files.position(&path).map_or(0, |n| self.files.entries[self.files.shown[n]].modified);
        let area = Rect::from_min_max(full.min + vec2(0.0, 56.0), full.max - vec2(0.0, 16.0));
        match whole.or_else(|| self.picture(&place, &path, modified, false, false)) {
            Some(pic) => {
                let size = pic.tex.size_vec2();
                let k = (area.width() / size.x).min(area.height() / size.y);
                let k = if size.x > 1000.0 { k.min(1.0 / ui.ctx().pixels_per_point() * 2.0) } else { k.min(3.0) };
                ui.painter().image(pic.tex.id(), Rect::from_center_size(area.center(), size * k), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            None => { ui.put(Rect::from_center_size(area.center(), vec2(30.0, 30.0)), egui::Spinner::new().color(Color32::GRAY)); }
        }

        let white = |r: Rect, icon, label: &str| {
            let resp = theme::click(ui, r, Id::unique(("viewer", label)), label, 20);
            theme::rect(ui.painter(), r, 20, Color32::from_white_alpha(if resp.hovered() { 60 } else { 28 }), None);
            theme::icon(ui.painter(), Rect::from_center_size(r.center(), vec2(18.0, 18.0)), icon, Color32::WHITE);
            resp.clicked()
        };
        let left = full.left() + if super::MAC { 90.0 } else { 24.0 };
        let name = path.rsplit('/').next().unwrap_or(&path);
        theme::text(ui.painter(), left, full.top() + 33.0, name, BODY, S, Color32::WHITE, full.width() - 260.0);
        theme::text_right(ui.painter(), full.right() - 76.0, full.top() + 33.0, &format!("{} of {}", at + 1, photos.len()), 13.0, R, Color32::from_gray(170));
        let key = |k| ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k));
        let close = white(Rect::from_center_size(pos2(full.right() - 36.0, full.top() + 28.0), vec2(36.0, 36.0)), Icon::Close, "Close") || key(Key::Escape);
        let side = |x| Rect::from_center_size(pos2(x, full.center().y), vec2(40.0, 40.0));
        let mut next = at;
        if at > 0 && (white(side(full.left() + 36.0), Icon::Left, "Previous photo") || key(Key::ArrowLeft)) { next -= 1 }
        if at + 1 < photos.len() && (white(side(full.right() - 36.0), Icon::Right, "Next photo") || key(Key::ArrowRight)) { next += 1 }
        if close {
            self.files.viewer = None;
        } else if next != at {
            // only the photos around the current one are kept whole
            self.pictures.all.retain(|k, _| !k.starts_with("whole|") || photos[next.saturating_sub(1)..(next + 2).min(photos.len())].iter().any(|f| k.ends_with(f.as_str())));
            (self.files.viewer, self.files.picked) = (Some(photos[next].clone()), Some(photos[next].clone()));
            self.files.reveal = true;
        }
    }
}
