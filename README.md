# PedCode

**A plain-text language for family pedigrees.** It comes with a Rust library, a command-line tool and an interactive viewer.

A `.pedc` file records every relative and every relationship: diagnoses with age at onset, genetic variants (VUS included), dates, labels and the position of each symbol on the drawing. People can read it and machines can parse it. You can diff it, paste it into a chart note or hand it to an LLM, and the drawing still comes back exactly as it was left.

![Pedigree drawn by PedCode from examples/hboc.pedc](examples/hboc.svg)

<sub>The synthetic HBOC family in <code>examples/hboc.pedc</code>, drawn by <code>pedcode svg</code>.</sub>

---

## Contents

- [The language at a glance](#the-language-at-a-glance)
- [Quick start](#quick-start)
- [Command-line tool](#command-line-tool)
- [Viewer](#viewer)
- [AI import and advice](#ai-import-and-advice)
- [Interoperability: FHIR and PED](#interoperability-fhir-and-ped)
- [Browser build](#browser-build)
- [Repository layout](#repository-layout)
- [Status and licence](#status-and-licence)

---

## The language at a glance

```text
pedcode 0.1
condition BrCa "Breast cancer" icd10:C50
variant V1 BRCA1 c.5266dupC p.(Gln1756Profs*74) tx:NM_007294.4 class:P
variant V2 ATM   c.1229T>C  p.(Val410Ala)       tx:NM_000051.4 class:VUS

I-1   M b:1932 d:1999
I-2   F b:1936 d:1988 var:V1/obligate
II-1  F b:1962 dx:BrCa@44y var:V1/het var:V2/het proband
II-2  M b:1965 var:V1/neg

I-1 = I-2 -> II-1 II-2
pos II-1 1.5 2
```

| Line | Meaning |
|---|---|
| `condition` | A diagnosis key with its ontology code. It also sets the shading. |
| `variant` | HGVS DNA and protein change, transcript and ACMG/AMP class (`P`, `LP`, `VUS`, `LB`, `B`) |
| `I-1 M …` | One person: gender, birth/death, `dx:` with age, `var:` with result, proband, notes |
| `A = B -> …` | A union and its children in birth order |
| `pos ID x y` | Saved position: `x` = slot, `y` = generation. Delete the line to get the suggested layout back. |

The vocabulary follows the **NSGC** standardized pedigree nomenclature, **HGVS** and the **ACMG/AMP** variant classes. Full grammar: [docs/SPEC.md](docs/SPEC.md).

---

## Quick start

```bash
cargo build --release

./target/release/pedcode-viewer examples/hboc.pedc   # interactive viewer
./target/release/pedcode check   examples/hboc.pedc   # hboc.pedc: ok, 16 individuals, 4 unions, 0 warnings
```

You need a stable Rust toolchain. The AI features also need an Azure OpenAI endpoint ([see below](#ai-import-and-advice)).

---

## Command-line tool

| Command | Output |
|---|---|
| `pedcode check FILE.pedc` | Errors and warnings |
| `pedcode svg FILE.pedc` | `FILE.svg` drawing |
| `pedcode pdf FILE.pedc [-o OUT.pdf]` | One-page vector PDF sized to the pedigree |
| `pedcode json FILE.pedc` | Data model with positions |
| `pedcode fhir FILE.pedc [-o OUT]` | FHIR R4 Bundle |
| `pedcode ped FILE.pedc` | Linkage PED |
| `pedcode layout FILE.pedc --write` | Pins the suggested positions as `pos` lines |
| `pedcode from-ped FAMILY.ped -o FAMILY.pedc` | Imports a linkage / PLINK PED file |
| `pedcode from-fhir FILE.json [-o OUT.pedc]` | Imports a FHIR R4 Bundle |

PDF text uses the built-in Helvetica, so characters outside Latin-1 (for example Arabic labels) print as `?`.

---

## Viewer

The viewer follows iOS conventions. The navigation bar holds **Code**, **File**, the title and status, **Undo**, **Redo**, **AI**, **Export** and **Inspector**. A floating bar at the bottom of the drawing holds zoom, **Fit**, **Snap**, **Axes** and **Reset Layout**.

### Drawing

| Action | How |
|---|---|
| Move a symbol | Drag it. It snaps to half slots and half generations; hold **Shift** for free placement. |
| Pan / zoom | Drag the background; pinch or **Ctrl**-scroll; **− / +** zoom about the centre; **Fit** shows everything |
| Exact position | Select a symbol and type `x` / `y` |
| Reset positions | **Reset Layout** (Undo brings them back) |
| Undo / redo | **Cmd+Z** / **Shift+Cmd+Z**. Covers moves, edits, adds, deletes and applied code. |

### Editing people

| Action | How |
|---|---|
| Edit a person | Select, open **Inspector → Person**, then **Apply Changes**. Fields: gender, sex at birth, dates, deceased, proband, diagnoses with age, variants, carrier mark, notes. |
| See everything about a person | **Double-click** the symbol. **Edit** in the popup switches to the form. |
| Add a relative | **Inspector → Relatives**: child, partner, sibling, both parents or unrelated person. Parents needed for a sibling are created automatically. A new top generation renumbers the IDs. |
| Context menu | **Right-click** a symbol: view, edit, add relative, add or remove a diagnosis, set a variant result, mark proband, mark deceased, delete. On empty space: add a person, fit, reset layout. |
| Declare a diagnosis or variant | **Inspector → Definitions**: name, codes, gene, HGVS, transcript, ACMG class. You can record it for the selected person in the same step. |
| Delete a person | **Delete** key. A partner keeps the children with an unknown partner; a childless union is removed. |

### Code and files

- **Code panel** (left): edit or paste PedCode, then press **Apply Code** to redraw. **Copy** puts the text on the clipboard. The Code and Inspector panels both start hidden.
- **File → Open…** opens `.pedc` files, converts `.ped` files and reads FHIR R4 Bundles (`.json`).
- **File → Save** writes back to the open file. **Save As…** (or **Export → PedCode…**) saves a new file. Moved symbols are stored as `pos` lines.
- **Export → PDF…** and **Export → FHIR…** match the command-line exports.
- With no file open, **New Pedigree** starts an empty one.

---

## AI import and advice

Three features use an Azure OpenAI deployment (`gpt-6.1-sol` by default):

```bash
export AZURE_OPENAI_ENDPOINT=https://<resource>.openai.azure.com
export AZURE_OPENAI_API_KEY=...             # or AZURE_OPENAI_AD_TOKEN; with neither, the signed-in Azure CLI user is used
export AZURE_OPENAI_DEPLOYMENT=gpt-6.1-sol  # the default
```

| Feature | Viewer | Command line |
|---|---|---|
| Pedigree image → PedCode | **File → Import Pedigree Image…** | `pedcode-import image family.png -o family.pedc` |
| Clinic note → PedCode | **File → Import Clinic Note…** | `pedcode-import notes history.txt -o family.pedc` |
| Recommendations | **AI → Recommendations for the Proband / Family** | `pedcode-import advise proband\|family FILE.pedc` |
| Score an import | — | `pedcode-import score reference.pedc family.pedc [--kinship]` |

**How the importers work.** The model writes PedCode and the PedCode parser checks it. Errors go back to the model for up to two correction rounds. An answer that still fails is kept as `family.pedc.invalid`, never as `.pedc`. In the note importer the patient becomes the proband. Relatives needed to connect the family are added with `note:"implied"`, and anything ambiguous (for example which side a cousin is on) is left unconnected with `note:"unclear: ..."`. PDF pages must be converted to PNG first.

**Privacy.** The model is told not to copy names or hospital numbers. Recommendations send only the pedigree code, never names or saved positions. The image importer sends the whole picture, so **crop out names first**.

**Recommendations** need a proband or consultand. For the proband they cover testing, surveillance and counselling points. For the family they cover inheritance pattern, cascade testing by ID, at-risk relatives and information still to collect. The output opens under a warning that the text is AI-generated and must be checked by a clinician; **Copy** and **Save** keep that warning at the top.

### Accuracy on synthetic examples

These are clean, computer-drawn images and a synthetic note, one run each. Hand-drawn or scanned pedigrees will score lower. **Every import needs a human check against the source.**

| Deployment | hboc image (16 people) | symbols image (20 people) | Family lines correct |
|---|---|---|---|
| gpt-4.1-mini | rejected | rejected | — |
| gpt-4.1 | 95.8% | 95.5% | 3 of 9 |
| gpt-5.5 | 100% | 98.1% | 7 of 9 |
| gpt-6-astra | 100% | 98.5% | 7 of 9 |
| gpt-6.1-sol | 100% | 98.9% | 9 of 9 |

Clinic note describing the `hboc` family (2026-12-11): gpt-6.1-sol 99.4% with no correction rounds; gpt-4.1-mini 99.4% after two correction rounds. Notes carry no IDs, so they are scored with `--kinship` (by relationship to the proband).

---

## Interoperability: FHIR and PED

**FHIR R4 export** writes one Bundle containing:

- a `Patient` for the proband (or consultand);
- one `FamilyMemberHistory` per relative, with relationship code, sex, birth/death, diagnoses with age at onset and parent links (genetics-parent extension);
- one variant `Observation` per test result, with gene, HGVS, transcript, zygosity and ACMG class.

Facts with no FHIR element (twins, adoption, carrier marks, pregnancy symbols) go into notes. Positions are not exported. To validate a bundle:

```bash
java -jar validator_cli.jar FILE.fhir.json -version 4.0.1 -tx https://tx.fhir.org
```

**FHIR R4 import.** Bundles written by PedCode come back with the same tree. For other bundles the tree is rebuilt from each relative's relationship code (parents, grandparents by side, siblings, maternal/paternal aunts and uncles, partner, children). People are added with `note:"implied"` where a link needs them. Relatives whose place is not stated (cousin, half-sibling, plain "aunt") stay unconnected with `note:"unclear: ..."`. The patient's own `Condition` resources and variant `Observation`s are read too. Example: [`examples/fhir_family_history.json`](examples/fhir_family_history.json).

FHIR does not carry the title, condition short codes and colours, `separated`, consanguinity degree, `nochildren` or positions, so these are lost on a round trip.

**PED import** reads the six standard columns (family, individual, father, mother, sex, phenotype). It builds one union per pair of parents, marks unions between relatives as `consang`, adds any parent that is named but has no row, and writes one `.pedc` per family. PED has no dates, diagnosis names, variants or birth order, so those stay empty. Genotype columns are ignored.

---

## Browser build

The viewer also compiles to WebAssembly. It is served at `/pedigree/` inside the iNotes web app.

```bash
rustup target add wasm32-unknown-unknown
brew install trunk
./build_web.sh
```

Inside iNotes (`family_pedigree/pedcode/`) the script copies `pedcode_viewer.js` and `pedcode_viewer_bg.wasm` into `static/family_pedigree/`; elsewhere the output stays in `target/web/`. In the browser:

- **Save** stores the PedCode text in the patient's record;
- exports are downloads;
- AI requests go through the iNotes server, which reads the prompts in `crates/pedcode-import/src/` and `docs/SPEC.md`.

Every difference between desktop and browser lives in [`crates/pedcode-viewer/src/host.rs`](crates/pedcode-viewer/src/host.rs).

---

## Repository layout

| Path | Contents |
|---|---|
| [`crates/pedcode`](crates/pedcode) | Parser, checks, suggested layout, drawing, exports, CLI |
| [`crates/pedcode-viewer`](crates/pedcode-viewer) | egui viewer (desktop and WebAssembly) |
| [`crates/pedcode-import`](crates/pedcode-import) | Image and note importers, recommendations, scoring |
| [`docs/SPEC.md`](docs/SPEC.md) | Language specification |
| [`examples/`](examples) | Synthetic families only |
| [`skill/`](skill) | PedCode skill for AI assistants. The viewer embeds it; rebuild the zip after editing `SKILL.md`. |

Run the tests with `cargo test`.

---

## Status and licence

Version 0.1. Known limits are listed in [section 6 of the specification](docs/SPEC.md#6-not-in-01).

All example data are invented. **No patient data belongs in this repository.**

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option. Unless you state otherwise, any contribution you intentionally submit for inclusion in this work, as defined in the Apache-2.0 license, is dual-licensed as above, without any additional terms or conditions.
