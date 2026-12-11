use pedcode::{export, layout, parse, scene};
use std::process::exit;

const USAGE: &str = "usage: pedcode <command> FILE [options]
  check  FILE            report errors and warnings
  svg    FILE [-o OUT]   draw the pedigree (default: FILE with .svg)
  pdf    FILE [-o OUT]   draw the pedigree as a one-page vector PDF (default FILE.pdf)
  json   FILE            print the pedigree as JSON, with positions
  ped    FILE            print linkage-format PED
  layout FILE [--write]  print suggested positions, or write them into FILE as `pos` lines
  fhir   FILE [-o OUT]   write a FHIR R4 Bundle (default: print it)
  from-ped FILE.ped [-o OUT.pedc]  convert a linkage / PLINK PED file (one output per family)
  from-fhir FILE.json [-o OUT.pedc]  convert a FHIR R4 Bundle with FamilyMemberHistory (one output per patient)";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(cmd), Some(file)) = (args.first(), args.get(1)) else {
        eprintln!("{USAGE}");
        exit(2);
    };
    let src = std::fs::read_to_string(file).unwrap_or_else(|e| {
        eprintln!("{file}: {e}");
        exit(2);
    });
    if cmd == "from-ped" || cmd == "from-fhir" {
        from_ped(&args, file, &src, cmd == "from-fhir");
        return;
    }
    let (ped, warnings) = match pedcode::load(&src) {
        Ok(x) => x,
        Err(diags) => {
            diags.iter().for_each(|d| eprintln!("{file}: {d}"));
            exit(1);
        }
    };
    warnings.iter().for_each(|d| eprintln!("{file}: {d}"));
    match cmd.as_str() {
        "check" => println!(
            "{file}: ok, {} individuals, {} unions, {} warnings",
            ped.individuals.len(),
            ped.unions.len(),
            warnings.len()
        ),
        "svg" | "pdf" => {
            let out = match args.iter().position(|a| a == "-o").and_then(|i| args.get(i + 1)) {
                Some(o) => o.clone(),
                None => std::path::Path::new(file).with_extension(cmd).to_string_lossy().into_owned(),
            };
            let drawing = scene::build(&ped, &layout::resolve(&ped));
            let s = if cmd == "pdf" { export::pdf(&drawing) } else { export::svg(&drawing).into_bytes() };
            std::fs::write(&out, s).unwrap_or_else(|e| {
                eprintln!("{out}: {e}");
                exit(2);
            });
            println!("wrote {out}");
        }
        "json" => println!("{}", export::json(&ped)),
        "fhir" => {
            let bundle = pedcode::fhir::export(&ped).unwrap_or_else(|e| {
                eprintln!("{file}: {e}");
                exit(1);
            });
            match args.iter().position(|a| a == "-o").and_then(|i| args.get(i + 1)) {
                Some(out) => {
                    std::fs::write(out, bundle + "\n").unwrap_or_else(|e| {
                        eprintln!("{out}: {e}");
                        exit(2);
                    });
                    println!("wrote {out}");
                }
                None => println!("{bundle}"),
            }
        }
        "ped" => print!("{}", export::ped(&ped)),
        "layout" => {
            let sug = layout::suggest(&ped);
            let list: Vec<_> = ped.individuals.iter().map(|i| (i.id.clone(), sug[&i.id])).collect();
            if args.iter().any(|a| a == "--write") {
                std::fs::write(file, parse::write_positions(&src, &list)).unwrap_or_else(|e| {
                    eprintln!("{file}: {e}");
                    exit(2);
                });
                println!("wrote {} positions into {file}", list.len());
            } else {
                for (id, p) in list {
                    println!("pos {} {} {}", id, parse::fmt(p.x), parse::fmt(p.y));
                }
            }
        }
        _ => {
            eprintln!("{USAGE}");
            exit(2);
        }
    }
}

fn from_ped(args: &[String], file: &str, src: &str, fhir: bool) {
    let result = if fhir { pedcode::fhir_import::from_fhir(src) } else { pedcode::import::from_ped(src) };
    let families = result.unwrap_or_else(|errs| {
        errs.iter().for_each(|e| eprintln!("{file}: error: {e}"));
        exit(1);
    });
    let base = match args.iter().position(|a| a == "-o").and_then(|i| args.get(i + 1)) {
        Some(o) => std::path::PathBuf::from(o),
        None => std::path::Path::new(file).with_extension("pedc"),
    };
    for f in &families {
        // Several families in one PED file: one output each, with the family ID in the name.
        let out = if families.len() == 1 { base.clone() } else { base.with_extension(format!("{}.pedc", f.family.replace(['/', ':'], "_"))) };
        std::fs::write(&out, &f.text).unwrap_or_else(|e| {
            eprintln!("{}: {e}", out.display());
            exit(2);
        });
        f.warnings.iter().for_each(|w| eprintln!("{}: warning: {w}", out.display()));
        let p = pedcode::parse::parse(&f.text).unwrap();
        println!("wrote {}: family {}, {} individuals, {} unions", out.display(), f.family, p.individuals.len(), p.unions.len());
    }
}
