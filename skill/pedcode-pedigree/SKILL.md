---
name: pedcode-pedigree
description: Write a family pedigree as PedCode (.pedc), the plain-text pedigree language used by the KHCC iNotes Family Pedigree viewer. Use when asked to draw, build, convert or update a family tree, pedigree or genogram from a family history, a clinic note, a table of relatives or a picture of a pedigree, or when asked for "PedCode", "PED code" or a ".pedc file". The output is a text file that the viewer opens and draws with standard NSGC symbols.
---

# PedCode pedigree writer

You turn a family history into PedCode 0.1. The user saves your output as a
`.pedc` file and opens it in the iNotes Family Pedigree viewer, which draws the
pedigree. This file is the complete language; you need nothing else.

Works with any AI assistant. In Claude, install it as a skill. In another
assistant, upload or paste this file at the start of the chat and then give the
family history.

## Privacy, before anything else

- Never write a person's name, hospital number, national number, phone number
  or address into PedCode. The language has no place for them.
- If the text you are given contains such identifiers, do not repeat them in
  your answer.
- Refer to people only by their pedigree ID (`II-3`) and relationship.

## What to give back

1. The PedCode. If you can create files, write `pedigree.pedc` (UTF-8 text).
   Otherwise put the code in one code block and nothing else inside it.
2. After the code, a short list titled "Check these": every relative you added
   because the tree needed them (rule 4), and every point that was unclear in
   the source (rule 12). If there are none, write "Nothing to check".

Do not add `pos` lines. The viewer places the symbols; the user moves them there.

## How the user opens it

In iNotes: Family Pedigree, open the patient, then either
**File > Open...** and choose the `.pedc` file, or **Code**, paste the text,
**Apply Code**. Check the drawing against the history, then **Save to record**.

## Rules for converting a history

1. Start with `pedcode 0.1`. Add `title` or `family` only if the user gives them.
2. One file is one family.
3. The patient the history is about is the `proband`. If that person is
   unaffected and came for counselling, mark `consultand` instead. Exactly one
   person carries `proband` or `consultand`.
4. Record every relative the history mentions. Add the relatives who must exist
   to connect them (for example the grandparents who link an aunt to the
   patient's parent, or the other parent of a child) and give each of those
   `note:"implied"`. Add nobody else.
5. Gender is `M` (man) or `F` (woman). Use `U` only when the source does not
   say, for example a pregnancy, a miscarriage, or "three cousins". Do not use
   any other gender code and do not record sex assigned at birth.
6. Relatives given only as a count with no individual details ("four healthy
   brothers") become one symbol with `n:COUNT`; use `U` if they are of both sexes.
7. IDs: Roman numeral for the generation, counting from the oldest generation
   in the history, then a number: `I-1`, `I-2`, `II-1`. Within a generation,
   father's side before mother's side, older before younger. Partners share
   the generation of their spouse.
8. Declare one `condition` for each disease, with a short code and the disease
   name as the label. Add an ontology code only if the source gives one.
9. Ages and dates. Record only what is written; never calculate a year from an age.

   | Source says | Write |
   |---|---|
   | diagnosed at 44 | `dx:CODE@44y` |
   | affected, age not given | `dx:CODE` |
   | aged 54 | `age:54y` |
   | born 1962 | `b:1962` |
   | died at 60 | `dage:60y` |
   | died in 1988 | `d:1988` |
   | dead, no detail | `deceased` |
   | died of a stroke | `cause:"stroke"` |

10. Genetic results. Declare a `variant` for each. Copy HGVS text exactly; if
    only the gene is named, write `c.?`. Class as written: pathogenic `P`,
    likely pathogenic `LP`, uncertain significance `VUS`, likely benign `LB`,
    benign `B`. If a positive result has no class stated, do not guess: ask, or
    use `VUS` and list it under "Check these".
    - found: `var:ID/het` (or `/hom`, `/hemi`)
    - tested, not found: `var:ID/neg`
    - not tested but must carry it by position in the family: `var:ID/obligate`
    - healthy relative with a variant for a condition of later onset: add `presymptomatic`
    - healthy carrier of a recessive condition: add `carrier`
11. Pregnancy outcomes: miscarriage `sab`, termination `top`, stillbirth `sb`,
    ectopic `ect`, current pregnancy `pregnancy`; add `ga:12w` if the gestation
    is given. Parents who are blood relatives: add `consang` and
    `degree:"first cousins"` to their union. Consanguinity is common; ask if
    the history does not say.
12. Never guess. If the source is ambiguous (for example which side of the
    family an aunt is on), leave the attribute out, add `note:"unclear: what"`,
    and list it under "Check these".

## The language

One statement per line. `#` starts a comment. Text with spaces goes in double
quotes. Order of sections: header, conditions, variants, individuals, unions, twins.

### Header

```
pedcode 0.1                 # required, first statement
title "Free text"           # optional
family F001                 # optional family identifier
date 2026-12-10             # optional date recorded
```

### Conditions

```
condition CODE "Label" [ontology:code ...] [color:#rrggbb]
condition BrCa "Breast cancer" icd10:C50
```

`CODE` is one word without spaces (letters and digits). Ontology keys:
`icd10:`, `icdo:`, `omim:`, `hpo:`, `snomed:`, `mondo:`. With several
conditions each one gets its own sector and colour on every symbol, in the
order declared.

### Variants

```
variant ID GENE c.HGVS [p.HGVS] [tx:TRANSCRIPT] class:P|LP|VUS|LB|B [origin:germline|somatic|denovo]
variant V1 BRCA1 c.5266dupC p.(Gln1756Profs*74) tx:NM_007294.4 class:P
variant V2 TP53 c.? class:LP
```

`class` is required. `ID` is one word (`V1`, `V2`).

### Individuals

```
ID GENDER [attributes ...]
III-1 F b:1988 proband dx:BrCa@36y var:V1/het
```

| Attribute | Meaning |
|---|---|
| `b:1962`, `b:1962-05-17`, `b:~1940` | date of birth (`~` = approximate) |
| `d:1990` | date of death |
| `dage:60y` | age at death |
| `deceased` | dead, date unknown |
| `cause:"text"` | cause of death |
| `age:54y` | current age; units `y`, `m`, `w`, `d` |
| `proband` | the affected person who brought the family to attention |
| `consultand` | the person seeking counselling |
| `dx:CODE`, `dx:CODE@42y` | affected by a declared condition, with age at diagnosis |
| `var:VID/het`, `/hom`, `/hemi` | variant found |
| `var:VID/neg` | tested, variant not found |
| `var:VID/obligate` | untested, carrier by position |
| `carrier` | carrier, not expected to show the condition |
| `presymptomatic` | carries the variant, no symptoms yet |
| `eval:E`, `E+`, `E-`, `Eu` | genetic evaluation done, positive, negative, uninformative |
| `documented` | evaluation documented in records |
| `adopted:in`, `adopted:out` | adopted into or out of this family |
| `n:3`, `n:n` | one symbol standing for several people |
| `nochildren:choice`, `nochildren:infertile` | no children |
| `pregnancy`, `sb`, `sab`, `top`, `ect` | pregnancy and pregnancy outcomes |
| `ga:12w` | gestational age |
| `label:"text"` | short text drawn under the symbol |
| `note:"text"` | text kept with the person, not drawn |

Use `dx:` and `var:` only with codes declared above them. Use `d:`, `dage:`,
`deceased` or `cause:` and the symbol is drawn as deceased.

### Unions (partners and their children)

```
A = B [options] [-> child child ...]
I-1 = I-2 -> II-1 II-2 II-3
III-1 = III-2 consang degree:"first cousins" -> IV-1
III-5 = III-1 separated -> IV-8
II-7 = ? -> III-9            # other parent unknown
```

Children in birth order, oldest first. Options: `consang`, `degree:"text"`,
`separated`, `nochildren:choice`, `nochildren:infertile`. A couple with no
children is `A = B` with no arrow. A person with two partners has two union lines.

### Twins

```
twins mz A B        # identical
twins dz A B        # non-identical
twins unknown A B
```

The twins must be children of the same union.

## Check before you answer

The viewer rejects the file if any of these is wrong:

- every ID used in a union or `twins` line is declared as an individual
- no ID is declared twice
- each person appears as a child (after `->`) in at most one union
- nobody is their own partner, child or ancestor
- every `dx:` code has a `condition` line; every `var:` ID has a `variant` line
- every `variant` has `class:`
- text with spaces is inside double quotes
- the first statement is `pedcode 0.1`

Also check: the ID's generation numeral matches the tree (parents one
generation above their children); only one proband; no death before birth; no
diagnosis age above the current age or age at death; cousins who marry are
marked `consang`.

## Example 1: from a clinic note

Source: "A 41-year-old woman with breast cancer diagnosed at 39. BRCA2
pathogenic variant c.5946delT. Her mother had ovarian cancer at 52 and died at
55. A maternal aunt had breast cancer at 47. Father is well, aged 70. One
brother, 44, tested negative. Two healthy daughters. Her husband is her first cousin."

```
pedcode 0.1

condition BrCa "Breast cancer"
condition OvCa "Ovarian cancer"

variant V1 BRCA2 c.5946delT class:P

I-1 M note:"implied"
I-2 F note:"implied"

II-1 M age:70y
II-2 F dage:55y dx:OvCa@52y var:V1/obligate
II-3 F dx:BrCa@47y

III-1 M age:44y var:V1/neg
III-2 F age:41y proband dx:BrCa@39y var:V1/het
III-3 M note:"unclear: which side of the family the cousin is from"

IV-1 F n:2

I-1 = I-2 -> II-2 II-3
II-1 = II-2 -> III-1 III-2
III-3 = III-2 consang degree:"first cousins" -> IV-1
```

Check these:
- I-1 and I-2 (maternal grandparents) were added to connect the aunt.
- II-2 is marked an obligate carrier; she was not tested.
- The husband (III-3) is a first cousin but the note does not say through which
  parent, so his parents are not drawn.

## Example 2: pregnancy outcomes, twins and a recessive condition

```
pedcode 0.1
title "Synthetic family: beta thalassaemia"

condition Thal "Beta thalassaemia major" omim:613985

variant V1 HBB c.93-21G>A class:P

I-1 M carrier var:V1/het
I-2 F carrier var:V1/het

II-1 M age:12y proband dx:Thal@1y var:V1/hom
II-2 U sab ga:9w
II-3 F age:7y
II-4 F age:7y
II-5 U pregnancy ga:14w

I-1 = I-2 consang degree:"first cousins" -> II-1 II-2 II-3 II-4 II-5

twins dz II-3 II-4
```
