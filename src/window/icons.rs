//! The web page's line icons, drawn from the same path data so both look alike. A small reader for the parts of SVG paths they use.

use eframe::egui::{pos2, vec2, Color32, Painter, Pos2, Rect, Shape, Stroke};
use std::{collections::HashMap, sync::{Arc, Mutex, OnceLock}};

macro_rules! icons {
    ($($name:ident: $path:literal),* $(,)?) => {
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
        pub enum Icon { $($name),* }
        #[cfg(test)]
        const ALL: &[Icon] = &[$(Icon::$name),*];
        fn data(i: Icon) -> &'static str { match i { $(Icon::$name => $path),* } }
    };
}

// 24x24, from src/index.html; circles and rounded rectangles are written as paths
icons! {
    Wifi: "M5 12.5a10 10 0 0 1 14 0M8.5 16a5 5 0 0 1 7 0M2 9a15 15 0 0 1 20 0M11 19.5a1 1 0 1 0 2 0a1 1 0 1 0-2 0z",
    Home: "M4 11 12 4l8 7v8a1 1 0 0 1-1 1h-4v-6H9v6H5a1 1 0 0 1-1-1z",
    Plus: "M12 5v14M5 12h14",
    Search: "M4 11a7 7 0 1 0 14 0a7 7 0 1 0-14 0zM20 20l-3.5-3.5",
    Download: "M12 4v12M7 11l5 5 5-5M4 17v2a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-2",
    Upload: "M12 16V4M7 9l5-5 5 5M4 17v2a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-2",
    Tv: "M5 5h14a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2zM8 20.5h8",
    Refresh: "M20 11a8 8 0 0 0-14.3-4L4 9M4 4.5V9h4.5M4 13a8 8 0 0 0 14.3 4L20 15M20 19.5V15h-4.5",
    Folder: "M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z",
    File: "M14 3H6a1 1 0 0 0-1 1v16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1V8zM14 3v5h5",
    Image: "M5 4h14a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2zM7 10a2 2 0 1 0 4 0a2 2 0 1 0-4 0zM21 16l-5-5-9 9",
    Video: "M5 5h9a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2zM16 10l5-3v10l-5-3",
    Audio: "M9 18V6l11-2v12M4 18a2.5 2.5 0 1 0 5 0a2.5 2.5 0 1 0-5 0zM15 16a2.5 2.5 0 1 0 5 0a2.5 2.5 0 1 0-5 0z",
    Laptop: "M5.5 5h13a1.5 1.5 0 0 1 1.5 1.5v8a1.5 1.5 0 0 1-1.5 1.5h-13A1.5 1.5 0 0 1 4 14.5v-8A1.5 1.5 0 0 1 5.5 5zM2 19h20",
    Phone: "M9 2.5h6a2 2 0 0 1 2 2v15a2 2 0 0 1-2 2H9a2 2 0 0 1-2-2v-15a2 2 0 0 1 2-2zM11 18.5h2",
    Right: "M9 6l6 6-6 6",
    Left: "M15 6l-6 6 6 6",
    Down: "M6 9l6 6 6-6",
    Router: "M5 13h14a2 2 0 0 1 2 2v3a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-3a2 2 0 0 1 2-2zM7 16.5h.2M11 16.5h.2M17 13V8M13.5 6a5 5 0 0 1 7 0",
    Close: "M6 6l12 12M18 6L6 18",
    Clipboard: "M8 4h8a2 2 0 0 1 2 2v13a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2zM9 4.5V3.5a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v1M9 10h6M9 14h4",
    Send: "M4 12L20 4l-6 16-3-7zM11 13l9-9",
    Copy: "M10 8h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-8a2 2 0 0 1-2-2v-8a2 2 0 0 1 2-2zM16 8V5a1 1 0 0 0-1-1H5a1 1 0 0 0-1 1v10a1 1 0 0 0 1 1h3",
    Trash: "M4 7h16M10 11v6M14 11v6M6 7l1 12a2 2 0 0 0 2 2h6a2 2 0 0 0 2-2l1-12M9 7V4h6v3",
    Grid: "M5 4h5a1 1 0 0 1 1 1v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1zM14 4h5a1 1 0 0 1 1 1v5a1 1 0 0 1-1 1h-5a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1zM5 13h5a1 1 0 0 1 1 1v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1v-5a1 1 0 0 1 1-1zM14 13h5a1 1 0 0 1 1 1v5a1 1 0 0 1-1 1h-5a1 1 0 0 1-1-1v-5a1 1 0 0 1 1-1z",
    List: "M9 6h11M9 12h11M9 18h11M4.5 6h.2M4.5 12h.2M4.5 18h.2",
    Play: "M8 5.5v13l10.5-6.5z",
    Globe: "M3 12a9 9 0 1 0 18 0a9 9 0 1 0-18 0zM3 12h18M12 3c3 3 3 15 0 18M12 3c-3 3-3 15 0 18",
    Check: "M5 12.5l4.5 4.5L19 7.5",
    Gear: "M9 12a3 3 0 1 0 6 0a3 3 0 1 0-6 0zM19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z",
}

type Lines = Arc<Vec<(Vec<Pos2>, bool)>>; // (points, closed)

pub fn paint(p: &Painter, r: Rect, which: Icon, color: Color32, width: f32) {
    static CACHE: OnceLock<Mutex<HashMap<Icon, Lines>>> = OnceLock::new();
    let lines = CACHE.get_or_init(Default::default).lock().unwrap().entry(which).or_insert_with(|| Arc::new(read(data(which)))).clone();
    let k = r.width() / 24.0;
    for (points, closed) in lines.iter() {
        let points: Vec<Pos2> = points.iter().map(|q| r.min + q.to_vec2() * k).collect();
        if *closed {
            p.add(Shape::closed_line(points, Stroke::new(width, color)));
        } else {
            for end in [points[0], points[points.len() - 1]] {
                p.circle_filled(end, width / 2.0, color); // round ends
            }
            p.add(Shape::line(points, Stroke::new(width, color)));
        }
    }
}

/// The path as straight pieces. Reads M, L, H, V, A, C and Z in both forms, which is all the icons use.
fn read(d: &str) -> Vec<(Vec<Pos2>, bool)> {
    let b = d.as_bytes();
    let mut i = 0;
    let mut out: Vec<(Vec<Pos2>, bool)> = vec![];
    let (mut at, mut cmd) = (Pos2::ZERO, b'M');
    while i < b.len() {
        if b[i].is_ascii_alphabetic() {
            cmd = b[i];
            i += 1;
        } else if b[i] == b' ' || b[i] == b',' {
            i += 1;
            continue;
        }
        let rel = cmd.is_ascii_lowercase();
        let from = if rel { at.to_vec2() } else { vec2(0.0, 0.0) };
        let count = match cmd.to_ascii_uppercase() { b'H' | b'V' => 1, b'M' | b'L' => 2, b'C' => 6, b'A' => 7, _ => 0 };
        let mut n = [0f32; 7];
        for (k, v) in n.iter_mut().take(count).enumerate() {
            *v = number(b, &mut i, count == 7 && (k == 3 || k == 4));
        }
        match cmd.to_ascii_uppercase() {
            b'M' => {
                at = pos2(n[0], n[1]) + from;
                out.push((vec![at], false));
                cmd = if rel { b'l' } else { b'L' }; // more pairs after a move are lines
                continue;
            }
            b'L' => at = pos2(n[0], n[1]) + from,
            b'H' => at.x = n[0] + from.x,
            b'V' => at.y = n[0] + from.y,
            b'C' => {
                let (a, q, w, e) = (at, pos2(n[0], n[1]) + from, pos2(n[2], n[3]) + from, pos2(n[4], n[5]) + from);
                for k in 1..16 {
                    let t = k as f32 / 16.0;
                    let u = 1.0 - t;
                    let v = a.to_vec2() * (u * u * u) + q.to_vec2() * (3.0 * u * u * t) + w.to_vec2() * (3.0 * u * t * t) + e.to_vec2() * (t * t * t);
                    out.last_mut().unwrap().0.push(v.to_pos2());
                }
                at = e;
            }
            b'A' => {
                let to = pos2(n[5], n[6]) + from;
                arc(&mut out.last_mut().unwrap().0, at, to, n[0], n[3] != 0.0, n[4] != 0.0);
                at = to;
            }
            _ => {
                let last = out.last_mut().unwrap();
                last.1 = true;
                at = last.0[0];
                if last.0.len() > 1 && last.0[last.0.len() - 1].distance(at) < 0.01 {
                    last.0.pop(); // the closing line is drawn anyway
                }
                continue;
            }
        }
        out.last_mut().unwrap().0.push(at);
    }
    out
}

fn number(b: &[u8], i: &mut usize, flag: bool) -> f32 {
    while matches!(b.get(*i), Some(b' ' | b',')) {
        *i += 1;
    }
    let start = *i;
    if flag {
        *i += 1; // arc flags may be written without a space after them
    } else {
        let mut dot = false;
        while let Some(&ch) = b.get(*i) {
            let sign = ch == b'-' && *i == start;
            if !(ch.is_ascii_digit() || sign || (ch == b'.' && !dot)) { break }
            dot |= ch == b'.';
            *i += 1;
        }
    }
    std::str::from_utf8(&b[start..*i]).unwrap().parse().expect("number in an icon")
}

/// A circular arc (rx = ry in every icon), without its end points.
fn arc(out: &mut Vec<Pos2>, a: Pos2, b: Pos2, r: f32, large: bool, sweep: bool) {
    let half = (b - a) / 2.0;
    let r = r.max(half.length());
    let h = (r * r - half.length_sq()).max(0.0).sqrt() * if large == sweep { -1.0 } else { 1.0 };
    let mid = a + half;
    let center = mid + half.normalized().rot90() * -h;
    let (s, e) = ((a - center).angle(), (b - center).angle());
    let mut turn = e - s;
    if sweep && turn < 0.0 { turn += std::f32::consts::TAU }
    if !sweep && turn > 0.0 { turn -= std::f32::consts::TAU }
    let steps = ((turn.abs() * r.sqrt() * 3.0).ceil() as usize).clamp(3, 40);
    for k in 1..steps {
        let t = s + turn * k as f32 / steps as f32;
        out.push(center + vec2(t.cos(), t.sin()) * r);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_reads_and_stays_in_its_box() {
        for &i in ALL {
            let lines = read(data(i));
            assert!(!lines.is_empty(), "{i:?}");
            for (points, _) in lines {
                assert!(points.len() > 1, "{i:?}");
                assert!(points.iter().all(|p| (0.5..=23.5).contains(&p.x) && (0.5..=23.5).contains(&p.y)), "{i:?} {points:?}");
            }
        }
    }

    #[test]
    fn arcs_bend_the_right_way() {
        // half circle from (4,11) to (18,11), anticlockwise on screen: passes below the centre
        let lines = read("M4 11a7 7 0 1 0 14 0");
        let lowest = lines[0].0.iter().map(|p| p.y).fold(0.0, f32::max);
        assert!((lowest - 18.0).abs() < 0.3, "{lowest}");
    }
}
