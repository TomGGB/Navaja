//! Componentes propios de la interfaz.
use crate::i18n::tr;
use crate::theme::{dim, glide, icon, icon_font, pal, strong, strong_font};
use eframe::egui::{
    self, Align2, Color32, FontId, Rect, Response, RichText, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2,
    vec2,
};

fn focus_ring(ui: &Ui, r: &Response, radius: u8) {
    if r.has_focus() {
        ui.painter().rect_stroke(r.rect, radius, Stroke::new(1.5, pal().accent), StrokeKind::Inside);
    }
}

fn paint_icon(ui: &Ui, center: egui::Pos2, glyph: &str, size: f32, color: Color32) {
    ui.painter().text(center, Align2::CENTER_CENTER, glyph, icon_font(size), color);
}

pub fn primary(ui: &mut Ui, text: &str) -> Response {
    let p = pal();
    let b = egui::Button::new(strong(text, 14.5).color(p.on_accent)).fill(p.accent).min_size(vec2(118.0, 38.0));
    ui.add(b.corner_radius(14))
}

pub fn icon_button(ui: &mut Ui, glyph: &str, tip: &str) -> Response {
    icon_button_tinted(ui, glyph, tip, pal().text)
}

pub fn icon_button_tinted(ui: &mut Ui, glyph: &str, tip: &str, color: Color32) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(38.0, 38.0), Sense::click());
    let t = glide(ui.ctx(), r.id, f32::from(r.hovered()), 0.12);
    ui.painter().rect_filled(rect, 13, pal().hover.gamma_multiply(t));
    // El icono cede un poco al pulsarlo.
    let size = if r.is_pointer_button_down_on() { 17.0 } else { 19.0 };
    paint_icon(ui, rect.center(), glyph, size, color);
    focus_ring(ui, &r, 13);
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, tip));
    r.on_hover_text(tip)
}

/// Opciones excluyentes con un indicador que se desliza hasta la elegida.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, options: &[(T, &str)], current: &mut T, width: f32) -> bool {
    let p = pal();
    let (rect, base) = ui.allocate_exact_size(vec2(width, 42.0), Sense::hover());
    ui.painter().rect_filled(rect, 14, p.raised);
    let inner = rect.shrink(3.0);
    let w = inner.width() / options.len() as f32;
    let index = options.iter().position(|o| o.0 == *current).unwrap_or(0);
    let x = glide(ui.ctx(), base.id.with("x"), index as f32, 0.16);
    let thumb = Rect::from_min_size(inner.min + vec2(x * w, 0.0), vec2(w, inner.height()));
    let fill = if p.dark { p.hover } else { Color32::WHITE };
    ui.painter().rect_filled(thumb, 11, fill);
    let mut changed = false;
    for (i, (value, label)) in options.iter().enumerate() {
        let cell = Rect::from_min_size(inner.min + vec2(i as f32 * w, 0.0), vec2(w, inner.height()));
        let r = ui.interact(cell, base.id.with(i), Sense::click());
        let on = i == index;
        let (font, color) = if on {
            (strong_font(14.0), p.text)
        } else {
            (FontId::proportional(14.0), if r.hovered() { p.text } else { p.dim })
        };
        centered(ui, cell.center(), label, font, color, w - 8.0);
        focus_ring(ui, &r, 11);
        r.widget_info(|| WidgetInfo::selected(Role::Tab, true, on, *label));
        if r.clicked() && !on {
            *current = *value;
            changed = true;
        }
    }
    changed
}

/// Texto centrado que, si no cabe en `width`, se dibuja más pequeño: los idiomas miden distinto.
fn centered(ui: &Ui, center: egui::Pos2, text: &str, mut font: FontId, color: Color32, width: f32) {
    let mut g = ui.painter().layout_no_wrap(text.into(), font.clone(), color);
    while g.size().x > width && font.size > 9.0 {
        font.size -= 0.5;
        g = ui.painter().layout_no_wrap(text.into(), font.clone(), color);
    }
    ui.painter().galley(center - g.size() / 2.0, g, color);
}

pub fn switch(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let p = pal();
    let (rect, mut r) = ui.allocate_exact_size(vec2(46.0, 26.0), Sense::click());
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    let t = glide(ui.ctx(), r.id, f32::from(*on), 0.14);
    ui.painter().rect_filled(rect, 13, p.hover);
    ui.painter().rect_filled(rect, 13, p.accent.gamma_multiply(t));
    let x = egui::lerp(rect.left() + 13.0..=rect.right() - 13.0, t);
    let knob = if *on { p.on_accent } else { p.text };
    ui.painter().circle_filled(pos2(x, rect.center().y), 8.5, knob);
    focus_ring(ui, &r, 13);
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, *on, label));
    r
}

pub fn input(text: &mut String) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text).margin(egui::Margin::symmetric(14, 9))
}

pub fn area<'a>(text: &'a mut String, hint: &str, rows: usize) -> egui::TextEdit<'a> {
    egui::TextEdit::multiline(text)
        .font(egui::TextStyle::Monospace)
        .hint_text(hint.to_string())
        .margin(egui::Margin::same(16))
        .desired_rows(rows)
        .desired_width(f32::INFINITY)
}

/// Tarjeta que ocupa todo el espacio disponible.
pub fn card(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let rect = ui.available_rect_before_wrap();
    ui.painter().rect_filled(rect, 20, pal().card);
    let b = egui::UiBuilder::new().max_rect(rect.shrink(16.0)).layout(egui::Layout::top_down(egui::Align::Min));
    ui.scope_builder(b, add);
}

/// Tarjeta del alto de su contenido.
pub fn group(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    egui::Frame::new().fill(pal().card).corner_radius(20).inner_margin(16).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
}

/// Texto técnico, seleccionable con el ratón.
pub fn code(ui: &mut Ui, text: &str) {
    // El recorte evita copiar varios megabytes en cada cuadro.
    code_pieces(ui, &[(text.chars().take(MAX).collect(), None)]);
}

const MAX: usize = 4000;

pub fn code_pieces(ui: &mut Ui, pieces: &[(String, Option<String>)]) {
    let p = pal();
    let mut job = egui::text::LayoutJob::default();
    let mut left = MAX;
    for (t, missing) in pieces {
        let short: String = t.chars().take(left).collect();
        left -= short.chars().count();
        let color = if missing.is_some() { p.secret } else { p.text };
        job.append(&short, 0.0, egui::TextFormat::simple(FontId::monospace(13.0), color));
    }
    egui::Frame::new().fill(p.raised).inner_margin(14).corner_radius(14).show(ui, |ui| {
        ui.set_width(ui.available_width());
        job.wrap.max_width = ui.available_width();
        ui.add(egui::Label::new(job).wrap());
        if left == 0 {
            ui.label(dim(tr("Vista recortada. Al copiar se usa el texto completo.")));
        }
    });
}

pub fn tile(ui: &Ui, rect: Rect, glyph: &str, color: Color32) {
    ui.painter().rect_filled(rect, 12, pal().raised);
    paint_icon(ui, rect.center(), glyph, rect.width() * 0.48, color);
}

/// Icono, título y detalle que encabezan una tarjeta.
pub fn headline(ui: &mut Ui, glyph: &str, title: &str, detail: RichText) {
    headline_with(ui, glyph, title, detail, |_| {});
}

/// Como `headline`, con botones al final de la línea. Se dibujan de derecha a izquierda.
pub fn headline_with(ui: &mut Ui, glyph: &str, title: &str, detail: RichText, buttons: impl FnOnce(&mut Ui)) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
    let place = |r: Rect, l| egui::UiBuilder::new().max_rect(r).layout(l);
    let right = egui::Layout::right_to_left(egui::Align::Center);
    let used = ui
        .scope_builder(place(row, right), |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            buttons(ui);
        })
        .response
        .rect;
    tile(ui, Rect::from_min_size(row.min, vec2(44.0, 44.0)), glyph, pal().accent);
    let text = row.with_min_x(row.left() + 52.0).with_max_x(used.left().min(row.right()));
    ui.scope_builder(place(text, egui::Layout::top_down(egui::Align::Min)), |ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.add_space(3.0);
        ui.add(egui::Label::new(strong(title, 17.0)).truncate());
        ui.add(egui::Label::new(detail.size(12.5)).truncate());
    });
}

/// Fila de controles de distinta altura, centrados entre sí.
pub fn bar(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let size = vec2(ui.available_width(), 42.0);
    ui.allocate_ui_with_layout(size, egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_height(42.0);
        add(ui);
    });
}

/// Franja con un aviso y sus botones, que se dibujan de derecha a izquierda.
pub fn banner(ui: &mut Ui, glyph: &str, text: &str, buttons: impl FnOnce(&mut Ui)) {
    egui::Frame::new().fill(pal().raised).corner_radius(14).inner_margin(8).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            ui.label(RichText::new(glyph).font(icon_font(18.0)).color(pal().accent));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                buttons(ui);
                let left = egui::Layout::left_to_right(egui::Align::Center);
                ui.with_layout(left, |ui| ui.add(egui::Label::new(text).wrap()));
            });
        });
    });
    ui.add_space(4.0);
}

/// Mensaje centrado para listas vacías.
pub fn empty(ui: &mut Ui, glyph: &str, title: &str, detail: &str) {
    let bottom = ui.max_rect().bottom();
    ui.vertical_centered(|ui| {
        // Con poco alto sobra primero el icono: lo que importa es el texto.
        let space = ui.available_height();
        if space > 170.0 {
            ui.add_space(((space - 150.0) * 0.4).min(110.0));
            let (rect, _) = ui.allocate_exact_size(vec2(72.0, 72.0), Sense::hover());
            ui.painter().rect_filled(rect, 22, pal().raised);
            paint_icon(ui, rect.center(), glyph, 32.0, pal().dim);
            ui.add_space(8.0);
        } else {
            ui.add_space(((space - 70.0) * 0.4).max(0.0));
        }
        ui.label(strong(title, 17.0));
        ui.label(dim(detail));
        if cfg!(test) {
            let end = ui.min_rect().bottom();
            assert!(end <= bottom + 1.0, "«{title}: {detail}» se sale {} puntos por abajo", end - bottom);
        }
    });
}

/// Desplegable del ancho indicado.
pub fn select(ui: &mut Ui, id: &str, now: &str, width: f32, options: impl FnOnce(&mut Ui)) {
    egui::ComboBox::from_id_salt(id).selected_text(now).width(width).height(280.0).truncate().show_ui(ui, options);
}

pub struct Item<'a> {
    pub text: &'a str,
    pub glyph: &'a str,
    /// Título de grupo que va justo antes.
    pub header: Option<&'a str>,
}

/// Lista estrecha de una línea por elemento. Devuelve el pulsado.
pub fn rail(ui: &mut Ui, id: &str, items: &[Item], selected: Option<usize>, scroll: bool) -> Option<usize> {
    const H: f32 = 34.0;
    const HEAD: f32 = 28.0;
    let p = pal();
    let mut y = 0.0;
    let tops: Vec<f32> = items
        .iter()
        .map(|i| {
            y += H + if i.header.is_some() { HEAD } else { 0.0 };
            y - H
        })
        .collect();
    let mut clicked = None;
    egui::ScrollArea::vertical().id_salt(id).auto_shrink(false).show_viewport(ui, |ui, view| {
        ui.set_height(y);
        let origin = ui.max_rect().min;
        let width = ui.available_width() - 8.0;
        let at = |top: f32| Rect::from_min_size(origin + vec2(0.0, top), vec2(width, H - 2.0));
        if let Some(s) = selected {
            if scroll {
                ui.scroll_to_rect(at(tops[s]).expand(HEAD), None);
            }
            let glided = glide(ui.ctx(), ui.scope_id().with("marco"), tops[s], 0.12);
            ui.painter().rect_filled(at(glided), 12, p.raised);
        }
        for (i, item) in items.iter().enumerate() {
            if tops[i] + H < view.min.y || tops[i] - HEAD > view.max.y {
                continue;
            }
            let rect = at(tops[i]);
            if let Some(h) = item.header {
                let pos = rect.min + vec2(10.0, -HEAD / 2.0 + 2.0);
                ui.painter().text(pos, Align2::LEFT_CENTER, h, strong_font(12.5), p.dim);
            }
            let mut r = ui.interact(rect, ui.scope_id().with(("fila", i)), Sense::CLICK);
            let on = selected == Some(i);
            if r.hovered() && !on {
                ui.painter().rect_filled(rect, 12, p.card);
            }
            let mut x = 10.0;
            if !item.glyph.is_empty() {
                let color = if on { p.accent } else { p.dim };
                paint_icon(ui, rect.left_center() + vec2(19.0, 0.0), item.glyph, 17.0, color);
                x = 36.0;
            }
            let font = if on { strong_font(13.5) } else { FontId::proportional(13.5) };
            let mut job = egui::text::LayoutJob::simple_singleline(item.text.into(), font, p.text);
            job.wrap = egui::text::TextWrapping::truncate_at_width(width - x - 8.0);
            let g = ui.painter().layout_job(job);
            if g.elided {
                r = r.on_hover_text(item.text);
            }
            ui.painter().galley(rect.left_center() + vec2(x, -g.size().y / 2.0), g, p.text);
            r.widget_info(|| WidgetInfo::selected(Role::ListBoxOption, true, on, item.text));
            if r.clicked() {
                clicked = Some(i);
            }
        }
    });
    clicked
}

pub struct Row {
    pub icon: &'static str,
    pub main: String,
    pub meta: String,
    pub secret: bool,
    pub pinned: bool,
    pub mono_meta: bool,
    /// Título de grupo que va justo antes de esta fila.
    pub header: Option<&'static str>,
}

/// Lista con grupos. Devuelve (fila pulsada, si fue doble clic).
pub fn list(ui: &mut Ui, rows: &[Row], selected: Option<usize>, scroll: bool) -> (Option<usize>, bool) {
    const H: f32 = 56.0;
    const HEAD: f32 = 30.0;
    let p = pal();
    let mut y = 0.0;
    let tops: Vec<f32> = rows
        .iter()
        .map(|r| {
            y += if r.header.is_some() { HEAD } else { 0.0 };
            y += H;
            y - H
        })
        .collect();
    let (mut clicked, mut double) = (None, false);
    egui::ScrollArea::vertical().id_salt("lista").auto_shrink(false).show_viewport(ui, |ui, view| {
        ui.set_height(y);
        let origin = ui.max_rect().min;
        let width = ui.available_width() - 8.0;
        let at = |top: f32| Rect::from_min_size(origin + vec2(0.0, top), vec2(width, H - 2.0));
        if let Some(s) = selected {
            if scroll {
                let mut target = at(tops[s]);
                target.min.y -= if rows[s].header.is_some() { HEAD } else { 0.0 };
                ui.scroll_to_rect(target, None);
            }
            // Un único marco viaja de fila en fila.
            let glided = glide(ui.ctx(), ui.scope_id().with("marco"), tops[s], 0.12);
            ui.painter().rect(at(glided), 16, p.card, Stroke::new(1.5, p.accent), StrokeKind::Inside);
        }
        for (i, row) in rows.iter().enumerate() {
            if tops[i] + H < view.min.y || tops[i] - HEAD > view.max.y {
                continue;
            }
            let rect = at(tops[i]);
            if let Some(h) = row.header {
                let pos = rect.min + vec2(6.0, -HEAD / 2.0);
                ui.painter().text(pos, Align2::LEFT_CENTER, h, strong_font(12.5), p.dim);
            }
            let r = ui.interact(rect, ui.scope_id().with(("fila", i)), Sense::CLICK);
            if r.hovered() && selected != Some(i) {
                ui.painter().rect_filled(rect, 16, p.card);
            }
            let icon_rect = Rect::from_min_size(rect.min + vec2(7.0, 7.0), vec2(40.0, 40.0));
            tile(ui, icon_rect, row.icon, if row.secret { p.secret } else { p.text });
            let right = if row.pinned { 34.0 } else { 12.0 };
            let line = |text: &str, font: FontId, color, y: f32| {
                let mut job = egui::text::LayoutJob::simple_singleline(text.into(), font, color);
                job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 58.0 - right);
                let g = ui.painter().layout_job(job);
                ui.painter().galley(rect.min + vec2(58.0, y), g, color);
            };
            line(&row.main, strong_font(14.0), p.text, 9.0);
            let meta_font = if row.mono_meta { FontId::monospace(11.5) } else { FontId::proportional(12.5) };
            line(&row.meta, meta_font, if row.secret { p.secret } else { p.dim }, 30.0);
            if row.pinned {
                paint_icon(ui, pos2(rect.right() - 20.0, rect.center().y), icon::PIN, 16.0, p.accent);
            }
            r.widget_info(|| WidgetInfo::selected(Role::ListBoxOption, true, selected == Some(i), &row.main));
            if r.clicked() {
                clicked = Some(i);
            }
            double |= r.double_clicked();
        }
    });
    (clicked, double)
}

/// Dos columnas a toda la altura disponible.
pub fn split(ui: &mut Ui, ratio: f32, left: impl FnOnce(&mut Ui), right: impl FnOnce(&mut Ui)) {
    const GAP: f32 = 14.0;
    let full = ui.available_rect_before_wrap();
    let mid = full.left() + (full.width() - GAP) * ratio;
    let layout = egui::Layout::top_down(egui::Align::Min);
    ui.scope_builder(egui::UiBuilder::new().max_rect(full.with_max_x(mid)).layout(layout), left);
    ui.scope_builder(egui::UiBuilder::new().max_rect(full.with_min_x(mid + GAP)).layout(layout), right);
}

/// Teclas útiles al pie, dibujadas como teclas, y un resumen a la derecha.
pub fn footer(ui: &mut Ui, keys: &[(&str, &str)], summary: &str) {
    let margin = egui::Margin { top: 12, ..Default::default() };
    let frame = egui::Frame::new().inner_margin(margin);
    egui::Panel::bottom("teclas").show_separator_line(false).frame(frame).show(ui, |ui| {
        ui.spacing_mut().interact_size.y = 22.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (k, what) in keys {
                egui::Frame::new()
                    .fill(pal().raised)
                    .corner_radius(6)
                    .inner_margin(egui::Margin::symmetric(7, 2))
                    .show(ui, |ui| {
                        ui.add(egui::Label::new(strong(*k, 12.0)).selectable(false));
                    });
                ui.add(egui::Label::new(dim(*what).size(12.5)).selectable(false));
                ui.add_space(8.0);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(egui::Label::new(dim(summary).size(12.5)).selectable(false));
            });
        });
    });
}

/// Pestaña de la barra: icono sobre su nombre.
pub fn dock_tab(ui: &Ui, rect: Rect, id: egui::Id, glyph: &str, label: &str, on: bool, badge: usize) -> Response {
    let p = pal();
    let r = ui.interact(rect, id, Sense::click());
    let t = glide(ui.ctx(), id.with("t"), f32::from(on || r.hovered()), 0.14);
    let color = if on { p.accent } else { p.dim.lerp_to_gamma(p.text, t) };
    let size = if r.is_pointer_button_down_on() { 19.0 } else { 22.0 };
    let c = rect.center();
    paint_icon(ui, c - vec2(0.0, 8.0), glyph, size, color);
    let font = if on { strong_font(12.0) } else { FontId::proportional(12.0) };
    centered(ui, c + vec2(0.0, 14.0), label, font, if on { p.text } else { color }, rect.width() - 6.0);
    if badge > 0 {
        let at = c + vec2(17.0, -13.0);
        let text = if badge > 99 { "99+".to_string() } else { badge.to_string() };
        let g = ui.painter().layout_no_wrap(text, strong_font(11.0), p.on_accent);
        let size = vec2((g.size().x + 9.0).max(17.0), 17.0);
        ui.painter().rect_filled(Rect::from_center_size(at, size), 8, p.accent);
        ui.painter().galley(at - g.size() / 2.0, g, p.on_accent);
    }
    focus_ring(ui, &r, 16);
    r.widget_info(|| WidgetInfo::selected(Role::Tab, true, on, label));
    r
}
