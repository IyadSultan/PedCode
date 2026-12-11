//! Line-oriented parser for PedCode. See docs/SPEC.md for the grammar.

use crate::model::*;
use std::collections::BTreeMap;

pub const KEYWORDS: [&str; 8] = ["pedcode", "title", "family", "date", "condition", "variant", "twins", "pos"];

struct Tok {
    text: String,
    quoted: bool,
}

/// Split on whitespace; double quotes group words (also inside key:"a b"); `#` starts a comment.
fn tokenize(line: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let (mut in_q, mut quoted, mut any) = (false, false, false);
    for ch in line.chars() {
        match ch {
            '"' => {
                if !in_q && cur.is_empty() {
                    quoted = true;
                }
                in_q = !in_q;
                any = true;
            }
            '#' if !in_q && !any => break,
            c if c.is_whitespace() && !in_q => {
                if any {
                    out.push(Tok { text: std::mem::take(&mut cur), quoted });
                }
                quoted = false;
                any = false;
            }
            c => {
                cur.push(c);
                any = true;
            }
        }
    }
    if any {
        out.push(Tok { text: cur, quoted });
    }
    out
}

fn key_val(t: &Tok) -> Option<(&str, &str)> {
    if t.quoted {
        return None;
    }
    t.text.split_once(':')
}

fn no_children(v: &str) -> Option<NoChildren> {
    match v {
        "choice" => Some(NoChildren::Choice),
        "infertile" => Some(NoChildren::Infertile),
        _ => None,
    }
}

pub fn parse(src: &str) -> Result<Pedigree, Vec<Diag>> {
    let mut p = Pedigree::default();
    let mut errs: Vec<Diag> = Vec::new();
    for (n, raw) in src.lines().enumerate() {
        let line = n + 1;
        let toks = tokenize(raw);
        if toks.is_empty() {
            continue;
        }
        let mut err = |msg: String| errs.push(Diag { line, severity: Severity::Error, msg });
        let first = toks[0].text.as_str();
        if toks.len() >= 2 && toks[1].text == "=" && !toks[1].quoted {
            match parse_union(&toks, line) {
                Ok(u) => p.unions.push(u),
                Err(m) => err(m),
            }
            continue;
        }
        match first {
            "pedcode" => p.version = toks.get(1).map(|t| t.text.clone()).unwrap_or_default(),
            "title" => p.title = toks.get(1).map(|t| t.text.clone()),
            "family" => p.family = toks.get(1).map(|t| t.text.clone()),
            "date" => p.date = toks.get(1).map(|t| t.text.clone()),
            "condition" => match parse_condition(&toks, line) {
                Ok(c) => {
                    if p.condition(&c.code).is_some() {
                        err(format!("condition '{}' defined twice", c.code));
                    } else {
                        p.conditions.push(c)
                    }
                }
                Err(m) => err(m),
            },
            "variant" => match parse_variant(&toks, line) {
                Ok(v) => {
                    if p.variant(&v.id).is_some() {
                        err(format!("variant '{}' defined twice", v.id));
                    } else {
                        p.variants.push(v)
                    }
                }
                Err(m) => err(m),
            },
            "twins" => {
                let z = match toks.get(1).map(|t| t.text.as_str()) {
                    Some("mz") => TwinType::Mz,
                    Some("dz") => TwinType::Dz,
                    Some("unknown") => TwinType::Unknown,
                    _ => {
                        err("twins: expected mz, dz or unknown".into());
                        continue;
                    }
                };
                let members: Vec<String> = toks[2..].iter().map(|t| t.text.clone()).collect();
                p.twins.push(Twins { zygosity: z, members, line });
            }
            "pos" => {
                let x = toks.get(2).and_then(|t| t.text.parse::<f64>().ok());
                let y = toks.get(3).and_then(|t| t.text.parse::<f64>().ok());
                match (toks.get(1), x, y) {
                    (Some(id), Some(x), Some(y)) => {
                        p.positions.insert(id.text.clone(), Pos { x, y });
                    }
                    _ => err("pos: expected `pos ID x y`".into()),
                }
            }
            _ => match parse_individual(&toks, line) {
                Ok(i) => {
                    if p.index(&i.id).is_some() {
                        err(format!("individual '{}' defined twice", i.id));
                    } else {
                        p.individuals.push(i)
                    }
                }
                Err(m) => err(m),
            },
        }
    }
    if p.version.is_empty() {
        errs.push(Diag { line: 1, severity: Severity::Error, msg: "missing `pedcode <version>` header".into() });
    }
    if errs.is_empty() {
        Ok(p)
    } else {
        Err(errs)
    }
}

fn parse_condition(t: &[Tok], line: usize) -> Result<Condition, String> {
    if t.len() < 3 {
        return Err("condition: expected `condition CODE \"Label\" [key:value ...]`".into());
    }
    let mut c = Condition { code: t[1].text.clone(), label: t[2].text.clone(), color: None, codes: BTreeMap::new(), line };
    for tok in &t[3..] {
        match key_val(tok) {
            Some(("color", v)) => c.color = Some(v.to_string()),
            Some((k, v)) => {
                c.codes.insert(k.to_string(), v.to_string());
            }
            None => return Err(format!("condition: unexpected '{}'", tok.text)),
        }
    }
    Ok(c)
}

fn parse_variant(t: &[Tok], line: usize) -> Result<Variant, String> {
    if t.len() < 4 {
        return Err("variant: expected `variant ID GENE c.HGVS [p.HGVS] class:P|LP|VUS|LB|B`".into());
    }
    let mut v = Variant {
        id: t[1].text.clone(),
        gene: t[2].text.clone(),
        hgvs_c: t[3].text.clone(),
        hgvs_p: None,
        transcript: None,
        class: Class::VUS,
        origin: None,
        line,
    };
    let mut class = None;
    for tok in &t[4..] {
        match key_val(tok) {
            Some(("class", c)) => {
                class = Some(match c {
                    "P" => Class::P,
                    "LP" => Class::LP,
                    "VUS" => Class::VUS,
                    "LB" => Class::LB,
                    "B" => Class::B,
                    _ => return Err(format!("variant: class '{}' is not one of P, LP, VUS, LB, B", c)),
                })
            }
            Some(("tx", x)) => v.transcript = Some(x.to_string()),
            Some(("origin", x)) => v.origin = Some(x.to_string()),
            _ if tok.text.starts_with("p.") => v.hgvs_p = Some(tok.text.clone()),
            _ => return Err(format!("variant: unexpected '{}'", tok.text)),
        }
    }
    v.class = class.ok_or("variant: missing class:P|LP|VUS|LB|B")?;
    Ok(v)
}

pub fn valid_id(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn parse_individual(t: &[Tok], line: usize) -> Result<Individual, String> {
    let id = t[0].text.clone();
    if !valid_id(&id) || KEYWORDS.contains(&id.as_str()) {
        return Err(format!("'{}' is not a valid individual ID", id));
    }
    let gender = match t.get(1).map(|x| x.text.as_str()) {
        Some("M") => Gender::Man,
        Some("F") => Gender::Woman,
        Some("NB") => Gender::Nonbinary,
        Some("U") => Gender::Unknown,
        _ => return Err(format!("individual '{}': second word must be M, F, NB or U", id)),
    };
    let mut i = Individual {
        id,
        gender,
        sex: None,
        kind: Kind::Person,
        born: None,
        died: None,
        age_at_death: None,
        age: None,
        cause: None,
        deceased: false,
        proband: false,
        consultand: false,
        diagnoses: vec![],
        genotypes: vec![],
        carrier: None,
        evaluation: None,
        documented: false,
        adopted: None,
        donor: None,
        surrogate: false,
        count: None,
        no_children: None,
        ga: None,
        label: None,
        note: None,
        line,
    };
    for tok in &t[2..] {
        let bad = |what: &str| Err(format!("individual '{}': {} '{}'", i.id, what, tok.text));
        if let Some((k, v)) = key_val(tok) {
            let s = Some(v.to_string());
            match k {
                "b" => i.born = s,
                "d" => i.died = s,
                "dage" => i.age_at_death = s,
                "age" => i.age = s,
                "cause" => i.cause = s,
                "ga" => i.ga = s,
                "n" => i.count = s,
                "label" => i.label = s,
                "note" => i.note = s,
                "sex" => {
                    i.sex = Some(match v {
                        "AMAB" => Sex::AMAB,
                        "AFAB" => Sex::AFAB,
                        "UAAB" => Sex::UAAB,
                        _ => return bad("sex must be AMAB, AFAB or UAAB, got"),
                    })
                }
                "dx" => {
                    let (c, a) = match v.split_once('@') {
                        Some((c, a)) => (c, Some(a.to_string())),
                        None => (v, None),
                    };
                    i.diagnoses.push(Diagnosis { condition: c.to_string(), age: a });
                }
                "var" => {
                    let (id, z) = v.split_once('/').unwrap_or((v, "het"));
                    let zygosity = match z {
                        "het" => Zygosity::Het,
                        "hom" => Zygosity::Hom,
                        "hemi" => Zygosity::Hemi,
                        "neg" => Zygosity::Neg,
                        "obligate" => Zygosity::Obligate,
                        _ => return bad("zygosity must be het, hom, hemi, neg or obligate in"),
                    };
                    i.genotypes.push(Genotype { variant: id.to_string(), zygosity });
                }
                "eval" => match v {
                    "E" | "E+" | "E-" | "Eu" => i.evaluation = s,
                    _ => return bad("eval must be E, E+, E- or Eu, got"),
                },
                "adopted" => {
                    i.adopted = Some(match v {
                        "in" => Adopted::In,
                        "out" => Adopted::Out,
                        _ => return bad("adopted must be in or out, got"),
                    })
                }
                "donor" => match v {
                    "sperm" | "ovum" | "embryo" => i.donor = s,
                    _ => return bad("donor must be sperm, ovum or embryo, got"),
                },
                "nochildren" => match no_children(v) {
                    Some(x) => i.no_children = Some(x),
                    None => return bad("nochildren must be choice or infertile, got"),
                },
                _ => return bad("unknown attribute"),
            }
        } else if tok.quoted {
            i.note = Some(tok.text.clone());
        } else {
            match tok.text.to_lowercase().as_str() {
                "proband" => i.proband = true,
                "consultand" => i.consultand = true,
                "deceased" => i.deceased = true,
                "carrier" => i.carrier = Some(CarrierMark::Carrier),
                "presymptomatic" => i.carrier = Some(CarrierMark::Presymptomatic),
                "surrogate" => i.surrogate = true,
                "documented" | "*" => i.documented = true,
                "pregnancy" => i.kind = Kind::Pregnancy,
                "sb" | "stillbirth" => i.kind = Kind::Stillbirth,
                "sab" => i.kind = Kind::Sab,
                "top" => i.kind = Kind::Top,
                "ect" | "ectopic" => i.kind = Kind::Ectopic,
                _ => return bad("unknown word"),
            }
        }
    }
    if i.died.is_some() || i.age_at_death.is_some() || i.cause.is_some() {
        i.deceased = true;
    }
    Ok(i)
}

fn parse_union(t: &[Tok], line: usize) -> Result<Union, String> {
    let b = match t.get(2) {
        Some(x) if x.text == "?" => None,
        Some(x) => Some(x.text.clone()),
        None => return Err("union: expected `A = B [options] [-> children]`".into()),
    };
    let mut u = Union {
        a: t[0].text.clone(),
        b,
        consanguineous: false,
        degree: None,
        separated: false,
        no_children: None,
        children: vec![],
        line,
    };
    let mut kids = false;
    for tok in &t[3..] {
        if kids {
            u.children.push(tok.text.clone());
        } else if tok.text == "->" {
            kids = true;
        } else if let Some((k, v)) = key_val(tok) {
            match k {
                "degree" => u.degree = Some(v.to_string()),
                "nochildren" => u.no_children = Some(no_children(v).ok_or("union: nochildren must be choice or infertile")?),
                _ => return Err(format!("union: unknown attribute '{}'", tok.text)),
            }
        } else {
            match tok.text.as_str() {
                "consang" | "consanguineous" => u.consanguineous = true,
                "separated" | "divorced" => u.separated = true,
                _ => return Err(format!("union: unknown word '{}'", tok.text)),
            }
        }
    }
    Ok(u)
}

/// Return `src` with every `pos` line replaced by a fresh layout section at the end.
pub fn write_positions(src: &str, positions: &[(String, Pos)]) -> String {
    const MARK: &str = "# layout: pos ID x y  (x = slot, y = generation; delete a line to get the suggested position back)";
    let mut out: Vec<&str> = src
        .lines()
        .filter(|l| {
            let t = l.trim_start();
            !(t.starts_with("pos ") || t.starts_with("# layout: pos"))
        })
        .collect();
    while out.last().is_some_and(|l| l.trim().is_empty()) {
        out.pop();
    }
    let mut s = out.join("\n");
    s.push_str("\n\n");
    s.push_str(MARK);
    s.push('\n');
    for (id, p) in positions {
        s.push_str(&format!("pos {} {} {}\n", id, fmt(p.x), fmt(p.y)));
    }
    s
}

pub fn fmt(v: f64) -> String {
    let r = (v * 100.0).round() / 100.0;
    format!("{}", r)
}
