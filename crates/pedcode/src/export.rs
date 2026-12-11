//! Output formats: SVG, JSON and linkage-format PED.

use crate::layout::{resolve, Graph};
use crate::model::*;
use crate::scene::{Anchor, Prim, Scene};

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

pub fn svg(scene: &Scene) -> String {
    let m = 20.0;
    let [x0, y0, x1, y1] = scene.bounds;
    let (w, h) = (x1 - x0 + 2.0 * m, y1 - y0 + 2.0 * m);
    let mut s = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{:.1} {:.1} {:.1} {:.1}\" width=\"{:.0}\" height=\"{:.0}\" font-family=\"Helvetica, Arial, sans-serif\">\n<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" fill=\"white\"/>\n",
        x0 - m, y0 - m, w, h, w, h, x0 - m, y0 - m, w, h
    );
    for p in &scene.prims {
        match p {
            Prim::Line { a, b, dash } => {
                let d = if *dash { " stroke-dasharray=\"5 4\"" } else { "" };
                s.push_str(&format!(
                    "<line x1=\"{:.1}\" y1=\"{:.1}\" x2=\"{:.1}\" y2=\"{:.1}\" stroke=\"black\" stroke-width=\"1.5\"{}/>\n",
                    a[0], a[1], b[0], b[1], d
                ));
            }
            Prim::Poly { pts, fill, stroke } => {
                let pts: Vec<String> = pts.iter().map(|q| format!("{:.1},{:.1}", q[0], q[1])).collect();
                let f = fill.map_or("none".to_string(), |c| format!("rgb({},{},{})", c[0], c[1], c[2]));
                let st = if *stroke { " stroke=\"black\" stroke-width=\"1.5\"" } else { "" };
                s.push_str(&format!("<polygon points=\"{}\" fill=\"{}\"{}/>\n", pts.join(" "), f, st));
            }
            Prim::Circle { c, r } => s.push_str(&format!(
                "<circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"{:.1}\" fill=\"none\" stroke=\"black\" stroke-width=\"1.5\"/>\n",
                c[0], c[1], r
            )),
            Prim::Text { p, s: t, size, anchor, bold } => {
                let a = if *anchor == Anchor::Middle { "middle" } else { "start" };
                let w = if *bold { " font-weight=\"bold\"" } else { "" };
                s.push_str(&format!(
                    "<text x=\"{:.1}\" y=\"{:.1}\" font-size=\"{}\" text-anchor=\"{}\"{}>{}</text>\n",
                    p[0], p[1], size, a, w, esc(t)
                ));
            }
        }
    }
    s.push_str("</svg>\n");
    s
}

/// The pedigree with resolved positions and computed generations.
pub fn json(p: &Pedigree) -> String {
    let g = Graph::new(p);
    let mut v = serde_json::to_value(p).unwrap();
    v["layout"] = serde_json::to_value(resolve(p)).unwrap();
    v["layout_axes"] = serde_json::json!({"x": "slot, 1.0 = one symbol slot", "y": "generation, 1.0 = generation I"});
    if let Some(gens) = g.generations() {
        let m: std::collections::BTreeMap<&str, i32> = p.individuals.iter().zip(gens).map(|(i, g)| (i.id.as_str(), g)).collect();
        v["generations"] = serde_json::to_value(m).unwrap();
    }
    serde_json::to_string_pretty(&v).unwrap()
}

/// Linkage PED: family, id, father, mother, sex (1 male, 2 female, 0 unknown), affected (2 yes, 1 no).
pub fn ped(p: &Pedigree) -> String {
    let g = Graph::new(p);
    let fam = p.family.as_deref().unwrap_or("FAM");
    let sex = |i: &Individual| match (i.sex, i.gender) {
        (Some(Sex::AMAB), _) | (None, Gender::Man) => 1,
        (Some(Sex::AFAB), _) | (None, Gender::Woman) => 2,
        _ => 0,
    };
    let mut out = String::new();
    for (n, i) in p.individuals.iter().enumerate() {
        let (mut father, mut mother) = ("0", "0");
        if let Some(u) = g.parents[n] {
            let (a, b, _) = &g.unions[u];
            for q in [Some(*a), *b].into_iter().flatten() {
                match sex(&p.individuals[q]) {
                    1 => father = &p.individuals[q].id,
                    2 => mother = &p.individuals[q].id,
                    _ => {}
                }
            }
        }
        let aff = if i.diagnoses.is_empty() { 1 } else { 2 };
        out.push_str(&format!("{}\t{}\t{}\t{}\t{}\t{}\n", fam, i.id, father, mother, sex(i), aff));
    }
    out
}

/// Helvetica advance widths (1/1000 em) for the characters 32..=126.
const HELVETICA: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778,
    667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];

/// Text as WinAnsi bytes (what the built-in PDF fonts can show) and its width in 1/1000 em.
fn winansi(t: &str) -> (Vec<u8>, f64) {
    let mut bytes = Vec::new();
    let mut width = 0.0;
    for ch in t.chars() {
        let (b, w) = match ch {
            ' '..='~' => (ch as u8, HELVETICA[ch as usize - 32]),
            '\u{2212}' | '\u{2013}' => (0x96, 556),
            '\u{2014}' => (0x97, 1000),
            '\u{2026}' => (0x85, 1000),
            '\u{2018}' => (0x91, 222),
            '\u{2019}' => (0x92, 222),
            '\u{201C}' => (0x93, 333),
            '\u{201D}' => (0x94, 333),
            '\u{A0}'..='\u{FF}' => (ch as u8, 556),
            _ => (b'?', 556),
        };
        bytes.push(b);
        width += w as f64;
    }
    (bytes, width)
}

/// The drawing as a one-page vector PDF, the page sized to the pedigree (1 unit = 1 pt).
/// Text uses the built-in Helvetica, so characters outside Latin-1 print as `?`.
pub fn pdf(scene: &Scene) -> Vec<u8> {
    let m = 20.0;
    let [x0, y0, x1, y1] = scene.bounds;
    let (w, h) = (x1 - x0 + 2.0 * m, y1 - y0 + 2.0 * m);
    // Flip the y axis so scene coordinates (y down) can be used as they are.
    let mut c = format!("1 0 0 -1 {:.2} {:.2} cm\n1.5 w\n0 G\n", m - x0, h - m + y0);
    let path = |pts: &[[f64; 2]]| {
        let mut s = String::new();
        for (n, q) in pts.iter().enumerate() {
            s.push_str(&format!("{:.2} {:.2} {} ", q[0], q[1], if n == 0 { "m" } else { "l" }));
        }
        s
    };
    for p in &scene.prims {
        match p {
            Prim::Line { a, b, dash } => {
                let (on, off) = if *dash { ("[5 4] 0 d ", "[] 0 d ") } else { ("", "") };
                c.push_str(&format!("{on}{}S {off}\n", path(&[*a, *b])));
            }
            Prim::Poly { pts, fill, stroke } => {
                let op = match (fill, stroke) {
                    (Some(f), true) => format!("{:.3} {:.3} {:.3} rg B", f[0] as f64 / 255.0, f[1] as f64 / 255.0, f[2] as f64 / 255.0),
                    (Some(f), false) => format!("{:.3} {:.3} {:.3} rg f", f[0] as f64 / 255.0, f[1] as f64 / 255.0, f[2] as f64 / 255.0),
                    (None, true) => "S".to_string(),
                    (None, false) => "n".to_string(),
                };
                // The fill colour must be set before the path is painted.
                let (set, paint) = op.rsplit_once(' ').map_or((String::new(), op.clone()), |(a, b)| (format!("{a} "), b.to_string()));
                c.push_str(&format!("{set}{}h {paint}\n", path(pts)));
            }
            Prim::Circle { c: o, r } => {
                // Four Bezier arcs.
                let k = 0.5523 * r;
                let (x, y) = (o[0], o[1]);
                c.push_str(&format!(
                    "{:.2} {:.2} m {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c h S\n",
                    x + r, y,
                    x + r, y + k, x + k, y + r, x, y + r,
                    x - k, y + r, x - r, y + k, x - r, y,
                    x - r, y - k, x - k, y - r, x, y - r,
                    x + k, y - r, x + r, y - k, x + r, y
                ));
            }
            Prim::Text { p, s, size, anchor, bold } => {
                let (bytes, width) = winansi(s);
                let width = width / 1000.0 * size * if *bold { 1.06 } else { 1.0 };
                let x = if *anchor == Anchor::Middle { p[0] - width / 2.0 } else { p[0] };
                let mut lit = String::new();
                for b in bytes {
                    match b {
                        b'(' | b')' | b'\\' => lit.push_str(&format!("\\{}", b as char)),
                        32..=126 => lit.push(b as char),
                        _ => lit.push_str(&format!("\\{b:03o}")),
                    }
                }
                // Undo the page flip for the glyphs.
                c.push_str(&format!("BT /F{} {size} Tf 0 g 1 0 0 -1 {:.2} {:.2} Tm ({lit}) Tj ET\n", if *bold { 2 } else { 1 }, x, p[1]));
            }
        }
    }
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w:.2} {h:.2}] /Contents 4 0 R /Resources << /Font << /F1 5 0 R /F2 6 0 R >> >> >>"),
        format!("<< /Length {} >>\nstream\n{c}endstream", c.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_string(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>".to_string(),
    ];
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (n, o) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n{o}\nendobj\n", n + 1).bytes());
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).bytes());
    offsets.iter().for_each(|o| out.extend(format!("{o:010} 00000 n \n").bytes()));
    out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1).bytes());
    out
}
