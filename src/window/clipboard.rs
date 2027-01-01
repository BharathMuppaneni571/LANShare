//! Clipboard: notes and links that every connected device sees.

use super::{backend, icons::Icon, system, theme::{self, c, Kind, BODY, LABEL, R, S, SMALL}, Action, App, Dialog, PAD};
use eframe::egui::{self, pos2, vec2, Id, Key, Rect, Sense, Ui, UiBuilder};

impl App {
    pub fn draw_clipboard(&mut self, ui: &mut Ui, page: Rect) {
        let c = c();
        let p = ui.painter().clone();
        let (x, wide) = (page.left() + PAD, page.width() - 2.0 * PAD);
        let notes: Vec<crate::Text> = self.b.s.texts.lock().unwrap().iter().rev().cloned().collect();
        theme::text(&p, x, page.top() + 66.0, "Clipboard", theme::TITLE, S, c.text, 400.0);
        theme::text(&p, x, page.top() + 89.0, "Notes and links that every device on this Wi-Fi can see. Gone when LAN Share stops.", LABEL, R, c.muted, wide);

        // write one
        let id = Id::unique("note");
        let card = Rect::from_min_size(pos2(x, page.top() + 112.0), vec2(wide, 104.0));
        let card_clicked = ui.interact(card, id.with("card"), Sense::click()).on_hover_cursor(egui::CursorIcon::Text).clicked();
        let focused = ui.memory(|m| m.has_focus(id));
        theme::rect(&p, card, 14, c.surface, Some(if focused { c.accent } else { c.active }));
        let inner = Rect::from_min_max(card.min + vec2(4.0, 6.0), card.max - vec2(4.0, 48.0));
        let send_key = focused && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Enter));
        ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| egui::ScrollArea::vertical().id_salt("note").auto_shrink(false).show(ui, |ui| {
            let edit = egui::TextEdit::multiline(&mut self.note).id(id).frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(12, 4))).desired_rows(2)
                .desired_width(f32::INFINITY).hint_text("Type or paste text, a link, a note…").char_limit(crate::MAX_TEXT_CHARS);
            ui.add(edit);
        }));
        if card_clicked { ui.memory_mut(|m| m.request_focus(id)) } // after the field, which gives up its focus on a click outside
        let ready = !self.note.trim().is_empty();
        let r = Rect::from_min_size(pos2(card.right() - 92.0, card.bottom() - 42.0), vec2(80.0, 32.0));
        let send = ready && theme::button(ui, r, "Send", None, Kind::Primary).clicked();
        if !ready {
            theme::rect(&p, r, 16, c.hover, None);
            theme::text_center(&p, r.center().x, r.center().y + 5.0, "Send", theme::BODY, theme::S, c.muted, r.width());
        }
        let paste = Rect::from_min_size(pos2(card.right() - 190.0, card.bottom() - 42.0), vec2(90.0, 32.0));
        if theme::button(ui, paste, "Paste", Some(Icon::Clipboard), Kind::Plain).clicked() {
            ui.memory_mut(|m| m.request_focus(id));
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestPaste);
        }
        if send || ready && send_key {
            match crate::post_text(&self.b.s, &crate::computer_name(), &self.note) {
                Ok(()) => self.note.clear(),
                Err(e) => self.say(e),
            }
        }

        let area = Rect::from_min_max(pos2(x, card.bottom() + 20.0), page.max);
        if notes.is_empty() {
            self.notes_seen = 0;
            return theme::empty(ui, area, Icon::Clipboard, "Nothing here yet", "Send a link or a note, and it shows up on every device that has LAN Share open.");
        }
        // new ones keep their dot while this screen is open
        let id = Id::unique("new notes from");
        let since = match ui.data(|d| d.get_temp::<(f64, u64)>(id)).filter(|(at, _)| *at == self.since) {
            Some((_, seen)) => seen,
            None => self.notes_seen,
        };
        ui.data_mut(|d| d.insert_temp(id, (self.since, since)));
        self.notes_seen = notes[0].id;
        let me = crate::computer_name();

        ui.scope_builder(UiBuilder::new().max_rect(area), |ui| egui::ScrollArea::vertical().id_salt("notes").auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
            for (i, n) in notes.iter().enumerate() {
                let link = (n.text.starts_with("http://") || n.text.starts_with("https://")) && !n.text.contains(char::is_whitespace);
                let room = wide - 34.0 - if link { 160.0 } else { 60.0 };
                let g = theme::layout(ui.painter(), &n.text, BODY, R, if link { c.accent_text } else { c.text }, room, if link { 1 } else { 6 });
                let (r, _) = ui.allocate_exact_size(vec2(wide, g.size().y + 49.0), Sense::hover());
                let p = ui.painter();
                let over = ui.rect_contains_pointer(r) && self.dialog.is_none();
                if over { theme::rect(p, r, 12, c.hover, None) } else if i > 0 { theme::hairline(p, r.left() + 14.0, r.top() - 1.0, wide - 28.0) }
                if n.id > since && n.from != me { p.circle_filled(pos2(r.left() + 19.0, r.top() + 24.0), 3.5, c.accent); }
                let bottom = r.top() + 15.0 + g.size().y;
                p.galley(r.min + vec2(34.0, 15.0), g, c.text);
                let from = if n.from == me { "This computer" } else if n.from.is_empty() { "Someone" } else { &n.from };
                theme::text(p, r.left() + 34.0, bottom + 19.0, &format!("{from} · {}", backend::ago(n.at)), SMALL, R, c.muted, room);
                if theme::icon_button(ui, pos2(r.right() - 28.0, r.center().y), Icon::Copy, "Copy").clicked() {
                    ui.ctx().copy_text(n.text.clone());
                    self.say("Copied");
                }
                if link && theme::button_at(ui, r.right() - 56.0, r.center().y - 16.0, true, "Open link", None, Kind::Plain).0.clicked() { system::open(n.text.as_ref()); }
            }
            let (r, _) = ui.allocate_exact_size(vec2(wide, 56.0), Sense::hover());
            if theme::link(ui, r.right() - 4.0, r.top() + 28.0, true, "Clear all", c.muted).clicked() {
                self.dialog = Some(Dialog::Confirm { title: "Clear all notes?".into(), body: "They disappear from every device.".into(), yes: "Clear", action: Action::ClearNotes });
            }
        }));
    }
}
