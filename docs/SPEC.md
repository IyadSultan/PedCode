# PedCode 0.1 — language specification

PedCode is a plain-text language for family pedigrees. One file holds one family:
who is in it, how they are related, what they have, what was found on genetic
testing, and where each symbol sits on the drawing.

File extension: `.pedc`. Encoding: UTF-8. One statement per line. `#` starts a
comment. Text with spaces goes in double quotes.

## 1. Vocabulary and where it comes from

| Area | Standard followed |
|---|---|
| Symbols, lines, abbreviations | NSGC standardized pedigree nomenclature: Bennett 1995, 2008 update, 2022 sex and gender revision |
| Gender and sex assigned at birth | NSGC 2022: the symbol shows gender; sex assigned at birth is written below it (AMAB, AFAB, UAAB) |
| Variant names | HGVS (`c.` and `p.` descriptions, transcript accession) |
| Variant classification | ACMG/AMP five tiers: P, LP, VUS, LB, B |
| Disease codes | Free key:value pairs, e.g. `icd10:`, `icdo:`, `omim:`, `hpo:`, `snomed:`, `mondo:` |
| Individual IDs | Generation in Roman numerals, position in Arabic numerals: `III-2` |

The four NSGC line types are all derived from union statements:

| NSGC term | Meaning | PedCode source |
|---|---|---|
| Relationship line | joins two partners | `A = B` |
| Line of descent | drops from the relationship line | `->` |
| Sibship line | horizontal bar joining siblings | the children after `->` |
| Individual's line | joins one child to the sibship line | each child |

## 2. Statements

### Header

```
pedcode 0.1                 # required, first statement
title "Free text"
family F001                 # family identifier
date 2026-12-10             # date the pedigree was recorded
```

### Conditions (the key for shading)

```
condition CODE "Label" [ontology:code ...] [color:#rrggbb]
condition BrCa "Breast cancer" icd10:C50
```

With one condition, affected symbols are filled completely. With several, each
condition owns a fixed sector of every symbol (clockwise from 12 o'clock, in the
order declared) and a colour, so the same position always means the same disease.

### Variants

```
variant ID GENE c.HGVS [p.HGVS] [tx:TRANSCRIPT] class:P|LP|VUS|LB|B [origin:germline|somatic|denovo]
variant V1 BRCA1 c.5266dupC p.(Gln1756Profs*74) tx:NM_007294.4 class:P
variant V2 ATM   c.1229T>C  p.(Val410Ala)       tx:NM_000051.4 class:VUS
```

`class` is required. A VUS is a first-class variant: it is declared, carried by
individuals and drawn the same way as any other, labelled `VUS`.

### Individuals

```
ID GENDER [attributes ...]
III-1 F b:1988 proband dx:BrCa@36y var:V1/het var:V2/het eval:E+ documented
```

`GENDER` is `M` (man, square), `F` (woman, circle), `NB` (non-binary, diamond) or
`U` (unknown, diamond).

| Attribute | Meaning | Drawn as |
|---|---|---|
| `sex:AMAB\|AFAB\|UAAB` | sex assigned at birth, when it needs stating | text below symbol |
| `b:1962`, `b:1962-05-17`, `b:~1940` | date of birth (`~` = approximate) | `b. 1962` |
| `d:1990` | date of death; implies deceased | slash, `d. 1990` |
| `dage:60y` | age at death; implies deceased | slash, `d. 60y` |
| `deceased` | deceased, date unknown | slash |
| `cause:"text"` | cause of death; implies deceased | kept in data |
| `age:54y` | current age (`y`, `m`, `w`, `d`) | text |
| `proband` | first affected person bringing the family to attention | arrow with P |
| `consultand` | person seeking counselling | arrow |
| `dx:CODE` or `dx:CODE@42y` | affected, with age at diagnosis | shading, `CODE dx 42y` |
| `var:VID/het\|hom\|hemi` | variant detected (default `het`) | gene label; `+` if P or LP |
| `var:VID/neg` | tested, variant not detected | `GENE neg`, `−` |
| `var:VID/obligate` | untested, carrier by pedigree position | `GENE obligate` |
| `carrier` | carrier, not expected to show the condition | dot in the centre |
| `presymptomatic` | carries the variant, no symptoms yet | vertical line |
| `eval:E\|E+\|E-\|Eu` | genetic evaluation done / positive / negative / uninformative | text |
| `documented` | evaluation documented in records | `*` |
| `adopted:in\|out` | adopted into or out of this family | brackets; dashed line for `in` |
| `donor:sperm\|ovum\|embryo` | gamete or embryo donor | D |
| `surrogate` | gestational carrier | S |
| `n:3`, `n:n` | symbol stands for several people | number inside |
| `nochildren:choice\|infertile` | no children by choice / infertility | single / double bar |
| `pregnancy` | ongoing pregnancy | P inside |
| `sb` | stillbirth | SB below |
| `sab` | spontaneous abortion | small triangle |
| `top` | termination of pregnancy | triangle with slash |
| `ect` | ectopic pregnancy | triangle, ECT below |
| `ga:12w` | gestational age | text |
| `label:"text"`, `note:"text"` | free text | label drawn; note kept in data |

### Unions

```
A = B [options] [-> child child ...]
I-1 = I-2 -> II-1 II-2 II-3
III-1 = III-2 consang degree:"first cousins" -> IV-1
III-5 = III-1 separated -> IV-8
II-7 = ? -> III-9            # partner unknown
```

Children are listed in birth order, oldest first. Options: `consang` (double
relationship line), `degree:"text"`, `separated` (double slash),
`nochildren:choice|infertile`.

### Twins

```
twins mz|dz|unknown A B [C ...]
```

Members must be children of the same union. `mz` adds the bar between the twin
lines; `unknown` adds a `?`.

### Positions

```
pos ID x y
pos III-1 3.5 3
```

## 3. Position axes

| Axis | Unit | Origin |
|---|---|---|
| x | slot: 1.0 is the centre-to-centre distance of two neighbouring symbols | left to right |
| y | generation: 1.0 is generation I, 2.0 is generation II | top to bottom |

Fractions are allowed on both axes.

Every individual gets a **suggested** position from the relationship graph:
generation from descent, x from a family-block layout (partners side by side,
parents centred over children). A `pos` line **pins** an individual and always
wins over the suggestion. Delete the line and the suggestion returns.

The suggestion is a starting point. It handles two families joined by a marriage
and consanguineous loops, but it can leave long or crossing lines in complex
families; move those symbols in the viewer and save.

## 4. Checks

Errors (the file is rejected): unknown individual, condition or variant; duplicate
ID; a person listed as their own partner, child or ancestor; a child listed under
two unions; twins from different unions; malformed attribute.

Warnings: partners share an ancestor but the union is not marked `consang`; ID
generation prefix disagrees with the relationships; death before birth; diagnosis
after death or above current age; more than one proband; monozygotic twins with
different gender symbols.

## 5. Outputs

| Command | Output |
|---|---|
| `pedcode check FILE` | errors and warnings |
| `pedcode svg FILE` | drawing with key |
| `pedcode json FILE` | full data model, resolved positions, computed generations |
| `pedcode ped FILE` | linkage-format PED (family, id, father, mother, sex, affected) |
| `pedcode layout FILE [--write]` | suggested positions; `--write` pins them in the file |
| `pedcode from-ped FILE.ped [-o OUT]` | PedCode from a linkage / PLINK PED file, one output per family |

## 6. Not in 0.1

- Carrier depiction follows the 2008 nomenclature (dot, vertical line). The 2022
  revision changed how carrier status is shown; that text was not available when
  this was written, so the carrier vocabulary needs checking against it.
- Donor and gestational-carrier lines are recorded and marked D / S on the
  symbol; the dedicated connecting lines are not drawn.
- Adoption records one set of parents per child. A child linked to both birth
  and adoptive parents is not expressible yet.
- Importers exist for pedigree images (`pedcode-import image`), clinic notes
  (`pedcode-import notes`) and PED files (`pedcode from-ped`). Progeny still needs one.
- Names and hospital identifiers are deliberately absent from the language.

## References

- Bennett RL, Steinhaus KA, Uhrich SB, et al. Recommendations for standardized human pedigree nomenclature. Am J Hum Genet. 1995;56(3):745-752. PMID 7887430.
- Bennett RL, French KS, Resta RG, Doyle DL. Standardized human pedigree nomenclature: update and assessment of the recommendations of the National Society of Genetic Counselors. J Genet Couns. 2008;17(5):424-433. https://doi.org/10.1007/s10897-008-9169-9
- Bennett RL, French KS, Resta RG, Austin J. Practice resource-focused revision: standardized pedigree nomenclature update centered on sex and gender inclusivity. J Genet Couns. 2022;31(6):1238-1248. https://doi.org/10.1002/jgc4.1621
