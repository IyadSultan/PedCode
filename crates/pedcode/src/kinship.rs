//! Relationship of every individual to an index person, as a path of steps:
//! `f`/`m`/`x` = up to father/mother/parent, `s`/`d`/`c` = down to son/daughter/child,
//! `p` = partner. The shortest path wins; ties go to the alphabetically first.

use crate::layout::Graph;
use crate::model::{Gender, Pedigree};
use std::collections::BTreeSet;

/// The proband, or else the consultand.
pub fn index_person(p: &Pedigree) -> Option<usize> {
    p.individuals.iter().position(|i| i.proband).or_else(|| p.individuals.iter().position(|i| i.consultand))
}

/// Path from `root` to each individual; `None` when there is no connection.
pub fn paths(p: &Pedigree, root: usize) -> Vec<Option<String>> {
    let g = Graph::new(p);
    let letter = |i: usize, man: char, woman: char, other: char| match p.individuals[i].gender {
        Gender::Man => man,
        Gender::Woman => woman,
        _ => other,
    };
    let mut path: Vec<Option<String>> = vec![None; g.n];
    let mut queue: BTreeSet<(usize, String, usize)> = BTreeSet::from([(0, String::new(), root)]);
    while let Some((len, here, i)) = queue.pop_first() {
        if path[i].is_some() {
            continue;
        }
        path[i] = Some(here.clone());
        let mut step = |to: usize, c: char| {
            if path[to].is_none() {
                queue.insert((len + 1, format!("{here}{c}"), to));
            }
        };
        if let Some(u) = g.parents[i] {
            let (a, b, _) = &g.unions[u];
            for q in [Some(*a), *b].into_iter().flatten() {
                step(q, letter(q, 'f', 'm', 'x'));
            }
        }
        for (a, b, kids) in &g.unions {
            if *a == i || *b == Some(i) {
                for q in [Some(*a), *b].into_iter().flatten().filter(|q| *q != i) {
                    step(q, 'p');
                }
                for &k in kids {
                    step(k, letter(k, 's', 'd', 'c'));
                }
            }
        }
    }
    path
}
