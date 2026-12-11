//! FHIR R4 import: FamilyMemberHistory resources (in a Bundle) -> PedCode.
//!
//! The family tree comes from the family-member-history-genetics-parent extension
//! when the bundle has it (bundles written by `fhir::export` do). Otherwise it is
//! rebuilt from each relative's relationship code, adding implied people where a
//! link needs them; relatives whose place cannot be known are left unconnected
//! with a `note:"unclear: ..."`.

use crate::edit::{blank, format_individual, format_union, renumber};
use crate::import::Imported;
use crate::layout::Graph;
use crate::model::*;
use crate::parse::{valid_id, KEYWORDS};
use crate::validate::{related, year};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const EXT_PARENT: &str = "http://hl7.org/fhir/StructureDefinition/family-member-history-genetics-parent";
const EXT_OBSERVATION: &str = "http://hl7.org/fhir/StructureDefinition/family-member-history-genetics-observation";

/// A value that can stand as one PedCode word.
fn tok(s: &str) -> Option<String> {
    let s = s.trim();
    (!s.is_empty() && !s.contains(char::is_whitespace) && !s.contains('"') && !s.starts_with('#')).then(|| s.to_string())
}

/// "Type/id" from a relative or absolute reference; `urn:` references are kept whole.
fn ref_key(r: &str) -> String {
    if r.starts_with("urn:") {
        return r.to_string();
    }
    let parts: Vec<&str> = r.trim_end_matches('/').split('/').collect();
    match parts.len() {
        0 | 1 => r.to_string(),
        n => format!("{}/{}", parts[n - 2], parts[n - 1]),
    }
}

/// FHIR Age / Quantity as a PedCode age such as `44y` or `9w`.
fn age(q: &Value) -> Option<String> {
    let v = q["value"].as_f64()?;
    let unit = q["code"].as_str().or(q["unit"].as_str()).unwrap_or("a").to_lowercase();
    let u = match unit.as_str() {
        "mo" | "month" | "months" => "m",
        "wk" | "week" | "weeks" => "w",
        "d" | "day" | "days" => "d",
        _ => "y",
    };
    Some(if v.fract() == 0.0 { format!("{}{u}", v as i64) } else { format!("{v}{u}") })
}

/// First coding of a CodeableConcept as (system, code, display).
fn codings(cc: &Value) -> Vec<(&str, &str, &str)> {
    cc["coding"].as_array().map(|a| a.iter().map(|c| (c["system"].as_str().unwrap_or(""), c["code"].as_str().unwrap_or(""), c["display"].as_str().unwrap_or(""))).collect()).unwrap_or_default()
}

fn concept_text(cc: &Value) -> String {
    let c = codings(cc);
    cc["text"].as_str().map(str::to_string).or_else(|| c.iter().find(|x| !x.2.is_empty()).map(|x| x.2.to_string())).or_else(|| c.first().map(|x| x.1.to_string())).unwrap_or_default()
}

fn role_gender(code: &str) -> Option<Gender> {
    let has = |list: &[&str]| list.iter().any(|w| code.contains(w));
    if has(&["MTH", "SIS", "AUNT", "DAU", "WIFE", "NIECE"]) {
        Some(Gender::Woman)
    } else if has(&["FTH", "BRO", "UNCLE", "SON", "HUSB", "NEPHEW"]) {
        Some(Gender::Man)
    } else {
        None
    }
}

struct Person {
    ind: Individual,
    role: String,
    display: String,
    /// (parent reference, adoptive) from the genetics-parent extension.
    parents: Vec<(String, bool)>,
    own_id: bool,
    twins: Vec<(TwinType, Vec<String>)>,
    obligate: Vec<String>,
    notes: Vec<String>,
}

type Unions = Vec<(usize, Option<usize>, Vec<usize>)>;

fn union_of(unions: &mut Unions, a: usize, b: Option<usize>) -> usize {
    if let Some(n) = unions.iter().position(|u| (u.0 == a && u.1 == b) || (Some(u.0) == b && u.1 == Some(a))) {
        return n;
    }
    unions.push((a, b, Vec::new()));
    unions.len() - 1
}

fn add_child(unions: &mut Unions, u: usize, child: usize) {
    if !unions.iter().any(|x| x.2.contains(&child)) {
        unions[u].2.push(child);
    }
}

/// Facts that `fhir::export` writes as notes are read back into their fields.
fn read_note(p: &mut Person, text: &str) {
    let i = &mut p.ind;
    let after = |prefix: &str| text.strip_prefix(prefix).map(str::trim);
    if let Some(rest) = after("Pedigree symbol:") {
        let (kind, ga) = rest.split_once(", gestational age ").map_or((rest, None), |(k, g)| (k, Some(g)));
        i.kind = match kind {
            "ongoing pregnancy" => Kind::Pregnancy,
            "stillbirth" => Kind::Stillbirth,
            "spontaneous abortion" => Kind::Sab,
            "termination of pregnancy" => Kind::Top,
            "ectopic pregnancy" => Kind::Ectopic,
            _ => return p.notes.push(text.to_string()),
        };
        i.ga = ga.and_then(tok);
    } else if let Some(rest) = after("Gender:") {
        let (g, s) = rest.split_once("; sex assigned at birth:").unwrap_or((rest, ""));
        i.gender = match g.trim() {
            "man" => Gender::Man,
            "woman" => Gender::Woman,
            "nonbinary" => Gender::Nonbinary,
            _ => Gender::Unknown,
        };
        i.sex = match s.trim() {
            "AMAB" => Some(Sex::AMAB),
            "AFAB" => Some(Sex::AFAB),
            "UAAB" => Some(Sex::UAAB),
            _ => None,
        };
    } else if let Some(n) = after("This entry stands for").and_then(|r| r.strip_suffix("individuals")).and_then(tok) {
        i.count = Some(n);
    } else if let Some(c) = after("Cause of death:") {
        i.cause = Some(c.to_string());
    } else if let Some(a) = after("Age at death:").and_then(tok) {
        i.age_at_death.get_or_insert(a);
    } else if let Some(a) = after("Age when recorded:").and_then(tok) {
        i.age = Some(a);
    } else if text.starts_with("Carrier (") {
        i.carrier = Some(CarrierMark::Carrier);
    } else if text == "Presymptomatic carrier" {
        i.carrier = Some(CarrierMark::Presymptomatic);
    } else if let Some(e) = after("Genetic evaluation:") {
        i.documented = e.ends_with("(documented)");
        i.evaluation = tok(e.trim_end_matches("(documented)"));
    } else if text == "Adopted into this family" {
        i.adopted = Some(Adopted::In);
    } else if text == "Adopted out of this family" {
        i.adopted = Some(Adopted::Out);
    } else if let Some(d) = after("Donor:").and_then(tok) {
        i.donor = Some(d);
    } else if text == "Gestational carrier" {
        i.surrogate = true;
    } else if text == "Consultand" {
        i.consultand = true;
    } else if let Some((kind, rest)) = text.split_once(" twin of ") {
        let z = match kind {
            "Monozygotic" => TwinType::Mz,
            "Dizygotic" => TwinType::Dz,
            _ => TwinType::Unknown,
        };
        p.twins.push((z, rest.split(", ").map(str::to_string).collect()));
    } else if let Some(v) = after("Obligate carrier of").and_then(|r| r.strip_suffix("(not tested)")) {
        p.obligate.push(v.trim().to_string());
    } else {
        p.notes.push(text.to_string());
    }
}

struct Registry {
    conditions: Vec<Condition>,
    variants: Vec<Variant>,
    no_class: usize,
}

impl Registry {
    fn condition(&mut self, cc: &Value) -> Option<String> {
        let label = concept_text(cc);
        if label.is_empty() {
            return None;
        }
        if let Some(c) = self.conditions.iter().find(|c| c.label.eq_ignore_ascii_case(&label)) {
            return Some(c.code.clone());
        }
        let mut codes = BTreeMap::new();
        for (system, code, _) in codings(cc) {
            let key = match system {
                "http://hl7.org/fhir/sid/icd-10" | "http://hl7.org/fhir/sid/icd-10-cm" => "icd10",
                "http://snomed.info/sct" => "snomed",
                "http://www.omim.org" => "omim",
                "http://human-phenotype-ontology.org" => "hpo",
                "http://purl.obolibrary.org/obo/mondo.owl" => "mondo",
                "http://terminology.hl7.org/CodeSystem/icd-o-3" => "icdo",
                _ => continue,
            };
            if let Some(c) = tok(code) {
                codes.entry(key.to_string()).or_insert(c);
            }
        }
        let code = format!("C{}", self.conditions.len() + 1);
        self.conditions.push(Condition { code: code.clone(), label, color: None, codes, line: 0 });
        Some(code)
    }

    /// Register the variant of a genomics Observation; returns its ID and the person's result.
    fn variant(&mut self, o: &Value) -> Option<(String, Zygosity)> {
        let comp = |loinc: &str| o["component"].as_array().and_then(|a| a.iter().find(|c| codings(&c["code"]).iter().any(|x| x.1 == loinc))).map(|c| &c["valueCodeableConcept"]);
        let word = |v: Option<&Value>| v.map(concept_text).map(|t| t.split_whitespace().collect::<String>()).filter(|t| !t.is_empty());
        let gene = word(comp("48018-6"))?;
        let mut transcript = comp("51958-7").and_then(|v| codings(v).first().map(|c| c.1.to_string()).or(v["text"].as_str().map(str::to_string))).and_then(|t| tok(&t));
        let mut hgvs_c = word(comp("48004-6")).unwrap_or_else(|| "c.?".into());
        if let Some((tx, c)) = hgvs_c.clone().split_once(':') {
            transcript.get_or_insert(tx.to_string());
            hgvs_c = c.to_string();
        }
        let hgvs_p = word(comp("48005-3")).map(|p| p.rsplit(':').next().unwrap().to_string()).filter(|p| p.starts_with("p."));
        let class = comp("53037-8").map(concept_text).map(|t| t.to_lowercase()).and_then(|t| {
            Some(match t.as_str() {
                _ if t.contains("likely pathogenic") => Class::LP,
                _ if t.contains("pathogenic") => Class::P,
                _ if t.contains("uncertain") => Class::VUS,
                _ if t.contains("likely benign") => Class::LB,
                _ if t.contains("benign") => Class::B,
                _ => return None,
            })
        });
        if class.is_none() {
            self.no_class += 1;
        }
        let class = class.unwrap_or(Class::VUS);
        let value = concept_text(&o["valueCodeableConcept"]).to_lowercase();
        let absent = value.contains("absent") || codings(&o["valueCodeableConcept"]).iter().any(|c| c.1 == "LA9634-2");
        let state = comp("53034-5").map(concept_text).unwrap_or_default().to_lowercase();
        let zyg = match () {
            _ if absent => Zygosity::Neg,
            _ if state.contains("homo") => Zygosity::Hom,
            _ if state.contains("hemi") => Zygosity::Hemi,
            _ => Zygosity::Het,
        };
        let id = match self.variants.iter().find(|v| v.gene == gene && v.hgvs_c == hgvs_c && v.hgvs_p == hgvs_p) {
            Some(v) => v.id.clone(),
            None => {
                let id = format!("V{}", self.variants.len() + 1);
                self.variants.push(Variant { id: id.clone(), gene, hgvs_c, hgvs_p, transcript, class, origin: None, line: 0 });
                id
            }
        };
        Some((id, zyg))
    }
}

fn person_from_fmh(r: &Value, reg: &mut Registry) -> Person {
    let role = codings(&r["relationship"]).first().map(|c| c.1.to_uppercase()).unwrap_or_default();
    let display = concept_text(&r["relationship"]);
    let gender = match codings(&r["sex"]).first().map(|c| c.1) {
        Some("male") => Gender::Man,
        Some("female") => Gender::Woman,
        Some("other") => Gender::Nonbinary,
        Some("unknown") => Gender::Unknown,
        _ => role_gender(&role).unwrap_or(Gender::Unknown),
    };
    let own = r["identifier"].as_array().and_then(|a| a.iter().find(|i| i["system"] == "urn:pedcode:individual")).and_then(|i| i["value"].as_str()).filter(|v| valid_id(v) && !KEYWORDS.contains(v));
    let mut p = Person {
        ind: blank(own.unwrap_or(""), gender),
        role,
        display,
        parents: Vec::new(),
        own_id: own.is_some(),
        twins: Vec::new(),
        obligate: Vec::new(),
        notes: Vec::new(),
    };
    let i = &mut p.ind;
    i.born = r["bornDate"].as_str().or(r["bornString"].as_str()).or(r["bornPeriod"]["start"].as_str()).and_then(tok);
    i.age = age(&r["ageAge"]).or(r["ageString"].as_str().and_then(tok));
    if let Some(d) = r["deceasedDate"].as_str().and_then(tok) {
        i.died = Some(d);
        i.deceased = true;
    } else if let Some(a) = age(&r["deceasedAge"]) {
        i.age_at_death = Some(a);
        i.deceased = true;
    } else if r["deceasedBoolean"] == true || r["deceasedString"].is_string() || r["deceasedRange"].is_object() {
        i.deceased = true;
    }
    for c in r["condition"].as_array().into_iter().flatten() {
        let Some(code) = reg.condition(&c["code"]) else { continue };
        if c["contributedToDeath"] == true && i.cause.is_none() {
            i.cause = Some(concept_text(&c["code"]));
        }
        if !i.diagnoses.iter().any(|d| d.condition == code) {
            i.diagnoses.push(Diagnosis { condition: code, age: age(&c["onsetAge"]).or(c["onsetString"].as_str().and_then(tok)) });
        }
    }
    for e in r["extension"].as_array().into_iter().flatten().filter(|e| e["url"] == EXT_PARENT) {
        let sub = |name: &str| e["extension"].as_array().and_then(|a| a.iter().find(|x| x["url"] == name));
        let adoptive = sub("type").is_some_and(|t| codings(&t["valueCodeableConcept"]).iter().any(|c| c.1.starts_with("ADOPT")));
        if let Some(reference) = sub("reference").and_then(|x| x["valueReference"]["reference"].as_str()) {
            p.parents.push((ref_key(reference), adoptive));
        }
    }
    let notes: Vec<String> = r["note"].as_array().into_iter().flatten().filter_map(|n| n["text"].as_str()).map(str::to_string).collect();
    for n in notes {
        read_note(&mut p, &n);
    }
    p
}

/// Place relatives by relationship code. Returns the indexes left unconnected.
fn infer_links(people: &mut Vec<Person>, unions: &mut Unions, root: usize) -> Vec<usize> {
    let implied = |people: &mut Vec<Person>, g: Gender| {
        let mut ind = blank("", g);
        ind.note = Some("implied".into());
        people.push(Person { ind, role: String::new(), display: String::new(), parents: vec![], own_id: false, twins: vec![], obligate: vec![], notes: vec![] });
        people.len() - 1
    };
    let roles: Vec<String> = people.iter().map(|p| p.role.clone()).collect();
    let is = |n: usize, list: &[&str]| list.contains(&roles[n].as_str());
    // [father, mother] and grandparents[side][sex]; side 0 = paternal, 1 = maternal.
    let mut parent: [Option<usize>; 2] = [None, None];
    let mut grand: [[Option<usize>; 2]; 2] = [[None; 2]; 2];
    let mut spouse = None;
    let mut placed: BTreeSet<usize> = BTreeSet::from([root]);
    let n_real = people.len();
    for n in (0..n_real).filter(|n| *n != root) {
        let woman = people[n].ind.gender == Gender::Woman;
        let slot = if is(n, &["FTH", "NFTH"]) {
            Some(&mut parent[0])
        } else if is(n, &["MTH", "NMTH"]) {
            Some(&mut parent[1])
        } else if is(n, &["PRN", "NPRN"]) {
            let k = if woman || (parent[0].is_some() && people[n].ind.gender != Gender::Man) { 1 } else { 0 };
            Some(&mut parent[k])
        } else if is(n, &["PGRFTH"]) {
            Some(&mut grand[0][0])
        } else if is(n, &["PGRMTH"]) {
            Some(&mut grand[0][1])
        } else if is(n, &["MGRFTH"]) {
            Some(&mut grand[1][0])
        } else if is(n, &["MGRMTH"]) {
            Some(&mut grand[1][1])
        } else if is(n, &["SPS", "HUSB", "WIFE", "DOMPART", "SIGOTHR"]) {
            Some(&mut spouse)
        } else {
            None
        };
        if let Some(s) = slot {
            if s.is_none() {
                *s = Some(n);
                placed.insert(n);
            }
        }
    }
    let sib = |n: usize| ["SIB", "BRO", "SIS", "NSIB", "NBRO", "NSIS"].contains(&roles[n].as_str()) || roles[n].contains("TWIN");
    let side_of = |n: usize| match roles[n].as_str() {
        "PAUNT" | "PUNCLE" => Some(0),
        "MAUNT" | "MUNCLE" => Some(1),
        _ => None,
    };
    let rest: Vec<usize> = (0..n_real).filter(|n| !placed.contains(n)).collect();
    // Implied people needed to hang relatives on.
    for side in 0..2 {
        let aunts = rest.iter().any(|n| side_of(*n) == Some(side));
        if parent[side].is_none() && (aunts || grand[side].iter().any(Option::is_some)) {
            parent[side] = Some(implied(people, if side == 0 { Gender::Man } else { Gender::Woman }));
        }
        if aunts && grand[side] == [None, None] {
            grand[side] = [Some(implied(people, Gender::Man)), Some(implied(people, Gender::Woman))];
        }
    }
    if parent == [None, None] && rest.iter().any(|n| sib(*n)) {
        parent = [Some(implied(people, Gender::Man)), Some(implied(people, Gender::Woman))];
    }
    let pair = |unions: &mut Unions, a: Option<usize>, b: Option<usize>| match (a, b) {
        (Some(a), b) => Some(union_of(unions, a, b)),
        (None, Some(b)) => Some(union_of(unions, b, None)),
        _ => None,
    };
    let mut side_union = [None, None];
    for side in 0..2 {
        side_union[side] = pair(unions, grand[side][0], grand[side][1]);
        if let (Some(u), Some(p)) = (side_union[side], parent[side]) {
            add_child(unions, u, p);
        }
    }
    let parents = pair(unions, parent[0], parent[1]);
    if let Some(u) = parents {
        add_child(unions, u, root);
    }
    let mut own = spouse.map(|s| union_of(unions, root, Some(s)));
    let mut loose = Vec::new();
    for n in rest {
        if sib(n) && parents.is_some() {
            add_child(unions, parents.unwrap(), n);
            let z = if roles[n].starts_with("ITWIN") { Some(TwinType::Mz) } else if roles[n].starts_with("FTWIN") { Some(TwinType::Dz) } else if roles[n].contains("TWIN") { Some(TwinType::Unknown) } else { None };
            if let Some(z) = z {
                people[n].twins.push((z, vec![format!("#{root}")]));
            }
        } else if let Some(u) = side_of(n).and_then(|s| side_union[s]) {
            add_child(unions, u, n);
        } else if is(n, &["SON", "DAU", "CHILD", "NCHILD", "SONC", "DAUC"]) {
            let u = *own.get_or_insert_with(|| union_of(unions, root, None));
            add_child(unions, u, n);
        } else {
            let what = if people[n].display.is_empty() { roles[n].to_lowercase() } else { people[n].display.clone() };
            people[n].notes.insert(0, format!("unclear: {what}; link to the family not stated"));
            loose.push(n);
        }
    }
    loose
}

/// FHIR R4 Bundle (or a bare array of resources) with FamilyMemberHistory -> one PedCode file per patient.
pub fn from_fhir(src: &str) -> Result<Vec<Imported>, Vec<String>> {
    let json: Value = serde_json::from_str(src).map_err(|e| vec![format!("not valid JSON: {e}")])?;
    let mut index: BTreeMap<String, &Value> = BTreeMap::new();
    let mut resources: Vec<&Value> = Vec::new();
    let entries: Vec<(&Value, Option<&str>)> = if json["resourceType"] == "Bundle" {
        json["entry"].as_array().into_iter().flatten().map(|e| (&e["resource"], e["fullUrl"].as_str())).collect()
    } else if let Some(a) = json.as_array() {
        a.iter().map(|r| (r, None)).collect()
    } else {
        vec![(&json, None)]
    };
    for (r, url) in entries {
        let Some(kind) = r["resourceType"].as_str() else { continue };
        if let Some(id) = r["id"].as_str() {
            index.insert(format!("{kind}/{id}"), r);
        }
        if let Some(u) = url {
            index.insert(u.to_string(), r);
            index.insert(ref_key(u), r);
        }
        resources.push(r);
    }
    let of_kind = |k: &'static str| resources.iter().copied().filter(move |r| r["resourceType"] == k);
    let patient_of = |r: &Value, field: &str| r[field]["reference"].as_str().map(ref_key).unwrap_or_default();
    let mut groups: BTreeMap<String, Vec<&Value>> = BTreeMap::new();
    for r in of_kind("FamilyMemberHistory") {
        groups.entry(patient_of(r, "patient")).or_default().push(r);
    }
    if groups.is_empty() {
        return Err(vec!["no FamilyMemberHistory resources found".into()]);
    }

    let mut out = Vec::new();
    let mut errors = Vec::new();
    for (patient_ref, fmhs) in groups {
        let mut warnings = Vec::new();
        let mut reg = Registry { conditions: vec![], variants: vec![], no_class: 0 };
        let mut people: Vec<Person> = fmhs.iter().map(|r| person_from_fmh(r, &mut reg)).collect();
        let keys: Vec<String> = fmhs.iter().map(|r| format!("FamilyMemberHistory/{}", r["id"].as_str().unwrap_or(""))).collect();
        let patient = index.get(&patient_ref).copied();

        // The index person: the ONESELF entry, or else the Patient resource.
        let root = match people.iter().position(|p| p.role == "ONESELF") {
            Some(n) => n,
            None => {
                let g = match patient.and_then(|p| p["gender"].as_str()) {
                    Some("male") => Gender::Man,
                    Some("female") => Gender::Woman,
                    Some("other") => Gender::Nonbinary,
                    _ => Gender::Unknown,
                };
                let mut ind = blank("", g);
                if let Some(p) = patient {
                    ind.born = p["birthDate"].as_str().and_then(tok);
                    ind.died = p["deceasedDateTime"].as_str().map(|d| d.chars().take(10).collect::<String>()).and_then(|d| tok(&d));
                    ind.deceased = ind.died.is_some() || p["deceasedBoolean"] == true;
                }
                people.push(Person { ind, role: "ONESELF".into(), display: String::new(), parents: vec![], own_id: false, twins: vec![], obligate: vec![], notes: vec![] });
                people.len() - 1
            }
        };
        if !people[root].ind.consultand {
            people[root].ind.proband = true;
        }
        // The patient's own diagnoses.
        for c in of_kind("Condition").filter(|c| patient_of(c, "subject") == patient_ref) {
            if let Some(code) = reg.condition(&c["code"]) {
                if !people[root].ind.diagnoses.iter().any(|d| d.condition == code) {
                    people[root].ind.diagnoses.push(Diagnosis { condition: code, age: age(&c["onsetAge"]) });
                }
            }
        }
        // Genetic results: linked from the relative, by Observation.focus, or the patient's own.
        let mut seen: BTreeSet<*const Value> = BTreeSet::new();
        let mut results: Vec<(usize, &Value)> = Vec::new();
        for (n, r) in fmhs.iter().enumerate() {
            for e in r["extension"].as_array().into_iter().flatten().filter(|e| e["url"] == EXT_OBSERVATION) {
                if let Some(o) = e["valueReference"]["reference"].as_str().and_then(|x| index.get(x).or(index.get(&ref_key(x)))) {
                    results.push((n, *o));
                }
            }
        }
        for o in of_kind("Observation").filter(|o| patient_of(o, "subject") == patient_ref) {
            let who = match o["focus"][0]["reference"].as_str().map(ref_key) {
                Some(f) => keys.iter().position(|k| *k == f),
                None => Some(root),
            };
            if let Some(n) = who {
                results.push((n, o));
            }
        }
        for (n, o) in results {
            if !seen.insert(o as *const Value) {
                continue;
            }
            if let Some((variant, zygosity)) = reg.variant(o) {
                if !people[n].ind.genotypes.iter().any(|g| g.variant == variant) {
                    people[n].ind.genotypes.push(Genotype { variant, zygosity });
                }
            }
        }
        if reg.no_class > 0 {
            warnings.push(format!("{} variant results had no classification; recorded as VUS", reg.no_class));
        }
        for p in people.iter_mut() {
            for text in std::mem::take(&mut p.obligate) {
                match reg.variants.iter().find(|v| text == format!("{} {}", v.gene, v.hgvs_c)) {
                    Some(v) => p.ind.genotypes.push(Genotype { variant: v.id.clone(), zygosity: Zygosity::Obligate }),
                    None => p.notes.push(format!("Obligate carrier of {text}")),
                }
            }
        }

        // Relationships.
        let mut unions: Unions = Vec::new();
        if people.iter().any(|p| !p.parents.is_empty()) {
            for n in 0..people.len() {
                let found: Vec<usize> = people[n].parents.iter().filter_map(|(k, _)| keys.iter().position(|x| x == k)).collect();
                if people[n].parents.iter().any(|(_, adoptive)| *adoptive) {
                    people[n].ind.adopted = Some(Adopted::In);
                }
                let (a, b) = match found[..] {
                    [a] => (a, None),
                    [a, b, ..] if people[b].ind.gender == Gender::Man && people[a].ind.gender != Gender::Man => (b, Some(a)),
                    [a, b, ..] => (a, Some(b)),
                    [] => continue,
                };
                let u = union_of(&mut unions, a, b);
                add_child(&mut unions, u, n);
            }
            for n in 0..people.len() {
                if ["SPS", "HUSB", "WIFE", "DOMPART", "SIGOTHR"].contains(&people[n].role.as_str()) {
                    union_of(&mut unions, root, Some(n));
                }
            }
        } else {
            let loose = infer_links(&mut people, &mut unions, root);
            if !loose.is_empty() {
                warnings.push(format!("{} relatives could not be placed from their relationship code; left unconnected with an 'unclear' note", loose.len()));
            }
        }
        let implied = people.iter().filter(|p| p.ind.note.as_deref() == Some("implied")).count();
        if implied > 0 {
            warnings.push(format!("{implied} people added to connect the family (note \"implied\")"));
        }
        // Oldest first where every birth year in a sibship is known.
        for u in unions.iter_mut() {
            let years: Vec<Option<i32>> = u.2.iter().map(|c| people[*c].ind.born.as_deref().and_then(year)).collect();
            if years.iter().all(Option::is_some) {
                u.2.sort_by_key(|c| people[*c].ind.born.as_deref().and_then(year));
            }
        }

        // IDs: keep PedCode IDs when every person has a distinct one, otherwise number afresh.
        let distinct: BTreeSet<&str> = people.iter().map(|p| p.ind.id.as_str()).collect();
        let keep = people.iter().all(|p| p.own_id) && distinct.len() == people.len();
        for (n, p) in people.iter_mut().enumerate() {
            if !keep {
                p.ind.id = format!("p{}", n + 1);
            }
            if !p.notes.is_empty() {
                p.ind.note = Some(p.notes.join("; "));
            }
        }
        let id = |n: usize| people[n].ind.id.clone();
        let mut twins: BTreeSet<(u8, BTreeSet<String>)> = BTreeSet::new();
        for (n, p) in people.iter().enumerate() {
            for (z, members) in &p.twins {
                let mut set: BTreeSet<String> = members.iter().map(|m| m.strip_prefix('#').and_then(|x| x.parse().ok()).map_or(m.clone(), id)).collect();
                set.insert(id(n));
                if set.iter().all(|m| people.iter().any(|p| p.ind.id == *m)) {
                    twins.insert((*z as u8, set));
                }
            }
        }
        let build = |consang: &[bool]| {
            let mut t = String::from("# Imported from FHIR FamilyMemberHistory. Review before use.\npedcode 0.1\n");
            for c in &reg.conditions {
                t.push_str(&format!("condition {} \"{}\"", c.code, c.label.replace('"', "'")));
                c.codes.iter().for_each(|(k, v)| t.push_str(&format!(" {k}:{v}")));
                t.push('\n');
            }
            for v in &reg.variants {
                t.push_str(&format!("variant {} {} {}", v.id, v.gene, v.hgvs_c));
                t.extend(v.hgvs_p.as_ref().map(|p| format!(" {p}")));
                t.extend(v.transcript.as_ref().map(|x| format!(" tx:{x}")));
                t.push_str(&format!(" class:{:?}\n", v.class));
            }
            people.iter().for_each(|p| t.push_str(&(format_individual(&p.ind) + "\n")));
            for (n, (a, b, kids)) in unions.iter().enumerate() {
                let u = Union { a: id(*a), b: b.map(id), consanguineous: consang.get(n) == Some(&true), degree: None, separated: false, no_children: None, children: kids.iter().map(|k| id(*k)).collect(), line: 0 };
                t.push_str(&(format_union(&u) + "\n"));
            }
            for (z, set) in &twins {
                let kind = ["mz", "dz", "unknown"][*z as usize];
                t.push_str(&format!("twins {kind} {}\n", set.iter().cloned().collect::<Vec<_>>().join(" ")));
            }
            t
        };
        let first = build(&[]);
        // Partners who are blood relatives are marked consanguineous, as in the PED importer.
        let consang: Vec<bool> = match crate::parse::parse(&first) {
            Ok(ped) => {
                let g = Graph::new(&ped);
                let loop_free = g.generations().is_some();
                g.unions.iter().map(|(a, b, _)| loop_free && b.is_some_and(|b| related(&g, *a, b))).collect()
            }
            Err(_) => Vec::new(),
        };
        let mut text = build(&consang);
        if !keep {
            if let Ok((renumbered, _)) = renumber(&text) {
                text = renumbered;
            }
        }
        match crate::load(&text) {
            Ok((_, diags)) => {
                warnings.extend(diags.iter().map(|d| d.to_string()));
                out.push(Imported { family: patient_ref, text, warnings });
            }
            Err(diags) => errors.extend(diags.iter().map(|d| format!("patient '{patient_ref}': {d}"))),
        }
    }
    if out.is_empty() {
        return Err(errors);
    }
    Ok(out)
}
