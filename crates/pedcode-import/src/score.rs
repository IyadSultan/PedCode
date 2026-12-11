//! Field-by-field comparison of an imported pedigree with a reference file.

use pedcode::model::{Individual, Pedigree};
use std::collections::{BTreeMap, BTreeSet};

fn load(path: &str) -> Pedigree {
    let src = std::fs::read_to_string(path).unwrap_or_else(|e| crate::fail(&format!("{path}: {e}")));
    match pedcode::load(&src) {
        Ok((p, _)) => p,
        Err(d) => {
            d.iter().for_each(|x| eprintln!("{path}: {x}"));
            std::process::exit(1)
        }
    }
}

/// Comparable facts per individual; variants are compared by gene, class and zygosity
/// because the importer is free to choose variant IDs.
fn fields(p: &Pedigree, i: &Individual) -> Vec<(&'static str, String)> {
    let mut dx: Vec<String> = i.diagnoses.iter().map(|d| format!("{}@{}", d.condition, d.age.as_deref().unwrap_or(""))).collect();
    dx.sort();
    let mut var: Vec<String> = i
        .genotypes
        .iter()
        .map(|g| match p.variant(&g.variant) {
            Some(v) => format!("{} {:?} {:?}", v.gene, v.class, g.zygosity),
            None => g.variant.clone(),
        })
        .collect();
    var.sort();
    vec![
        ("gender", format!("{:?}", i.gender)),
        ("sex at birth", format!("{:?}", i.sex)),
        ("kind", format!("{:?}", i.kind)),
        ("born", format!("{:?}", i.born)),
        ("died", format!("{:?}", i.died)),
        ("deceased", i.deceased.to_string()),
        ("proband/consultand", format!("{}{}", i.proband, i.consultand)),
        ("diagnoses", dx.join(";")),
        ("variants", var.join(";")),
        ("carrier mark", format!("{:?}", i.carrier)),
        ("adopted", format!("{:?}", i.adopted)),
        ("count", format!("{:?}", i.count)),
    ]
}

fn unions(p: &Pedigree) -> BTreeSet<String> {
    p.unions
        .iter()
        .map(|u| {
            let mut pair = vec![u.a.clone(), u.b.clone().unwrap_or_else(|| "?".into())];
            pair.sort();
            let mut kids = u.children.clone();
            kids.sort();
            format!("{} -> {} consang={} separated={}", pair.join(" = "), kids.join(" "), u.consanguineous, u.separated)
        })
        .collect()
}

fn twins(p: &Pedigree) -> BTreeSet<String> {
    p.twins
        .iter()
        .map(|t| {
            let mut m = t.members.clone();
            m.sort();
            format!("{:?} {}", t.zygosity, m.join(" "))
        })
        .collect()
}

/// People grouped by their relationship path from the proband (or consultand).
fn kinship(p: &Pedigree) -> BTreeMap<String, Vec<usize>> {
    let Some(root) = pedcode::kinship::index_person(p) else { crate::fail("--kinship needs a proband or consultand in both files") };
    let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, k) in pedcode::kinship::paths(p, root).into_iter().enumerate() {
        groups.entry(k.unwrap_or_else(|| "unconnected".into())).or_default().push(i);
    }
    groups
}

/// Facts that do not depend on IDs or on the importer's choice of condition codes.
fn kin_fields(p: &Pedigree, i: &Individual) -> Vec<(&'static str, String)> {
    let mut dx: Vec<String> = i
        .diagnoses
        .iter()
        .map(|d| format!("{}@{}", p.condition(&d.condition).map_or(d.condition.clone(), |c| c.label.to_lowercase()), d.age.as_deref().unwrap_or("")))
        .collect();
    dx.sort();
    let mut f: Vec<(&'static str, String)> =
        fields(p, i).into_iter().filter(|(n, _)| !["diagnoses", "proband/consultand", "sex at birth", "adopted"].contains(n)).collect();
    f.push(("diagnoses", dx.join(";")));
    f.push(("age at death", format!("{:?}", i.age_at_death)));
    f
}

fn run_kinship(truth: &Pedigree, got: &Pedigree) {
    let (tk, gk) = (kinship(truth), kinship(got));
    let n_truth = truth.individuals.len();
    let (mut right, mut total) = (0usize, 0usize);
    let found: usize = tk.iter().map(|(k, v)| v.len().min(gk.get(k).map_or(0, Vec::len))).sum();
    println!("{:<22} {:>3} / {:<3}", "relatives found", found, n_truth);
    right += found;
    total += n_truth;
    let names: Vec<&str> = kin_fields(truth, &truth.individuals[0]).iter().map(|f| f.0).collect();
    for (n, name) in names.iter().enumerate() {
        let mut ok = 0;
        for (k, members) in &tk {
            // Relatives with the same relationship (two brothers) are compared as a group.
            let mut theirs: Vec<String> = gk.get(k).into_iter().flatten().map(|&i| kin_fields(got, &got.individuals[i])[n].1.clone()).collect();
            for &i in members {
                let want = &kin_fields(truth, &truth.individuals[i])[n].1;
                if let Some(pos) = theirs.iter().position(|t| t == want) {
                    theirs.swap_remove(pos);
                    ok += 1;
                }
            }
        }
        println!("{:<22} {:>3} / {:<3}", name, ok, n_truth);
        right += ok;
        total += n_truth;
    }
    println!("{:<22} {:>3}", "extra relatives", got.individuals.len() - found);
    println!("overall                {:.1}%  ({} of {} facts)", 100.0 * right as f64 / total.max(1) as f64, right, total);
    for (k, v) in &tk {
        let have = gk.get(k).map_or(0, Vec::len);
        if have < v.len() {
            let ids: Vec<&str> = v.iter().map(|&i| truth.individuals[i].id.as_str()).collect();
            println!("  missing: {} of {} at relationship '{}' ({})", v.len() - have, v.len(), k, ids.join(", "));
        }
    }
}

pub fn run(truth_path: &str, got_path: &str, by_kinship: bool) {
    let (truth, got) = (load(truth_path), load(got_path));
    if by_kinship {
        return run_kinship(&truth, &got);
    }
    let (mut right, mut total) = (0usize, 0usize);
    let mut tally = |name: &str, ok: usize, of: usize| {
        println!("{:<22} {:>3} / {:<3}", name, ok, of);
        right += ok;
        total += of;
    };

    let found: Vec<(&Individual, &Individual)> =
        truth.individuals.iter().filter_map(|t| got.index(&t.id).map(|n| (t, &got.individuals[n]))).collect();
    tally("individuals found", found.len(), truth.individuals.len());
    let extra = got.individuals.iter().filter(|g| truth.index(&g.id).is_none()).count();

    let names: Vec<&str> = truth.individuals.first().map(|i| fields(&truth, i).iter().map(|f| f.0).collect()).unwrap_or_default();
    for (k, name) in names.iter().enumerate() {
        let ok = found.iter().filter(|(t, g)| fields(&truth, t)[k].1 == fields(&got, g)[k].1).count();
        // Individuals the import missed count as wrong for every field.
        tally(name, ok, truth.individuals.len());
    }
    let (tu, gu) = (unions(&truth), unions(&got));
    tally("unions exact", tu.intersection(&gu).count(), tu.len());
    let (tt, gt) = (twins(&truth), twins(&got));
    tally("twin sets exact", tt.intersection(&gt).count(), tt.len());

    println!("{:<22} {:>3}", "extra individuals", extra);
    println!("{:<22} {:>3}", "extra unions", gu.difference(&tu).count());
    println!("overall                {:.1}%  ({} of {} facts)", 100.0 * right as f64 / total.max(1) as f64, right, total);
    for u in tu.difference(&gu) {
        println!("  missing or wrong union: {u}");
    }
}
