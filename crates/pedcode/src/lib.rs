//! PedCode: a text language for family pedigrees.
//!
//! `parse` reads the text, `validate` checks it, `layout` suggests positions,
//! `scene` builds the drawing and `export` writes SVG, JSON or PED.

pub mod edit;
pub mod export;
pub mod fhir;
pub mod fhir_import;
pub mod import;
pub mod kinship;
pub mod layout;
pub mod model;
pub mod parse;
pub mod scene;
pub mod validate;

use model::{Diag, Pedigree, Severity};

/// Parse and validate. `Err` holds the errors; `Ok` holds the pedigree and any warnings.
pub fn load(src: &str) -> Result<(Pedigree, Vec<Diag>), Vec<Diag>> {
    let p = parse::parse(src)?;
    let d = validate::validate(&p);
    if d.iter().any(|x| x.severity == Severity::Error) {
        Err(d)
    } else {
        Ok((p, d))
    }
}
