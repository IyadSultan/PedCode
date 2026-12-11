//! Semantic checks on a parsed pedigree.

use crate::layout::{roman, Graph};
use crate::model::*;
use std::collections::{BTreeSet, HashMap};

/// First 4-digit year in a date such as `1962`, `~1940` or `1962-05-17`.
pub fn year(s: &str) -> Option<i32> {
    s.trim_start_matches('~').get(0..4)?.parse().ok()
}

/// Age such as `42y`, `6m`, `3w`, `5d` or a bare number of years, in years.
pub fn age_years(s: &str) -> Option<f64> {
    let s = s.trim_start_matches('~');
    let (num, div) = match s.chars().last()? {
        'y' => (&s[..s.len() - 1], 1.0),
        'm' => (&s[..s.len() - 1], 12.0),
        'w' => (&s[..s.len() - 1], 52.0),
        'd' => (&s[..s.len() - 1], 365.0),
        _ => (s, 1.0),
    };
    num.parse::<f64>().ok().map(|v| v / div)
}

fn ancestors(g: &Graph, i: usize) -> BTreeSet<usize> {
    let mut seen = BTreeSet::new();
    let mut stack = vec![i];
    while let Some(c) = stack.pop() {
        if let Some(u) = g.parents[c] {
            let (a, b, _) = &g.unions[u];
            for p in [Some(*a), *b].into_iter().flatten() {
                if seen.insert(p) {
                    stack.push(p);
                }
            }
        }
    }
    seen
}

/// True when two individuals share an ancestor, or one descends from the other.
pub fn related(g: &Graph, a: usize, b: usize) -> bool {
    let (mut aa, mut ab) = (ancestors(g, a), ancestors(g, b));
    aa.insert(a);
    ab.insert(b);
    aa.intersection(&ab).next().is_some()
}

pub fn validate(p: &Pedigree) -> Vec<Diag> {
    let mut d: Vec<Diag> = Vec::new();
    let mut err = |line: usize, msg: String| d.push(Diag { line, severity: Severity::Error, msg });
    let known = |id: &str| p.index(id).is_some();

    for i in &p.individuals {
        for dx in &i.diagnoses {
            if p.condition(&dx.condition).is_none() {
                err(i.line, format!("{}: condition '{}' is not defined", i.id, dx.condition));
            }
        }
        for gt in &i.genotypes {
            if p.variant(&gt.variant).is_none() {
                err(i.line, format!("{}: variant '{}' is not defined", i.id, gt.variant));
            }
        }
    }
    let mut child_of: HashMap<&str, usize> = HashMap::new();
    for u in &p.unions {
        for id in std::iter::once(&u.a).chain(u.b.iter()).chain(u.children.iter()) {
            if !known(id) {
                err(u.line, format!("union: individual '{}' is not defined", id));
            }
        }
        if u.b.as_ref() == Some(&u.a) {
            err(u.line, format!("union: '{}' is paired with themselves", u.a));
        }
        for c in &u.children {
            if c == &u.a || Some(c) == u.b.as_ref() {
                err(u.line, format!("union: '{}' is listed as their own child", c));
            }
            if let Some(first) = child_of.insert(c, u.line) {
                err(u.line, format!("'{}' is already a child of the union on line {}", c, first));
            }
        }
    }
    for t in &p.twins {
        if t.members.len() < 2 {
            err(t.line, "twins: needs at least two individuals".into());
        }
        for m in &t.members {
            if !known(m) {
                err(t.line, format!("twins: individual '{}' is not defined", m));
            }
        }
        let lines: BTreeSet<Option<&usize>> = t.members.iter().map(|m| child_of.get(m.as_str())).collect();
        if lines.len() > 1 || lines.contains(&None) {
            err(t.line, "twins: members must be children of the same union".into());
        }
    }
    for id in p.positions.keys() {
        if !known(id) {
            err(0, format!("pos: individual '{}' is not defined", id));
        }
    }

    let g = Graph::new(p);
    let gens = g.generations();
    if gens.is_none() {
        err(0, "relationship loop: someone is their own ancestor".into());
    }
    let mut warn = |line: usize, msg: String| d.push(Diag { line, severity: Severity::Warning, msg });

    if let Some(gens) = &gens {
        for (i, ind) in p.individuals.iter().enumerate() {
            if let Some((pre, _)) = ind.id.split_once('-') {
                let named = (1..=30).find(|&n| roman(n) == pre);
                if named.is_some_and(|n| n != gens[i]) {
                    warn(ind.line, format!("{}: ID says generation {}, relationships say {}", ind.id, pre, roman(gens[i])));
                }
            }
        }
        for (k, (a, b, _)) in g.unions.iter().enumerate() {
            let Some(b) = b else { continue };
            let related = related(&g, *a, *b);
            let u = &p.unions[k];
            if related && !u.consanguineous {
                warn(u.line, format!("{} and {} share an ancestor; mark the union `consang`", u.a, u.b.as_deref().unwrap_or("?")));
            }
        }
    }
    if p.individuals.iter().filter(|i| i.proband).count() > 1 {
        warn(0, "more than one proband".into());
    }
    for i in &p.individuals {
        let (b, dd) = (i.born.as_deref().and_then(year), i.died.as_deref().and_then(year));
        if let (Some(b), Some(dd)) = (b, dd) {
            if dd < b {
                warn(i.line, format!("{}: died ({}) before born ({})", i.id, dd, b));
            }
            for dx in &i.diagnoses {
                if dx.age.as_deref().and_then(age_years).is_some_and(|a| a > (dd - b + 1) as f64) {
                    warn(i.line, format!("{}: {} diagnosed after death", i.id, dx.condition));
                }
            }
        }
        if let Some(age) = i.age.as_deref().and_then(age_years) {
            for dx in &i.diagnoses {
                if dx.age.as_deref().and_then(age_years).is_some_and(|a| a > age) {
                    warn(i.line, format!("{}: {} diagnosed at an age above current age", i.id, dx.condition));
                }
            }
        }
        if i.deceased && i.kind != Kind::Person {
            warn(i.line, format!("{}: pregnancy/loss symbols do not take `deceased`", i.id));
        }
    }
    for t in &p.twins {
        if t.zygosity == TwinType::Mz {
            let sexes: BTreeSet<u8> = t.members.iter().filter_map(|m| p.index(m)).map(|i| p.individuals[i].gender as u8).collect();
            if sexes.len() > 1 {
                warn(t.line, "monozygotic twins recorded with different gender symbols".into());
            }
        }
    }
    d
}
