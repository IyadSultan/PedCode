//! Edits to PedCode text: add a relative, change an individual, renumber IDs.
//! Edits are made line by line so comments and the rest of the file are kept.

use crate::layout::{resolve, roman, Graph};
use crate::model::*;
use crate::parse::write_positions;
use std::collections::BTreeMap;

fn quote(v: &str) -> String {
    let v = v.trim().replace('"', "'");
    if v.is_empty() || v.contains(char::is_whitespace) || v.contains('#') {
        format!("\"{v}\"")
    } else {
        v
    }
}

/// The PedCode line for one individual.
pub fn format_individual(i: &Individual) -> String {
    let mut t: Vec<String> = vec![
        i.id.clone(),
        match i.gender {
            Gender::Man => "M",
            Gender::Woman => "F",
            Gender::Nonbinary => "NB",
            Gender::Unknown => "U",
        }
        .into(),
    ];
    let mut kv = |k: &str, v: &Option<String>| {
        if let Some(v) = v.as_deref().filter(|v| !v.trim().is_empty()) {
            t.push(format!("{k}:{}", quote(v)));
        }
    };
    kv("b", &i.born);
    kv("d", &i.died);
    kv("dage", &i.age_at_death);
    kv("age", &i.age);
    kv("cause", &i.cause);
    kv("ga", &i.ga);
    kv("n", &i.count);
    kv("sex", &i.sex.map(|s| format!("{s:?}")));
    kv("eval", &i.evaluation);
    kv("donor", &i.donor);
    kv("adopted", &i.adopted.map(|a| format!("{a:?}").to_lowercase()));
    kv("nochildren", &i.no_children.map(|a| format!("{a:?}").to_lowercase()));
    for d in &i.diagnoses {
        let age = d.age.as_deref().map(str::trim).filter(|a| !a.is_empty());
        t.push(format!("dx:{}{}", d.condition, age.map(|a| format!("@{a}")).unwrap_or_default()));
    }
    for g in &i.genotypes {
        t.push(format!("var:{}/{}", g.variant, format!("{:?}", g.zygosity).to_lowercase()));
    }
    let word = match i.kind {
        Kind::Person => None,
        Kind::Pregnancy => Some("pregnancy"),
        Kind::Stillbirth => Some("sb"),
        Kind::Sab => Some("sab"),
        Kind::Top => Some("top"),
        Kind::Ectopic => Some("ect"),
    };
    t.extend(word.map(String::from));
    let dated = [&i.died, &i.age_at_death, &i.cause].iter().any(|v| v.as_deref().is_some_and(|v| !v.trim().is_empty()));
    for (on, w) in [
        (i.deceased && !dated, "deceased"),
        (i.proband, "proband"),
        (i.consultand, "consultand"),
        (i.carrier == Some(CarrierMark::Carrier), "carrier"),
        (i.carrier == Some(CarrierMark::Presymptomatic), "presymptomatic"),
        (i.surrogate, "surrogate"),
        (i.documented, "documented"),
    ] {
        if on {
            t.push(w.into());
        }
    }
    let mut kv = |k: &str, v: &Option<String>| {
        if let Some(v) = v.as_deref().filter(|v| !v.trim().is_empty()) {
            t.push(format!("{k}:{}", quote(v)));
        }
    };
    kv("label", &i.label);
    kv("note", &i.note);
    t.join(" ")
}

/// Byte offset where a `#` comment starts, using the tokenizer's rules.
fn comment_start(line: &str) -> Option<usize> {
    let (mut in_q, mut in_tok) = (false, false);
    for (n, ch) in line.char_indices() {
        match ch {
            '"' => {
                in_q = !in_q;
                in_tok = true;
            }
            '#' if !in_q && !in_tok => return Some(n),
            c if c.is_whitespace() && !in_q => in_tok = false,
            _ => in_tok = true,
        }
    }
    None
}

fn split_comment(line: &str) -> (&str, &str) {
    match comment_start(line) {
        Some(n) => (line[..n].trim_end(), &line[n..]),
        None => (line.trim_end(), ""),
    }
}

fn join_comment(code: String, comment: &str) -> String {
    if comment.is_empty() {
        code
    } else {
        format!("{code}  {comment}")
    }
}

fn lines(src: &str) -> Vec<String> {
    src.lines().map(String::from).collect()
}

fn unlines(l: Vec<String>) -> String {
    l.join("\n") + "\n"
}

/// Insert after 1-based line `after`; with `None`, before the layout section (or at the end).
fn insert(src: &str, after: Option<usize>, text: String) -> String {
    let mut l = lines(src);
    let at = after.unwrap_or_else(|| {
        let layout = l.iter().position(|x| x.trim_start().starts_with("pos ") || x.trim_start().starts_with("# layout: pos"));
        let mut at = layout.unwrap_or(l.len());
        while at > 0 && l[at - 1].trim().is_empty() {
            at -= 1;
        }
        at
    });
    l.insert(at.min(l.len()), text);
    unlines(l)
}

fn parsed(src: &str) -> Result<Pedigree, String> {
    crate::parse::parse(src).map_err(|d| d.iter().map(|x| x.to_string()).collect::<Vec<_>>().join("; "))
}

/// Replace the line of the individual with the same ID.
pub fn replace_individual(src: &str, new: &Individual) -> Result<String, String> {
    let ped = parsed(src)?;
    let old = ped.individuals.iter().find(|i| i.id == new.id).ok_or(format!("'{}' is not in the pedigree", new.id))?;
    let mut l = lines(src);
    let comment = split_comment(&l[old.line - 1]).1.to_string();
    l[old.line - 1] = join_comment(format_individual(new), &comment);
    Ok(unlines(l))
}

fn add_individual_line(src: &str, text: String) -> Result<String, String> {
    let ped = parsed(src)?;
    let after = ped.individuals.iter().map(|i| i.line).max();
    Ok(insert(src, after, text))
}

fn same_pair(u: &Union, a: &str, b: Option<&str>) -> bool {
    (u.a == a && u.b.as_deref() == b) || (Some(u.a.as_str()) == b && u.b.as_deref() == Some(a))
}

/// Make sure the union `a = b` exists and, if given, lists `child`.
fn add_to_union(src: &str, a: &str, b: Option<&str>, child: Option<&str>) -> Result<String, String> {
    let ped = parsed(src)?;
    if let Some(u) = ped.unions.iter().find(|u| same_pair(u, a, b)) {
        let Some(child) = child else { return Ok(src.to_string()) };
        let mut l = lines(src);
        let (code, comment) = split_comment(&l[u.line - 1]);
        let sep = if u.children.is_empty() && !code.trim_end().ends_with("->") { " ->" } else { "" };
        l[u.line - 1] = join_comment(format!("{code}{sep} {child}"), &comment.to_string());
        return Ok(unlines(l));
    }
    let kids = child.map(|c| format!(" -> {c}")).unwrap_or_default();
    let after = ped.unions.iter().map(|u| u.line).chain(ped.twins.iter().map(|t| t.line)).max().or(ped.individuals.iter().map(|i| i.line).max());
    Ok(insert(src, after, format!("{a} = {}{kids}", b.unwrap_or("?"))))
}

fn is_roman_id(id: &str) -> bool {
    id.split_once('-').is_some_and(|(g, n)| (1..=40).any(|k| roman(k) == g) && !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

fn free_id(ped: &Pedigree, prefix: &str) -> String {
    (1..).map(|n| format!("{prefix}-{n}")).find(|id| ped.index(id).is_none()).unwrap()
}

/// Rename individuals everywhere they are referenced (their own line, unions, twins, pos).
pub fn rename_ids(src: &str, map: &BTreeMap<String, String>) -> String {
    let out = lines(src)
        .into_iter()
        .map(|line| {
            let (code, comment) = split_comment(&line);
            let first = code.split_whitespace().next().unwrap_or("");
            if ["pedcode", "title", "family", "date", "condition", "variant"].contains(&first) {
                return line; // header lines hold no IDs
            }
            let is_union = code.split_whitespace().nth(1) == Some("=");
            let mut n = 0;
            let mut res = String::new();
            let mut tok = String::new();
            let mut in_q = false;
            let flush = |tok: &mut String, res: &mut String, n: &mut usize| {
                if tok.is_empty() {
                    return;
                }
                // Which tokens are IDs: all on a union line, the first on an individual line,
                // those after the keyword on twins / pos lines.
                let is_id = match first {
                    "twins" => *n >= 2,
                    "pos" => *n == 1,
                    _ => is_union || *n == 0,
                };
                match map.get(tok.as_str()).filter(|_| is_id && !tok.contains('"')) {
                    Some(new) => res.push_str(new),
                    None => res.push_str(tok),
                }
                tok.clear();
                *n += 1;
            };
            for ch in code.chars() {
                if ch == '"' {
                    in_q = !in_q;
                }
                if ch.is_whitespace() && !in_q {
                    flush(&mut tok, &mut res, &mut n);
                    res.push(ch);
                } else {
                    tok.push(ch);
                }
            }
            flush(&mut tok, &mut res, &mut n);
            join_comment(res, comment)
        })
        .collect();
    unlines(out)
}

/// Rename everyone to generation-number IDs (I-1, I-2, II-1 ...), left to right as drawn.
/// Returns the new text and the old-to-new map.
pub fn renumber(src: &str) -> Result<(String, BTreeMap<String, String>), String> {
    let ped = parsed(src)?;
    let gens = Graph::new(&ped).generations().ok_or("relationship loop: cannot renumber")?;
    let pos = resolve(&ped);
    let mut order: Vec<usize> = (0..ped.individuals.len()).collect();
    order.sort_by(|&a, &b| {
        let (pa, pb) = (pos[&ped.individuals[a].id], pos[&ped.individuals[b].id]);
        gens[a].cmp(&gens[b]).then(pa.x.total_cmp(&pb.x)).then(a.cmp(&b))
    });
    let mut count: BTreeMap<i32, usize> = BTreeMap::new();
    let mut map = BTreeMap::new();
    for i in order {
        let k = count.entry(gens[i]).or_insert(0);
        *k += 1;
        map.insert(ped.individuals[i].id.clone(), format!("{}-{}", roman(gens[i]), k));
    }
    Ok((rename_ids(src, &map), map))
}

#[derive(Clone, Debug, PartialEq)]
pub enum Relation {
    /// Child of the anchor and `other` (a partner's ID, or `None` for an unknown partner).
    Child { other: Option<String> },
    Partner,
    Sibling,
    /// Father and mother of the anchor.
    Parents,
    /// No relationship; starts a new founder.
    Unrelated,
}

pub struct Added {
    pub text: String,
    /// IDs of the people created, the requested one first.
    pub ids: Vec<String>,
}

/// Add a person related to `anchor`. Parents needed to hang a sibling on are created too.
/// If the file pins positions, the new people are pinned in a free slot next to the anchor.
pub fn add_relative(src: &str, anchor: Option<&str>, rel: &Relation, gender: Gender, born: Option<String>) -> Result<Added, String> {
    let ped = parsed(src)?;
    let g = Graph::new(&ped);
    let gens = g.generations().ok_or("relationship loop: fix it before adding people")?;
    let all_roman = ped.individuals.iter().all(|i| is_roman_id(&i.id));
    let a_idx = match (rel, anchor) {
        (Relation::Unrelated, _) => None,
        (_, Some(a)) => Some(ped.index(a).ok_or(format!("'{a}' is not in the pedigree"))?),
        (_, None) => return Err("select an individual first".into()),
    };
    let a_gen = a_idx.map_or(1, |i| gens[i]);
    let a_id = a_idx.map(|i| ped.individuals[i].id.clone()).unwrap_or_default();
    let a_has_parents = a_idx.is_some_and(|i| g.parents[i].is_some());
    let pos = resolve(&ped);
    let a_pos = pos.get(&a_id).copied().unwrap_or(Pos { x: pos.values().map(|p| p.x).fold(0.0, f64::max) + 1.0, y: 1.0 });

    // (generation, gender, born, wanted position) for each new person; the requested one first.
    let person = |gen: i32, gender: Gender, born: Option<String>, at: Pos| (gen, gender, born, at);
    let parents_at = [Pos { x: a_pos.x - 0.5, y: a_pos.y - 1.0 }, Pos { x: a_pos.x + 0.5, y: a_pos.y - 1.0 }];
    let beside = Pos { x: a_pos.x + 1.0, y: a_pos.y };
    let mut new = match rel {
        Relation::Child { other } => {
            let mid = other.as_ref().and_then(|o| pos.get(o)).map_or(a_pos.x, |o| (o.x + a_pos.x) / 2.0);
            let last = ped.unions.iter().find(|u| same_pair(u, &a_id, other.as_deref())).and_then(|u| u.children.iter().filter_map(|c| pos.get(c)).map(|p| p.x).reduce(f64::max));
            vec![person(a_gen + 1, gender, born, Pos { x: last.map_or(mid, |x| x + 1.0), y: a_pos.y + 1.0 })]
        }
        Relation::Partner | Relation::Unrelated => vec![person(a_gen, gender, born, beside)],
        Relation::Sibling if a_has_parents => vec![person(a_gen, gender, born, beside)],
        Relation::Sibling => vec![
            person(a_gen, gender, born, beside),
            person(a_gen - 1, Gender::Man, None, parents_at[0]),
            person(a_gen - 1, Gender::Woman, None, parents_at[1]),
        ],
        Relation::Parents if a_has_parents => return Err(format!("{a_id} already has parents")),
        Relation::Parents => vec![person(a_gen - 1, Gender::Man, None, parents_at[0]), person(a_gen - 1, Gender::Woman, None, parents_at[1])],
    };
    if let Relation::Child { other: Some(o) } = rel {
        if !ped.unions.iter().any(|u| same_pair(u, &a_id, Some(o))) {
            return Err(format!("{a_id} and {o} are not partners"));
        }
    }

    // Create the people.
    let above_top = new.iter().any(|n| n.0 < 1);
    let mut text = src.to_string();
    let mut ids = Vec::new();
    let mut taken: Vec<Pos> = pos.values().copied().collect();
    let mut pins: Vec<(String, Pos)> = Vec::new();
    for (gen, gender, born, at) in new.drain(..) {
        let now = parsed(&text)?;
        // People above generation I get a temporary prefix; renumbering fixes it below.
        let id = free_id(&now, &if gen >= 1 { roman(gen) } else { "new".into() });
        let mut at = at;
        while taken.iter().any(|p| (p.x - at.x).abs() < 0.9 && (p.y - at.y).abs() < 0.5) {
            at.x += 1.0;
        }
        taken.push(at);
        pins.push((id.clone(), at));
        let ind = Individual { born, ..blank(&id, gender) };
        text = add_individual_line(&text, format_individual(&ind))?;
        ids.push(id);
    }
    // Connect them.
    text = match rel {
        Relation::Child { other } => add_to_union(&text, &a_id, other.as_deref(), Some(&ids[0]))?,
        Relation::Partner => add_to_union(&text, &a_id, Some(&ids[0]), None)?,
        Relation::Sibling if a_has_parents => {
            let u = &ped.unions[g.parents[a_idx.unwrap()].unwrap()];
            add_to_union(&text, &u.a, u.b.as_deref(), Some(&ids[0]))?
        }
        Relation::Sibling => {
            let t = add_to_union(&text, &ids[1], Some(&ids[2]), Some(&a_id))?;
            add_to_union(&t, &ids[1], Some(&ids[2]), Some(&ids[0]))?
        }
        Relation::Parents => add_to_union(&text, &ids[0], Some(&ids[1]), Some(&a_id))?,
        Relation::Unrelated => text,
    };
    // Keep pinned layouts intact: pin the newcomers, and move everything down one
    // generation if a new top generation was added.
    if !ped.positions.is_empty() {
        let shift = if above_top { 1.0 } else { 0.0 };
        let mut list: Vec<(String, Pos)> = ped.individuals.iter().filter_map(|i| ped.positions.get(&i.id).map(|p| (i.id.clone(), Pos { x: p.x, y: p.y + shift }))).collect();
        list.extend(pins.into_iter().map(|(id, p)| (id, Pos { x: p.x, y: p.y + shift })));
        text = write_positions(&text, &list);
    }
    if above_top && all_roman {
        let (t, map) = renumber(&text)?;
        text = t;
        ids = ids.iter().map(|i| map.get(i).cloned().unwrap_or(i.clone())).collect();
    }
    crate::load(&text).map_err(|d| d.iter().map(|x| x.to_string()).collect::<Vec<_>>().join("; "))?;
    Ok(Added { text, ids })
}

/// An individual with only an ID and a gender.
pub fn blank(id: &str, gender: Gender) -> Individual {
    Individual {
        id: id.to_string(),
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
        line: 0,
    }
}

/// A new file with one person in it.
pub fn new_pedigree(gender: Gender) -> String {
    format!("pedcode 0.1\n\n{}\n", format_individual(&Individual { proband: true, ..blank("I-1", gender) }))
}

pub fn format_union(u: &Union) -> String {
    let mut t = vec![u.a.clone(), "=".into(), u.b.clone().unwrap_or_else(|| "?".into())];
    if u.consanguineous {
        t.push("consang".into());
    }
    t.extend(u.degree.as_ref().map(|d| format!("degree:{}", quote(d))));
    if u.separated {
        t.push("separated".into());
    }
    t.extend(u.no_children.map(|n| format!("nochildren:{}", format!("{n:?}").to_lowercase())));
    if !u.children.is_empty() {
        t.push("->".into());
        t.extend(u.children.iter().cloned());
    }
    t.join(" ")
}

/// Remove a person and every reference to them.
/// - Their partner keeps the children, with an unknown partner (`A = ?`).
/// - A childless union with them disappears.
/// - If they were the only known parent, the children become founders (and stop being
///   recorded as twins, which needs shared parents).
pub fn delete_individual(src: &str, id: &str) -> Result<String, String> {
    let ped = parsed(src)?;
    let target = ped.individuals.iter().find(|i| i.id == id).ok_or(format!("'{id}' is not in the pedigree"))?;
    let mut l: Vec<Option<String>> = lines(src).into_iter().map(Some).collect();
    let mut set = |line: usize, code: Option<String>| {
        let old = l[line - 1].take().unwrap_or_default();
        let comment = split_comment(&old).1.to_string();
        l[line - 1] = code.map(|c| join_comment(c, &comment));
    };
    set(target.line, None);
    // Children left with no recorded parent; a twins statement cannot survive that.
    let mut orphaned: Vec<String> = Vec::new();
    for u in &ped.unions {
        let mut n = u.clone();
        n.children.retain(|c| c != id);
        let partner_gone = u.a == id || u.b.as_deref() == Some(id);
        if partner_gone {
            let other = if u.a == id { u.b.clone() } else { Some(u.a.clone()) };
            match other {
                Some(o) if !n.children.is_empty() => {
                    n.a = o;
                    n.b = None;
                    n.consanguineous = false;
                    n.degree = None;
                    n.separated = false;
                }
                _ => {
                    orphaned.extend(n.children.iter().cloned());
                    set(u.line, None);
                    continue;
                }
            }
        }
        if partner_gone || n.children.len() != u.children.len() {
            set(u.line, Some(format_union(&n)));
        }
    }
    for t in &ped.twins {
        if t.members.iter().any(|m| m == id || orphaned.contains(m)) {
            let rest: Vec<&str> = t.members.iter().filter(|m| *m != id).map(String::as_str).collect();
            let code = (rest.len() >= 2 && !rest.iter().any(|m| orphaned.iter().any(|o| o == m))).then(|| format!("twins {} {}", format!("{:?}", t.zygosity).to_lowercase(), rest.join(" ")));
            set(t.line, code);
        }
    }
    // Drop the pinned position, if any.
    for line in l.iter_mut() {
        if line.as_deref().is_some_and(|x| x.split_whitespace().take(2).eq(["pos", id])) {
            *line = None;
        }
    }
    let text = unlines(l.into_iter().flatten().collect());
    crate::load(&text).map_err(|d| d.iter().map(|x| x.to_string()).collect::<Vec<_>>().join("; "))?;
    Ok(text)
}

/// 1-based number of the last line whose first word is one of `words`.
fn last_line_with(src: &str, words: &[&str]) -> Option<usize> {
    src.lines().enumerate().filter(|(_, l)| l.split_whitespace().next().is_some_and(|w| words.contains(&w))).map(|(n, _)| n + 1).last()
}

/// One word with no spaces, quotes or comment sign, as codes, gene names and HGVS need.
fn word(what: &str, v: &str) -> Result<String, String> {
    let v = v.trim();
    if v.is_empty() || v.contains(char::is_whitespace) || v.contains('"') || v.starts_with('#') {
        return Err(format!("{what} must be one word without spaces or quotes"));
    }
    Ok(v.to_string())
}

/// Declare a condition. `code` empty = next free C1, C2 ...; `ontology` is free
/// `key:value` words such as `icd10:C50 omim:114480`. Returns the text and the code used.
pub fn add_condition(src: &str, code: &str, label: &str, ontology: &str) -> Result<(String, String), String> {
    let ped = parsed(src)?;
    let label = label.trim();
    if label.is_empty() {
        return Err("give the condition a name".into());
    }
    let code = if code.trim().is_empty() {
        (1..).map(|n| format!("C{n}")).find(|c| ped.condition(c).is_none()).unwrap()
    } else {
        word("condition code", code)?
    };
    if !crate::parse::valid_id(&code) {
        return Err("condition code may use letters, digits, '-', '_' and '.' only".into());
    }
    if ped.condition(&code).is_some() {
        return Err(format!("condition '{code}' already exists"));
    }
    let mut line = format!("condition {code} {}", quote_always(label));
    for kv in ontology.split_whitespace() {
        if !kv.contains(':') || kv.contains('"') {
            return Err(format!("ontology code '{kv}' must look like icd10:C50"));
        }
        line.push_str(&format!(" {kv}"));
    }
    let after = last_line_with(src, &["condition"]).or(last_line_with(src, &["pedcode", "title", "family", "date"]));
    Ok((insert(src, after, line), code))
}

fn quote_always(v: &str) -> String {
    format!("\"{}\"", v.trim().replace('"', "'"))
}

/// Declare a variant. `id` empty = next free V1, V2 ...; `hgvs_c` empty = `c.?`.
/// Returns the text and the ID used.
pub fn add_variant(src: &str, id: &str, gene: &str, hgvs_c: &str, hgvs_p: &str, transcript: &str, class: Class) -> Result<(String, String), String> {
    let ped = parsed(src)?;
    let id = if id.trim().is_empty() {
        (1..).map(|n| format!("V{n}")).find(|v| ped.variant(v).is_none()).unwrap()
    } else {
        word("variant ID", id)?
    };
    if ped.variant(&id).is_some() {
        return Err(format!("variant '{id}' already exists"));
    }
    let gene = word("gene", gene)?;
    let c = if hgvs_c.trim().is_empty() { "c.?".to_string() } else { word("c. HGVS", hgvs_c)? };
    let mut line = format!("variant {id} {gene} {c}");
    if !hgvs_p.trim().is_empty() {
        let p = word("p. HGVS", hgvs_p)?;
        if !p.starts_with("p.") {
            return Err("protein change must start with p.".into());
        }
        line.push_str(&format!(" {p}"));
    }
    if !transcript.trim().is_empty() {
        line.push_str(&format!(" tx:{}", word("transcript", transcript)?));
    }
    line.push_str(&format!(" class:{class:?}"));
    let after = last_line_with(src, &["variant"]).or(last_line_with(src, &["condition"])).or(last_line_with(src, &["pedcode", "title", "family", "date"]));
    let text = insert(src, after, line);
    parsed(&text)?;
    Ok((text, id))
}
