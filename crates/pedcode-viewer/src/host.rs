//! What differs between the desktop and the browser: picking and writing files,
//! saving the pedigree, and the AI requests.
//!
//! On the desktop these use file dialogs, the disk and Azure OpenAI directly. In the
//! browser the viewer runs inside an iNotes page, which provides a `PedHost` object:
//! saving goes to the patient's record and AI requests go through the iNotes server.
//! Slow or asynchronous work returns a channel that the viewer polls every frame.

use eframe::egui;
use pedcode_import::{Config, Converted, Scope};
use std::sync::mpsc::Receiver;

/// A picked file: its name (the full path on the desktop) and its text. `None` = cancelled.
pub type Picked = Option<Result<(String, String), String>>;

/// Pictures of a pedigree that can be converted to PedCode.
pub const IMAGE_EXTS: [&str; 4] = ["png", "jpg", "jpeg", "webp"];

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use super::*;
    use std::sync::mpsc::channel;

    pub const WEB: bool = false;

    pub fn pick_file(label: &str, exts: &[&str], _ctx: &egui::Context) -> Receiver<Picked> {
        let (tx, rx) = channel();
        let picked = rfd::FileDialog::new().add_filter(label, exts).pick_file().map(|p| {
            let name = p.to_string_lossy().into_owned();
            std::fs::read_to_string(&p).map(|text| (name.clone(), text)).map_err(|e| format!("{name}: {e}"))
        });
        let _ = tx.send(picked);
        rx
    }

    /// Ask where to write `bytes`. `Ok(None)` = cancelled; `Ok(Some(path))` = written.
    pub fn save_file(label: &str, exts: &[&str], name: &str, bytes: &[u8]) -> Result<Option<String>, String> {
        let Some(out) = rfd::FileDialog::new().add_filter(label, exts).set_file_name(name).save_file() else { return Ok(None) };
        std::fs::write(&out, bytes).map_err(|e| e.to_string())?;
        Ok(Some(out.display().to_string()))
    }

    pub fn advise(cfg: &Config, text: String, scope: Scope, ctx: &egui::Context) -> Receiver<Result<String, String>> {
        let (tx, rx) = channel();
        let (cfg, ctx) = (cfg.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(pedcode_import::recommend(&cfg, &text, scope));
            ctx.request_repaint();
        });
        rx
    }

    pub fn convert_note(cfg: &Config, note: String, ctx: &egui::Context) -> Receiver<Result<Converted, String>> {
        let (tx, rx) = channel();
        let (cfg, ctx) = (cfg.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(pedcode_import::convert_notes(&cfg, &note).map_err(|e| e.to_string()));
            ctx.request_repaint();
        });
        rx
    }

    /// Convert a picture of a pedigree. `path` = that file; `None` = ask for one.
    /// An empty error means the user cancelled the file dialog.
    pub fn convert_image(cfg: &Config, path: Option<String>, ctx: &egui::Context) -> Receiver<Result<Converted, String>> {
        let (tx, rx) = channel();
        let path = path.or_else(|| rfd::FileDialog::new().add_filter("Image", &IMAGE_EXTS).pick_file().map(|p| p.to_string_lossy().into_owned()));
        let Some(path) = path else {
            let _ = tx.send(Err(String::new()));
            return rx;
        };
        let (cfg, ctx) = (cfg.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(pedcode_import::convert_image(&cfg, &path).map_err(|e| e.to_string()));
            ctx.request_repaint();
        });
        rx
    }

    /// The desktop saves to a file itself; see `App::write_to`.
    pub fn save_record(_text: &str, _ctx: &egui::Context) -> Receiver<Result<String, String>> {
        channel().1
    }

    pub fn take_opened() -> Option<(String, String)> {
        None
    }

    pub fn take_save_request() -> bool {
        false
    }

    pub fn set_dirty(_dirty: bool) {}

    pub fn new_family() {}
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use super::*;
    use js_sys::Promise;
    use std::cell::RefCell;
    use std::sync::mpsc::channel;
    use wasm_bindgen::prelude::*;
    use wasm_bindgen_futures::JsFuture;

    pub const WEB: bool = true;

    // Provided by the iNotes page (templates/family_pedigree/editor.html).
    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(js_namespace = PedHost, js_name = save, catch)]
        fn host_save(code: &str) -> Result<Promise, JsValue>;
        #[wasm_bindgen(js_namespace = PedHost, js_name = advise, catch)]
        fn host_advise(code: &str, scope: &str) -> Result<Promise, JsValue>;
        #[wasm_bindgen(js_namespace = PedHost, js_name = convertNote, catch)]
        fn host_convert_note(note: &str, previous: &str, errors: &str) -> Result<Promise, JsValue>;
        #[wasm_bindgen(js_namespace = PedHost, js_name = pickImage, catch)]
        fn host_pick_image(accept: &str) -> Result<Promise, JsValue>;
        #[wasm_bindgen(js_namespace = PedHost, js_name = convertImage, catch)]
        fn host_convert_image(previous: &str, errors: &str) -> Result<Promise, JsValue>;
        #[wasm_bindgen(js_namespace = PedHost, js_name = pickFile, catch)]
        fn host_pick_file(accept: &str) -> Result<Promise, JsValue>;
        #[wasm_bindgen(js_namespace = PedHost, js_name = download, catch)]
        fn host_download(name: &str, mime: &str, bytes: &[u8]) -> Result<(), JsValue>;
        #[wasm_bindgen(js_namespace = PedHost, js_name = setDirty, catch)]
        fn host_set_dirty(dirty: bool) -> Result<(), JsValue>;
        #[wasm_bindgen(js_namespace = PedHost, js_name = newFamily, catch)]
        fn host_new_family() -> Result<(), JsValue>;
    }

    thread_local! {
        /// A pedigree the page asked the viewer to show: (name, PedCode text).
        static INBOX: RefCell<Option<(String, String)>> = const { RefCell::new(None) };
        static CTX: RefCell<Option<egui::Context>> = const { RefCell::new(None) };
        static SAVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    fn repaint() {
        CTX.with(|c| {
            if let Some(ctx) = c.borrow().as_ref() {
                ctx.request_repaint();
            }
        });
    }

    /// Called by the page's Save button: save the pedigree as it stands now.
    #[wasm_bindgen]
    pub fn request_save() {
        SAVE.with(|s| s.set(true));
        repaint();
    }

    pub fn take_save_request() -> bool {
        SAVE.with(|s| s.replace(false))
    }

    /// Called by the page: show this pedigree (empty text = no pedigree).
    #[wasm_bindgen]
    pub fn open_pedigree(name: String, code: String) {
        INBOX.with(|i| *i.borrow_mut() = Some((name, code)));
        repaint();
    }

    pub fn remember(ctx: &egui::Context) {
        CTX.with(|c| *c.borrow_mut() = Some(ctx.clone()));
    }

    pub fn take_opened() -> Option<(String, String)> {
        INBOX.with(|i| i.borrow_mut().take())
    }

    pub fn set_dirty(dirty: bool) {
        let _ = host_set_dirty(dirty);
    }

    /// The drawing was replaced by another family (opened file, converted note):
    /// the next save must not overwrite the pedigree that was open.
    pub fn new_family() {
        let _ = host_new_family();
    }

    fn message(e: JsValue) -> String {
        e.as_string()
            .or_else(|| js_sys::Reflect::get(&e, &"message".into()).ok().and_then(|m| m.as_string()))
            .unwrap_or_else(|| "the request failed".into())
    }

    async fn text_of(p: Result<Promise, JsValue>) -> Result<String, String> {
        let v = JsFuture::from(p.map_err(message)?).await.map_err(message)?;
        v.as_string().ok_or_else(|| "unexpected answer from the page".to_string())
    }

    /// Run `work` in the background and hand its result to the viewer.
    fn spawn<T: 'static>(ctx: &egui::Context, work: impl std::future::Future<Output = T> + 'static) -> Receiver<T> {
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let _ = tx.send(work.await);
            ctx.request_repaint();
        });
        rx
    }

    pub fn pick_file(_label: &str, exts: &[&str], ctx: &egui::Context) -> Receiver<Picked> {
        let accept = exts.iter().map(|e| format!(".{e}")).collect::<Vec<_>>().join(",");
        spawn(ctx, async move {
            let v = match host_pick_file(&accept) {
                Ok(p) => JsFuture::from(p).await,
                Err(e) => Err(e),
            };
            match v {
                Err(e) => Some(Err(message(e))),
                Ok(v) if v.is_null() || v.is_undefined() => None,
                Ok(v) => {
                    let part = |n: u32| js_sys::Reflect::get_u32(&v, n).ok().and_then(|x| x.as_string());
                    Some(part(0).zip(part(1)).ok_or_else(|| "could not read the file".to_string()))
                }
            }
        })
    }

    /// Hand `bytes` to the browser as a download.
    pub fn save_file(_label: &str, exts: &[&str], name: &str, bytes: &[u8]) -> Result<Option<String>, String> {
        let mime = match exts.first().copied() {
            Some("pdf") => "application/pdf",
            Some("svg") => "image/svg+xml",
            Some("json") => "application/json",
            Some("zip") => "application/zip",
            Some("md") => "text/markdown",
            _ => "text/plain",
        };
        host_download(name, mime, bytes).map_err(message)?;
        Ok(Some(format!("{name} (downloaded)")))
    }

    pub fn save_record(text: &str, ctx: &egui::Context) -> Receiver<Result<String, String>> {
        let p = host_save(text);
        spawn(ctx, text_of(p))
    }

    pub fn advise(_cfg: &Config, text: String, scope: Scope, ctx: &egui::Context) -> Receiver<Result<String, String>> {
        spawn(ctx, async move {
            let body = pedcode_import::advice_input(&text)?;
            let scope = if scope == Scope::Family { "family" } else { "proband" };
            let answer = text_of(host_advise(&body, scope)).await?;
            Ok(answer.trim().replace("**", ""))
        })
    }

    /// The server asks the model (`ask(previous, errors)`); the answer is checked here, and
    /// the checker's errors go back for up to `MAX_REPAIRS` corrections, as on the desktop.
    async fn checked(ask: impl Fn(&str, &str) -> Result<Promise, JsValue>) -> Result<Converted, String> {
        let (mut previous, mut errors) = (String::new(), String::new());
        for attempt in 0..=pedcode_import::MAX_REPAIRS {
            let answer = text_of(ask(&previous, &errors)).await?;
            let text = pedcode_import::strip_fence(&answer);
            match pedcode_import::check_answer(&text, attempt) {
                Ok(c) => return Ok(c),
                Err(errs) => {
                    if attempt == pedcode_import::MAX_REPAIRS {
                        return Err(format!("the model's answer failed the PedCode checker: {}", errs.join("; ")));
                    }
                    (previous, errors) = (text, errs.join("\n"));
                }
            }
        }
        unreachable!()
    }

    pub fn convert_note(_cfg: &Config, note: String, ctx: &egui::Context) -> Receiver<Result<Converted, String>> {
        spawn(ctx, async move {
            if note.trim().is_empty() {
                return Err("the note is empty".to_string());
            }
            checked(|previous, errors| host_convert_note(&note, previous, errors)).await
        })
    }

    /// The page asks for the picture and keeps it; each round sends it to the server again.
    /// An empty error means the user cancelled the file dialog.
    pub fn convert_image(_cfg: &Config, _path: Option<String>, ctx: &egui::Context) -> Receiver<Result<Converted, String>> {
        let accept = IMAGE_EXTS.iter().map(|e| format!(".{e}")).collect::<Vec<_>>().join(",");
        spawn(ctx, async move {
            let picked = JsFuture::from(host_pick_image(&accept).map_err(message)?).await.map_err(message)?;
            if picked.is_null() || picked.is_undefined() {
                return Err(String::new());
            }
            checked(host_convert_image).await
        })
    }
}

pub use imp::*;
