//! Interactive PedCode viewer: drag individuals on the slot/generation grid and
//! save the positions back into the file as `pos` lines.

mod host;
mod ios;

use eframe::egui::{self, Align2, Color32, FontId, Pos2, RichText, Sense, Shape, Stroke, Vec2};
use pedcode::edit::{self, Relation};
use pedcode::model::{CarrierMark, Class, Diag, Diagnosis, Gender, Genotype, Individual, Kind, Pedigree, Pos, Zygosity};
use pedcode::scene::{self, Anchor, Prim, R, SX, SY};
use pedcode::{export, layout, parse};
use std::collections::BTreeMap;

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    // The file to open is the first argument that is neither a flag nor a flag's value.
    let mut path = String::new();
    let mut i = 1;
    while i < args.len() {
        if ["--screenshot", "--select", "--note", "--advise", "--details", "--edit"].contains(&args[i].as_str()) {
            i += 2;
        } else if args[i] == "--panels" {
            i += 1;
        } else {
            path = args[i].clone();
            break;
        }
    }
    // `--screenshot OUT.ppm` draws a few frames, writes the window as a PPM image and exits.
    let shot = args.iter().position(|a| a == "--screenshot").and_then(|i| args.get(i + 1).cloned());
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1280.0, 820.0]),
        ..Default::default()
    };
    eframe::run_native(
        "PedCode viewer",
        options,
        Box::new(move |cc| {
            let mut app = App { path, shot, ..App::new(&cc.egui_ctx) };
            if !app.path.is_empty() {
                app.load();
            }
            // `--advise proband|family` asks for AI recommendations straight away.
            if let Some(scope) = args.iter().position(|a| a == "--advise").and_then(|i| args.get(i + 1)) {
                let scope = if scope == "family" { pedcode_import::Scope::Family } else { pedcode_import::Scope::Proband };
                app.start_advice(scope, &cc.egui_ctx);
            }
            // `--note FILE` opens the viewer and converts that clinic note straight away.
            if let Some(note) = args.iter().position(|a| a == "--note").and_then(|i| args.get(i + 1)) {
                match std::fs::read_to_string(note) {
                    Ok(t) => {
                        app.note_text = t;
                        app.note_open = true;
                        app.start_note(&cc.egui_ctx);
                    }
                    Err(e) => app.status = format!("{note}: {e}"),
                }
            }
            // `--image FILE` opens the viewer and converts that pedigree picture straight away.
            if let Some(image) = args.iter().position(|a| a == "--image").and_then(|i| args.get(i + 1)) {
                app.note_open = true;
                app.note_image = true;
                app.start_image(Some(image.clone()), &cc.egui_ctx);
            }
            // `--select ID` opens with that individual selected.
            app.selected = args.iter().position(|a| a == "--select").and_then(|i| args.get(i + 1).cloned());
            // `--details ID` / `--edit ID` open the details popup for that individual.
            for (flag, edit) in [("--details", false), ("--edit", true)] {
                if let Some(id) = args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)) {
                    app.selected = Some(id.clone());
                    (app.detail_open, app.detail_edit) = (true, edit);
                }
            }
            if args.iter().any(|a| a == "--panels") {
                (app.show_code, app.show_side) = (true, true);
            }
            Ok(Box::new(app))
        }),
    )
}

/// Browser entry point: the iNotes page loads this and provides the canvas.
#[cfg(target_arch = "wasm32")]
fn main() {
    use wasm_bindgen::JsCast as _;
    wasm_bindgen_futures::spawn_local(async {
        let canvas = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id("pedcode_canvas"))
            .and_then(|e| e.dyn_into::<web_sys::HtmlCanvasElement>().ok())
            .expect("the page has no <canvas id=\"pedcode_canvas\">");
        let started = eframe::WebRunner::new()
            .start(
                canvas,
                eframe::WebOptions::default(),
                Box::new(|cc| {
                    host::remember(&cc.egui_ctx);
                    Ok(Box::new(App::new(&cc.egui_ctx)))
                }),
            )
            .await;
        if let Err(e) = started {
            panic!("the pedigree viewer could not start: {e:?}");
        }
    });
}

#[derive(Default)]
struct App {
    path: String,
    src: String,
    ped: Option<Pedigree>,
    diags: Vec<Diag>,
    pos: BTreeMap<String, Pos>,
    dirty: bool,
    zoom: f32,
    pan: Vec2,
    drag: Option<String>,
    selected: Option<String>,
    snap: bool,
    grid: bool,
    fit: bool,
    /// Size the view was last fitted to; refit on resize until the user pans, zooms or drags.
    fitted: Option<Vec2>,
    status: String,
    shot: Option<String>,
    frames: u32,
    /// Text in the code panel, and whether the user has edited it since it was last synced.
    code: String,
    code_edited: bool,
    code_errors: Vec<Diag>,
    show_code: bool,
    /// Working copy of the selected individual while it is being edited.
    draft: Option<Individual>,
    add_rel: usize,
    add_other: Option<String>,
    /// Selection the "other parent" default was last chosen for.
    add_for: Option<String>,
    add_gender: usize,
    add_born: String,
    /// Earlier and undone versions of the text, newest last.
    undo: Vec<String>,
    redo: Vec<String>,
    /// Where the drawing was last painted; zoom buttons zoom about its centre.
    canvas_rect: Option<egui::Rect>,
    defs: DefForm,
    note_open: bool,
    /// The import sheet shows the picture tab (otherwise the clinic-note tab).
    note_image: bool,
    /// The running or last conversion started from a picture.
    note_from_image: bool,
    note_text: String,
    note_error: String,
    note_cfg: NoteConfig,
    /// Result channel of a conversion running in the background.
    note_job: Option<std::sync::mpsc::Receiver<Result<pedcode_import::Converted, String>>>,
    ai_open: bool,
    ai_scope: Option<pedcode_import::Scope>,
    ai_text: String,
    ai_error: String,
    ai_job: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    /// Right-hand edit panel shown (collapsed by default, like the code panel).
    show_side: bool,
    /// Details popup: open, in edit mode, and with the new diagnosis / variant forms expanded.
    detail_open: bool,
    detail_edit: bool,
    detail_defs: bool,
    /// Person the right-click menu was opened on; `None` = empty canvas.
    menu_target: Option<String>,
    /// Inspector tab: 0 person, 1 relatives, 2 definitions, 3 checks.
    tab: usize,
    /// Width of the floating zoom bar last frame, used to centre it.
    bar_w: f32,
    /// File pickers and the save request in progress (see `host`).
    open_job: Option<std::sync::mpsc::Receiver<host::Picked>>,
    note_file_job: Option<std::sync::mpsc::Receiver<host::Picked>>,
    /// Browser only: the text sent to the patient's record, and the pending answer.
    save_job: Option<(String, std::sync::mpsc::Receiver<Result<String, String>>)>,
    /// Last `dirty` value reported to the page.
    dirty_told: bool,
    /// Small window (a phone, upright or sideways): one menu in the bar, one panel at a time.
    compact: bool,
    /// Compact only: the bottom sheet last showed the Inspector (not the code).
    sheet_side: bool,
}

/// Wrapper so the app can derive `Default`; the real values come from the environment.
struct NoteConfig(pedcode_import::Config);

impl Default for NoteConfig {
    fn default() -> Self {
        NoteConfig(pedcode_import::Config::from_env())
    }
}

impl std::ops::Deref for NoteConfig {
    type Target = pedcode_import::Config;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for NoteConfig {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

/// Fields of the "Add diagnosis" and "Add genetic variant" forms.
#[derive(Default)]
struct DefForm {
    c_label: String,
    c_code: String,
    c_onto: String,
    c_age: String,
    v_gene: String,
    v_c: String,
    v_p: String,
    v_tx: String,
    v_id: String,
    v_class: usize,
    v_zyg: usize,
    /// Also record the new item for the selected person.
    assign: bool,
}

impl App {
    fn new(ctx: &egui::Context) -> App {
        ctx.set_theme(egui::Theme::Light);
        ios::apply(ctx);
        App { zoom: 1.0, snap: true, grid: true, fit: true, show_code: false, defs: DefForm { assign: true, ..Default::default() }, ..Default::default() }
    }

    /// Collect finished file picks and saves, and pedigrees sent by the iNotes page.
    fn poll_host(&mut self, ctx: &egui::Context) {
        if let Some(picked) = self.open_job.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.open_job = None;
            match picked {
                Some(Ok((name, text))) => self.opened(name, text),
                Some(Err(e)) => self.status = e,
                None => {}
            }
        }
        if let Some(picked) = self.note_file_job.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.note_file_job = None;
            match picked {
                Some(Ok((_, text))) => self.note_text = text,
                Some(Err(e)) => self.note_error = e,
                None => {}
            }
        }
        if let Some(result) = self.save_job.as_ref().and_then(|(_, rx)| rx.try_recv().ok()) {
            let (sent, _) = self.save_job.take().unwrap();
            match result {
                Ok(done) => {
                    // Edits made while the request was running stay unsaved.
                    if self.current_text() == sent {
                        let sel = self.selected.clone();
                        self.set_source(sent);
                        self.selected = sel;
                        self.dirty = false;
                    }
                    self.status = done;
                }
                Err(e) => self.status = format!("save failed: {e}"),
            }
        }
        if let Some((name, code)) = host::take_opened() {
            self.path = name;
            self.save_job = None;
            self.load_text(code);
        }
        if host::take_save_request() && self.ped.is_some() {
            self.save(ctx);
        }
        if self.dirty != self.dirty_told {
            self.dirty_told = self.dirty;
            host::set_dirty(self.dirty);
        }
    }

    /// Parse `text`; on success it becomes the current pedigree. On failure nothing changes
    /// except `code_errors`.
    fn set_source(&mut self, text: String) -> bool {
        match pedcode::load(&text) {
            Ok((ped, warnings)) => {
                self.pos = layout::resolve(&ped);
                self.status = format!("{} individuals, {} saved positions", ped.individuals.len(), ped.positions.len());
                self.ped = Some(ped);
                self.diags = warnings;
                self.code = text.clone();
                self.src = text;
                self.code_edited = false;
                self.code_errors.clear();
                self.selected = None;
                true
            }
            Err(d) => {
                self.code_errors = d;
                false
            }
        }
    }

    /// Remember the current text so the next change can be undone. Returns false if
    /// nothing was stored (no pedigree, or no change since the last checkpoint).
    fn checkpoint(&mut self) -> bool {
        if self.ped.is_none() {
            return false;
        }
        let t = self.current_text();
        self.redo.clear();
        if self.undo.last() == Some(&t) {
            return false;
        }
        self.undo.push(t);
        if self.undo.len() > 200 {
            self.undo.remove(0);
        }
        true
    }

    fn restore(&mut self, text: String, what: &str) {
        let sel = self.selected.clone();
        if self.set_source(text) {
            self.selected = sel.filter(|s| self.ped.as_ref().is_some_and(|p| p.index(s).is_some()));
            self.draft = None;
            self.dirty = true;
            self.status = what.into();
        }
    }

    fn undo(&mut self) {
        let now = self.current_text();
        // Skip checkpoints identical to the present (a click that moved nothing).
        while let Some(t) = self.undo.pop() {
            if t != now {
                self.redo.push(now);
                self.restore(t, "undone");
                break;
            }
        }
    }

    fn redo(&mut self) {
        if let Some(t) = self.redo.pop() {
            let now = self.current_text();
            self.undo.push(now);
            self.restore(t, "redone");
        }
    }

    fn delete_selected(&mut self) {
        let Some(sel) = self.selected.clone() else { return };
        match edit::delete_individual(&self.current_text(), &sel) {
            Ok(text) => self.apply_text(text, None, format!("{sel} deleted")),
            Err(e) => self.status = e,
        }
    }

    fn zoom_by(&mut self, factor: f32) {
        let Some(rect) = self.canvas_rect else { return };
        let c = rect.center();
        let before = (c - rect.min - self.pan) / self.zoom;
        self.zoom = (self.zoom * factor).clamp(0.2, 5.0);
        self.pan = c - rect.min - before * self.zoom;
        self.fitted = None;
    }

    fn load(&mut self) {
        match std::fs::read_to_string(&self.path) {
            Err(e) => self.status = format!("{}: {}", self.path, e),
            Ok(src) => self.load_text(src),
        }
    }

    /// Show `src` as the saved state of the open file. Empty text = no pedigree.
    fn load_text(&mut self, src: String) {
        self.undo.clear();
        self.redo.clear();
        self.dirty = false;
        self.fit = true;
        self.draft = None;
        (self.detail_open, self.detail_edit) = (false, false);
        if src.trim().is_empty() {
            (self.ped, self.selected) = (None, None);
            (self.src, self.code, self.status) = (String::new(), String::new(), String::new());
            self.diags.clear();
            self.code_errors.clear();
        } else if !self.set_source(src.clone()) {
            (self.ped, self.selected) = (None, None);
            self.code = src;
            self.diags = self.code_errors.clone();
            self.status = format!("{} errors", self.diags.len());
        }
    }

    /// The PedCode text as it stands now: the source, plus `pos` lines if anything was moved.
    fn current_text(&self) -> String {
        match &self.ped {
            Some(ped) if self.pos != layout::resolve(ped) => {
                let list: Vec<(String, Pos)> = ped.individuals.iter().map(|i| (i.id.clone(), self.pos[&i.id])).collect();
                parse::write_positions(&self.src, &list)
            }
            _ => self.src.clone(),
        }
    }

    fn write_to(&mut self, path: String) {
        let out = self.current_text();
        match std::fs::write(&path, &out) {
            Ok(()) => {
                self.set_source(out);
                self.status = format!("saved {}", path);
                self.path = path;
                self.dirty = false;
            }
            Err(e) => self.status = format!("save failed: {}", e),
        }
    }

    /// Desktop: write the open file. Browser: save to the patient's record in iNotes.
    fn save(&mut self, ctx: &egui::Context) {
        if host::WEB {
            if self.save_job.is_none() {
                let text = self.current_text();
                self.save_job = Some((text.clone(), host::save_record(&text, ctx)));
                self.status = "saving...".into();
            }
        } else if self.path.is_empty() {
            self.export_code();
        } else {
            self.write_to(self.path.clone());
        }
    }

    /// File name without folders, or `default` when nothing is open.
    fn file_name(&self, default: &str) -> String {
        std::path::Path::new(&self.path).file_name().map_or(default.into(), |n| n.to_string_lossy().into_owned())
    }

    fn file_stem(&self) -> String {
        std::path::Path::new(&self.path).file_stem().map_or("pedigree".into(), |n| n.to_string_lossy().into_owned())
    }

    /// Status line after `host::save_file`.
    fn wrote(&mut self, what: &str, result: Result<Option<String>, String>) {
        match result {
            Ok(Some(to)) => self.status = format!("wrote {what}{to}"),
            Ok(None) => {}
            Err(e) => self.status = format!("export failed: {e}"),
        }
    }

    /// Ask where to save the PedCode text. In the browser this is a download and the
    /// patient's record is not changed.
    #[cfg(target_arch = "wasm32")]
    fn export_code(&mut self) {
        let result = host::save_file("PedCode", &["pedc"], &self.file_name("pedigree.pedc"), self.current_text().as_bytes());
        self.wrote("", result);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn export_code(&mut self) {
        let name = self.file_name("pedigree.pedc");
        if let Some(p) = rfd::FileDialog::new().add_filter("PedCode", &["pedc"]).set_file_name(name).save_file() {
            self.write_to(p.to_string_lossy().into_owned());
        }
    }

    /// Open a PedCode file, or convert a PED or FHIR file (first family) into PedCode.
    fn import_code(&mut self, ctx: &egui::Context) {
        self.open_job = Some(host::pick_file("PedCode, PED or FHIR", &["pedc", "ped", "json", "txt"], ctx));
    }

    /// A file picked by `import_code`: `name` is its path (desktop) or file name (browser).
    fn opened(&mut self, name: String, text: String) {
        let p = std::path::Path::new(&name);
        let fhir = p.extension().is_some_and(|e| e == "json");
        if fhir || p.extension().is_some_and(|e| e == "ped") {
            let kind = if fhir { "FHIR" } else { "PED" };
            let fams = if fhir { pedcode::fhir_import::from_fhir(&text) } else { pedcode::import::from_ped(&text) };
            match fams {
                Ok(mut fams) => {
                    let n = fams.len();
                    let first = fams.remove(0);
                    if self.set_source(first.text) {
                        self.undo.clear();
                        self.redo.clear();
                        if !host::WEB {
                            self.path = p.with_extension("pedc").to_string_lossy().into_owned();
                        }
                        host::new_family();
                        self.dirty = true;
                        self.fit = true;
                        self.status = format!("imported family {} from {kind} ({} in file); not saved yet. {}", first.family, n, first.warnings.join("; "));
                    }
                }
                Err(e) => self.status = format!("{kind} import failed: {}", e.join("; ")),
            }
        } else if host::WEB {
            // The file replaces the drawing but not the patient's record until Save.
            let stored = self.checkpoint();
            if self.set_source(text) {
                host::new_family();
                self.dirty = true;
                self.fit = true;
                self.status.push_str("; opened from a file, not saved to the record yet");
            } else {
                if stored {
                    self.undo.pop();
                }
                self.status = format!("{name}: {}", self.code_errors.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("; "));
            }
        } else {
            self.path = name;
            self.load_text(text);
        }
    }

    /// Replace the pedigree with the text in the code panel.
    fn apply_code(&mut self) {
        let stored = self.checkpoint();
        if self.set_source(self.code.clone()) {
            self.dirty = true;
            self.fit = true;
            self.status.push_str("; code applied, not saved yet");
        } else if stored {
            self.undo.pop();
        }
    }

    fn code_panel(&mut self, ui: &mut egui::Ui) {
        egui::Sides::new().show(
            ui,
            |ui| ui.heading("PedCode"),
            |ui| {
                if ui.add(ios::plain("Clear")).on_hover_text("Empty the box, then paste code and press Apply").clicked() {
                    self.code.clear();
                    self.code_edited = true;
                }
                if ui.add(ios::plain("Copy")).clicked() {
                    ui.ctx().copy_text(self.code.clone());
                    self.status = "code copied to the clipboard".into();
                }
            },
        );
        if ios::primary(ui, "Apply Code", self.code_edited).on_hover_text("Redraw the pedigree from this text").clicked() {
            self.apply_code();
        }
        for d in &self.code_errors {
            ui.colored_label(ios::RED, d.to_string());
        }
        egui::ScrollArea::both().show(ui, |ui| {
            let edit = egui::TextEdit::multiline(&mut self.code).code_editor().background_color(ios::CARD).desired_width(f32::INFINITY).desired_rows(40);
            if ui.add(edit).changed() {
                self.code_edited = true;
            }
        });
    }

    fn export_svg(&mut self) {
        let Some(ped) = &self.ped else { return };
        let svg = export::svg(&scene::build(ped, &self.pos));
        if host::WEB {
            let result = host::save_file("SVG", &["svg"], &format!("{}.svg", self.file_stem()), svg.as_bytes());
            self.wrote("", result);
            return;
        }
        let out = std::path::Path::new(&self.path).with_extension("svg");
        self.status = match std::fs::write(&out, svg) {
            Ok(()) => format!("wrote {}", out.display()),
            Err(e) => format!("export failed: {}", e),
        };
    }

    fn export_pdf(&mut self) {
        let Some(ped) = &self.ped else { return };
        let pdf = export::pdf(&scene::build(ped, &self.pos));
        let result = host::save_file("PDF", &["pdf"], &format!("{}.pdf", self.file_stem()), &pdf);
        self.wrote("", result);
    }

    fn export_fhir(&mut self) {
        let Some(ped) = &self.ped else { return };
        let bundle = match pedcode::fhir::export(ped) {
            Ok(b) => b,
            Err(e) => {
                self.status = format!("FHIR export failed: {e}");
                return;
            }
        };
        let result = host::save_file("FHIR JSON", &["json"], &format!("{}.fhir.json", self.file_stem()), (bundle + "\n").as_bytes());
        self.wrote("FHIR R4 bundle ", result);
    }

    /// Change one person through a closure and apply it as an undoable edit.
    fn update_person(&mut self, id: &str, change: impl FnOnce(&mut Individual), done: String) {
        let Some(mut p) = self.ped.as_ref().and_then(|ped| ped.index(id).map(|n| ped.individuals[n].clone())) else { return };
        change(&mut p);
        match edit::replace_individual(&self.current_text(), &p) {
            Ok(text) => {
                self.apply_text(text, Some(id.to_string()), done);
                self.draft = None;
            }
            Err(e) => self.status = e,
        }
    }

    /// Carry out a choice from the right-click menu.
    fn run(&mut self, act: Act) {
        let target = self.menu_target.clone();
        let id = target.clone().unwrap_or_default();
        match act {
            Act::Details { edit, defs } => {
                self.selected = target;
                self.detail_open = true;
                self.detail_edit = edit;
                self.detail_defs = defs;
            }
            Act::Delete => {
                self.selected = target;
                self.delete_selected();
            }
            Act::Add(rel, gender) => match edit::add_relative(&self.current_text(), target.as_deref(), &rel, gender, None) {
                Ok(a) => {
                    let done = format!("added {}; double-click to fill in details", a.ids.join(", "));
                    self.apply_text(a.text, a.ids.first().cloned(), done);
                }
                Err(e) => self.status = e,
            },
            Act::ToggleDx(code) => self.update_person(
                &id,
                |p| match p.diagnoses.iter().position(|d| d.condition == code) {
                    Some(n) => drop(p.diagnoses.remove(n)),
                    None => p.diagnoses.push(Diagnosis { condition: code.clone(), age: None }),
                },
                format!("{id}: {code} changed; double-click to add the age at diagnosis"),
            ),
            Act::SetVar(variant, zygosity) => self.update_person(
                &id,
                |p| {
                    p.genotypes.retain(|g| g.variant != variant);
                    p.genotypes.extend(zygosity.map(|z| Genotype { variant: variant.clone(), zygosity: z }));
                },
                format!("{id}: result for {variant} changed"),
            ),
            Act::Deceased => self.update_person(&id, |p| p.deceased = !p.deceased, format!("{id}: deceased changed")),
            Act::Proband => {
                // Only one proband: clear the mark on anyone else first.
                let Some(ped) = &self.ped else { return };
                let mut text = self.current_text();
                for other in ped.individuals.iter().filter(|i| i.proband && i.id != id) {
                    let mut o = other.clone();
                    o.proband = false;
                    text = edit::replace_individual(&text, &o).unwrap_or(text);
                }
                let Some(mut p) = ped.index(&id).map(|n| ped.individuals[n].clone()) else { return };
                p.proband = !p.proband;
                match edit::replace_individual(&text, &p) {
                    Ok(text) => {
                        self.apply_text(text, Some(id.clone()), format!("{id}: proband changed"));
                        self.draft = None;
                    }
                    Err(e) => self.status = e,
                }
            }
            Act::Fit => self.fit = true,
            Act::Reset => {
                if let Some(ped) = &self.ped {
                    let suggested = layout::suggest(ped);
                    self.checkpoint();
                    self.pos = suggested;
                    self.dirty = true;
                }
            }
        }
    }

    /// Popup opened by double-clicking a symbol: all saved details, with an Edit button.
    fn detail_window(&mut self, ui: &mut egui::Ui) {
        let saved = self.ped.as_ref().and_then(|ped| self.selected.as_ref().and_then(|s| ped.index(s)).map(|n| ped.individuals[n].clone()));
        let (true, Some(ind)) = (self.detail_open, saved) else {
            self.detail_open = false;
            return;
        };
        let mut open = true;
        let mut delete = false;
        let editing = self.detail_edit;
        let left = if editing { "Details" } else { "Edit" };
        let toggled = ios::sheet(ui.ctx(), "details", &ind.id, Some(left), &mut open, 400.0, |ui| {
            if editing {
                egui::ScrollArea::vertical().max_height(ios::room(ui, 600.0, 150.0)).show(ui, |ui| {
                    self.edit_form(ui);
                    egui::CollapsingHeader::new("New diagnosis or genetic variant").open(self.detail_defs.then_some(true)).show(ui, |ui| self.defs_form(ui));
                    egui::CollapsingHeader::new("Add a relative").show(ui, |ui| self.add_form(ui));
                });
                self.detail_defs = false;
            } else {
                egui::ScrollArea::vertical().max_height(ios::room(ui, 600.0, 150.0)).show(ui, |ui| {
                    details(ui, self.ped.as_ref().unwrap(), &ind, self.pos.get(&ind.id));
                    delete = ios::destructive(ui, "Delete Person").clicked();
                });
            }
        });
        if toggled {
            self.detail_edit = !editing;
        }
        if delete {
            self.delete_selected();
            open = false;
        }
        if !open {
            (self.detail_open, self.detail_edit, self.detail_defs) = (false, false, false);
        }
    }

    fn canvas(&mut self, ui: &mut egui::Ui) {
        let (resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        let rect = resp.rect;
        self.canvas_rect = Some(rect);
        painter.rect_filled(rect, 0.0, Color32::WHITE);
        if self.ped.is_none() {
            self.empty_state(ui, rect);
            return;
        }
        let ped = self.ped.as_ref().unwrap();

        if self.fit || self.fitted.is_some_and(|s| s != rect.size()) {
            self.fitted = Some(rect.size());
            let b = scene::build(ped, &self.pos).bounds;
            let (w, h) = ((b[2] - b[0]) as f32 + 60.0, (b[3] - b[1]) as f32 + 60.0);
            self.zoom = (rect.width() / w).min(rect.height() / h).clamp(0.2, 2.0);
            self.pan = Vec2::new(30.0 - b[0] as f32, 30.0 - b[1] as f32) * self.zoom;
            self.fit = false;
        }
        if let Some(mouse) = resp.hover_pos() {
            let (z, scroll) = ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta));
            if z != 1.0 || scroll != Vec2::ZERO {
                self.fitted = None;
            }
            if z != 1.0 {
                let before = (mouse - rect.min - self.pan) / self.zoom;
                self.zoom = (self.zoom * z).clamp(0.2, 5.0);
                self.pan = mouse - rect.min - before * self.zoom;
            }
            self.pan += scroll;
        }
        let (zoom, origin) = (self.zoom, rect.min + self.pan);
        let to_screen = |q: [f64; 2]| origin + Vec2::new(q[0] as f32, q[1] as f32) * zoom;
        let hit = |at: Pos2| {
            let reach = (R as f32 * zoom * 1.3).max(20.0);
            self.pos
                .iter()
                .map(|(id, p)| (to_screen(scene::to_px(*p)).distance(at), id))
                .filter(|(d, _)| *d < reach)
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, id)| id.clone())
        };

        if resp.drag_started() {
            self.drag = resp.interact_pointer_pos().and_then(&hit);
            if self.drag.is_some() {
                // Checkpoint before the move so it can be undone.
                let t = self.current_text();
                self.undo.push(t);
                self.redo.clear();
                self.selected = self.drag.clone();
            }
        }
        if resp.clicked() {
            self.selected = resp.interact_pointer_pos().and_then(&hit);
        }
        if resp.double_clicked() {
            if let Some(id) = resp.interact_pointer_pos().and_then(&hit) {
                self.selected = Some(id);
                (self.detail_open, self.detail_edit) = (true, false);
            }
        }
        if resp.secondary_clicked() {
            self.menu_target = resp.interact_pointer_pos().and_then(&hit);
            if self.menu_target.is_some() {
                self.selected = self.menu_target.clone();
            }
        }
        let mut act: Option<Act> = None;
        let person = self.menu_target.as_ref().and_then(|t| ped.index(t)).map(|n| &ped.individuals[n]);
        resp.context_menu(|ui| {
            let mut pick = |ui: &mut egui::Ui, label: &str, a: Act| {
                if ui.button(label).clicked() {
                    act = Some(a);
                    ui.close();
                }
            };
            let Some(p) = person else {
                pick(ui, "Add unrelated person", Act::Add(Relation::Unrelated, Gender::Woman));
                pick(ui, "Fit view", Act::Fit);
                pick(ui, "Reset to suggested layout", Act::Reset);
                return;
            };
            ui.strong(&p.id);
            pick(ui, "View details", Act::Details { edit: false, defs: false });
            pick(ui, "Edit...", Act::Details { edit: true, defs: false });
            ui.separator();
            ui.menu_button("Add relative", |ui| {
                let partner = ped.unions.iter().find_map(|u| if u.a == p.id { u.b.clone() } else if u.b.as_ref() == Some(&p.id) { Some(u.a.clone()) } else { None });
                let child = || Relation::Child { other: partner.clone() };
                pick(ui, "Son", Act::Add(child(), Gender::Man));
                pick(ui, "Daughter", Act::Add(child(), Gender::Woman));
                ui.separator();
                pick(ui, "Brother", Act::Add(Relation::Sibling, Gender::Man));
                pick(ui, "Sister", Act::Add(Relation::Sibling, Gender::Woman));
                ui.separator();
                pick(ui, "Partner", Act::Add(Relation::Partner, if p.gender == Gender::Woman { Gender::Man } else { Gender::Woman }));
                pick(ui, "Both parents", Act::Add(Relation::Parents, Gender::Unknown));
            });
            ui.menu_button("Cancer / diagnosis", |ui| {
                for c in &ped.conditions {
                    let has = p.diagnoses.iter().any(|d| d.condition == c.code);
                    pick(ui, &format!("{} {}", if has { "Remove" } else { "Add" }, c.label), Act::ToggleDx(c.code.clone()));
                }
                if !ped.conditions.is_empty() {
                    ui.separator();
                }
                pick(ui, "New cancer / diagnosis...", Act::Details { edit: true, defs: true });
            });
            ui.menu_button("Mutation / variant", |ui| {
                for v in &ped.variants {
                    ui.menu_button(format!("{} {} [{:?}]", v.gene, v.hgvs_c, v.class), |ui| {
                        for (z, label) in [(Zygosity::Het, "Heterozygous"), (Zygosity::Hom, "Homozygous"), (Zygosity::Hemi, "Hemizygous"), (Zygosity::Neg, "Tested negative"), (Zygosity::Obligate, "Obligate carrier")] {
                            let now = p.genotypes.iter().any(|g| g.variant == v.id && g.zygosity == z);
                            pick(ui, &format!("{}{label}", if now { "(current) " } else { "" }), Act::SetVar(v.id.clone(), Some(z)));
                        }
                        if p.genotypes.iter().any(|g| g.variant == v.id) {
                            pick(ui, "Remove result", Act::SetVar(v.id.clone(), None));
                        }
                    });
                }
                if !ped.variants.is_empty() {
                    ui.separator();
                }
                pick(ui, "New mutation / variant...", Act::Details { edit: true, defs: true });
            });
            ui.separator();
            pick(ui, if p.proband { "Unmark as proband" } else { "Mark as proband" }, Act::Proband);
            pick(ui, if p.deceased { "Mark as alive" } else { "Mark as deceased" }, Act::Deceased);
            ui.separator();
            if ui.button(RichText::new("Delete").color(ios::RED)).clicked() {
                act = Some(Act::Delete);
                ui.close();
            }
        });
        if resp.dragged() {
            self.fitted = None;
            match (&self.drag, resp.interact_pointer_pos()) {
                (Some(id), Some(at)) => {
                    let q = (at - origin) / zoom;
                    let mut p = scene::from_px([q.x as f64, q.y as f64]);
                    // Shift = free placement; otherwise snap to half slots and half generations.
                    if self.snap && !ui.input(|i| i.modifiers.shift) {
                        p = Pos { x: (p.x * 2.0).round() / 2.0, y: (p.y * 2.0).round() / 2.0 };
                    }
                    if self.pos.get(id) != Some(&p) {
                        self.pos.insert(id.clone(), p);
                        self.dirty = true;
                    }
                }
                _ => self.pan += resp.drag_delta(),
            }
        }
        if resp.drag_stopped() {
            self.drag = None;
        }

        let origin = rect.min + self.pan;
        let to_screen = |q: [f64; 2]| origin + Vec2::new(q[0] as f32, q[1] as f32) * zoom;
        let painter = painter.with_clip_rect(rect);
        let ink = Stroke::new((1.5 * zoom).max(1.0), Color32::BLACK);

        if self.grid {
            let faint = Stroke::new(1.0, Color32::from_gray(225));
            let label = Color32::from_gray(140);
            let x0 = ((rect.min.x - origin.x) / zoom / SX as f32).floor() as i32;
            let x1 = ((rect.max.x - origin.x) / zoom / SX as f32).ceil() as i32;
            for x in x0..=x1 {
                let sx = origin.x + x as f32 * SX as f32 * zoom;
                painter.line_segment([Pos2::new(sx, rect.min.y), Pos2::new(sx, rect.max.y)], faint);
                painter.text(Pos2::new(sx + 3.0, rect.min.y + 3.0), Align2::LEFT_TOP, format!("x {}", x), FontId::proportional(11.0), label);
            }
            let y0 = ((rect.min.y - origin.y) / zoom / SY as f32).floor() as i32;
            let y1 = ((rect.max.y - origin.y) / zoom / SY as f32).ceil() as i32;
            for y in y0..=y1 {
                let sy = origin.y + y as f32 * SY as f32 * zoom;
                painter.line_segment([Pos2::new(rect.min.x, sy), Pos2::new(rect.max.x, sy)], faint);
                painter.text(Pos2::new(rect.min.x + 3.0, sy + 3.0), Align2::LEFT_TOP, format!("y {}", y + 1), FontId::proportional(11.0), label);
            }
        }

        let sc = scene::build(ped, &self.pos);
        for prim in &sc.prims {
            match prim {
                Prim::Line { a, b, dash } => {
                    let pts = [to_screen(*a), to_screen(*b)];
                    if *dash {
                        painter.extend(Shape::dashed_line(&pts, ink, 5.0 * zoom, 4.0 * zoom));
                    } else {
                        painter.line_segment(pts, ink);
                    }
                }
                Prim::Poly { pts, fill, stroke } => {
                    let pts: Vec<Pos2> = pts.iter().map(|q| to_screen(*q)).collect();
                    if let Some(c) = fill {
                        painter.add(Shape::convex_polygon(pts.clone(), Color32::from_rgb(c[0], c[1], c[2]), Stroke::NONE));
                    }
                    if *stroke {
                        painter.add(Shape::closed_line(pts, ink));
                    }
                }
                Prim::Circle { c, r } => {
                    painter.circle_stroke(to_screen(*c), *r as f32 * zoom, ink);
                }
                Prim::Text { p, s, size, anchor, bold } => {
                    let align = if *anchor == Anchor::Middle { Align2::CENTER_BOTTOM } else { Align2::LEFT_BOTTOM };
                    let at = to_screen([p[0], p[1] + size * 0.25]);
                    let color = if *bold { Color32::BLACK } else { Color32::from_gray(40) };
                    painter.text(at, align, s, FontId::proportional(*size as f32 * zoom), color);
                }
            }
        }
        if let Some(p) = self.selected.as_ref().and_then(|id| self.pos.get(id)) {
            let ring = Stroke::new(2.0, ios::TINT);
            painter.circle_stroke(to_screen(scene::to_px(*p)), R as f32 * zoom * 1.6, ring);
        }
        if let Some(a) = act {
            self.run(a);
        }
        self.zoom_bar(ui, rect);
    }

    /// Floating capsule at the bottom of the drawing: zoom, fit, snap, axes, reset layout.
    fn zoom_bar(&mut self, ui: &mut egui::Ui, canvas: egui::Rect) {
        let at = egui::pos2(canvas.center().x - self.bar_w / 2.0, canvas.bottom() - 60.0);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(at, Vec2::new(canvas.width(), 44.0))));
        let shadow = egui::Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(36) };
        let frame = egui::Frame::new().fill(ios::CARD).corner_radius(22).stroke(Stroke::new(1.0, ios::SEPARATOR)).shadow(shadow).inner_margin(egui::Margin::symmetric(10, 6));
        let shown = frame.show(&mut child, |ui| {
            ui.horizontal(|ui| {
                ios::bar_style(ui);
                if ui.add(ios::plain("\u{2212}")).on_hover_text("Zoom out").clicked() {
                    self.zoom_by(1.0 / 1.25);
                }
                ui.add_sized([44.0, 20.0], egui::Label::new(format!("{:.0}%", self.zoom * 100.0)));
                if ui.add(ios::plain("+")).on_hover_text("Zoom in").clicked() {
                    self.zoom_by(1.25);
                }
                ui.separator();
                if ui.add(ios::plain("Fit")).clicked() {
                    self.fit = true;
                }
                // On a narrow window these three are in the Menu instead.
                if !self.compact {
                    ui.toggle_value(&mut self.snap, "Snap").on_hover_text("Snap dragged symbols to half slots (hold Shift to place freely)");
                    ui.toggle_value(&mut self.grid, "Axes").on_hover_text("Show the slot and generation grid");
                    ui.separator();
                    if ui.add(ios::plain("Reset Layout")).on_hover_text("Move everyone back to the suggested positions (can be undone)").clicked() {
                        self.run(Act::Reset);
                    }
                }
            });
        });
        self.bar_w = shown.response.rect.width();
    }

    /// Shown in place of the drawing when no pedigree is loaded.
    fn empty_state(&mut self, ui: &mut egui::Ui, canvas: egui::Rect) {
        let area = egui::Rect::from_center_size(canvas.center(), Vec2::new(340.0_f32.min(canvas.width() - 24.0), 360.0));
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(egui::Layout::top_down(egui::Align::Center)));
        ui.label(ios::bold("No Pedigree", 22.0));
        ui.label(RichText::new("Start a new family, open a PedCode, PED or FHIR file, or convert a clinic note or a picture of a pedigree.").color(ios::SECONDARY));
        ui.add_space(8.0);
        if ios::primary(&mut ui, "New Pedigree", true).on_hover_text("Start with one person, then add relatives").clicked() && self.set_source(edit::new_pedigree(Gender::Woman)) {
            self.dirty = true;
            self.fit = true;
            self.selected = Some("I-1".into());
        }
        if ui.add(ios::plain("Open...")).clicked() {
            self.import_code(ui.ctx());
        }
        if ui.add(ios::plain("Import Clinic Note...")).clicked() {
            (self.note_open, self.note_image) = (true, false);
        }
        if ui.add(ios::plain("Import Pedigree Image...")).clicked() {
            (self.note_open, self.note_image) = (true, true);
        }
        for d in &self.diags {
            ui.colored_label(ios::RED, d.to_string());
        }
    }

    /// Replace the text after an edit made in the side panel.
    fn apply_text(&mut self, text: String, select: Option<String>, done: String) {
        let stored = self.checkpoint();
        if !self.set_source(text) {
            if stored {
                self.undo.pop();
            }
            self.status = format!("edit rejected: {}", self.code_errors.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("; "));
            return;
        }
        self.dirty = true;
        self.fit = true;
        self.selected = select;
        self.draft = None;
        self.status = format!("{done}; not saved yet");
    }

    fn side(&mut self, ui: &mut egui::Ui) {
        if self.ped.is_none() {
            ios::footnote(ui, "Open or start a pedigree to edit it here.");
            return;
        }
        let checks = if self.diags.is_empty() { "Checks".to_string() } else { format!("Checks ({})", self.diags.len()) };
        ios::segmented(ui, &mut self.tab, &[(0, "Person"), (1, "Relatives"), (2, "Definitions"), (3, &checks)]);
        egui::ScrollArea::vertical().show(ui, |ui| match self.tab {
            0..=2 if self.detail_open && self.detail_edit => ios::footnote(ui, "Editing in the details window."),
            0 => self.edit_form(ui),
            1 => self.add_form(ui),
            2 => self.defs_form(ui),
            _ => ios::section(ui, "Checks", |ui| {
                if self.diags.is_empty() {
                    ios::row(ui, "No warnings", |_| {});
                }
                for d in &self.diags {
                    ui.add_space(8.0);
                    ui.add(egui::Label::new(d.to_string()).wrap());
                    ui.add_space(8.0);
                }
            }),
        });
    }

    /// Form for the selected individual. Changes go into the text on "Apply changes".
    fn edit_form(&mut self, ui: &mut egui::Ui) {
        let ped = self.ped.as_ref().unwrap();
        let Some(sel) = self.selected.clone().filter(|id| ped.index(id).is_some()) else {
            ios::footnote(ui, "Click a symbol to select it. Drag it to move it.");
            self.draft = None;
            return;
        };
        if self.draft.as_ref().map(|d| &d.id) != Some(&sel) {
            self.draft = Some(ped.individuals[ped.index(&sel).unwrap()].clone());
        }
        let conditions: Vec<(String, String)> = ped.conditions.iter().map(|c| (c.code.clone(), c.label.clone())).collect();
        let variants: Vec<(String, String)> = ped.variants.iter().map(|v| (v.id.clone(), format!("{} {} [{:?}]", v.gene, v.hgvs_c, v.class))).collect();
        let mut d = self.draft.take().unwrap();

        ui.heading(&d.id);
        ios::section(ui, "Identity", |ui| {
            ios::row(ui, "Gender", |ui| combo(ui, "gender", &mut d.gender, &GENDERS));
            let kinds = [
                (Kind::Person, "person"),
                (Kind::Pregnancy, "pregnancy"),
                (Kind::Stillbirth, "stillbirth"),
                (Kind::Sab, "miscarriage (SAB)"),
                (Kind::Top, "termination (TOP)"),
                (Kind::Ectopic, "ectopic"),
            ];
            ios::row(ui, "Symbol", |ui| combo(ui, "kind", &mut d.kind, &kinds));
            ios::row(ui, "Carrier mark", |ui| combo(ui, "carrier", &mut d.carrier, &[(None, "none"), (Some(CarrierMark::Carrier), "carrier (dot)"), (Some(CarrierMark::Presymptomatic), "presymptomatic (line)")]));
            ios::row(ui, "Proband", |ui| drop(ios::toggle(ui, &mut d.proband, "Proband")));
            ios::row(ui, "Consultand", |ui| drop(ios::toggle(ui, &mut d.consultand, "Consultand")));
            ios::row(ui, "Documented (*)", |ui| drop(ios::toggle(ui, &mut d.documented, "Documented")));
        });
        ios::section(ui, "Life", |ui| {
            ios::row(ui, "Born", |ui| opt_text(ui, &mut d.born));
            ios::row(ui, "Current age", |ui| opt_text(ui, &mut d.age));
            ios::row(ui, "Gestational age", |ui| opt_text(ui, &mut d.ga));
            ios::row(ui, "Deceased", |ui| drop(ios::toggle(ui, &mut d.deceased, "Deceased")));
            ios::row(ui, "Died", |ui| opt_text(ui, &mut d.died));
            ios::row(ui, "Age at death", |ui| opt_text(ui, &mut d.age_at_death));
            ios::row(ui, "Cause of death", |ui| opt_text(ui, &mut d.cause));
        });
        if !conditions.is_empty() {
            ios::section(ui, "Diagnoses", |ui| {
                for (code, label) in &conditions {
                    ios::row(ui, label, |ui| {
                        let at = d.diagnoses.iter().position(|x| &x.condition == code);
                        let mut on = at.is_some();
                        if ios::toggle(ui, &mut on, label).changed() {
                            match at {
                                Some(n) => drop(d.diagnoses.remove(n)),
                                None => d.diagnoses.push(Diagnosis { condition: code.clone(), age: None }),
                            }
                        }
                        if let Some(dx) = d.diagnoses.iter_mut().find(|x| &x.condition == code) {
                            let mut s = dx.age.clone().unwrap_or_default();
                            if ui.add(egui::TextEdit::singleline(&mut s).desired_width(60.0).hint_text("age")).changed() {
                                dx.age = (!s.is_empty()).then_some(s);
                            }
                        }
                    });
                }
            });
            ios::footnote(ui, "Switch a diagnosis on, then type the age at diagnosis.");
        }
        if !variants.is_empty() {
            ios::section(ui, "Variants", |ui| {
                for (id, label) in &variants {
                    let at = d.genotypes.iter().position(|x| &x.variant == id);
                    let mut z = at.map(|n| d.genotypes[n].zygosity);
                    let options = [
                        (None, "not recorded"),
                        (Some(Zygosity::Het), "heterozygous"),
                        (Some(Zygosity::Hom), "homozygous"),
                        (Some(Zygosity::Hemi), "hemizygous"),
                        (Some(Zygosity::Neg), "tested negative"),
                        (Some(Zygosity::Obligate), "obligate carrier"),
                    ];
                    ios::row(ui, label, |ui| combo(ui, id, &mut z, &options));
                    match (at, z) {
                        (Some(n), Some(z)) => d.genotypes[n].zygosity = z,
                        (Some(n), None) => drop(d.genotypes.remove(n)),
                        (None, Some(z)) => d.genotypes.push(Genotype { variant: id.clone(), zygosity: z }),
                        (None, None) => {}
                    }
                }
            });
        }
        if conditions.is_empty() || variants.is_empty() {
            ios::footnote(ui, "Add a diagnosis or a variant under Definitions.");
        }
        ios::section(ui, "Annotation", |ui| {
            ios::row(ui, "Label", |ui| opt_text(ui, &mut d.label));
            ios::row(ui, "Note", |ui| opt_text(ui, &mut d.note));
            if let Some(before) = self.pos.get(&sel).copied() {
                let mut p = before;
                let mut started = false;
                ios::row(ui, "Position", |ui| {
                    let ry = ui.add(egui::DragValue::new(&mut p.y).speed(0.05).prefix("y "));
                    let rx = ui.add(egui::DragValue::new(&mut p.x).speed(0.05).prefix("x "));
                    started = rx.drag_started() || ry.drag_started() || rx.gained_focus() || ry.gained_focus();
                });
                if started {
                    self.checkpoint();
                }
                if p != before {
                    self.pos.insert(sel.clone(), p);
                    self.dirty = true;
                }
            }
        });
        ui.add_space(8.0);
        let apply = ios::primary(ui, "Apply Changes", true).clicked();
        let delete = ios::destructive(ui, "Delete Person").clicked();
        if delete {
            self.delete_selected();
        } else if apply {
            match edit::replace_individual(&self.current_text(), &d) {
                Ok(text) => self.apply_text(text, Some(sel.clone()), format!("{sel} updated")),
                Err(e) => self.status = e,
            }
        } else {
            self.draft = Some(d);
        }
    }

    /// The selected person as currently shown in the edit form (unsaved form changes included).
    fn selected_individual(&self) -> Option<Individual> {
        let ped = self.ped.as_ref()?;
        let sel = self.selected.as_ref()?;
        let n = ped.index(sel)?;
        Some(self.draft.clone().filter(|d| &d.id == sel).unwrap_or_else(|| ped.individuals[n].clone()))
    }

    /// Forms that declare a new condition or variant, and optionally record it for the
    /// selected person in the same step.
    fn defs_form(&mut self, ui: &mut egui::Ui) {
        let person = self.selected_individual();
        let who = person.as_ref().map(|p| p.id.clone());
        let field = |ui: &mut egui::Ui, label: &str, v: &mut String, hint: &'static str| {
            ios::row(ui, label, |ui| drop(ui.add(egui::TextEdit::singleline(v).desired_width(170.0).hint_text(hint))));
        };

        ios::section(ui, "New diagnosis", |ui| {
            field(ui, "Name", &mut self.defs.c_label, "Breast cancer");
            field(ui, "Code", &mut self.defs.c_code, "automatic");
            field(ui, "Ontology", &mut self.defs.c_onto, "icd10:C50");
            if let Some(w) = &who {
                field(ui, "Age at diagnosis", &mut self.defs.c_age, "44y");
                ios::row(ui, &format!("Record for {w}"), |ui| drop(ios::toggle(ui, &mut self.defs.assign, "Record for the selected person")));
            }
        });
        if ui.add_sized([ui.available_width(), 36.0], ios::plain("Add Diagnosis").frame_when_inactive(true)).clicked() {
            let d = &self.defs;
            let result = edit::add_condition(&self.current_text(), &d.c_code, &d.c_label, &d.c_onto).and_then(|(text, code)| match &person {
                Some(p) if d.assign => {
                    let mut p = p.clone();
                    let age = Some(d.c_age.trim().to_string()).filter(|a| !a.is_empty());
                    p.diagnoses.push(Diagnosis { condition: code.clone(), age });
                    Ok((edit::replace_individual(&text, &p)?, format!("diagnosis {code} added and recorded for {}", p.id)))
                }
                _ => Ok((text, format!("diagnosis {code} added"))),
            });
            match result {
                Ok((text, done)) => {
                    self.apply_text(text, who.clone(), done);
                    let d = &mut self.defs;
                    (d.c_label, d.c_code, d.c_onto, d.c_age) = Default::default();
                }
                Err(e) => self.status = e,
            }
        }

        ios::section(ui, "New genetic variant", |ui| {
            field(ui, "Gene", &mut self.defs.v_gene, "BRCA1");
            field(ui, "DNA change", &mut self.defs.v_c, "c.5266dupC");
            field(ui, "Protein change", &mut self.defs.v_p, "p.(Gln1756Profs*74)");
            field(ui, "Transcript", &mut self.defs.v_tx, "NM_007294.4");
            ios::row(ui, "Class", |ui| combo(ui, "class", &mut self.defs.v_class, &CLASSES));
            field(ui, "ID", &mut self.defs.v_id, "automatic");
            if let Some(w) = &who {
                ios::row(ui, "Result", |ui| combo(ui, "new_zyg", &mut self.defs.v_zyg, &[(0, "heterozygous"), (1, "homozygous"), (2, "hemizygous"), (3, "tested negative"), (4, "obligate carrier")]));
                ios::row(ui, &format!("Record for {w}"), |ui| drop(ios::toggle(ui, &mut self.defs.assign, "Record for the selected person")));
            }
        });
        if ui.add_sized([ui.available_width(), 36.0], ios::plain("Add Variant").frame_when_inactive(true)).clicked() {
            let d = &self.defs;
            let class = [Class::P, Class::LP, Class::VUS, Class::LB, Class::B][d.v_class];
            let zyg = [Zygosity::Het, Zygosity::Hom, Zygosity::Hemi, Zygosity::Neg, Zygosity::Obligate][d.v_zyg];
            let result = edit::add_variant(&self.current_text(), &d.v_id, &d.v_gene, &d.v_c, &d.v_p, &d.v_tx, class).and_then(|(text, id)| match &person {
                Some(p) if d.assign => {
                    let mut p = p.clone();
                    p.genotypes.push(Genotype { variant: id.clone(), zygosity: zyg });
                    Ok((edit::replace_individual(&text, &p)?, format!("variant {id} added and recorded for {}", p.id)))
                }
                _ => Ok((text, format!("variant {id} added"))),
            });
            match result {
                Ok((text, done)) => {
                    self.apply_text(text, who.clone(), done);
                    let d = &mut self.defs;
                    (d.v_gene, d.v_c, d.v_p, d.v_tx, d.v_id) = Default::default();
                }
                Err(e) => self.status = e,
            }
        }
        ios::footnote(ui, "Existing diagnoses and variants are switched on per person under Person.");
    }

    /// Send the pedigree for AI recommendations; the request runs off the UI thread.
    fn start_advice(&mut self, scope: pedcode_import::Scope, ctx: &egui::Context) {
        self.ai_scope = Some(scope);
        self.ai_text.clear();
        self.ai_error.clear();
        self.ai_open = true;
        self.ai_job = Some(host::advise(&self.note_cfg, self.current_text(), scope, ctx));
    }

    /// Window that shows AI recommendations for the proband or the family.
    fn advice_window(&mut self, ui: &mut egui::Ui) {
        if let Some(rx) = &self.ai_job {
            if let Ok(result) = rx.try_recv() {
                self.ai_job = None;
                match result {
                    Ok(t) => self.ai_text = t,
                    Err(e) => self.ai_error = e,
                }
            }
        }
        if !self.ai_open {
            return;
        }
        let who = if self.ai_scope == Some(pedcode_import::Scope::Family) { "family" } else { "proband" };
        let mut open = true;
        ios::sheet(ui.ctx(), "advice", &format!("AI Recommendations: {who}"), None, &mut open, 560.0, |ui| {
            egui::Frame::new().fill(Color32::from_rgb(255, 244, 214)).corner_radius(12).inner_margin(12.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(ios::bold(format!("Warning: {}", pedcode_import::AI_WARNING), 14.0).color(Color32::from_rgb(110, 60, 0)));
            });
            if host::WEB {
                ios::footnote(ui, "The pedigree code (no names) is sent to the iNotes AI service.");
            } else {
                let endpoint = if self.note_cfg.endpoint.is_empty() { "(endpoint not set)" } else { &self.note_cfg.endpoint };
                ios::footnote(ui, &format!("Model: {} at {endpoint}. The pedigree code (no names) is sent to this service.", self.note_cfg.deployment));
            }
            if self.ai_job.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Asking the model, usually under a minute...");
                });
            }
            if !self.ai_error.is_empty() {
                ui.colored_label(ios::RED, &self.ai_error);
            }
            if !self.ai_text.is_empty() {
                ios::section(ui, "", |ui| {
                    ui.add_space(10.0);
                    egui::ScrollArea::vertical().max_height(ios::room(ui, 440.0, 330.0)).show(ui, |ui| {
                        ui.add(egui::Label::new(&self.ai_text).wrap().selectable(true));
                    });
                    ui.add_space(10.0);
                });
                ui.horizontal(|ui| {
                    let full = format!("*** {} ***\n\n{}\n", pedcode_import::AI_WARNING, self.ai_text);
                    if ui.add(ios::plain("Copy")).clicked() {
                        ui.ctx().copy_text(full.clone());
                    }
                    if ui.add(ios::plain("Save as Text...")).clicked() {
                        match host::save_file("Text", &["txt"], &format!("ai_recommendations_{who}.txt"), full.as_bytes()) {
                            Ok(Some(to)) => self.status = format!("wrote {to}"),
                            Ok(None) => {}
                            Err(e) => self.status = format!("save failed: {e}"),
                        }
                    }
                });
                ios::footnote(ui, "Copied and saved text starts with the warning.");
            }
        });
        self.ai_open = open;
    }

    /// Send the note for conversion. The request takes a while, so it runs off the UI thread.
    fn start_note(&mut self, ctx: &egui::Context) {
        self.note_error.clear();
        self.note_from_image = false;
        self.note_job = Some(host::convert_note(&self.note_cfg, self.note_text.clone(), ctx));
    }

    /// Ask for a picture of a pedigree (or use `path`) and convert it.
    fn start_image(&mut self, path: Option<String>, ctx: &egui::Context) {
        self.note_error.clear();
        self.note_from_image = true;
        self.note_job = Some(host::convert_image(&self.note_cfg, path, ctx));
    }

    /// Window that turns a pasted clinic note, or a picture of a pedigree, into a pedigree
    /// using the Azure OpenAI importer.
    fn note_window(&mut self, ui: &mut egui::Ui) {
        // Collect a finished conversion.
        if let Some(rx) = &self.note_job {
            if let Ok(result) = rx.try_recv() {
                self.note_job = None;
                match result {
                    Ok(c) => {
                        let what = if self.note_from_image { "image" } else { "note" };
                        let done = format!(
                            "{what} converted: {} people ({} implied, {} marked unclear), {} correction rounds",
                            c.individuals, c.implied, c.unclear, c.correction_rounds
                        );
                        let head = if self.note_from_image {
                            "# Imported from a pedigree image by a language model. Review against the image before use.\n"
                        } else {
                            "# Imported from a clinic note by a language model. Review against the note before use.\n"
                        };
                        self.apply_text(format!("{head}{}", c.text), None, done);
                        // A new family: never save it over the file that was open.
                        // (In the browser the page then saves it as a new pedigree of the patient.)
                        if !host::WEB {
                            self.path.clear();
                        }
                        host::new_family();
                        self.note_error.clear();
                        self.note_open = false;
                    }
                    // Empty = the file dialog was cancelled.
                    Err(e) => self.note_error = e,
                }
            }
        }
        if !self.note_open {
            return;
        }
        let mut open = true;
        let title = if self.note_image { "Import Pedigree Image" } else { "Import Clinic Note" };
        ios::sheet(ui.ctx(), "note", title, None, &mut open, 520.0, |ui| {
            let running = self.note_job.is_some();
            ui.add_enabled_ui(!running, |ui| ios::segmented(ui, &mut self.note_image, &[(false, "Clinic Note"), (true, "Pedigree Image")]));
            ui.add_space(6.0);
            let service = if host::WEB { "the iNotes AI service" } else { "this service" };
            if !host::WEB {
                ios::section(ui, "Azure OpenAI service", |ui| {
                    ios::row(ui, "Endpoint", |ui| drop(ui.add(egui::TextEdit::singleline(&mut self.note_cfg.endpoint).desired_width(330.0).hint_text("https://<resource>.openai.azure.com"))));
                    ios::row(ui, "Model deployment", |ui| drop(ui.add(egui::TextEdit::singleline(&mut self.note_cfg.deployment).desired_width(160.0))));
                });
            }
            if self.note_image {
                ios::footnote(ui, &format!("Choose a photo, scan or screenshot of a drawn pedigree (PNG, JPEG or WebP). The picture is sent to {service} and converted to PedCode."));
                ios::footnote(ui, "The whole picture is sent as it is: crop out or cover names and hospital numbers written on it first.");
                if !self.note_error.is_empty() {
                    ui.colored_label(ios::RED, &self.note_error);
                }
                if running {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Reading the picture, usually under a minute...");
                    });
                }
                if ios::primary(ui, "Choose Image and Convert", !running).clicked() {
                    self.start_image(None, ui.ctx());
                }
                ios::footnote(ui, "The result replaces the pedigree on screen (Undo brings the old one back) and is not saved until you press Save. Faint, hand-drawn or crowded pictures are read less reliably. Check every person against the picture.");
                return;
            }
            ios::footnote(ui, &format!("The family history below is sent to {service} and converted to PedCode."));
            egui::ScrollArea::vertical().max_height(ios::room(ui, 300.0, 380.0)).show(ui, |ui| {
                ui.add(egui::TextEdit::multiline(&mut self.note_text).background_color(ios::CARD).desired_width(f32::INFINITY).desired_rows(12).hint_text("Mother breast cancer at 44, maternal aunt ovarian cancer at 43 ..."));
            });
            if !self.note_error.is_empty() {
                ui.colored_label(ios::RED, &self.note_error);
            }
            if running {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Converting, usually under a minute...");
                });
            }
            let ready = !running && !self.note_text.trim().is_empty();
            if ios::primary(ui, "Convert to Pedigree", ready).clicked() {
                self.start_note(ui.ctx());
            }
            if ui.add_enabled(!running, ios::plain("Load Text File...")).clicked() {
                self.note_file_job = Some(host::pick_file("Text", &["txt", "md"], ui.ctx()));
            }
            ios::footnote(ui, "The result replaces the pedigree on screen (Undo brings the old one back) and is not saved until you press Save. Names and hospital numbers are not copied into the code. Check the result against the note.");
        });
        self.note_open = open;
    }

    /// Form that adds a person related to the selected individual.
    fn add_form(&mut self, ui: &mut egui::Ui) {
        let ped = self.ped.as_ref().unwrap();
        let sel = self.selected.clone().filter(|id| ped.index(id).is_some());
        // Existing partners of the selected person; `None` is an existing or new unknown partner.
        let partners: Vec<String> = sel
            .iter()
            .flat_map(|s| ped.unions.iter().filter_map(move |u| if &u.a == s { u.b.clone() } else if u.b.as_ref() == Some(s) { Some(u.a.clone()) } else { None }))
            .collect();
        if self.add_for != sel {
            // New selection: default the other parent to the first existing partner.
            self.add_for = sel.clone();
            self.add_other = partners.first().cloned();
        }
        if sel.is_none() {
            self.add_rel = 4;
        }
        if self.add_rel == 0 && self.add_other.as_ref().is_some_and(|o| !partners.contains(o)) {
            self.add_other = None;
        }
        let header = sel.as_ref().map_or("Add a person".to_string(), |s| format!("Add a relative of {s}"));
        ios::section(ui, &header, |ui| {
            if sel.is_some() {
                ios::row(ui, "Relation", |ui| combo(ui, "rel", &mut self.add_rel, &[(0, "child"), (1, "partner"), (2, "sibling"), (3, "both parents"), (4, "unrelated person")]));
            }
            if self.add_rel == 0 {
                let mut options: Vec<(Option<String>, &str)> = partners.iter().map(|p| (Some(p.clone()), p.as_str())).collect();
                options.push((None, "unknown partner"));
                ios::row(ui, "Other parent", |ui| combo(ui, "other", &mut self.add_other, &options));
            }
            if self.add_rel != 3 {
                ios::row(ui, "Gender", |ui| combo(ui, "new_gender", &mut self.add_gender, &[(0, "woman"), (1, "man")]));
                ios::row(ui, "Born", |ui| drop(ui.add(egui::TextEdit::singleline(&mut self.add_born).desired_width(90.0).hint_text("1990"))));
            }
        });
        if sel.is_none() {
            ios::footnote(ui, "Nobody selected: adds an unrelated person.");
        }
        ui.add_space(8.0);
        if ios::primary(ui, "Add", true).clicked() {
            let rel = match self.add_rel {
                0 => Relation::Child { other: self.add_other.clone() },
                1 => Relation::Partner,
                2 => Relation::Sibling,
                3 => Relation::Parents,
                _ => Relation::Unrelated,
            };
            let born = Some(self.add_born.trim().to_string()).filter(|b| !b.is_empty());
            match edit::add_relative(&self.current_text(), sel.as_deref(), &rel, GENDERS[self.add_gender].0, born) {
                Ok(a) => {
                    let done = format!("added {}", a.ids.join(", "));
                    self.apply_text(a.text, a.ids.first().cloned(), done);
                    self.add_born.clear();
                }
                Err(e) => self.status = e,
            }
        }
        if ui.add_sized([ui.available_width(), 36.0], ios::plain("Renumber IDs").frame_when_inactive(true)).on_hover_text("Rename everyone I-1, I-2, II-1 ... left to right as drawn").clicked() {
            match edit::renumber(&self.current_text()) {
                Ok((text, map)) => {
                    let keep = self.selected.as_ref().and_then(|s| map.get(s).cloned());
                    self.apply_text(text, keep, "IDs renumbered".into());
                }
                Err(e) => self.status = e,
            }
        }
        ios::footnote(ui, "The new person is selected after adding, so Person can fill in the rest.");
    }
}

/// A command from the navigation bar. `Export`: 0 PedCode, 1 SVG, 2 PDF, 3 FHIR.
enum Cmd {
    Open,
    Reload,
    Note,
    Image,
    Save,
    Export(usize),
    Advise(pedcode_import::Scope),
    Undo,
    Redo,
    ResetLayout,
    /// Download the PedCode writing skill: as a zip for Claude, or as one text file for any AI.
    Skill { zip: bool },
}

/// The skill that teaches an AI assistant to write PedCode (see `skill/` at the workspace root).
/// After editing SKILL.md, rebuild the zip: `cd skill && zip -X -r pedcode-pedigree.zip pedcode-pedigree`.
const SKILL_MD: &[u8] = include_bytes!("../../../skill/pedcode-pedigree/SKILL.md");
const SKILL_ZIP: &[u8] = include_bytes!("../../../skill/pedcode-pedigree.zip");
const SKILL_HINT: &str = "Teaches an AI assistant to write PedCode\nfrom a family history. Remove names and\nhospital numbers before using an outside AI.";

/// A choice from the right-click menu.
enum Act {
    Details { edit: bool, defs: bool },
    Delete,
    Add(Relation, Gender),
    ToggleDx(String),
    SetVar(String, Option<Zygosity>),
    Proband,
    Deceased,
    Fit,
    Reset,
}

/// Read-only list of everything saved for one person.
fn details(ui: &mut egui::Ui, ped: &Pedigree, i: &Individual, pos: Option<&Pos>) {
    let lower = |v: &dyn std::fmt::Debug| format!("{v:?}").to_lowercase();
    let mut rows: Vec<(&str, String)> = vec![("ID", i.id.clone()), ("Gender", GENDERS.iter().find(|g| g.0 == i.gender).map_or("not recorded", |g| g.1).to_string())];
    let mut add = |k: &'static str, v: Option<String>| rows.extend(v.filter(|v| !v.is_empty()).map(|v| (k, v)));
    add("Sex at birth", i.sex.map(|s| format!("{s:?}")));
    add("Symbol", (i.kind != Kind::Person).then(|| lower(&i.kind)));
    add("Born", i.born.clone());
    add("Current age", i.age.clone());
    add("Status", i.deceased.then(|| "deceased".to_string()));
    add("Died", i.died.clone());
    add("Age at death", i.age_at_death.clone());
    add("Cause of death", i.cause.clone());
    add("Gestational age", i.ga.clone());
    let role: Vec<&str> = [(i.proband, "proband"), (i.consultand, "consultand"), (i.surrogate, "gestational carrier")].iter().filter(|r| r.0).map(|r| r.1).collect();
    add("Role", Some(role.join(", ")));
    for d in &i.diagnoses {
        let label = ped.condition(&d.condition).map_or(d.condition.clone(), |c| c.label.clone());
        add("Diagnosis", Some(format!("{label}{}", d.age.as_ref().map(|a| format!(", at {a}")).unwrap_or_default())));
    }
    for g in &i.genotypes {
        let Some(v) = ped.variant(&g.variant) else { continue };
        let result = match g.zygosity {
            Zygosity::Het => "heterozygous",
            Zygosity::Hom => "homozygous",
            Zygosity::Hemi => "hemizygous",
            Zygosity::Neg => "tested, not detected",
            Zygosity::Obligate => "obligate carrier (not tested)",
        };
        let name = format!("{} {} {}", v.gene, v.hgvs_c, v.hgvs_p.clone().unwrap_or_default());
        add("Variant", Some(format!("{}\n{} ({:?}); {result}", name.trim(), pedcode::scene::class_name(v.class), v.class)));
    }
    add("Carrier mark", i.carrier.map(|c| lower(&c)));
    add("Genetic evaluation", i.evaluation.as_ref().map(|e| format!("{e}{}", if i.documented { " (documented)" } else { "" })));
    add("Adopted", i.adopted.map(|a| lower(&a)));
    add("Donor", i.donor.clone());
    add("Stands for", i.count.as_ref().map(|c| format!("{c} individuals")));
    add("No children", i.no_children.map(|n| lower(&n)));
    // Relatives, from the unions.
    let mine: Vec<&pedcode::model::Union> = ped.unions.iter().filter(|u| u.a == i.id || u.b.as_ref() == Some(&i.id)).collect();
    let birth = ped.unions.iter().find(|u| u.children.contains(&i.id));
    add("Parents", birth.map(|u| format!("{}, {}", u.a, u.b.clone().unwrap_or_else(|| "unknown".into()))));
    add("Siblings", birth.map(|u| u.children.iter().filter(|c| **c != i.id).cloned().collect::<Vec<_>>().join(", ")));
    let partners: Vec<String> = mine.iter().map(|u| if u.a == i.id { u.b.clone().unwrap_or_else(|| "unknown".into()) } else { u.a.clone() }).collect();
    add("Partners", Some(partners.join(", ")));
    add("Children", Some(mine.iter().flat_map(|u| u.children.iter().cloned()).collect::<Vec<_>>().join(", ")));
    for t in ped.twins.iter().filter(|t| t.members.contains(&i.id)) {
        add("Twin of", Some(format!("{} ({})", t.members.iter().filter(|m| **m != i.id).cloned().collect::<Vec<_>>().join(", "), lower(&t.zygosity))));
    }
    add("Label", i.label.clone());
    add("Note", i.note.clone());
    add("Position", pos.map(|p| format!("x {}, y {}", pedcode::parse::fmt(p.x), pedcode::parse::fmt(p.y))));
    ios::section(ui, "", |ui| {
        ui.add_space(10.0);
        egui::Grid::new("details").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
            for (k, v) in rows {
                ui.label(RichText::new(k).color(ios::SECONDARY));
                ui.add(egui::Label::new(v).wrap());
                ui.end_row();
            }
        });
        ui.add_space(10.0);
    });
}

const CLASSES: [(usize, &str); 5] = [(0, "P: pathogenic"), (1, "LP: likely pathogenic"), (2, "VUS: uncertain significance"), (3, "LB: likely benign"), (4, "B: benign")];
/// Choices offered when editing. Files that carry another gender still open and draw.
const GENDERS: [(Gender, &str); 2] = [(Gender::Woman, "woman"), (Gender::Man, "man")];

/// Drop-down for a small fixed list of choices.
fn combo<T: PartialEq + Clone>(ui: &mut egui::Ui, id: &str, value: &mut T, options: &[(T, &str)]) {
    let shown = options.iter().find(|(v, _)| v == value).map_or("", |(_, l)| *l);
    egui::ComboBox::from_id_salt(id).selected_text(shown).show_ui(ui, |ui| {
        for (v, label) in options {
            ui.selectable_value(value, v.clone(), *label);
        }
    });
}

/// Menu entries that download the PedCode writing skill.
fn skill_items(ui: &mut egui::Ui, cmd: &std::cell::Cell<Option<Cmd>>) {
    for (label, zip) in [("Download Skill for Claude (.zip)", true), ("Download Skill for Other AI (.md)", false)] {
        if ui.button(label).clicked() {
            cmd.set(Some(Cmd::Skill { zip }));
            ui.close();
        }
    }
    ui.label(RichText::new(SKILL_HINT).size(12.0).color(ios::SECONDARY));
}

/// One-line text box for an optional value; empty means absent.
fn opt_text(ui: &mut egui::Ui, v: &mut Option<String>) {
    let mut s = v.clone().unwrap_or_default();
    if ui.add(egui::TextEdit::singleline(&mut s).desired_width(150.0)).changed() {
        *v = (!s.is_empty()).then_some(s);
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll_host(ui.ctx());
        // A phone held upright is narrow; held sideways it is short.
        let screen = ui.ctx().content_rect().size();
        self.compact = screen.x < 600.0 || screen.y < 480.0;
        if let Some(out) = self.shot.clone() {
            // Wait for a running note conversion before counting down to the screenshot.
            if self.note_job.is_none() && self.ai_job.is_none() {
                self.frames += 1;
            }
            ui.request_repaint();
            if self.frames == 10 {
                ui.ctx().request_screenshot(move |img| {
                    let mut data = format!("P6\n{} {}\n255\n", img.width(), img.height()).into_bytes();
                    data.extend(img.pixels().iter().flat_map(|c| [c.r(), c.g(), c.b()]));
                    let ok = std::fs::write(&out, data).is_ok();
                    std::process::exit(if ok { 0 } else { 1 });
                });
            }
        }
        // Shortcuts act on the drawing only when no text box has the keyboard.
        if ui.ctx().memory(|m| m.focused().is_none()) {
            let cmd = egui::Modifiers::COMMAND;
            let (redo, undo, del) = ui.input_mut(|i| {
                (
                    i.consume_key(cmd | egui::Modifiers::SHIFT, egui::Key::Z),
                    i.consume_key(cmd, egui::Key::Z),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Delete) || i.consume_key(egui::Modifiers::NONE, egui::Key::Backspace),
                )
            });
            if redo {
                self.redo();
            } else if undo {
                self.undo();
            } else if del {
                self.delete_selected();
            }
        }
        self.note_window(ui);
        self.advice_window(ui);
        self.detail_window(ui);
        let before = self.pos.clone();
        let ready = self.ped.is_some();
        let bar = egui::Frame::new().fill(ios::CARD).inner_margin(egui::Margin::symmetric(12, 8));
        // Both halves of the bar record the chosen command here; it runs once the bar is drawn.
        let cmd = std::cell::Cell::new(None);
        egui::Panel::top("bar").frame(bar).show(ui, |ui| {
            let (left, right) = egui::Sides::new().height(36.0).show(
                ui,
                |ui| {
                    ios::bar_style(ui);
                    if self.compact {
                        // One menu holds everything that does not fit on a narrow bar.
                        ui.menu_button("Menu", |ui| {
                            let pick = |ui: &mut egui::Ui, label: &str, on: bool, c: Cmd| {
                                if ui.add_enabled(on, egui::Button::new(label)).clicked() {
                                    cmd.set(Some(c));
                                    ui.close();
                                }
                            };
                            pick(ui, "Open...", true, Cmd::Open);
                            pick(ui, "Import Clinic Note...", true, Cmd::Note);
                            pick(ui, "Import Pedigree Image...", true, Cmd::Image);
                            if host::WEB {
                                pick(ui, "Save to Patient Record", ready && self.dirty && self.save_job.is_none(), Cmd::Save);
                            } else {
                                pick(ui, "Save", ready && self.dirty, Cmd::Save);
                            }
                            ui.separator();
                            for (n, label) in ["Export PedCode...", "Export SVG", "Export PDF...", "Export FHIR..."].into_iter().enumerate() {
                                pick(ui, label, ready, Cmd::Export(n));
                            }
                            ui.separator();
                            let ai = ready && self.ai_job.is_none();
                            pick(ui, "AI: Advice for the Proband", ai, Cmd::Advise(pedcode_import::Scope::Proband));
                            pick(ui, "AI: Advice for the Family", ai, Cmd::Advise(pedcode_import::Scope::Family));
                            ui.menu_button("AI: Download PedCode Skill", |ui| skill_items(ui, &cmd));
                            ui.separator();
                            ui.checkbox(&mut self.show_code, "Show PedCode Text");
                            ui.checkbox(&mut self.snap, "Snap to Grid");
                            ui.checkbox(&mut self.grid, "Show Axes");
                            pick(ui, "Reset Layout", ready, Cmd::ResetLayout);
                        });
                    } else {
                        ui.toggle_value(&mut self.show_code, "Code").on_hover_text("Show or hide the PedCode text");
                        ui.menu_button("File", |ui| {
                            let pick = |ui: &mut egui::Ui, label: &str, on: bool, c: Cmd| {
                                if ui.add_enabled(on, egui::Button::new(label)).clicked() {
                                    cmd.set(Some(c));
                                    ui.close();
                                }
                            };
                            pick(ui, "Open...", true, Cmd::Open);
                            if !host::WEB {
                                pick(ui, "Reload from Disk", !self.path.is_empty(), Cmd::Reload);
                            }
                            pick(ui, "Import Clinic Note...", true, Cmd::Note);
                            pick(ui, "Import Pedigree Image...", true, Cmd::Image);
                            ui.separator();
                            if host::WEB {
                                pick(ui, "Save to Patient Record", ready && self.dirty && self.save_job.is_none(), Cmd::Save);
                                pick(ui, "Download PedCode...", ready, Cmd::Export(0));
                            } else {
                                pick(ui, "Save", ready && self.dirty, Cmd::Save);
                                pick(ui, "Save As...", ready, Cmd::Export(0));
                            }
                        });
                    }
                    ui.add(egui::Label::new("").selectable(false)).rect.right()
                },
                |ui| {
                    ios::bar_style(ui);
                    let inspector = if self.compact { "Edit" } else { "Inspector" };
                    ui.toggle_value(&mut self.show_side, inspector).on_hover_text("Show or hide the edit panel: person, relatives, definitions, checks");
                    if !self.compact {
                        ui.add_enabled_ui(ready, |ui| {
                            ui.menu_button("Export", |ui| {
                                for (n, label) in ["PedCode...", "SVG", "PDF...", "FHIR..."].into_iter().enumerate() {
                                    if ui.button(label).clicked() {
                                        cmd.set(Some(Cmd::Export(n)));
                                        ui.close();
                                    }
                                }
                            });
                        });
                        // Always open: the skill download needs no pedigree.
                        let can_advise = ready && self.ai_job.is_none();
                        ui.menu_button("AI", |ui| {
                            for (label, scope) in [("Recommendations for the Proband", pedcode_import::Scope::Proband), ("Recommendations for the Family", pedcode_import::Scope::Family)] {
                                if ui.add_enabled(can_advise, egui::Button::new(label)).clicked() {
                                    cmd.set(Some(Cmd::Advise(scope)));
                                    ui.close();
                                }
                            }
                            ui.separator();
                            ui.label(RichText::new("Sends the pedigree code to the AI model.\nOutput must be checked by a clinician.").size(12.0).color(ios::SECONDARY));
                            ui.separator();
                            skill_items(ui, &cmd);
                        });
                    }
                    if ui.add_enabled(!self.redo.is_empty(), ios::plain("Redo")).clicked() {
                        cmd.set(Some(Cmd::Redo));
                    }
                    if ui.add_enabled(!self.undo.is_empty(), ios::plain("Undo")).clicked() {
                        cmd.set(Some(Cmd::Undo));
                    }
                    ui.add(egui::Label::new("").selectable(false)).rect.left()
                },
            );
            // Title and status, centred on the bar and kept clear of both button groups.
            let all = ui.max_rect();
            let half = (all.center().x - left).min(right - all.center().x) - 12.0;
            if self.compact {
                if !self.status.is_empty() {
                    ui.add(egui::Label::new(RichText::new(&self.status).size(12.0).color(ios::SECONDARY)).truncate());
                }
            } else if half > 40.0 {
                let rect = egui::Rect::from_center_size(egui::pos2(all.center().x, ui.min_rect().center().y), Vec2::new(half * 2.0, 36.0));
                let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Center)));
                ui.spacing_mut().item_spacing.y = 0.0;
                let name = std::path::Path::new(&self.path).file_name().map_or("Untitled".into(), |n| n.to_string_lossy().into_owned());
                let title = if self.dirty { format!("{name} \u{2014} Edited") } else { name };
                if self.status.is_empty() {
                    ui.add_space(9.0);
                }
                ui.add(egui::Label::new(ios::bold(title, 15.0)).truncate()).on_hover_text(&self.path);
                ui.add(egui::Label::new(RichText::new(&self.status).size(12.0).color(ios::SECONDARY)).truncate());
            }
        });
        match cmd.take() {
            Some(Cmd::Open) => self.import_code(ui.ctx()),
            Some(Cmd::Reload) => self.load(),
            Some(Cmd::Note) => (self.note_open, self.note_image) = (true, false),
            Some(Cmd::Image) => (self.note_open, self.note_image) = (true, true),
            Some(Cmd::Save) => self.save(ui.ctx()),
            Some(Cmd::Export(0)) => self.export_code(),
            Some(Cmd::Export(1)) => self.export_svg(),
            Some(Cmd::Export(2)) => self.export_pdf(),
            Some(Cmd::Export(_)) => self.export_fhir(),
            Some(Cmd::Advise(scope)) => self.start_advice(scope, ui.ctx()),
            Some(Cmd::Undo) => self.undo(),
            Some(Cmd::Redo) => self.redo(),
            Some(Cmd::ResetLayout) => self.run(Act::Reset),
            Some(Cmd::Skill { zip: true }) => {
                let r = host::save_file("Skill", &["zip"], "pedcode-pedigree.zip", SKILL_ZIP);
                self.wrote("", r);
            }
            Some(Cmd::Skill { zip: false }) => {
                let r = host::save_file("Markdown", &["md"], "pedcode-pedigree-skill.md", SKILL_MD);
                self.wrote("", r);
            }
            None => {}
        }
        if self.compact {
            // One bottom sheet, so the drawing stays visible above it; the panel opened last wins.
            if self.show_side && self.show_code {
                if self.sheet_side {
                    self.show_side = false;
                } else {
                    self.show_code = false;
                }
            }
            self.sheet_side = self.show_side;
            if self.show_side || self.show_code {
                // Upright: lower half of the screen. Sideways: right-hand part.
                let panel = if screen.x < 600.0 {
                    egui::Panel::bottom("sheet").exact_size((screen.y * 0.5).max(220.0))
                } else {
                    egui::Panel::right("sheet_side").exact_size((screen.x * 0.45).min(360.0))
                };
                panel.show(ui, |ui| {
                    if self.show_side {
                        self.side(ui)
                    } else {
                        self.code_panel(ui)
                    }
                });
            }
        } else {
            if self.show_side {
                egui::Panel::right("side").default_size(360.0).show(ui, |ui| self.side(ui));
            }
            if self.show_code {
                egui::Panel::left("code").default_size(360.0).show(ui, |ui| self.code_panel(ui));
            }
        }
        egui::CentralPanel::default().frame(egui::Frame::new()).show(ui, |ui| self.canvas(ui));
        // Keep the code panel showing moved positions, unless the user is typing in it.
        if self.pos != before && !self.code_edited {
            self.code = self.current_text();
        }
    }
}
