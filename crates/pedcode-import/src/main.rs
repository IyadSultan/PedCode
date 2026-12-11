//! Command line for the image and clinic-note importers, plus scoring.

use pedcode_import::{convert_image, convert_notes, Config, Failure};
use std::process::exit;

mod score;

const USAGE: &str = "usage:
  pedcode-import image IMAGE [-o OUT.pedc]   read a pedigree image (png, jpg, webp, gif)
  pedcode-import notes NOTE.txt [-o OUT.pedc]  read a written family history
  pedcode-import advise proband|family FILE.pedc   AI recommendations for the proband or the family
  pedcode-import score TRUTH.pedc GOT.pedc [--kinship]
        compare an import with a reference file; --kinship matches people by their
        relationship to the proband instead of by ID (use it for notes)

environment for `image` and `notes`:
  AZURE_OPENAI_ENDPOINT      https://<resource>.openai.azure.com
  AZURE_OPENAI_API_KEY       or AZURE_OPENAI_AD_TOKEN; with neither, `az login` credentials are used
  AZURE_OPENAI_DEPLOYMENT    default gpt-6.1-sol
  AZURE_OPENAI_API_VERSION   default 2024-10-21";

fn fail(msg: &str) -> ! {
    eprintln!("{msg}");
    exit(2)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match (args.first().map(String::as_str), args.get(1), args.get(2)) {
        (Some(cmd @ ("image" | "notes")), Some(src), _) => {
            let out = match args.iter().position(|a| a == "-o").and_then(|i| args.get(i + 1)) {
                Some(o) => o.clone(),
                None => std::path::Path::new(src).with_extension("pedc").to_string_lossy().into_owned(),
            };
            let cfg = Config::from_env();
            let (kind, result) = if cmd == "image" {
                ("image", convert_image(&cfg, src))
            } else {
                let note = std::fs::read_to_string(src).unwrap_or_else(|e| fail(&format!("{src}: {e}")));
                ("clinic note", convert_notes(&cfg, &note))
            };
            write_result(kind, src, &out, result);
        }
        (Some("advise"), Some(scope), Some(file)) => {
            let scope = match scope.as_str() {
                "proband" => pedcode_import::Scope::Proband,
                "family" => pedcode_import::Scope::Family,
                _ => fail(USAGE),
            };
            let src = std::fs::read_to_string(file).unwrap_or_else(|e| fail(&format!("{file}: {e}")));
            match pedcode_import::recommend(&Config::from_env(), &src, scope) {
                Ok(text) => println!("*** {} ***\n\n{text}", pedcode_import::AI_WARNING),
                Err(e) => fail(&e),
            }
        }
        (Some("score"), Some(truth), Some(got)) => score::run(truth, got, args.iter().any(|a| a == "--kinship")),
        _ => fail(USAGE),
    }
}

fn write_result(kind: &str, source: &str, out: &str, result: Result<pedcode_import::Converted, Failure>) {
    match result {
        Ok(c) => {
            let name = std::path::Path::new(source).file_name().unwrap_or_default().to_string_lossy();
            let head = format!("# Imported from {kind} {name} by a language model. Review against the source before use.\n");
            std::fs::write(out, head + &c.text).unwrap_or_else(|e| fail(&format!("{out}: {e}")));
            c.warnings.iter().for_each(|w| eprintln!("{out}: {w}"));
            println!(
                "wrote {out}: {} individuals ({} implied, {} marked unclear), {} unions, {} warnings, {} correction rounds",
                c.individuals,
                c.implied,
                c.unclear,
                c.unions,
                c.warnings.len(),
                c.correction_rounds
            );
        }
        Err(Failure::Request(m)) => fail(&m),
        Err(Failure::Invalid { text, errors }) => {
            let bad = format!("{out}.invalid");
            std::fs::write(&bad, &text).unwrap_or_else(|e| fail(&format!("{bad}: {e}")));
            errors.iter().for_each(|l| eprintln!("  {l}"));
            eprintln!("gave up after {} attempts; last answer kept in {bad}", pedcode_import::MAX_REPAIRS + 1);
            exit(1);
        }
    }
}
