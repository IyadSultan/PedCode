//! Suggested positions. Axes: x = slot (1.0 = one symbol slot), y = generation
//! (1.0 = generation I). Pinned `pos` lines always win over suggestions.

use crate::model::*;
use std::collections::BTreeMap;

/// Index view of the relationship graph.
pub struct Graph {
    pub n: usize,
    /// (a, b, children) per union, as individual indices. Unknown ids are dropped.
    pub unions: Vec<(usize, Option<usize>, Vec<usize>)>,
    /// Parental union of each individual.
    pub parents: Vec<Option<usize>>,
}

impl Graph {
    pub fn new(p: &Pedigree) -> Graph {
        let n = p.individuals.len();
        let mut unions = Vec::new();
        let mut parents = vec![None; n];
        for u in &p.unions {
            let Some(a) = p.index(&u.a) else { continue };
            let b = u.b.as_deref().and_then(|b| p.index(b));
            let kids: Vec<usize> = u.children.iter().filter_map(|c| p.index(c)).collect();
            for &k in &kids {
                if parents[k].is_none() {
                    parents[k] = Some(unions.len());
                }
            }
            unions.push((a, b, kids));
        }
        Graph { n, unions, parents }
    }

    fn partner(&self, u: usize, p: usize) -> Option<usize> {
        let (a, b, _) = &self.unions[u];
        if *a == p {
            *b
        } else {
            Some(*a)
        }
    }

    fn unions_of(&self, p: usize) -> Vec<usize> {
        (0..self.unions.len()).filter(|&u| self.unions[u].0 == p || self.unions[u].1 == Some(p)).collect()
    }

    /// Generation index per individual, 1-based. `None` if someone is their own ancestor.
    pub fn generations(&self) -> Option<Vec<i32>> {
        let mut g = vec![0i32; self.n];
        let relax = |g: &mut Vec<i32>| -> bool {
            for _ in 0..self.n + 2 {
                let mut changed = false;
                for (a, b, kids) in &self.unions {
                    if let Some(b) = b {
                        let m = g[*a].max(g[*b]);
                        if g[*a] != m || g[*b] != m {
                            g[*a] = m;
                            g[*b] = m;
                            changed = true;
                        }
                    }
                    for &k in kids {
                        if g[k] < g[*a] + 1 {
                            g[k] = g[*a] + 1;
                            changed = true;
                        }
                    }
                }
                if !changed {
                    return true;
                }
            }
            false
        };
        if !relax(&mut g) {
            return None;
        }
        // Pull founders down next to their children so descent lines stay one generation long.
        for _ in 0..2 {
            for p in 0..self.n {
                if self.parents[p].is_some() {
                    continue;
                }
                let mut target: Option<i32> = None;
                for u in self.unions_of(p) {
                    let t = match self.partner(u, p) {
                        Some(q) if self.parents[q].is_some() => Some(g[q]),
                        _ => self.unions[u].2.iter().map(|&k| g[k] - 1).min(),
                    };
                    if let Some(t) = t {
                        target = Some(target.map_or(t, |x: i32| x.min(t)));
                    }
                }
                if let Some(t) = target {
                    g[p] = g[p].max(t);
                }
            }
            if !relax(&mut g) {
                return None;
            }
        }
        Some(g.iter().map(|x| x + 1).collect())
    }
}

struct Block {
    width: f64,
    anchor: f64,
    items: Vec<(usize, f64)>,
}

struct Placer<'a> {
    g: &'a Graph,
    p: &'a Pedigree,
    placed: Vec<bool>,
    done: Vec<bool>,
    /// Partners that sit in another family block; their block is laid out next.
    pending: Vec<usize>,
}

impl Placer<'_> {
    fn has_cross_partner(&self, c: usize, want_placed: bool) -> bool {
        self.g.unions_of(c).iter().any(|&u| {
            self.g.partner(u, c).is_some_and(|q| self.g.parents[q].is_some() && self.placed[q] == want_placed)
        })
    }

    fn place(&mut self, p: usize) -> Block {
        // A partner from another family block sits to the left if that block is already
        // drawn, to the right if it comes next; married-in partners go on the other side.
        let cross_left = self.has_cross_partner(p, true);
        self.placed[p] = true;
        let mut us: Vec<usize> = self.g.unions_of(p).into_iter().filter(|&u| !self.done[u]).collect();
        let mut adjacent = Vec::new();
        let mut cross_right = Vec::new();
        for &u in &us {
            self.done[u] = true;
            if let Some(q) = self.g.partner(u, p) {
                if !self.placed[q] {
                    if self.g.parents[q].is_none() {
                        self.placed[q] = true;
                        adjacent.push(q);
                    } else {
                        self.pending.push(q);
                        cross_right.push(u);
                    }
                }
            }
        }
        us.sort_by_key(|u| cross_right.contains(u));
        let mut items = Vec::new();
        let mut child_x = Vec::new();
        let mut cursor = 0.0;
        for &u in &us {
            // Birth order, except: a child whose partner's family is already drawn goes
            // first, one whose partner's family comes next goes last (shorter lines).
            let mut kids: Vec<usize> = self.g.unions[u].2.iter().copied().filter(|&c| !self.placed[c]).collect();
            kids.sort_by_key(|&c| {
                if self.has_cross_partner(c, true) {
                    0
                } else if self.has_cross_partner(c, false) {
                    2
                } else {
                    1
                }
            });
            for c in kids {
                if self.placed[c] {
                    continue;
                }
                let b = self.place(c);
                items.extend(b.items.iter().map(|&(i, x)| (i, x + cursor)));
                child_x.push(cursor + b.anchor);
                cursor += b.width;
            }
        }
        let row: Vec<usize> = match adjacent.as_slice() {
            [] => vec![p],
            a if !cross_right.is_empty() => a.iter().copied().chain([p]).collect(),
            a if cross_left => [p].into_iter().chain(a.iter().copied()).collect(),
            [q] => {
                let man = |i: usize| self.p.individuals[i].gender == Gender::Man;
                if man(*q) && !man(p) {
                    vec![*q, p]
                } else {
                    vec![p, *q]
                }
            }
            [q, rest @ ..] => {
                let mut r = vec![*q, p];
                r.extend_from_slice(rest);
                r
            }
        };
        let row_w = row.len() as f64 + if row.len() > 1 { 0.5 } else { 0.0 };
        let width = cursor.max(row_w);
        let off = (width - cursor) / 2.0;
        for it in &mut items {
            it.1 += off;
        }
        let center = match (child_x.first(), child_x.last()) {
            (Some(a), Some(b)) => off + (a + b) / 2.0,
            _ => width / 2.0,
        };
        let start = (center - row.len() as f64 / 2.0).clamp(0.0, width - row.len() as f64);
        let mut anchor = 0.0;
        for (k, &m) in row.iter().enumerate() {
            let x = start + 0.5 + k as f64;
            if m == p {
                anchor = x;
            }
            items.push((m, x));
        }
        Block { width, anchor, items }
    }
}

/// Suggested position for every individual.
pub fn suggest(p: &Pedigree) -> BTreeMap<String, Pos> {
    let g = Graph::new(p);
    let gens = g.generations().unwrap_or_else(|| vec![1; g.n]);
    let mut pl = Placer { g: &g, p, placed: vec![false; g.n], done: vec![false; g.unions.len()], pending: vec![] };
    let mut xs = vec![0.0; g.n];
    let mut cursor = 0.5;
    let mut emit = |pl: &mut Placer, root: usize, cursor: &mut f64| {
        let b = pl.place(root);
        for (i, x) in b.items {
            xs[i] = x + *cursor;
        }
        *cursor += b.width + 0.5;
    };
    let is_root = |pl: &Placer, i: usize| {
        !pl.placed[i] && g.parents[i].is_none() && !g.unions_of(i).iter().any(|&u| g.partner(u, i).is_some_and(|q| g.parents[q].is_some()))
    };
    for i in 0..g.n {
        if !is_root(&pl, i) {
            continue;
        }
        emit(&mut pl, i, &mut cursor);
        while let Some(q) = pl.pending.pop() {
            if pl.placed[q] {
                continue;
            }
            // Walk up to the founder of the partner's family and lay that block out next.
            let mut r = q;
            while let Some(u) = g.parents[r] {
                r = g.unions[u].0;
            }
            let r = if pl.placed[r] { q } else { r };
            emit(&mut pl, r, &mut cursor);
        }
    }
    for i in 0..g.n {
        if !pl.placed[i] {
            emit(&mut pl, i, &mut cursor);
        }
    }
    let round = |v: f64| (v * 100.0).round() / 100.0;
    p.individuals.iter().enumerate().map(|(i, ind)| (ind.id.clone(), Pos { x: round(xs[i]), y: gens[i] as f64 })).collect()
}

/// Suggested positions overridden by pinned `pos` lines.
pub fn resolve(p: &Pedigree) -> BTreeMap<String, Pos> {
    let mut m = suggest(p);
    for (id, pos) in &p.positions {
        if m.contains_key(id) {
            m.insert(id.clone(), *pos);
        }
    }
    m
}

pub fn roman(n: i32) -> String {
    const T: [(i32, &str); 9] = [(100, "C"), (90, "XC"), (50, "L"), (40, "XL"), (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")];
    let (mut n, mut s) = (n, String::new());
    for (v, r) in T {
        while n >= v {
            s.push_str(r);
            n -= v;
        }
    }
    s
}
