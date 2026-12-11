Family pedigrees sit at the centre of cancer genetics, yet most are still kept as drawings. A counsellor can read a drawing at a glance. A computer cannot, and a drawing is hard to search, share or move between systems. Pedigrees needed a language of their own. So we wrote one: PedCode.

PedCode is a plain-text coding system for family pedigrees. Each line records one relative or one relationship: sex, dates of birth and death, diagnoses with age at onset, genetic variants including VUS (with HGVS notation and ACMG class), carrier status, twins and pregnancies. Labels and the position of every symbol are saved too, so the drawing opens exactly as it was left. Symbols follow the NSGC standardized nomenclature.

The viewer is interactive and simple to use. Symbols are dragged into place, relatives are added from a right-click menu, and each person is edited in a side panel. Code can be copied and pasted like any text. Pedigrees export to PDF, and to FHIR R4 messages for the medical record.

Two features surprised us. A pedigree can be imported directly from a free-text clinic note, or from an image of a drawn pedigree; the model writes PedCode, the parser checks it, and any errors are sent back for correction. On our synthetic test families the image importer scored 98.9% and 100%, and the note importer 99.4%. These were clean examples. Real scanned pedigrees will score lower, and every import needs a human check. Names and hospital numbers are not copied.

What comes out is a pedigree that people and machines can both read, ready for analysis, for large language models, and for transfer between the pedigree drawing and the medical chart.

The video shows a synthetic family with hereditary breast and ovarian cancer, built line by line. Whether a shared text format will change how pedigrees are collected in clinic remains to be ascertained. We would welcome feedback from genetic counsellors and oncologists.

#CancerGenetics #GeneticCounseling #FHIR #HealthInformatics #ClinicalAI
