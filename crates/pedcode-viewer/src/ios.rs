//! iOS-style look for the viewer: colours, fonts, and the few widgets egui does not have
//! (grouped list sections, switches, segmented controls, sheets).

use eframe::egui::{self, Align, Align2, Color32, CornerRadius, FontFamily, FontId, Layout, Margin, RichText, Sense, Stroke, TextStyle, Ui, Vec2};

/// Tint for actions. Slightly darker than iOS system blue so small text passes 4.5:1 on white.
pub const TINT: Color32 = Color32::from_rgb(0, 100, 220);
/// Destructive actions and errors (4.5:1 on white).
pub const RED: Color32 = Color32::from_rgb(200, 20, 30);
pub const GREEN: Color32 = Color32::from_rgb(52, 199, 89);
/// Grouped background behind cards.
pub const BG: Color32 = Color32::from_rgb(242, 242, 247);
pub const CARD: Color32 = Color32::WHITE;
pub const SEPARATOR: Color32 = Color32::from_rgb(209, 209, 214);
/// Secondary labels (5:1 on the grouped background).
pub const SECONDARY: Color32 = Color32::from_rgb(99, 99, 102);
const ROW: f32 = 40.0;

fn fill(alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(118, 118, 128, alpha)
}

/// Install the fonts and the light iOS style.
pub fn apply(ctx: &egui::Context) {
    // San Francisco is read from the system when present; elsewhere egui's own font is used.
    let mut fonts = egui::FontDefinitions::default();
    let mut semibold = fonts.families[&FontFamily::Proportional].clone();
    if let Ok(bytes) = std::fs::read("/System/Library/Fonts/SFNS.ttf") {
        let heavy = egui::FontTweak { coords: egui::epaint::text::VariationCoords::new([(b"wght", 600.0)]), ..Default::default() };
        fonts.font_data.insert("sf".into(), egui::FontData::from_owned(bytes.clone()).into());
        fonts.font_data.insert("sf-semibold".into(), egui::FontData::from_owned(bytes).tweak(heavy).into());
        fonts.families.get_mut(&FontFamily::Proportional).unwrap().insert(0, "sf".into());
        semibold.insert(0, "sf-semibold".into());
    }
    if let Ok(bytes) = std::fs::read("/System/Library/Fonts/SFNSMono.ttf") {
        fonts.font_data.insert("sf-mono".into(), egui::FontData::from_owned(bytes).into());
        fonts.families.get_mut(&FontFamily::Monospace).unwrap().insert(0, "sf-mono".into());
    }
    fonts.families.insert(FontFamily::Name("semibold".into()), semibold);
    ctx.set_fonts(fonts);

    ctx.all_styles_mut(|s| {
        s.text_styles = [
            (TextStyle::Heading, FontId::new(20.0, FontFamily::Name("semibold".into()))),
            (TextStyle::Body, FontId::proportional(15.0)),
            (TextStyle::Button, FontId::proportional(15.0)),
            (TextStyle::Small, FontId::proportional(12.0)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ]
        .into();
        s.animation_time = 0.2;
        let sp = &mut s.spacing;
        sp.item_spacing = Vec2::new(8.0, 8.0);
        sp.button_padding = Vec2::new(12.0, 6.0);
        sp.interact_size = Vec2::new(40.0, 32.0);
        sp.window_margin = Margin::same(16);
        sp.menu_margin = Margin::same(6);
        sp.icon_width = 18.0;

        let v = &mut s.visuals;
        v.panel_fill = BG;
        v.window_fill = BG;
        v.window_corner_radius = CornerRadius::same(14);
        v.window_stroke = Stroke::new(1.0, SEPARATOR);
        v.window_shadow = egui::Shadow { offset: [0, 10], blur: 36, spread: 0, color: Color32::from_black_alpha(48) };
        v.popup_shadow = egui::Shadow { offset: [0, 6], blur: 24, spread: 0, color: Color32::from_black_alpha(40) };
        v.menu_corner_radius = CornerRadius::same(12);
        v.extreme_bg_color = CARD;
        v.text_edit_bg_color = Some(Color32::from_rgb(239, 239, 244));
        v.faint_bg_color = BG;
        v.hyperlink_color = TINT;
        v.error_fg_color = RED;
        v.selection.bg_fill = Color32::from_rgb(209, 227, 250);
        v.selection.stroke = Stroke::new(1.5, TINT);
        v.interact_cursor = Some(egui::CursorIcon::PointingHand);
        v.weak_text_color = Some(SECONDARY);
        let w = &mut v.widgets;
        w.noninteractive.bg_stroke = Stroke::new(1.0, SEPARATOR);
        w.noninteractive.fg_stroke.color = Color32::from_gray(20);
        w.noninteractive.corner_radius = CornerRadius::same(10);
        // Pressed and hovered states change the fill only, so nothing shifts.
        for (state, alpha) in [(&mut w.inactive, 30), (&mut w.hovered, 52), (&mut w.active, 76), (&mut w.open, 52)] {
            state.weak_bg_fill = fill(alpha);
            state.bg_fill = fill(alpha);
            state.bg_stroke = Stroke::NONE;
            state.fg_stroke = Stroke::new(1.5, Color32::from_gray(20));
            state.corner_radius = CornerRadius::same(9);
            state.expansion = 0.0;
        }
    });
}

/// Semibold text, used for titles and primary actions.
pub fn bold(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(FontId::new(size, FontFamily::Name("semibold".into())))
}

/// Make every button in this `ui` a borderless tinted one, as in an iOS navigation bar.
/// A selected toggle keeps its fill.
pub fn bar_style(ui: &mut Ui) {
    let w = &mut ui.visuals_mut().widgets;
    w.inactive.weak_bg_fill = Color32::TRANSPARENT;
    for state in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        state.fg_stroke.color = TINT;
    }
}

/// Height for a scrolling list inside a sheet: `wanted`, or less when the window is short.
/// `other` is the height of everything else in the sheet.
pub fn room(ui: &Ui, wanted: f32, other: f32) -> f32 {
    wanted.min((ui.ctx().content_rect().height() - other).max(120.0))
}

/// Borderless tinted button, as in an iOS navigation bar.
pub fn plain(text: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(text).color(TINT)).frame_when_inactive(false)
}

/// The one primary action of a form: filled, full width.
pub fn primary(ui: &mut Ui, text: &str, enabled: bool) -> egui::Response {
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.weak_bg_fill = TINT;
        w.hovered.weak_bg_fill = TINT.gamma_multiply(0.88);
        w.active.weak_bg_fill = TINT.gamma_multiply(0.75);
        if !enabled {
            ui.disable();
        }
        ui.add_sized([ui.available_width(), 38.0], egui::Button::new(bold(text, 15.0).color(Color32::WHITE)).corner_radius(10))
    })
    .inner
}

/// A destructive action on its own card, apart from the other controls.
pub fn destructive(ui: &mut Ui, text: &str) -> egui::Response {
    card(ui, |ui| ui.add_sized([ui.available_width(), ROW], egui::Button::new(RichText::new(text).color(RED)).frame(false))).inner
}

fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
    egui::Frame::new().fill(CARD).corner_radius(12).inner_margin(Margin::symmetric(14, 2)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.0;
        add(ui)
    })
}

/// A grouped list section: small grey header above a white rounded card of `row`s.
pub fn section(ui: &mut Ui, header: &str, add: impl FnOnce(&mut Ui)) {
    ui.add_space(6.0);
    if !header.is_empty() {
        ui.horizontal(|ui| {
            ui.add_space(14.0);
            ui.label(RichText::new(header.to_uppercase()).size(12.0).color(SECONDARY));
        });
    }
    card(ui, add);
}

/// Grey explanatory text under a section.
pub fn footnote(ui: &mut Ui, text: &str) {
    egui::Frame::new().inner_margin(Margin::symmetric(14, 0)).show(ui, |ui| ui.add(egui::Label::new(RichText::new(text).size(12.0).color(SECONDARY)).wrap()));
}

/// One line of a section: label on the left, controls on the right (added right to left),
/// with a hairline between rows.
pub fn row(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    if ui.cursor().top() > ui.max_rect().top() + 1.0 {
        let y = ui.cursor().top();
        ui.painter().hline(ui.max_rect().x_range(), y, Stroke::new(1.0, SEPARATOR));
    }
    ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), ROW), Layout::right_to_left(Align::Center), |ui| {
        ui.set_min_height(ROW);
        ui.spacing_mut().item_spacing.y = 8.0;
        add(ui);
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(egui::Label::new(label).truncate()));
    });
}

/// iOS switch. The knob position, not only the colour, shows the state.
pub fn toggle(ui: &mut Ui, on: &mut bool, label: &str) -> egui::Response {
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(46.0, 28.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), *on, label));
    if ui.is_rect_visible(rect) {
        let t = ui.ctx().animate_bool_responsive(resp.id, *on);
        let track = rect.shrink2(Vec2::new(0.0, 1.0));
        let r = track.height() / 2.0;
        ui.painter().rect_filled(track, r, fill(60).lerp_to_gamma(GREEN, t));
        let x = egui::lerp((track.left() + r)..=(track.right() - r), t);
        ui.painter().circle_filled(egui::pos2(x, track.center().y), r - 2.0, Color32::WHITE);
        if resp.has_focus() {
            ui.painter().rect_stroke(rect, r + 1.0, Stroke::new(2.0, TINT), egui::StrokeKind::Outside);
        }
    }
    resp
}

/// Segmented control over a few fixed choices; fills the available width.
pub fn segmented<T: PartialEq + Clone>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::hover());
    ui.painter().rect_filled(rect, 9, fill(30));
    let w = rect.width() / options.len() as f32;
    for (n, (v, label)) in options.iter().enumerate() {
        let cell = egui::Rect::from_min_size(rect.min + Vec2::new(n as f32 * w, 0.0), Vec2::new(w, rect.height())).shrink(2.0);
        let resp = ui.interact(cell, ui.scope_id().with(("segment", *label)), Sense::click());
        let selected = v == value;
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, *label));
        if resp.clicked() {
            *value = v.clone();
        }
        if selected {
            ui.painter().rect_filled(cell.translate(Vec2::new(0.0, 1.0)), 7, Color32::from_black_alpha(24));
            ui.painter().rect_filled(cell, 7, CARD);
        } else if resp.hovered() {
            ui.painter().rect_filled(cell, 7, fill(24));
        }
        if resp.has_focus() {
            ui.painter().rect_stroke(cell, 7, Stroke::new(2.0, TINT), egui::StrokeKind::Inside);
        }
        let font = if selected { FontId::new(13.0, FontFamily::Name("semibold".into())) } else { FontId::proportional(13.0) };
        ui.painter().text(cell.center(), Align2::CENTER_CENTER, label, font, Color32::from_gray(20));
    }
}

/// A floating window dressed as a sheet: centred title, optional action on the left, "Done" on
/// the right. `open` is cleared by Done; returns true when the left action was pressed.
pub fn sheet(ctx: &egui::Context, id: &str, title: &str, left: Option<&str>, open: &mut bool, width: f32, add: impl FnOnce(&mut Ui)) -> bool {
    let mut left_clicked = false;
    let mut done = false;
    // Never wider or taller than the window (a phone screen).
    let screen = ctx.content_rect().size();
    let fit = (screen.x - 40.0).max(240.0);
    let small = screen.x < 600.0 || screen.y < 480.0;
    let pos = if small { [4.0, 8.0] } else { [16.0, 68.0] };
    egui::Window::new(id).title_bar(false).default_width(width.min(fit)).max_width(fit).default_height(640.0).max_height(screen.y - 24.0).default_pos(pos).show(ctx, |ui| {
        egui::Sides::new().show(
            ui,
            |ui| left_clicked = left.is_some_and(|l| ui.add(plain(l)).clicked()),
            |ui| done = ui.add(egui::Button::new(bold("Done", 15.0).color(TINT)).frame_when_inactive(false)).clicked(),
        );
        let header = ui.min_rect();
        ui.painter().text(egui::pos2(header.center().x, header.top() + 16.0), Align2::CENTER_CENTER, title, FontId::new(16.0, FontFamily::Name("semibold".into())), Color32::from_gray(20));
        add(ui);
    });
    if done {
        *open = false;
    }
    left_clicked
}
