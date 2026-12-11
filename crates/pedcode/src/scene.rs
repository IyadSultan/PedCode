//! Turns a pedigree plus positions into drawing primitives. The SVG writer and
//! the interactive viewer both paint this one list, so they always agree.

use crate::layout::roman;
use crate::model::*;
use std::collections::BTreeMap;

/// Pixels per slot (x axis) and per generation (y axis); symbol half-size.
pub const SX: f64 = 90.0;
pub const SY: f64 = 170.0;
pub const R: f64 = 20.0;

pub type Pt = [f64; 2];

pub fn to_px(p: Pos) -> Pt {
    [p.x * SX, (p.y - 1.0) * SY]
}

pub fn from_px(q: Pt) -> Pos {
    Pos { x: q[0] / SX, y: q[1] / SY + 1.0 }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Anchor {
    Start,
    Middle,
}

#[derive(Clone, Debug)]
pub enum Prim {
    Line { a: Pt, b: Pt, dash: bool },
    /// Closed convex polygon.
    Poly { pts: Vec<Pt>, fill: Option<[u8; 3]>, stroke: bool },
    /// Outline only.
    Circle { c: Pt, r: f64 },
    Text { p: Pt, s: String, size: f64, anchor: Anchor, bold: bool },
}

pub struct Scene {
    pub prims: Vec<Prim>,
    /// Individual id and symbol centre, for hit testing.
    pub hits: Vec<(String, Pt)>,
    /// min x, min y, max x, max y.
    pub bounds: [f64; 4],
}

const PALETTE: [[u8; 3]; 6] = [[0, 0, 0], [192, 57, 43], [36, 113, 163], [30, 132, 73], [183, 149, 11], [125, 60, 152]];

pub fn condition_color(p: &Pedigree, k: usize) -> [u8; 3] {
    let hex = p.conditions[k].color.as_deref().and_then(|c| {
        let c = c.strip_prefix('#')?;
        let v = u32::from_str_radix(c, 16).ok()?;
        (c.len() == 6).then_some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
    });
    hex.unwrap_or(PALETTE[k % PALETTE.len()])
}

pub fn class_name(c: Class) -> &'static str {
    match c {
        Class::P => "pathogenic",
        Class::LP => "likely pathogenic",
        Class::VUS => "uncertain significance",
        Class::LB => "likely benign",
        Class::B => "benign",
    }
}

/// Keep the part of a convex polygon on the positive side of the line through `c` with normal `n`.
fn clip(poly: &[Pt], c: Pt, n: Pt) -> Vec<Pt> {
    let side = |p: &Pt| (p[0] - c[0]) * n[0] + (p[1] - c[1]) * n[1];
    let mut out = Vec::new();
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let (sa, sb) = (side(&a), side(&b));
        if sa >= 0.0 {
            out.push(a);
        }
        if (sa > 0.0 && sb < 0.0) || (sa < 0.0 && sb > 0.0) {
            let t = sa / (sa - sb);
            out.push([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]);
        }
    }
    out
}

fn ngon(c: Pt, r: f64, n: usize) -> Vec<Pt> {
    (0..n)
        .map(|i| {
            let t = i as f64 / n as f64 * std::f64::consts::TAU;
            [c[0] + r * t.cos(), c[1] + r * t.sin()]
        })
        .collect()
}

fn is_loss(k: Kind) -> bool {
    matches!(k, Kind::Sab | Kind::Top | Kind::Ectopic)
}

fn half(i: &Individual) -> f64 {
    if is_loss(i.kind) {
        12.0
    } else {
        R
    }
}

fn shape(i: &Individual, c: Pt) -> Vec<Pt> {
    let [x, y] = c;
    if is_loss(i.kind) {
        return vec![[x, y - 12.0], [x + 13.0, y + 10.0], [x - 13.0, y + 10.0]];
    }
    match i.gender {
        Gender::Man => vec![[x - R, y - R], [x + R, y - R], [x + R, y + R], [x - R, y + R]],
        Gender::Woman => ngon(c, R, 48),
        _ => {
            let d = R * 1.2;
            vec![[x, y - d], [x + d, y], [x, y + d], [x - d, y]]
        }
    }
}

fn gene_label(p: &Pedigree, g: &Genotype) -> String {
    let Some(v) = p.variant(&g.variant) else { return g.variant.clone() };
    let name = if p.variants.iter().filter(|o| o.gene == v.gene).count() > 1 {
        format!("{}:{}", v.gene, v.id)
    } else {
        v.gene.clone()
    };
    let zyg = match g.zygosity {
        Zygosity::Neg => return format!("{} neg", name),
        Zygosity::Obligate => return format!("{} obligate", name),
        Zygosity::Hom => " hom",
        Zygosity::Hemi => " hemi",
        Zygosity::Het => "",
    };
    match v.class {
        Class::P | Class::LP => format!("{}+{} ({:?})", name, zyg, v.class),
        c => format!("{} {:?}{}", name, c, zyg),
    }
}

fn text_lines(p: &Pedigree, i: &Individual) -> Vec<String> {
    let mut l = vec![i.id.clone()];
    l.extend(i.label.clone());
    let mut vital: Vec<String> = Vec::new();
    match i.kind {
        Kind::Stillbirth => vital.push("SB".into()),
        Kind::Sab => vital.push("SAB".into()),
        Kind::Top => vital.push("TOP".into()),
        Kind::Ectopic => vital.push("ECT".into()),
        _ => {}
    }
    vital.extend(i.ga.clone());
    vital.extend(i.born.as_ref().map(|b| format!("b. {}", b)));
    vital.extend(i.died.as_ref().map(|d| format!("d. {}", d)));
    vital.extend(i.age_at_death.as_ref().map(|d| format!("d. {}", d)));
    vital.extend(i.age.clone());
    if !vital.is_empty() {
        l.push(vital.join(", "));
    }
    l.extend(i.sex.map(|s| format!("{:?}", s)));
    for dx in &i.diagnoses {
        l.push(match &dx.age {
            Some(a) => format!("{} dx {}", dx.condition, a),
            None => dx.condition.clone(),
        });
    }
    for g in &i.genotypes {
        l.push(gene_label(p, g));
    }
    l.extend(i.evaluation.clone());
    l
}

pub fn build(p: &Pedigree, pos: &BTreeMap<String, Pos>) -> Scene {
    let mut prims: Vec<Prim> = Vec::new();
    let c: Vec<Pt> = p.individuals.iter().map(|i| pos.get(&i.id).map_or([0.0, 0.0], |q| to_px(*q))).collect();
    let line = |a: Pt, b: Pt| Prim::Line { a, b, dash: false };
    let text = |p: Pt, s: &str, size: f64, anchor: Anchor, bold: bool| Prim::Text { p, s: s.to_string(), size, anchor, bold };
    let no_kids = |prims: &mut Vec<Prim>, at: Pt, kind: NoChildren| {
        prims.push(line(at, [at[0], at[1] + 12.0]));
        prims.push(line([at[0] - 8.0, at[1] + 12.0], [at[0] + 8.0, at[1] + 12.0]));
        if kind == NoChildren::Infertile {
            prims.push(line([at[0] - 8.0, at[1] + 16.0], [at[0] + 8.0, at[1] + 16.0]));
        }
    };

    // Relationship, descent, sibship and individual lines.
    for (un, u) in p.unions.iter().enumerate() {
        let Some(a) = p.index(&u.a) else { continue };
        let b = u.b.as_deref().and_then(|b| p.index(b));
        let anchor = match b {
            Some(b) => {
                let (pa, pb) = (c[a], c[b]);
                let (dx, dy) = (pb[0] - pa[0], pb[1] - pa[1]);
                let len = (dx * dx + dy * dy).sqrt().max(1.0);
                let (nx, ny) = (-dy / len * 3.0, dx / len * 3.0);
                if u.consanguineous {
                    prims.push(line([pa[0] + nx, pa[1] + ny], [pb[0] + nx, pb[1] + ny]));
                    prims.push(line([pa[0] - nx, pa[1] - ny], [pb[0] - nx, pb[1] - ny]));
                } else {
                    prims.push(line(pa, pb));
                }
                let m = [(pa[0] + pb[0]) / 2.0, (pa[1] + pb[1]) / 2.0];
                if u.separated {
                    for off in [-3.0, 3.0] {
                        prims.push(line([m[0] + off - 4.0, m[1] + 9.0], [m[0] + off + 4.0, m[1] - 9.0]));
                    }
                }
                m
            }
            None => c[a],
        };
        if let Some(k) = u.no_children {
            no_kids(&mut prims, anchor, k);
        }
        let kids: Vec<usize> = u.children.iter().filter_map(|k| p.index(k)).collect();
        if kids.is_empty() {
            continue;
        }
        let top = |k: usize| c[k][1] - half(&p.individuals[k]);
        // Sibships of the same person get staggered bars so they do not read as one.
        let shares = |o: &Union| [Some(&o.a), o.b.as_ref()].into_iter().flatten().any(|x| x == &u.a || Some(x) == u.b.as_ref());
        let earlier = p.unions[..un].iter().filter(|o| !o.children.is_empty() && shares(o)).count();
        let bar_y = kids.iter().map(|&k| top(k)).fold(f64::INFINITY, f64::min) - 24.0 + 8.0 * earlier.min(2) as f64;
        let mut xs = vec![anchor[0]];
        let mut in_twins = vec![false; kids.len()];
        for t in &p.twins {
            let m: Vec<usize> = t.members.iter().filter_map(|m| p.index(m)).filter(|m| kids.contains(m)).collect();
            if m.len() < 2 {
                continue;
            }
            let apex = [m.iter().map(|&k| c[k][0]).sum::<f64>() / m.len() as f64, bar_y];
            xs.push(apex[0]);
            for &k in &m {
                in_twins[kids.iter().position(|&x| x == k).unwrap()] = true;
                prims.push(line(apex, [c[k][0], top(k)]));
            }
            let on = |k: usize| [apex[0] + (c[k][0] - apex[0]) * 0.6, bar_y + (top(k) - bar_y) * 0.6];
            match t.zygosity {
                TwinType::Mz => prims.push(line(on(m[0]), on(*m.last().unwrap()))),
                TwinType::Unknown => prims.push(text([apex[0], bar_y + 22.0], "?", 12.0, Anchor::Middle, false)),
                TwinType::Dz => {}
            }
        }
        for (n, &k) in kids.iter().enumerate() {
            if !in_twins[n] {
                xs.push(c[k][0]);
                let dash = p.individuals[k].adopted == Some(Adopted::In);
                prims.push(Prim::Line { a: [c[k][0], bar_y], b: [c[k][0], top(k)], dash });
            }
        }
        let (x0, x1) = xs.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &x| (lo.min(x), hi.max(x)));
        prims.push(line(anchor, [anchor[0], bar_y]));
        prims.push(line([x0, bar_y], [x1, bar_y]));
    }

    // Symbols and their annotations.
    let mut hits = Vec::new();
    let mut text_bottom = f64::NEG_INFINITY;
    let nc = p.conditions.len();
    for (n, i) in p.individuals.iter().enumerate() {
        let [x, y] = c[n];
        let r = half(i);
        let pts = shape(i, c[n]);
        prims.push(Prim::Poly { pts: pts.clone(), fill: Some([255, 255, 255]), stroke: false });
        for dx in &i.diagnoses {
            let Some(k) = p.conditions.iter().position(|cd| cd.code == dx.condition) else { continue };
            let mut part = pts.clone();
            if nc > 1 {
                // Each condition owns a fixed sector, starting at 12 o'clock.
                let t1 = -std::f64::consts::FRAC_PI_2 + k as f64 / nc as f64 * std::f64::consts::TAU;
                let t2 = t1 + std::f64::consts::TAU / nc as f64;
                part = clip(&part, c[n], [-t1.sin(), t1.cos()]);
                part = clip(&part, c[n], [t2.sin(), -t2.cos()]);
            }
            if part.len() >= 3 {
                prims.push(Prim::Poly { pts: part, fill: Some(condition_color(p, k)), stroke: false });
            }
        }
        if i.gender == Gender::Woman && !is_loss(i.kind) {
            prims.push(Prim::Circle { c: c[n], r: R });
        } else {
            prims.push(Prim::Poly { pts, fill: None, stroke: true });
        }
        match i.carrier {
            Some(CarrierMark::Carrier) => prims.push(Prim::Poly { pts: ngon(c[n], 4.0, 16), fill: Some([0, 0, 0]), stroke: false }),
            Some(CarrierMark::Presymptomatic) => prims.push(line([x, y - r], [x, y + r])),
            None => {}
        }
        let mut inside: Vec<&str> = Vec::new();
        inside.extend(i.count.as_deref());
        if i.kind == Kind::Pregnancy {
            inside.push("P");
        }
        if i.donor.is_some() {
            inside.push("D");
        }
        if i.surrogate {
            inside.push("S");
        }
        if !inside.is_empty() {
            prims.push(text([x, y + 5.0], &inside.join(""), 14.0, Anchor::Middle, false));
        }
        if i.deceased || i.kind == Kind::Top {
            let e = r + 7.0;
            prims.push(line([x - e, y + e], [x + e, y - e]));
        }
        if i.adopted.is_some() {
            for s in [-1.0, 1.0] {
                let (xi, xo) = (x + s * (r + 4.0), x + s * (r + 8.0));
                prims.push(line([xi, y - r - 3.0], [xo, y - r - 3.0]));
                prims.push(line([xo, y - r - 3.0], [xo, y + r + 3.0]));
                prims.push(line([xo, y + r + 3.0], [xi, y + r + 3.0]));
            }
        }
        // Arrow at the lower left, or lower right when a partner's line occupies the left.
        let partner_x = |u: &Union| {
            let other = if u.a == i.id { u.b.as_deref() } else { (u.b.as_deref() == Some(&i.id)).then_some(u.a.as_str()) };
            other.and_then(|o| p.index(o)).map(|o| c[o][0])
        };
        let px: Vec<f64> = p.unions.iter().filter_map(partner_x).collect();
        let s = if px.iter().any(|&q| q < x) && !px.iter().any(|&q| q > x) { 1.0 } else { -1.0 };
        if i.proband || i.consultand {
            let (tail, tip) = ([x + s * (r + 26.0), y + r + 20.0], [x + s * (r + 4.0), y + r + 2.0]);
            let (dx, dy) = (tip[0] - tail[0], tip[1] - tail[1]);
            let len = (dx * dx + dy * dy).sqrt();
            let (ux, uy) = (dx / len, dy / len);
            let base = [tip[0] - ux * 9.0, tip[1] - uy * 9.0];
            prims.push(line(tail, base));
            let head = vec![tip, [base[0] - uy * 4.0, base[1] + ux * 4.0], [base[0] + uy * 4.0, base[1] - ux * 4.0]];
            prims.push(Prim::Poly { pts: head, fill: Some([0, 0, 0]), stroke: false });
            if i.proband {
                prims.push(text([tail[0] + s * 6.0, tail[1] + 8.0], "P", 12.0, Anchor::Middle, true));
            }
        }
        if i.documented {
            prims.push(text([x - r - 8.0, y - r + 10.0], "*", 16.0, Anchor::Middle, true));
        }
        let class = |g: &Genotype| p.variant(&g.variant).map(|v| v.class);
        let carried = |g: &&Genotype| matches!(g.zygosity, Zygosity::Het | Zygosity::Hom | Zygosity::Hemi);
        if i.genotypes.iter().filter(carried).any(|g| matches!(class(g), Some(Class::P | Class::LP))) {
            prims.push(text([x + r + 4.0, y - r + 6.0], "+", 16.0, Anchor::Start, true));
        } else if !i.genotypes.is_empty() && i.genotypes.iter().all(|g| g.zygosity == Zygosity::Neg) {
            prims.push(text([x + r + 4.0, y - r + 6.0], "\u{2212}", 16.0, Anchor::Start, true));
        }
        let mut ty = y + r + 15.0;
        if let Some(k) = i.no_children {
            no_kids(&mut prims, [x, y + r], k);
            ty += 18.0;
        }
        for (k, s) in text_lines(p, i).iter().enumerate() {
            prims.push(text([x, ty], s, 11.0, Anchor::Middle, k == 0));
            ty += 13.0;
        }
        text_bottom = text_bottom.max(ty);
        hits.push((i.id.clone(), c[n]));
    }

    if !c.is_empty() {
        let left = c.iter().map(|q| q[0]).fold(f64::INFINITY, f64::min) - 80.0;
        let top = c.iter().map(|q| q[1]).fold(f64::INFINITY, f64::min);
        // Generation labels (the y axis).
        let mut gens: Vec<i64> = pos.values().filter(|q| q.y.fract() == 0.0).map(|q| q.y as i64).collect();
        gens.sort();
        gens.dedup();
        for g in gens {
            prims.push(text([left, (g - 1) as f64 * SY + 6.0], &roman(g as i32), 17.0, Anchor::Start, true));
        }
        if let Some(t) = &p.title {
            prims.push(text([left, top - 62.0], t, 18.0, Anchor::Start, true));
        }
        let sub: Vec<String> = [p.family.as_ref().map(|f| format!("Family {}", f)), p.date.clone()].into_iter().flatten().collect();
        if !sub.is_empty() {
            prims.push(text([left, top - 44.0], &sub.join("  \u{00b7}  "), 11.0, Anchor::Start, false));
        }
        // Key.
        let mut y = text_bottom + 30.0;
        for (k, cd) in p.conditions.iter().enumerate() {
            let sw = vec![[left, y - 10.0], [left + 12.0, y - 10.0], [left + 12.0, y + 2.0], [left, y + 2.0]];
            prims.push(Prim::Poly { pts: sw.clone(), fill: Some(condition_color(p, k)), stroke: false });
            prims.push(Prim::Poly { pts: sw, fill: None, stroke: true });
            let codes: Vec<String> = cd.codes.iter().map(|(a, b)| format!("{} {}", a, b)).collect();
            let tail = if codes.is_empty() { String::new() } else { format!("  ({})", codes.join(", ")) };
            prims.push(text([left + 20.0, y], &format!("{} = {}{}", cd.code, cd.label, tail), 11.0, Anchor::Start, false));
            y += 17.0;
        }
        for v in &p.variants {
            let tx = v.transcript.as_ref().map(|t| format!("{}:", t)).unwrap_or_default();
            let prot = v.hgvs_p.as_ref().map(|s| format!(" {}", s)).unwrap_or_default();
            let s = format!("{} = {} {}{}{} \u{2014} {} ({:?})", v.id, v.gene, tx, v.hgvs_c, prot, class_name(v.class), v.class);
            prims.push(text([left, y], &s, 11.0, Anchor::Start, false));
            y += 17.0;
        }
        if !p.variants.is_empty() {
            let s = "+ pathogenic or likely pathogenic variant detected   \u{2212} tested, not detected";
            prims.push(text([left, y], s, 11.0, Anchor::Start, false));
        }
    }

    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    let mut grow = |q: Pt| {
        b = [b[0].min(q[0]), b[1].min(q[1]), b[2].max(q[0]), b[3].max(q[1])];
    };
    for pr in &prims {
        match pr {
            Prim::Line { a, b, .. } => {
                grow(*a);
                grow(*b);
            }
            Prim::Poly { pts, .. } => pts.iter().for_each(|q| grow(*q)),
            Prim::Circle { c, r } => {
                grow([c[0] - r, c[1] - r]);
                grow([c[0] + r, c[1] + r]);
            }
            Prim::Text { p, s, size, anchor, .. } => {
                let w = s.chars().count() as f64 * size * 0.58;
                let x0 = if *anchor == Anchor::Middle { p[0] - w / 2.0 } else { p[0] };
                grow([x0, p[1] - size]);
                grow([x0 + w, p[1] + size * 0.3]);
            }
        }
    }
    if prims.is_empty() {
        b = [0.0, 0.0, 100.0, 100.0];
    }
    Scene { prims, hits, bounds: b }
}
