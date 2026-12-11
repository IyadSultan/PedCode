//! Importers that turn other formats into PedCode text.

use crate::layout::Graph;
use crate::parse::{valid_id, KEYWORDS};
use crate::validate::related;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug)]
pub struct Imported {
    pub family: String,
    /// PedCode text; already parsed and checked.
    pub text: String,
    pub warnings: Vec<String>,
}

struct Row {
    id: String,
    father: Option<String>,
    mother: Option<String>,
    sex: &'static str,
    affected: bool,
    line: usize,
}

/// PedCode IDs allow letters, digits, `-`, `_` and `.` only.
fn clean_id(s: &str) -> String {
    let c: String = s.chars().map(|ch| if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') { ch } else { '_' }).collect();
    if KEYWORDS.contains(&c.as_str()) || !valid_id(&c) {
        format!("id_{c}")
    } else {
        c
    }
}

/// Linkage / PLINK PED: family, individual, father, mother, sex (1 male, 2 female),
/// phenotype (2 affected, 1 unaffected, 0 or -9 missing). One PedCode file per family.
pub fn from_ped(src: &str) -> Result<Vec<Imported>, Vec<String>> {
    let mut errors = Vec::new();
    let mut general: Vec<String> = Vec::new();
    let mut families: BTreeMap<String, Vec<Row>> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    let (mut extra_cols, mut odd_pheno) = (0usize, 0usize);
    for (n, raw) in src.lines().enumerate() {
        let line = n + 1;
        let t: Vec<&str> = raw.split_whitespace().collect();
        let header = t.first().is_some_and(|f| ["fid", "famid", "family", "family_id"].contains(&f.to_lowercase().as_str()));
        if t.is_empty() || t[0].starts_with('#') || header {
            continue;
        }
        if t.len() < 6 {
            errors.push(format!("line {line}: expected 6 columns (family, id, father, mother, sex, phenotype), found {}", t.len()));
            continue;
        }
        extra_cols += usize::from(t.len() > 6);
        let parent = |s: &str| (s != "0").then(|| clean_id(s));
        let affected = match t[5] {
            "2" => true,
            "1" | "0" | "-9" => false,
            _ => {
                odd_pheno += 1;
                false
            }
        };
        let row = Row {
            id: clean_id(t[1]),
            father: parent(t[2]),
            mother: parent(t[3]),
            sex: match t[4] {
                "1" => "M",
                "2" => "F",
                _ => "U",
            },
            affected,
            line,
        };
        if !families.contains_key(t[0]) {
            order.push(t[0].to_string());
        }
        families.entry(t[0].to_string()).or_default().push(row);
    }
    if extra_cols > 0 {
        general.push(format!("{extra_cols} rows have genotype columns after column 6; these were ignored"));
    }
    if odd_pheno > 0 {
        general.push(format!("{odd_pheno} rows have a phenotype other than 2, 1, 0 or -9 (quantitative trait?); treated as not affected"));
    }

    let mut out = Vec::new();
    for fam in order {
        let rows = &families[&fam];
        let mut warnings = general.clone();
        let mut seen = BTreeSet::new();
        for r in rows {
            if !seen.insert(r.id.as_str()) {
                errors.push(format!("line {}: individual '{}' appears twice in family {}", r.line, r.id, fam));
            }
        }
        // Parents named but not listed get a row of their own.
        let mut added: Vec<(String, &str)> = Vec::new();
        for r in rows {
            for (p, sex) in [(&r.father, "M"), (&r.mother, "F")] {
                if let Some(p) = p {
                    if !seen.contains(p.as_str()) && !added.iter().any(|(a, _)| a == p) {
                        added.push((p.clone(), sex));
                    }
                }
            }
        }
        if !added.is_empty() {
            warnings.push(format!("{} parents were named but had no row of their own; added", added.len()));
        }
        // One union per distinct pair of parents, children in file order.
        let mut unions: Vec<((Option<String>, Option<String>), Vec<String>)> = Vec::new();
        for r in rows.iter().filter(|r| r.father.is_some() || r.mother.is_some()) {
            let key = (r.father.clone(), r.mother.clone());
            match unions.iter_mut().find(|(k, _)| *k == key) {
                Some((_, kids)) => kids.push(r.id.clone()),
                None => unions.push((key, vec![r.id.clone()])),
            }
        }
        let any_affected = rows.iter().any(|r| r.affected);
        let build = |consang: &[bool]| {
            let mut s = format!("# Imported from PED. Sibling order is file order; PED carries no dates.\npedcode 0.1\nfamily {}\n\n", clean_id(&fam));
            if any_affected {
                s.push_str("condition AFF \"Affected\"\n\n");
            }
            for r in rows {
                s.push_str(&format!("{} {}{}\n", r.id, r.sex, if r.affected { " dx:AFF" } else { "" }));
            }
            for (id, sex) in &added {
                s.push_str(&format!("{id} {sex} note:\"added: parent not listed in PED\"\n"));
            }
            s.push('\n');
            for (n, ((f, m), kids)) in unions.iter().enumerate() {
                let (a, b) = match (f, m) {
                    (Some(f), Some(m)) => (f.as_str(), m.as_str()),
                    (Some(x), None) | (None, Some(x)) => (x.as_str(), "?"),
                    (None, None) => unreachable!(),
                };
                let flag = if consang.get(n) == Some(&true) { " consang" } else { "" };
                s.push_str(&format!("{a} = {b}{flag} -> {}\n", kids.join(" ")));
            }
            s
        };
        // First pass finds partners who share an ancestor; second pass marks them.
        let first = build(&[]);
        let consang: Vec<bool> = match crate::parse::parse(&first) {
            Ok(p) => {
                let g = Graph::new(&p);
                let loop_free = g.generations().is_some();
                g.unions.iter().map(|(a, b, _)| loop_free && b.is_some_and(|b| related(&g, *a, b))).collect()
            }
            Err(_) => vec![],
        };
        let n_consang = consang.iter().filter(|c| **c).count();
        if n_consang > 0 {
            warnings.push(format!("{n_consang} unions are between relatives; marked consang"));
        }
        let text = build(&consang);
        match crate::load(&text) {
            Ok((_, w)) => {
                warnings.extend(w.iter().map(|d| d.to_string()));
                out.push(Imported { family: fam, text, warnings });
            }
            Err(d) => errors.extend(d.iter().map(|d| format!("family {fam}: {}", d.msg))),
        }
    }
    if out.is_empty() && errors.is_empty() {
        errors.push("no pedigree rows found".into());
    }
    if errors.is_empty() {
        Ok(out)
    } else {
        Err(errors)
    }
}
