//! Pedigree images and clinic notes -> PedCode, using a model on Azure OpenAI.
//! The model's answer is parsed and checked by the PedCode library; errors are sent
//! back for correction, and only an answer that passes is returned as a success.

#[cfg(not(target_arch = "wasm32"))]
use base64::Engine;
#[cfg(not(target_arch = "wasm32"))]
use serde_json::{json, Value};

pub const MAX_REPAIRS: usize = 2;

/// Where and how to call the model.
#[derive(Clone, Debug)]
pub struct Config {
    /// `https://<resource>.openai.azure.com`
    pub endpoint: String,
    pub deployment: String,
    pub api_version: String,
    pub api_key: Option<String>,
    /// Entra ID bearer token. If neither this nor `api_key` is set, the Azure CLI is asked for one.
    pub ad_token: Option<String>,
}

#[cfg(not(target_arch = "wasm32"))]
fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

#[cfg(not(target_arch = "wasm32"))]
impl Config {
    /// Read `AZURE_OPENAI_ENDPOINT`, `_DEPLOYMENT`, `_API_VERSION`, `_API_KEY`, `_AD_TOKEN`.
    pub fn from_env() -> Config {
        Config {
            endpoint: env("AZURE_OPENAI_ENDPOINT").unwrap_or_default(),
            deployment: env("AZURE_OPENAI_DEPLOYMENT").unwrap_or_else(|| "gpt-6.1-sol".into()),
            api_version: env("AZURE_OPENAI_API_VERSION").unwrap_or_else(|| "2024-10-21".into()),
            api_key: env("AZURE_OPENAI_API_KEY"),
            ad_token: env("AZURE_OPENAI_AD_TOKEN"),
        }
    }

    fn auth(&self) -> Result<(&'static str, String), String> {
        if let Some(k) = &self.api_key {
            return Ok(("api-key", k.clone()));
        }
        if let Some(t) = &self.ad_token {
            return Ok(("Authorization", format!("Bearer {t}")));
        }
        // Fall back to the signed-in Azure CLI user.
        let out = std::process::Command::new("az")
            .args(["account", "get-access-token", "--resource", "https://cognitiveservices.azure.com", "--query", "accessToken", "-o", "tsv"])
            .output()
            .map_err(|_| "no credentials: set AZURE_OPENAI_API_KEY or AZURE_OPENAI_AD_TOKEN, or install the Azure CLI and run `az login`".to_string())?;
        let token = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !out.status.success() || token.is_empty() {
            return Err("Azure CLI could not give a token; run `az login` and try again".into());
        }
        Ok(("Authorization", format!("Bearer {token}")))
    }
}

#[cfg(target_arch = "wasm32")]
impl Config {
    /// In the browser the server chooses the model; nothing is read here.
    pub fn from_env() -> Config {
        Config { endpoint: String::new(), deployment: String::new(), api_version: String::new(), api_key: None, ad_token: None }
    }
}

#[derive(Debug)]
pub struct Converted {
    /// PedCode text that passed the checker.
    pub text: String,
    pub individuals: usize,
    pub unions: usize,
    /// People the model added to connect the family (`note:"implied"`).
    pub implied: usize,
    /// People carrying a `note:"unclear: ..."`.
    pub unclear: usize,
    pub warnings: Vec<String>,
    pub correction_rounds: usize,
}

#[derive(Debug)]
pub enum Failure {
    /// Configuration, network or service problem.
    Request(String),
    /// The model's last answer still failed the PedCode checker.
    Invalid { text: String, errors: Vec<String> },
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Failure::Request(m) => write!(f, "{m}"),
            Failure::Invalid { errors, .. } => write!(f, "the model's answer failed the PedCode checker: {}", errors.join("; ")),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn chat(cfg: &Config, auth: &(&'static str, String), messages: &[Value]) -> Result<String, String> {
    if cfg.endpoint.trim().is_empty() {
        return Err("the Azure OpenAI endpoint is not set (AZURE_OPENAI_ENDPOINT)".into());
    }
    let url = format!("{}/openai/deployments/{}/chat/completions?api-version={}", cfg.endpoint.trim().trim_end_matches('/'), cfg.deployment, cfg.api_version);
    // Newer deployments only accept the default temperature: retry without it if 0 is refused.
    for temperature in [Some(0), None] {
        let req = ureq::post(&url).config().http_status_as_error(false).build().header(auth.0, &auth.1);
        let mut payload = json!({"messages": messages});
        if let Some(t) = temperature {
            payload["temperature"] = json!(t);
        }
        let mut resp = req.send_json(payload).map_err(|e| format!("request failed: {e}"))?;
        let status = resp.status();
        let body: Value = resp.body_mut().read_json().map_err(|e| format!("HTTP {status}: unreadable response: {e}"))?;
        if status.is_success() {
            return body["choices"][0]["message"]["content"].as_str().map(str::to_string).ok_or_else(|| "response has no message content".into());
        }
        let msg = body["error"]["message"].as_str().unwrap_or("no error message");
        if temperature.is_none() || !msg.contains("temperature") {
            return Err(format!("HTTP {status}: {msg}"));
        }
    }
    unreachable!()
}

/// Drop a Markdown code fence if the model added one despite the instructions.
pub fn strip_fence(s: &str) -> String {
    let lines: Vec<&str> = s.trim().lines().filter(|l| !l.trim_start().starts_with("```")).collect();
    lines.join("\n") + "\n"
}

/// Check a model answer (code fence already removed) with the PedCode library.
/// `Err` holds the checker's errors, to be sent back to the model.
pub fn check_answer(text: &str, correction_rounds: usize) -> Result<Converted, Vec<String>> {
    match pedcode::load(text) {
        Ok((ped, warnings)) => {
            let noted = |p: &str| ped.individuals.iter().filter(|i| i.note.as_deref().is_some_and(|n| n.contains(p))).count();
            Ok(Converted {
                individuals: ped.individuals.len(),
                unions: ped.unions.len(),
                implied: noted("implied"),
                unclear: noted("unclear"),
                warnings: warnings.iter().map(|d| d.to_string()).collect(),
                correction_rounds,
                text: text.to_string(),
            })
        }
        Err(errs) => Err(errs.iter().map(|d| d.to_string()).collect()),
    }
}

/// Ask the model, check the answer with the PedCode library, and send errors back for correction.
#[cfg(not(target_arch = "wasm32"))]
fn convert(cfg: &Config, rules: &str, user: Value) -> Result<Converted, Failure> {
    let auth = cfg.auth().map_err(Failure::Request)?;
    let system = format!("{}\n{}", rules, include_str!("../../../docs/SPEC.md"));
    let mut messages = vec![json!({"role": "system", "content": system}), json!({"role": "user", "content": user})];
    for attempt in 0..=MAX_REPAIRS {
        let text = strip_fence(&chat(cfg, &auth, &messages).map_err(Failure::Request)?);
        match check_answer(&text, attempt) {
            Ok(c) => return Ok(c),
            Err(errors) => {
                eprintln!("attempt {}: {} errors from the PedCode checker", attempt + 1, errors.len());
                if attempt == MAX_REPAIRS {
                    return Err(Failure::Invalid { text, errors });
                }
                messages.push(json!({"role": "assistant", "content": text}));
                messages.push(json!({"role": "user", "content": format!(
                    "The PedCode checker rejected that. Fix these errors using the source and return the full corrected file:\n{}",
                    errors.join("\n")
                )}));
            }
        }
    }
    unreachable!()
}

/// Convert a written family history to PedCode.
#[cfg(not(target_arch = "wasm32"))]
pub fn convert_notes(cfg: &Config, note: &str) -> Result<Converted, Failure> {
    if note.trim().is_empty() {
        return Err(Failure::Request("the note is empty".into()));
    }
    convert(cfg, include_str!("prompt_notes.md"), json!(format!("Convert this family history to PedCode.\n\n{note}")))
}

/// Convert a pedigree image (png, jpg, webp, gif) to PedCode.
#[cfg(not(target_arch = "wasm32"))]
pub fn convert_image(cfg: &Config, path: &str) -> Result<Converted, Failure> {
    let mime = match std::path::Path::new(path).extension().and_then(|e| e.to_str()).map(str::to_lowercase).as_deref() {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        _ => return Err(Failure::Request("image must be png, jpg, webp or gif (convert PDF pages to PNG first)".into())),
    };
    let bytes = std::fs::read(path).map_err(|e| Failure::Request(format!("{path}: {e}")))?;
    let data = base64::engine::general_purpose::STANDARD.encode(bytes);
    let user = json!([
        {"type": "text", "text": "Convert this pedigree to PedCode."},
        {"type": "image_url", "image_url": {"url": format!("data:{mime};base64,{data}"), "detail": "high"}}
    ]);
    convert(cfg, include_str!("prompt.md"), user)
}

/// Who the AI recommendations are for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scope {
    Proband,
    Family,
}

/// Shown with every recommendation.
pub const AI_WARNING: &str = "AI-generated recommendation. It may be wrong or incomplete, is not a clinical decision, and must be checked by a qualified clinician against current guidelines before any use.";

/// The text sent for recommendations: the pedigree must pass the PedCode checker and
/// have a proband or consultand; saved positions are left out.
pub fn advice_input(pedcode_text: &str) -> Result<String, String> {
    let (ped, _) = pedcode::load(pedcode_text).map_err(|d| format!("fix the pedigree first: {}", d.iter().map(|x| x.to_string()).collect::<Vec<_>>().join("; ")))?;
    if pedcode::kinship::index_person(&ped).is_none() {
        return Err("mark a proband or consultand first: recommendations are written relative to that person".into());
    }
    let body: Vec<&str> = pedcode_text.lines().filter(|l| !l.trim_start().starts_with("pos ")).collect();
    Ok(body.join("\n"))
}

/// Ask the model for recommendations on a pedigree. The pedigree must pass the PedCode
/// checker and have a proband or consultand; saved positions are not sent.
#[cfg(not(target_arch = "wasm32"))]
pub fn recommend(cfg: &Config, pedcode_text: &str, scope: Scope) -> Result<String, String> {
    let body = advice_input(pedcode_text)?;
    let auth = cfg.auth()?;
    let task = match scope {
        Scope::Proband => include_str!("prompt_advice_proband.md"),
        Scope::Family => include_str!("prompt_advice_family.md"),
    };
    let system = format!("{}\n{}\n{}", include_str!("prompt_advice.md"), task, include_str!("../../../docs/SPEC.md"));
    let messages = [json!({"role": "system", "content": system}), json!({"role": "user", "content": format!("The pedigree:\n\n{body}")})];
    let answer = chat(cfg, &auth, &messages)?;
    Ok(answer.trim().replace("**", ""))
}
