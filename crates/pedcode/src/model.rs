//! Data model of a PedCode pedigree. Vocabulary follows the NSGC standardized
//! pedigree nomenclature (Bennett 1995, 2008, 2022), HGVS variant names and the
//! ACMG/AMP five-tier variant classification.

use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Serialize, Clone, Debug, Default)]
pub struct Pedigree {
    pub version: String,
    pub title: Option<String>,
    pub family: Option<String>,
    pub date: Option<String>,
    pub conditions: Vec<Condition>,
    pub variants: Vec<Variant>,
    pub individuals: Vec<Individual>,
    pub unions: Vec<Union>,
    pub twins: Vec<Twins>,
    /// Pinned positions from `pos` lines.
    pub positions: BTreeMap<String, Pos>,
}

/// x = horizontal slot (1.0 = one symbol slot), y = generation (1.0 = generation I).
#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
pub struct Pos {
    pub x: f64,
    pub y: f64,
}

#[derive(Serialize, Clone, Debug)]
pub struct Condition {
    pub code: String,
    pub label: String,
    pub color: Option<String>,
    /// Ontology codes, e.g. icd10, icdo, omim, hpo, snomed, mondo.
    pub codes: BTreeMap<String, String>,
    #[serde(skip)]
    pub line: usize,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
pub enum Class {
    P,
    LP,
    VUS,
    LB,
    B,
}

#[derive(Serialize, Clone, Debug)]
pub struct Variant {
    pub id: String,
    pub gene: String,
    pub hgvs_c: String,
    pub hgvs_p: Option<String>,
    pub transcript: Option<String>,
    pub class: Class,
    pub origin: Option<String>,
    #[serde(skip)]
    pub line: usize,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Gender {
    Man,
    Woman,
    Nonbinary,
    Unknown,
}

/// Sex assigned at birth.
#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
pub enum Sex {
    AMAB,
    AFAB,
    UAAB,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Person,
    Pregnancy,
    Stillbirth,
    /// Spontaneous abortion.
    Sab,
    /// Termination of pregnancy.
    Top,
    Ectopic,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Zygosity {
    Het,
    Hom,
    Hemi,
    /// Tested, variant not detected.
    Neg,
    /// Untested, carrier by pedigree position.
    Obligate,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum CarrierMark {
    Carrier,
    Presymptomatic,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Adopted {
    In,
    Out,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum NoChildren {
    Choice,
    Infertile,
}

#[derive(Serialize, Clone, Debug)]
pub struct Diagnosis {
    pub condition: String,
    pub age: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct Genotype {
    pub variant: String,
    pub zygosity: Zygosity,
}

#[derive(Serialize, Clone, Debug)]
pub struct Individual {
    pub id: String,
    pub gender: Gender,
    pub sex: Option<Sex>,
    pub kind: Kind,
    pub born: Option<String>,
    pub died: Option<String>,
    /// Age at death, e.g. 60y.
    pub age_at_death: Option<String>,
    pub age: Option<String>,
    pub cause: Option<String>,
    pub deceased: bool,
    pub proband: bool,
    pub consultand: bool,
    pub diagnoses: Vec<Diagnosis>,
    pub genotypes: Vec<Genotype>,
    pub carrier: Option<CarrierMark>,
    /// Genetic evaluation: E, E+, E-, Eu.
    pub evaluation: Option<String>,
    /// Documented evaluation (the `*` mark).
    pub documented: bool,
    pub adopted: Option<Adopted>,
    /// sperm, ovum or embryo.
    pub donor: Option<String>,
    pub surrogate: bool,
    /// Number of individuals this symbol stands for ("3" or "n").
    pub count: Option<String>,
    pub no_children: Option<NoChildren>,
    /// Gestational age, e.g. 12w.
    pub ga: Option<String>,
    pub label: Option<String>,
    pub note: Option<String>,
    #[serde(skip)]
    pub line: usize,
}

#[derive(Serialize, Clone, Debug)]
pub struct Union {
    pub a: String,
    /// None when the partner is unknown (`?`).
    pub b: Option<String>,
    pub consanguineous: bool,
    pub degree: Option<String>,
    pub separated: bool,
    pub no_children: Option<NoChildren>,
    /// In birth order, oldest first.
    pub children: Vec<String>,
    #[serde(skip)]
    pub line: usize,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum TwinType {
    Mz,
    Dz,
    Unknown,
}

#[derive(Serialize, Clone, Debug)]
pub struct Twins {
    pub zygosity: TwinType,
    pub members: Vec<String>,
    #[serde(skip)]
    pub line: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Clone, Debug)]
pub struct Diag {
    pub line: usize,
    pub severity: Severity,
    pub msg: String,
}

impl std::fmt::Display for Diag {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let s = if self.severity == Severity::Error { "error" } else { "warning" };
        if self.line > 0 {
            write!(f, "line {}: {}: {}", self.line, s, self.msg)
        } else {
            write!(f, "{}: {}", s, self.msg)
        }
    }
}

impl Pedigree {
    pub fn index(&self, id: &str) -> Option<usize> {
        self.individuals.iter().position(|i| i.id == id)
    }
    pub fn condition(&self, code: &str) -> Option<&Condition> {
        self.conditions.iter().find(|c| c.code == code)
    }
    pub fn variant(&self, id: &str) -> Option<&Variant> {
        self.variants.iter().find(|v| v.id == id)
    }
}
