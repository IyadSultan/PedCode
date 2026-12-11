//! FHIR R4 export: a `collection` Bundle with a Patient for the index person, one
//! FamilyMemberHistory per individual (the index person as ONESELF) linked to parents
//! with the family-member-history-genetics-parent extension, and one Observation per
//! genetic test result.

use crate::kinship::{index_person, paths};
use crate::layout::Graph;
use crate::model::*;
use serde_json::{json, Value};

const ROLE: &str = "http://terminology.hl7.org/CodeSystem/v3-RoleCode";
const LOINC: &str = "http://loinc.org";
const UCUM: &str = "http://unitsofmeasure.org";
const EXT_PARENT: &str = "http://hl7.org/fhir/StructureDefinition/family-member-history-genetics-parent";
const EXT_OBSERVATION: &str = "http://hl7.org/fhir/StructureDefinition/family-member-history-genetics-observation";
const BASE: &str = "https://example.org/pedcode";

fn is_fhir_date(s: &str) -> bool {
    let b = s.as_bytes();
    let digits = |r: std::ops::Range<usize>| b[r].iter().all(u8::is_ascii_digit);
    match b.len() {
        4 => digits(0..4),
        7 => digits(0..4) && b[4] == b'-' && digits(5..7),
        10 => digits(0..4) && b[4] == b'-' && digits(5..7) && b[7] == b'-' && digits(8..10),
        _ => false,
    }
}

/// `44y`, `6m`, `3w`, `5d` or a bare number of years as a FHIR Age.
fn age(s: &str) -> Option<Value> {
    let (num, unit, code) = match s.chars().last()? {
        'y' => (&s[..s.len() - 1], "years", "a"),
        'm' => (&s[..s.len() - 1], "months", "mo"),
        'w' => (&s[..s.len() - 1], "weeks", "wk"),
        'd' => (&s[..s.len() - 1], "days", "d"),
        _ => (s, "years", "a"),
    };
    let v: f64 = num.parse().ok()?;
    Some(json!({"value": v, "unit": unit, "system": UCUM, "code": code}))
}

/// Resource ids allow letters, digits, `-` and `.` only.
fn rid(prefix: &str, id: &str) -> String {
    let clean: String = id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '.' { c } else { '-' }).collect();
    format!("{prefix}-{clean}").chars().take(64).collect()
}

fn admin_gender(i: &Individual) -> &'static str {
    match (i.sex, i.gender) {
        (Some(Sex::AMAB), _) | (None, Gender::Man) => "male",
        (Some(Sex::AFAB), _) | (None, Gender::Woman) => "female",
        (None, Gender::Nonbinary) => "other",
        _ => "unknown",
    }
}

/// v3-RoleCode for a relationship path (see `kinship`).
fn role(path: Option<&str>, gender: Gender, half_sibling: bool) -> (&'static str, &'static str) {
    let Some(path) = path else { return ("FAMMEMB", "family member") };
    let up = |c: u8| matches!(c, b'f' | b'm' | b'x');
    let down = |c: u8| matches!(c, b's' | b'd' | b'c');
    let by_gender = |man, woman, other| match gender {
        Gender::Man => man,
        Gender::Woman => woman,
        _ => other,
    };
    match *path.as_bytes() {
        [] => ("ONESELF", "self"),
        [b'f'] => ("FTH", "father"),
        [b'm'] => ("MTH", "mother"),
        [b'x'] => ("PRN", "parent"),
        [b's'] => ("SON", "natural son"),
        [b'd'] => ("DAU", "natural daughter"),
        [b'c'] => ("CHILD", "child"),
        [b'p'] => by_gender(("HUSB", "husband"), ("WIFE", "wife"), ("SPS", "spouse")),
        [u, b's'] if up(u) => if half_sibling { ("HBRO", "half-brother") } else { ("BRO", "brother") },
        [u, b'd'] if up(u) => if half_sibling { ("HSIS", "half-sister") } else { ("SIS", "sister") },
        [u, b'c'] if up(u) => if half_sibling { ("HSIB", "half-sibling") } else { ("SIB", "sibling") },
        [b'f', b'f'] => ("PGRFTH", "paternal grandfather"),
        [b'f', b'm'] => ("PGRMTH", "paternal grandmother"),
        [b'm', b'f'] => ("MGRFTH", "maternal grandfather"),
        [b'm', b'm'] => ("MGRMTH", "maternal grandmother"),
        [u, b'f'] if up(u) => ("GRFTH", "grandfather"),
        [u, b'm'] if up(u) => ("GRMTH", "grandmother"),
        [u, g] if up(u) && up(g) => ("GRPRN", "grandparent"),
        [a, b, b'f'] if up(a) && up(b) => ("GGRFTH", "great grandfather"),
        [a, b, b'm'] if up(a) && up(b) => ("GGRMTH", "great grandmother"),
        [a, b, c] if up(a) && up(b) && up(c) => ("GGRPRN", "great grandparent"),
        [b'f', g, b's'] if up(g) => ("PUNCLE", "paternal uncle"),
        [b'f', g, b'd'] if up(g) => ("PAUNT", "paternal aunt"),
        [b'm', g, b's'] if up(g) => ("MUNCLE", "maternal uncle"),
        [b'm', g, b'd'] if up(g) => ("MAUNT", "maternal aunt"),
        [a, g, b's'] if up(a) && up(g) => ("UNCLE", "uncle"),
        [a, g, b'd'] if up(a) && up(g) => ("AUNT", "aunt"),
        [b'f', g, d, e] if up(g) && down(d) && down(e) => ("PCOUSN", "paternal cousin"),
        [b'm', g, d, e] if up(g) && down(d) && down(e) => ("MCOUSN", "maternal cousin"),
        [a, g, d, e] if up(a) && up(g) && down(d) && down(e) => ("COUSN", "cousin"),
        [d, b's'] if down(d) => ("GRNDSON", "grandson"),
        [d, b'd'] if down(d) => ("GRNDDAU", "granddaughter"),
        [d, e] if down(d) && down(e) => ("GRNDCHILD", "grandchild"),
        [u, d, b's'] if up(u) && down(d) => ("NEPHEW", "nephew"),
        [u, d, b'd'] if up(u) && down(d) => ("NIECE", "niece"),
        [u, d, e] if up(u) && down(d) && down(e) => ("NIENEPH", "niece/nephew"),
        [d, b'p'] if down(d) => by_gender(("SONINLAW", "son in-law"), ("DAUINLAW", "daughter in-law"), ("CHLDINLAW", "child-in-law")),
        [b'p', b'f'] => ("FTHINLAW", "father-in-law"),
        [b'p', b'm'] => ("MTHINLAW", "mother-in-law"),
        [u, b'p'] if up(u) => by_gender(("STPFTH", "stepfather"), ("STPMTH", "stepmother"), ("STPPRN", "step parent")),
        [b'p', b's'] => ("STPSON", "stepson"),
        [b'p', b'd'] => ("STPDAU", "stepdaughter"),
        [b'p', b'c'] => ("STPCHLD", "step child"),
        [b'p', u, d] if up(u) && down(d) => by_gender(("BROINLAW", "brother-in-law"), ("SISINLAW", "sister-in-law"), ("SIBINLAW", "sibling in-law")),
        [u, d, b'p'] if up(u) && down(d) => by_gender(("BROINLAW", "brother-in-law"), ("SISINLAW", "sister-in-law"), ("SIBINLAW", "sibling in-law")),
        _ => ("EXT", "extended family member"),
    }
}

fn condition_code(c: &Condition) -> Value {
    let system = |k: &str| match k {
        "icd10" => Some("http://hl7.org/fhir/sid/icd-10"),
        "snomed" => Some("http://snomed.info/sct"),
        "omim" => Some("http://www.omim.org"),
        "hpo" => Some("http://human-phenotype-ontology.org"),
        "mondo" => Some("http://purl.obolibrary.org/obo/mondo.owl"),
        "icdo" => Some("http://terminology.hl7.org/CodeSystem/icd-o-3"),
        _ => None,
    };
    let coding: Vec<Value> = c.codes.iter().filter_map(|(k, v)| system(k).map(|s| json!({"system": s, "code": v}))).collect();
    let mut cc = json!({"text": c.label});
    if !coding.is_empty() {
        cc["coding"] = json!(coding);
    }
    cc
}

fn loinc(code: &str, display: &str) -> Value {
    json!({"coding": [{"system": LOINC, "code": code, "display": display}]})
}

fn variant_observation(i: &Individual, g: &Genotype, v: &Variant, patient: &str, is_index: bool) -> Value {
    let present = g.zygosity != Zygosity::Neg;
    let mut comp = vec![json!({"code": loinc("48018-6", "Gene studied [ID]"), "valueCodeableConcept": {"text": v.gene}})];
    let hgvs_c = match &v.transcript {
        Some(t) => format!("{t}:{}", v.hgvs_c),
        None => v.hgvs_c.clone(),
    };
    // HGVS is only a valid code with its reference sequence; without one it is sent as text.
    let mut dna = json!({"text": hgvs_c});
    if v.transcript.is_some() {
        dna["coding"] = json!([{"system": "http://varnomen.hgvs.org", "code": hgvs_c}]);
    }
    comp.push(json!({"code": loinc("48004-6", "DNA change (c.HGVS)"), "valueCodeableConcept": dna}));
    if let Some(pr) = &v.hgvs_p {
        comp.push(json!({"code": loinc("48005-3", "Amino acid change (pHGVS)"), "valueCodeableConcept": {"text": pr}}));
    }
    if let Some(t) = &v.transcript {
        comp.push(json!({"code": loinc("51958-7", "Transcript reference sequence [ID]"), "valueCodeableConcept": {"coding": [{"system": "http://www.ncbi.nlm.nih.gov/refseq", "code": t}]}}));
    }
    let state = match g.zygosity {
        Zygosity::Het => Some(("LA6706-1", "Heterozygous")),
        Zygosity::Hom => Some(("LA6705-3", "Homozygous")),
        Zygosity::Hemi => Some(("LA6707-9", "Hemizygous")),
        _ => None,
    };
    if let Some((c, d)) = state {
        comp.push(json!({"code": loinc("53034-5", "Allelic state"), "valueCodeableConcept": loinc(c, d)}));
    }
    let (c, d) = match v.class {
        Class::P => ("LA6668-3", "Pathogenic"),
        Class::LP => ("LA26332-9", "Likely pathogenic"),
        Class::VUS => ("LA26333-7", "Uncertain significance"),
        Class::LB => ("LA26334-5", "Likely benign"),
        Class::B => ("LA6675-8", "Benign"),
    };
    comp.push(json!({"code": loinc("53037-8", "Genetic variation clinical significance [Imp]"), "valueCodeableConcept": loinc(c, d)}));
    let mut o = json!({
        "resourceType": "Observation",
        "id": rid("var", &format!("{}-{}", i.id, v.id)),
        "status": "final",
        "category": [{"coding": [{"system": "http://terminology.hl7.org/CodeSystem/observation-category", "code": "laboratory"}]}],
        "code": loinc("69548-6", "Genetic variant assessment"),
        "subject": {"reference": patient},
        "valueCodeableConcept": if present { loinc("LA9633-4", "Present") } else { loinc("LA9634-2", "Absent") },
        "component": comp,
    });
    if !is_index {
        // The record belongs to the index patient; the result is about the relative.
        o["focus"] = json!([{"reference": format!("FamilyMemberHistory/{}", rid("fmh", &i.id))}]);
    }
    o
}

/// The pedigree as a FHIR R4 Bundle (pretty-printed JSON).
pub fn export(p: &Pedigree) -> Result<String, String> {
    if p.individuals.is_empty() {
        return Err("the pedigree has no individuals".into());
    }
    let root = index_person(p).ok_or("FHIR export needs a proband or consultand: the family history is recorded relative to that patient")?;
    let g = Graph::new(p);
    let path = paths(p, root);
    let index = &p.individuals[root];
    let patient_ref = format!("Patient/{}", rid("patient", &index.id));
    let mut resources: Vec<Value> = Vec::new();

    let mut patient = json!({
        "resourceType": "Patient",
        "id": rid("patient", &index.id),
        "identifier": [{"system": "urn:pedcode:individual", "value": index.id}],
        "gender": admin_gender(index),
    });
    if let Some(b) = index.born.as_deref().filter(|b| is_fhir_date(b)) {
        patient["birthDate"] = json!(b);
    }
    if index.deceased {
        match index.died.as_deref().filter(|d| is_fhir_date(d)) {
            Some(d) => patient["deceasedDateTime"] = json!(d),
            None => patient["deceasedBoolean"] = json!(true),
        }
    }
    resources.push(patient);

    let mut observations: Vec<Value> = Vec::new();
    for (n, i) in p.individuals.iter().enumerate() {
        let half = g.parents[n].is_some() && g.parents[root].is_some() && g.parents[n] != g.parents[root];
        let (code, display) = role(path[n].as_deref(), i.gender, half);
        let mut f = json!({
            "resourceType": "FamilyMemberHistory",
            "id": rid("fmh", &i.id),
            "identifier": [{"system": "urn:pedcode:individual", "value": i.id}],
            "status": "completed",
            "patient": {"reference": patient_ref},
            "relationship": {"coding": [{"system": ROLE, "code": code, "display": display}]},
            "sex": {"coding": [{"system": "http://hl7.org/fhir/administrative-gender", "code": admin_gender(i)}]},
        });
        if let Some(d) = &p.date {
            if is_fhir_date(d) {
                f["date"] = json!(d);
            }
        }
        // born[x] and age[x] are mutually exclusive in FHIR; a birth date wins.
        match (&i.born, &i.age) {
            (Some(b), _) if is_fhir_date(b) => f["bornDate"] = json!(b),
            (Some(b), _) => f["bornString"] = json!(b),
            (None, Some(a)) => match age(a) {
                Some(q) => f["ageAge"] = q,
                None => f["ageString"] = json!(a),
            },
            _ => {}
        }
        if i.deceased {
            match (i.died.as_deref().filter(|d| is_fhir_date(d)), i.age_at_death.as_deref().and_then(age)) {
                (Some(d), _) => f["deceasedDate"] = json!(d),
                (None, Some(a)) => f["deceasedAge"] = a,
                _ => f["deceasedBoolean"] = json!(true),
            }
        }
        let conditions: Vec<Value> = i
            .diagnoses
            .iter()
            .filter_map(|dx| {
                let c = p.condition(&dx.condition)?;
                let mut v = json!({"code": condition_code(c)});
                if let Some(a) = &dx.age {
                    match age(a) {
                        Some(q) => v["onsetAge"] = q,
                        None => v["onsetString"] = json!(a),
                    }
                }
                Some(v)
            })
            .collect();
        if !conditions.is_empty() {
            f["condition"] = json!(conditions);
        }

        let mut ext: Vec<Value> = Vec::new();
        if let Some(u) = g.parents[n] {
            let (a, b, _) = &g.unions[u];
            for q in [Some(*a), *b].into_iter().flatten() {
                let adopted = i.adopted == Some(Adopted::In);
                let (c, d) = match (p.individuals[q].gender, adopted) {
                    (Gender::Man, false) => ("NFTH", "natural father"),
                    (Gender::Woman, false) => ("NMTH", "natural mother"),
                    (_, false) => ("NPRN", "natural parent"),
                    (Gender::Man, true) => ("ADOPTF", "adoptive father"),
                    (Gender::Woman, true) => ("ADOPTM", "adoptive mother"),
                    (_, true) => ("ADOPTP", "adoptive parent"),
                };
                ext.push(json!({"url": EXT_PARENT, "extension": [
                    {"url": "type", "valueCodeableConcept": {"coding": [{"system": ROLE, "code": c, "display": d}]}},
                    {"url": "reference", "valueReference": {"reference": format!("FamilyMemberHistory/{}", rid("fmh", &p.individuals[q].id))}}
                ]}));
            }
        }

        // Pedigree facts with no dedicated FHIR element go into notes.
        let mut notes: Vec<String> = Vec::new();
        let kind = match i.kind {
            Kind::Person => None,
            Kind::Pregnancy => Some("ongoing pregnancy"),
            Kind::Stillbirth => Some("stillbirth"),
            Kind::Sab => Some("spontaneous abortion"),
            Kind::Top => Some("termination of pregnancy"),
            Kind::Ectopic => Some("ectopic pregnancy"),
        };
        if let Some(k) = kind {
            notes.push(format!("Pedigree symbol: {k}{}", i.ga.as_ref().map(|g| format!(", gestational age {g}")).unwrap_or_default()));
        }
        if i.sex.is_some() || i.gender == Gender::Nonbinary {
            notes.push(format!("Gender: {}; sex assigned at birth: {}", format!("{:?}", i.gender).to_lowercase(), i.sex.map_or("not stated".into(), |s| format!("{s:?}"))));
        }
        notes.extend(i.count.as_ref().map(|c| format!("This entry stands for {c} individuals")));
        notes.extend(i.cause.as_ref().map(|c| format!("Cause of death: {c}")));
        notes.extend(i.age_at_death.as_ref().filter(|_| f.get("deceasedAge").is_none()).map(|a| format!("Age at death: {a}")));
        notes.extend(i.age.as_ref().filter(|_| i.born.is_some()).map(|a| format!("Age when recorded: {a}")));
        match i.carrier {
            Some(CarrierMark::Carrier) => notes.push("Carrier (not expected to show the condition)".into()),
            Some(CarrierMark::Presymptomatic) => notes.push("Presymptomatic carrier".into()),
            None => {}
        }
        notes.extend(i.evaluation.as_ref().map(|e| format!("Genetic evaluation: {e}{}", if i.documented { " (documented)" } else { "" })));
        match i.adopted {
            Some(Adopted::In) => notes.push("Adopted into this family".into()),
            Some(Adopted::Out) => notes.push("Adopted out of this family".into()),
            None => {}
        }
        notes.extend(i.donor.as_ref().map(|d| format!("Donor: {d}")));
        if i.surrogate {
            notes.push("Gestational carrier".into());
        }
        if i.consultand {
            notes.push("Consultand".into());
        }
        for t in p.twins.iter().filter(|t| t.members.contains(&i.id)) {
            let others: Vec<&str> = t.members.iter().filter(|m| **m != i.id).map(String::as_str).collect();
            let kind = match t.zygosity {
                TwinType::Mz => "Monozygotic",
                TwinType::Dz => "Dizygotic",
                TwinType::Unknown => "Unknown-zygosity",
            };
            notes.push(format!("{kind} twin of {}", others.join(", ")));
        }
        for gt in &i.genotypes {
            let Some(v) = p.variant(&gt.variant) else { continue };
            if gt.zygosity == Zygosity::Obligate {
                notes.push(format!("Obligate carrier of {} {} (not tested)", v.gene, v.hgvs_c));
            } else {
                let o = variant_observation(i, gt, v, &patient_ref, n == root);
                ext.push(json!({"url": EXT_OBSERVATION, "valueReference": {"reference": format!("Observation/{}", o["id"].as_str().unwrap())}}));
                observations.push(o);
            }
        }
        notes.extend(i.label.clone());
        notes.extend(i.note.clone());
        if !notes.is_empty() {
            f["note"] = json!(notes.iter().map(|t| json!({"text": t})).collect::<Vec<_>>());
        }
        if !ext.is_empty() {
            f["extension"] = json!(ext);
        }
        resources.push(f);
    }
    resources.extend(observations);

    let entries: Vec<Value> = resources
        .into_iter()
        .map(|r| json!({"fullUrl": format!("{BASE}/{}/{}", r["resourceType"].as_str().unwrap(), r["id"].as_str().unwrap()), "resource": r}))
        .collect();
    let bundle = json!({"resourceType": "Bundle", "type": "collection", "entry": entries});
    Ok(serde_json::to_string_pretty(&bundle).unwrap())
}
