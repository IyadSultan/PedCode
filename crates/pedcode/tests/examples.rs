use pedcode::model::{Class, Pos, Severity, Zygosity};
use pedcode::{export, layout, load, parse, scene};

const HBOC: &str = include_str!("../../../examples/hboc.pedc");
const SYMBOLS: &str = include_str!("../../../examples/symbols.pedc");

#[test]
fn examples_load_without_warnings() {
    for src in [HBOC, SYMBOLS] {
        let (_, warnings) = load(src).expect("example should be valid");
        assert!(warnings.is_empty(), "{:?}", warnings);
    }
}

#[test]
fn vus_and_genotypes_are_kept() {
    let (p, _) = load(HBOC).unwrap();
    assert_eq!(p.variant("V2").unwrap().class, Class::VUS);
    let proband = p.individuals.iter().find(|i| i.proband).unwrap();
    assert_eq!(proband.id, "III-1");
    assert_eq!(proband.genotypes.len(), 2);
    assert_eq!(proband.diagnoses[0].age.as_deref(), Some("36y"));
    let i4 = &p.individuals[p.index("I-4").unwrap()];
    assert_eq!(i4.genotypes[0].zygosity, Zygosity::Obligate);
    assert!(i4.deceased);
}

#[test]
fn suggested_layout_has_one_slot_per_person_and_right_generations() {
    for src in [HBOC, SYMBOLS] {
        let (p, _) = load(src).unwrap();
        let pos = layout::suggest(&p);
        assert_eq!(pos.len(), p.individuals.len());
        let all: Vec<(&String, &Pos)> = pos.iter().collect();
        for (n, (a, pa)) in all.iter().enumerate() {
            for (b, pb) in &all[n + 1..] {
                assert!(pa.y != pb.y || (pa.x - pb.x).abs() >= 0.99, "{} and {} overlap", a, b);
            }
        }
        // IDs in the examples carry the generation as a Roman numeral prefix.
        for (id, q) in &pos {
            let gen = layout::roman(q.y as i32);
            assert_eq!(id.split('-').next().unwrap(), gen, "{}", id);
        }
    }
}

#[test]
fn saved_positions_round_trip_and_win_over_suggestions() {
    let (p, _) = load(HBOC).unwrap();
    let mut list: Vec<(String, Pos)> = p.individuals.iter().map(|i| (i.id.clone(), layout::suggest(&p)[&i.id])).collect();
    list[0].1 = Pos { x: 7.5, y: 1.5 };
    let saved = parse::write_positions(HBOC, &list);
    let again = parse::write_positions(&saved, &list);
    assert_eq!(saved, again, "saving twice must not duplicate pos lines");
    let (q, _) = load(&saved).unwrap();
    assert_eq!(q.positions.len(), p.individuals.len());
    assert_eq!(layout::resolve(&q)["I-1"], Pos { x: 7.5, y: 1.5 });
    assert_eq!(q.individuals.len(), p.individuals.len());
}

#[test]
fn errors_are_reported_with_line_numbers() {
    let bad = "pedcode 0.1\nI-1 M dx:Nope\nI-2 F var:V9\nI-1 = I-3 -> I-1\ntwins mz I-1 I-2\nI-2 X\n";
    let errs = load(bad).unwrap_err();
    assert!(errs.iter().all(|d| d.severity == Severity::Error));
    assert!(errs.iter().any(|d| d.line == 6), "{:?}", errs);
    let ok_syntax = "pedcode 0.1\nI-1 M dx:Nope\nI-2 F var:V9\nI-1 = I-3 -> I-1\ntwins mz I-1 I-2\n";
    let msgs: Vec<String> = load(ok_syntax).unwrap_err().iter().map(|d| d.to_string()).collect();
    for want in ["condition 'Nope' is not defined", "variant 'V9' is not defined", "'I-3' is not defined", "own child", "same union"] {
        assert!(msgs.iter().any(|m| m.contains(want)), "missing '{}' in {:?}", want, msgs);
    }
}

#[test]
fn warnings_flag_unmarked_consanguinity_and_generation_mismatch() {
    let src = "pedcode 0.1\nI-1 M\nI-2 F\nII-1 M\nII-2 F\nIII-9 F\nI-1 = I-2 -> II-1 II-2\nII-1 = II-2 -> III-9\nI-2 = ? -> \n";
    let (_, w) = load(src).unwrap();
    assert!(w.iter().any(|d| d.msg.contains("share an ancestor")), "{:?}", w);
    let src = "pedcode 0.1\nI-1 M\nI-2 F\nIII-1 M\nI-1 = I-2 -> III-1\n";
    let (_, w) = load(src).unwrap();
    assert!(w.iter().any(|d| d.msg.contains("ID says generation III")), "{:?}", w);
}

#[test]
fn exports_are_well_formed() {
    let (p, _) = load(HBOC).unwrap();
    let svg = export::svg(&scene::build(&p, &layout::resolve(&p)));
    assert!(svg.starts_with("<svg") && svg.trim_end().ends_with("</svg>"));
    assert!(svg.contains(">III-1<") && svg.contains("ATM VUS"));
    let v: serde_json::Value = serde_json::from_str(&export::json(&p)).unwrap();
    assert_eq!(v["variants"][1]["class"], "VUS");
    assert_eq!(v["generations"]["IV-2"], 4);
    assert!(v["layout"]["III-1"]["x"].is_number());
    let ped = export::ped(&p);
    assert!(ped.contains("F001\tIII-1\tII-2\tII-3\t2\t2"));
}

fn union_set(p: &pedcode::model::Pedigree) -> std::collections::BTreeSet<String> {
    p.unions
        .iter()
        .map(|u| {
            let mut pair = vec![u.a.clone(), u.b.clone().unwrap_or_default()];
            pair.sort();
            let mut kids = u.children.clone();
            kids.sort();
            format!("{:?} {:?} {}", pair, kids, u.consanguineous)
        })
        .collect()
}

#[test]
fn ped_round_trip_keeps_people_sex_affection_and_unions() {
    for src in [HBOC, SYMBOLS] {
        let (orig, _) = load(src).unwrap();
        let fams = pedcode::import::from_ped(&export::ped(&orig)).unwrap();
        assert_eq!(fams.len(), 1);
        let (back, _) = load(&fams[0].text).unwrap();
        assert_eq!(back.individuals.len(), orig.individuals.len());
        for i in &orig.individuals {
            let b = &back.individuals[back.index(&i.id).unwrap()];
            assert_eq!(b.diagnoses.is_empty(), i.diagnoses.is_empty(), "{}", i.id);
            if i.sex.is_none() && i.gender != pedcode::model::Gender::Nonbinary {
                assert_eq!(b.gender, i.gender, "{}", i.id);
            }
        }
        // Consanguinity is not in PED; the importer must rediscover it from the loop.
        assert_eq!(union_set(&back), union_set(&orig));
    }
}

#[test]
fn ped_import_handles_headers_families_missing_parents_and_bad_rows() {
    let ped = "#comment\nFID IID PAT MAT SEX PHENO\nA 1 0 0 1 1\nA 2 0 0 2 2\nA 3 1 2 2 2 A G\nA 4 1 0 0 -9\nB kid dad mom 1 2\nB twins 0 0 2 1\n";
    let fams = pedcode::import::from_ped(ped).unwrap();
    assert_eq!(fams.iter().map(|f| f.family.as_str()).collect::<Vec<_>>(), ["A", "B"]);
    let (a, _) = load(&fams[0].text).unwrap();
    assert_eq!(a.individuals.len(), 4);
    assert_eq!(a.unions.len(), 2);
    assert!(a.unions.iter().any(|u| u.b.is_none() && u.children == ["4"]), "single known parent becomes `1 = ?`");
    assert!(fams[0].warnings.iter().any(|w| w.contains("genotype columns")));
    let (b, _) = load(&fams[1].text).unwrap();
    assert_eq!(b.individuals.len(), 4, "dad and mom are added");
    assert!(b.index("id_twins").is_some(), "keyword IDs are renamed");
    assert!(fams[1].warnings.iter().any(|w| w.contains("no row of their own")));

    let errs = pedcode::import::from_ped("A 1 0 0\nA 2 0 0 1 1\nA 2 0 0 1 1\n").unwrap_err();
    assert!(errs.iter().any(|e| e.contains("line 1") && e.contains("6 columns")), "{:?}", errs);
    assert!(errs.iter().any(|e| e.contains("appears twice")), "{:?}", errs);
    assert!(pedcode::import::from_ped("A 1 1 0 1 1\n").is_err(), "own parent is rejected");
}

use pedcode::edit::{self, Relation};
use pedcode::model::Gender;

#[test]
fn every_individual_line_survives_format_and_reparse() {
    for src in [HBOC, SYMBOLS] {
        let (p, _) = load(src).unwrap();
        let mut text = src.to_string();
        for i in &p.individuals {
            text = edit::replace_individual(&text, i).unwrap();
        }
        let (q, _) = load(&text).unwrap();
        assert_eq!(serde_json::to_value(&q).unwrap(), serde_json::to_value(&p).unwrap());
    }
}

#[test]
fn edits_keep_comments_and_change_one_line() {
    let src = "pedcode 0.1\nI-1 M b:1950  # index case\nI-2 F\nI-1 = I-2  # married 1975\n";
    let (p, _) = load(src).unwrap();
    let mut i = p.individuals[0].clone();
    i.born = Some("1951".into());
    i.note = Some("two words".into());
    let out = edit::replace_individual(src, &i).unwrap();
    assert!(out.contains("I-1 M b:1951 note:\"two words\"  # index case"), "{out}");
    let add = edit::add_relative(&out, Some("I-1"), &Relation::Child { other: Some("I-2".into()) }, Gender::Woman, Some("1980".into())).unwrap();
    assert_eq!(add.ids, ["II-1"]);
    assert!(add.text.contains("I-1 = I-2 -> II-1  # married 1975"), "{}", add.text);
    assert!(add.text.contains("II-1 F b:1980"));
}

#[test]
fn add_child_partner_and_sibling() {
    let (p0, _) = load(HBOC).unwrap();
    // Child of the proband and her husband: next free number in generation IV.
    let a = edit::add_relative(HBOC, Some("III-1"), &Relation::Child { other: Some("III-5".into()) }, Gender::Man, None).unwrap();
    assert_eq!(a.ids, ["IV-3"]);
    let (p, w) = load(&a.text).unwrap();
    assert!(w.is_empty(), "{w:?}");
    assert_eq!(p.unions.iter().find(|u| u.a == "III-5").unwrap().children, ["IV-1", "IV-2", "IV-3"]);
    // The example has saved positions, so the newcomer is pinned next to its siblings.
    if !p0.positions.is_empty() {
        let (new, sib) = (p.positions["IV-3"], p.positions["IV-2"]);
        assert_eq!(new.y, sib.y);
        assert!(new.x > sib.x);
    }
    // Child with an unknown partner.
    let b = edit::add_relative(HBOC, Some("II-1"), &Relation::Child { other: None }, Gender::Unknown, None).unwrap();
    assert!(b.text.contains("II-1 = ? -> III-6"), "{}", b.text);
    // Partner.
    let c = edit::add_relative(HBOC, Some("II-4"), &Relation::Partner, Gender::Woman, None).unwrap();
    assert!(c.text.contains(&format!("II-4 = {}", c.ids[0])));
    // Sibling of someone with parents joins the same sibship.
    let d = edit::add_relative(HBOC, Some("II-1"), &Relation::Sibling, Gender::Man, None).unwrap();
    let (p, _) = load(&d.text).unwrap();
    assert!(p.unions.iter().find(|u| u.a == "I-1").unwrap().children.contains(&d.ids[0]));
    // Errors.
    assert!(edit::add_relative(HBOC, Some("II-1"), &Relation::Parents, Gender::Man, None).is_err());
    assert!(edit::add_relative(HBOC, Some("II-1"), &Relation::Child { other: Some("II-4".into()) }, Gender::Man, None).is_err());
    assert!(edit::add_relative(HBOC, None, &Relation::Partner, Gender::Man, None).is_err());
}

#[test]
fn adding_parents_above_the_top_generation_renumbers_everyone() {
    for src in [HBOC, SYMBOLS] {
        let (before, _) = load(src).unwrap();
        // I-1 is a founder: a sibling needs two new parents, who become generation I.
        let a = edit::add_relative(src, Some("I-1"), &Relation::Sibling, Gender::Woman, None).unwrap();
        let (p, w) = load(&a.text).unwrap();
        assert!(w.is_empty(), "IDs must match generations after renumbering: {w:?}");
        assert_eq!(p.individuals.len(), before.individuals.len() + 3);
        assert_eq!(p.unions.len(), before.unions.len() + 1);
        assert_eq!(p.twins.len(), before.twins.len());
        assert!(a.ids[0].starts_with("II-") && a.ids[1].starts_with("I-") && a.ids[2].starts_with("I-"), "{:?}", a.ids);
        assert_eq!(p.individuals.iter().filter(|i| i.proband || i.consultand).count(), 1);
        // Saved positions follow the people: nobody is left on generation row 0, nobody overlaps.
        assert_eq!(p.positions.len(), if before.positions.is_empty() { 0 } else { p.individuals.len() });
        let pos = layout::resolve(&p);
        assert!(pos.values().all(|q| q.y >= 1.0));
    }
}

#[test]
fn new_pedigree_and_unrelated_person() {
    let src = edit::new_pedigree(Gender::Woman);
    let (p, _) = load(&src).unwrap();
    assert!(p.individuals[0].proband);
    let a = edit::add_relative(&src, None, &Relation::Unrelated, Gender::Man, None).unwrap();
    assert_eq!(a.ids, ["I-2"]);
    let b = edit::add_relative(&a.text, Some("I-1"), &Relation::Parents, Gender::Man, None).unwrap();
    let (p, w) = load(&b.text).unwrap();
    assert!(w.is_empty(), "{w:?}");
    assert_eq!(p.individuals.len(), 4);
    assert!(p.individuals.iter().any(|i| i.proband && i.id.starts_with("II-")));
}

#[test]
fn delete_removes_every_reference() {
    // A child: leaves the sibship and its pinned position.
    let t = edit::delete_individual(HBOC, "IV-2").unwrap();
    let (p, _) = load(&t).unwrap();
    assert!(p.index("IV-2").is_none() && !t.contains("IV-2"));
    assert_eq!(p.unions.iter().find(|u| u.a == "III-5").unwrap().children, ["IV-1"]);
    // A twin: the twins statement goes when one member is left.
    let (p, _) = load(&edit::delete_individual(HBOC, "III-4").unwrap()).unwrap();
    assert!(p.twins.is_empty());
    // A parent with children: the partner keeps them with an unknown partner.
    let (p, _) = load(&edit::delete_individual(HBOC, "III-5").unwrap()).unwrap();
    let u = p.unions.iter().find(|u| u.a == "III-1").unwrap();
    assert!(u.b.is_none());
    assert_eq!(u.children, ["IV-1", "IV-2"]);
    // A partner in a consanguineous union: the flag goes with the partner.
    let (p, w) = load(&edit::delete_individual(SYMBOLS, "III-2").unwrap()).unwrap();
    assert!(p.unions.iter().all(|u| !u.consanguineous), "{w:?}");
    assert_eq!(p.individuals.len(), 19);
    // A childless partner: the union disappears.
    let with_partner = edit::add_relative(HBOC, Some("II-4"), &Relation::Partner, Gender::Woman, None).unwrap();
    let (p, _) = load(&edit::delete_individual(&with_partner.text, &with_partner.ids[0]).unwrap()).unwrap();
    assert_eq!(p.unions.len(), 4);
    // Adding then deleting returns the same pedigree.
    let (orig, _) = load(HBOC).unwrap();
    let added = edit::add_relative(HBOC, Some("III-1"), &Relation::Child { other: Some("III-5".into()) }, Gender::Man, None).unwrap();
    let (back, _) = load(&edit::delete_individual(&added.text, &added.ids[0]).unwrap()).unwrap();
    assert_eq!(serde_json::to_value(&back).unwrap(), serde_json::to_value(&orig).unwrap());
    assert!(edit::delete_individual(HBOC, "nobody").is_err());
    // Deleting everyone one by one never produces an invalid file.
    let mut text = SYMBOLS.to_string();
    let ids: Vec<String> = load(SYMBOLS).unwrap().0.individuals.iter().map(|i| i.id.clone()).collect();
    for id in ids {
        text = edit::delete_individual(&text, &id).unwrap();
    }
    assert!(load(&text).unwrap().0.individuals.is_empty());
}

#[test]
fn add_conditions_and_variants() {
    let src = edit::new_pedigree(Gender::Woman);
    let (t, code) = edit::add_condition(&src, "", "Colon cancer", "icd10:C18").unwrap();
    assert_eq!(code, "C1");
    let (t, code2) = edit::add_condition(&t, "EC", "Endometrial cancer", "").unwrap();
    assert_eq!(code2, "EC");
    let (t, v) = edit::add_variant(&t, "", "MSH2", "c.942+3A>T", "", "NM_000251.3", Class::P).unwrap();
    let (t, v2) = edit::add_variant(&t, "", "ATM", "", "p.(Val410Ala)", "", Class::VUS).unwrap();
    assert_eq!((v.as_str(), v2.as_str()), ("V1", "V2"));
    let (p, _) = load(&t).unwrap();
    assert_eq!(p.condition("C1").unwrap().codes["icd10"], "C18");
    assert_eq!(p.variant("V1").unwrap().transcript.as_deref(), Some("NM_000251.3"));
    assert_eq!(p.variant("V2").unwrap().hgvs_c, "c.?");
    assert_eq!(p.variant("V2").unwrap().class, Class::VUS);
    // Declarations sit above the people, in the order added.
    let order: Vec<&str> = t.lines().filter_map(|l| l.split_whitespace().next()).collect();
    assert_eq!(order, ["pedcode", "condition", "condition", "variant", "variant", "I-1"]);
    // They can then be recorded for a person.
    let mut i = p.individuals[0].clone();
    i.diagnoses.push(pedcode::model::Diagnosis { condition: "C1".into(), age: Some("49y".into()) });
    i.genotypes.push(pedcode::model::Genotype { variant: "V2".into(), zygosity: Zygosity::Het });
    let (p, w) = load(&edit::replace_individual(&t, &i).unwrap()).unwrap();
    assert!(w.is_empty());
    assert_eq!(p.individuals[0].diagnoses[0].age.as_deref(), Some("49y"));
    // Into an existing file: after the last declaration of the same kind.
    let (t, _) = edit::add_condition(HBOC, "", "Pancreatic cancer", "").unwrap();
    let lines: Vec<&str> = t.lines().collect();
    let at = lines.iter().position(|l| l.contains("Pancreatic")).unwrap();
    assert!(lines[at - 1].starts_with("condition PrCa") && load(&t).is_ok());
    // Rejected input.
    assert!(edit::add_condition(HBOC, "BrCa", "Again", "").is_err());
    assert!(edit::add_condition(HBOC, "", "  ", "").is_err());
    assert!(edit::add_condition(HBOC, "", "X", "C50").is_err());
    assert!(edit::add_variant(HBOC, "V1", "TP53", "", "", "", Class::P).is_err());
    assert!(edit::add_variant(HBOC, "", "", "c.1A>G", "", "", Class::P).is_err());
    assert!(edit::add_variant(HBOC, "", "TP53", "c.1A>G", "Arg1His", "", Class::P).is_err());
    assert!(edit::add_variant(HBOC, "", "TP 53", "", "", "", Class::P).is_err());
}

#[test]
fn fhir_bundle_is_consistent() {
    use std::collections::{BTreeMap, BTreeSet};
    let role = |b: &serde_json::Value, id: &str| -> String {
        b["entry"].as_array().unwrap().iter().map(|e| &e["resource"]).find(|r| r["id"] == format!("fmh-{id}")).unwrap()["relationship"]["coding"][0]["code"].as_str().unwrap().to_string()
    };
    for (src, people) in [(HBOC, 16), (SYMBOLS, 20)] {
        let (p, _) = load(src).unwrap();
        let b: serde_json::Value = serde_json::from_str(&pedcode::fhir::export(&p).unwrap()).unwrap();
        assert_eq!((b["resourceType"].as_str(), b["type"].as_str()), (Some("Bundle"), Some("collection")));
        let res: Vec<&serde_json::Value> = b["entry"].as_array().unwrap().iter().map(|e| &e["resource"]).collect();
        let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
        let ids: BTreeSet<String> = res.iter().map(|r| format!("{}/{}", r["resourceType"].as_str().unwrap(), r["id"].as_str().unwrap())).collect();
        assert_eq!(ids.len(), res.len(), "resource ids are unique");
        for r in &res {
            *kinds.entry(r["resourceType"].as_str().unwrap()).or_default() += 1;
            let text = r.to_string();
            // Every reference resolves inside the bundle.
            for part in text.split("\"reference\":\"").skip(1) {
                assert!(ids.contains(part.split('"').next().unwrap()), "dangling reference in {text}");
            }
            if r["resourceType"] == "FamilyMemberHistory" {
                let o = r.as_object().unwrap();
                assert!(!(o.keys().any(|k| k.starts_with("born")) && o.keys().any(|k| k.starts_with("age"))), "born[x] and age[x] together");
                assert_eq!(r["status"], "completed");
            }
        }
        assert_eq!((kinds["Patient"], kinds["FamilyMemberHistory"]), (1, people));
        // One Observation per tested genotype.
        let tested = p.individuals.iter().flat_map(|i| &i.genotypes).filter(|g| g.zygosity != Zygosity::Obligate).count();
        assert_eq!(kinds.get("Observation").copied().unwrap_or(0), tested);
        if src == HBOC {
            for (id, code) in [("III-1", "ONESELF"), ("II-3", "MTH"), ("II-2", "FTH"), ("I-4", "MGRMTH"), ("II-5", "MAUNT"), ("II-4", "MUNCLE"), ("III-2", "BRO"), ("III-5", "HUSB"), ("IV-1", "DAU")] {
                assert_eq!(role(&b, id), code, "{id}");
            }
            let me = res.iter().find(|r| r["id"] == "fmh-III-1").unwrap();
            assert_eq!(me["condition"][0]["onsetAge"]["code"], "a");
            let parents: Vec<&str> = me["extension"].as_array().unwrap().iter().filter(|e| e["url"].as_str().unwrap().ends_with("genetics-parent")).map(|e| e["extension"][0]["valueCodeableConcept"]["coding"][0]["code"].as_str().unwrap()).collect();
            assert_eq!(parents, ["NFTH", "NMTH"]);
        } else {
            assert_eq!((role(&b, "III-3"), role(&b, "IV-8")), ("BROINLAW".to_string(), "STPSON".to_string()));
        }
    }
    // No proband or consultand: nothing to anchor the family history on.
    let (p, _) = load("pedcode 0.1\nI-1 M\nI-2 F\nI-1 = I-2\n").unwrap();
    assert!(pedcode::fhir::export(&p).is_err());
}

#[test]
fn fhir_round_trip_and_third_party_bundle() {
    use pedcode::fhir_import::from_fhir;
    // Our own bundles come back with the same people, facts and parent links.
    for src in [HBOC, SYMBOLS] {
        let (a, _) = load(src).unwrap();
        let fams = from_fhir(&pedcode::fhir::export(&a).unwrap()).unwrap();
        assert_eq!(fams.len(), 1);
        let (b, _) = load(&fams[0].text).unwrap();
        assert_eq!(a.individuals.len(), b.individuals.len());
        let parents = |p: &pedcode::model::Pedigree, id: &str| -> Vec<String> {
            let mut v: Vec<String> = p.unions.iter().filter(|u| u.children.iter().any(|c| c == id)).flat_map(|u| [Some(u.a.clone()), u.b.clone()]).flatten().collect();
            v.sort();
            v
        };
        for x in &a.individuals {
            let y = &b.individuals[b.index(&x.id).unwrap()];
            assert_eq!((x.gender, x.sex, x.kind, &x.born, &x.died, x.deceased), (y.gender, y.sex, y.kind, &y.born, &y.died, y.deceased), "{}", x.id);
            assert_eq!((x.proband, x.consultand, x.carrier, x.adopted, &x.ga, &x.count, &x.cause), (y.proband, y.consultand, y.carrier, y.adopted, &y.ga, &y.count, &y.cause), "{}", x.id);
            let dx = |p: &pedcode::model::Pedigree, i: &pedcode::model::Individual| i.diagnoses.iter().map(|d| (p.condition(&d.condition).unwrap().label.clone(), d.age.clone())).collect::<Vec<_>>();
            assert_eq!(dx(&a, x), dx(&b, y), "{}", x.id);
            let gt = |p: &pedcode::model::Pedigree, i: &pedcode::model::Individual| i.genotypes.iter().map(|g| { let v = p.variant(&g.variant).unwrap(); (v.gene.clone(), v.hgvs_c.clone(), v.hgvs_p.clone(), v.transcript.clone(), v.class, g.zygosity) }).collect::<Vec<_>>();
            assert_eq!(gt(&a, x), gt(&b, y), "{}", x.id);
            assert_eq!(parents(&a, &x.id), parents(&b, &x.id), "{}", x.id);
        }
        assert_eq!(a.twins.len(), b.twins.len());
        assert_eq!(a.unions.iter().filter(|u| u.consanguineous).count(), b.unions.iter().filter(|u| u.consanguineous).count());
    }
    // A bundle without parent links: the tree is rebuilt from relationship codes.
    let fams = from_fhir(include_str!("../../../examples/fhir_family_history.json")).unwrap();
    let (p, _) = load(&fams[0].text).unwrap();
    let pro = p.individuals.iter().find(|i| i.proband).unwrap();
    assert_eq!((pro.gender, pro.born.as_deref(), pro.diagnoses.len(), pro.genotypes[0].zygosity), (Gender::Woman, Some("1980-03-02"), 1, Zygosity::Het));
    let v = &p.variants[0];
    assert_eq!((v.gene.as_str(), v.hgvs_c.as_str(), v.transcript.as_deref(), v.class), ("BRCA2", "c.5946del", Some("NM_000059.4"), Class::P));
    let sibship = p.unions.iter().find(|u| u.children.contains(&pro.id)).unwrap();
    assert_eq!(sibship.children.len(), 3);
    let mother = &p.individuals[p.index(sibship.b.as_ref().unwrap()).unwrap()];
    assert_eq!((mother.gender, mother.age_at_death.as_deref(), mother.diagnoses[0].age.as_deref(), mother.cause.as_deref()), (Gender::Woman, Some("52y"), Some("44y"), Some("Breast cancer")));
    // Mother and maternal aunt share implied parents; the cousin stays unconnected and flagged.
    let maternal = p.unions.iter().find(|u| u.children.contains(&mother.id)).unwrap();
    assert_eq!(maternal.children.len(), 2);
    assert_eq!(p.individuals.iter().filter(|i| i.note.as_deref() == Some("implied")).count(), 2);
    assert_eq!(p.individuals.iter().filter(|i| i.note.as_deref().is_some_and(|n| n.starts_with("unclear: cousin"))).count(), 1);
    assert_eq!(p.unions.iter().filter(|u| u.a == pro.id && u.b.is_none()).count(), 1);
    // Rejected input.
    assert!(from_fhir("not json").is_err());
    assert!(from_fhir(r#"{"resourceType":"Bundle","entry":[]}"#).is_err());
}

#[test]
fn pdf_is_well_formed() {
    for src in [HBOC, SYMBOLS] {
        let (p, _) = load(src).unwrap();
        let pdf = pedcode::export::pdf(&pedcode::scene::build(&p, &pedcode::layout::resolve(&p)));
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.starts_with("%PDF-1.4") && text.trim_end().ends_with("%%EOF"));
        // The cross-reference table points at each object.
        let xref: usize = text.rsplit("startxref\n").next().unwrap().lines().next().unwrap().parse().unwrap();
        assert!(text[xref..].starts_with("xref"));
        for (n, line) in text[xref..].lines().skip(3).take(6).enumerate() {
            let at: usize = line[..10].parse().unwrap();
            assert!(text[at..].starts_with(&format!("{} 0 obj", n + 1)), "object {}", n + 1);
        }
        // Stream length matches, and every individual's ID is drawn.
        let len: usize = text.split("/Length ").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap();
        let start = text.find("stream\n").unwrap() + 7;
        assert!(text[start + len..].starts_with("endstream"));
        assert!(p.individuals.iter().all(|i| text.contains(&format!("({}) Tj", i.id))));
    }
}
