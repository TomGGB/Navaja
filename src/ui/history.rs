use crate::app::{App, Tab};
use crate::core::lock;
use crate::i18n::{tr, trf};
use crate::theme::{self, icon, pal};
use crate::widgets::{self, Row, icon_button, icon_button_tinted};
use crate::{commands, decode, tools};
use eframe::egui::{self, Key, Modifiers, Ui};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use zeroize::Zeroizing;

#[derive(PartialEq, Clone, Copy)]
pub enum HistoryFilter {
    All,
    Pinned,
    Secrets,
}

impl App {
    /// Resultados de la búsqueda actual en (Historial, Comandos).
    pub fn counts(&self) -> (usize, usize) {
        if self.query.is_empty() {
            return (0, 0);
        }
        let c = lock(&self.core);
        let h = c.vault.iter().flat_map(|v| &v.data.entries).filter(|e| commands::matches(&self.query, &e.text));
        (h.count(), self.commands.iter().filter(|c| c.matches(&self.query)).count())
    }

    /// Solo lleva una vista previa de cada texto: el completo se lee al seleccionarlo.
    fn history_rows(&self) -> (Vec<u64>, Vec<Row>) {
        let c = lock(&self.core);
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let mut entries: Vec<_> = c
            .vault
            .iter()
            .flat_map(|v| &v.data.entries)
            .filter(|e| match self.filter {
                HistoryFilter::All => true,
                HistoryFilter::Pinned => e.pinned,
                HistoryFilter::Secrets => e.secret.is_some(),
            })
            .filter(|e| commands::matches(&self.query, &e.text))
            .collect();
        entries.sort_by_key(|e| !e.pinned);
        let mut group = None;
        entries
            .into_iter()
            .map(|e| {
                let mut meta = ago(now.saturating_sub(e.time));
                if let Some(kind) = &e.secret {
                    meta = match e.expires {
                        Some(t) => trf("{}, se borra en {}", &[&capital(tr(kind)), &left(t)]),
                        None => trf("{}, no caduca", &[&capital(tr(kind))]),
                    };
                }
                let title = if e.pinned { tr("Fijados") } else { tr("Recientes") };
                let header = (group.replace(title) != Some(title)).then_some(title);
                let row = Row {
                    icon: if e.secret.is_some() { icon::KEY } else { kind(&e.text).0 },
                    main: if e.secret.is_some() { mask(&e.text) } else { preview(&e.text) },
                    meta,
                    secret: e.secret.is_some(),
                    pinned: e.pinned,
                    mono_meta: false,
                    header,
                };
                (e.id, row)
            })
            .unzip()
    }

    pub fn history_ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.arrows(&ctx);
        let copy_decoded = self.take_enter(&ctx, Modifiers::SHIFT);
        let copy = std::cell::Cell::new(self.take_enter(&ctx, Modifiers::NONE));
        let key = |k| ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, k));
        let (pin, mark, delete) = (key(Key::P), key(Key::M), key(Key::D));

        let (ids, rows) = self.history_rows();
        let count = if rows.len() == 1 { tr("1 entrada").to_string() } else { trf("{} entradas", &[&rows.len()]) };
        widgets::footer(
            ui,
            &[
                ("Enter", tr("Copiar")),
                (tr("Mayús+Enter"), tr("Decodificado")),
                ("Ctrl+P", tr("Fijar")),
                ("Ctrl+M", tr("Secreto")),
                ("Ctrl+D", tr("Borrar")),
                ("Esc", tr("Ocultar")),
            ],
            &count,
        );
        ui.horizontal(|ui| {
            self.search(ui, tr("Buscar en lo que has copiado"), ui.available_width() - 298.0);
            let options = [
                (HistoryFilter::All, tr("Todo")),
                (HistoryFilter::Pinned, tr("Fijados")),
                (HistoryFilter::Secrets, tr("Secretos")),
            ];
            if widgets::segmented(ui, &options, &mut self.filter, 290.0) {
                self.selected = 0;
                self.focus = true;
            }
        });
        ui.add_space(4.0);
        if rows.is_empty() {
            return self.history_empty(ui);
        }
        self.selected = self.selected.min(rows.len() - 1);
        let id = ids[self.selected];
        if pin {
            lock(&self.core).toggle_pin(id);
        }
        if mark {
            lock(&self.core).toggle_secret(id);
        }
        if delete {
            return self.delete(id);
        }

        let scroll = std::mem::take(&mut self.scroll);
        let selected = self.selected;
        let mut picked = None;
        widgets::split(
            ui,
            0.52,
            |ui| {
                let (clicked, double) = widgets::list(ui, &rows, Some(selected), scroll);
                picked = clicked;
                copy.set(copy.get() | double);
            },
            |ui| {
                widgets::card(ui, |ui| self.entry_ui(ui, id, copy.get(), copy_decoded));
            },
        );
        if let Some(i) = picked {
            self.selected = i;
            self.focus = true;
        }
    }

    fn history_empty(&mut self, ui: &mut Ui) {
        if !self.query.is_empty() {
            widgets::empty(ui, icon::SEARCH, tr("Nada copiado coincide"), tr("Prueba con otra palabra."));
            let n = self.counts().1;
            if n > 0 {
                ui.vertical_centered(|ui| {
                    if ui.button(trf("Ver {} en Comandos", &[&n])).clicked() {
                        self.go(Tab::Commands);
                    }
                });
            }
            return;
        }
        let (glyph, title, text) = match self.filter {
            HistoryFilter::All => (
                icon::HISTORY,
                tr("Copia algo en cualquier programa"),
                tr("Aparecerá aquí al instante, cifrado y listo para buscar."),
            ),
            HistoryFilter::Pinned => (
                icon::PIN,
                tr("Aún no has fijado nada"),
                tr("Elige una entrada y pulsa Ctrl+P para tenerla siempre arriba."),
            ),
            HistoryFilter::Secrets => (
                icon::KEY,
                tr("No hay secretos en memoria"),
                tr("Las contraseñas y tokens que copies estarán aquí hasta que caduquen."),
            ),
        };
        widgets::empty(ui, glyph, title, text);
    }

    fn entry_ui(&mut self, ui: &mut Ui, id: u64, copy: bool, copy_decoded: bool) {
        let ctx = ui.ctx().clone();
        let Some((text, pinned, secret)) =
            lock(&self.core).entry(id).map(|e| (Zeroizing::new(e.text.clone()), e.pinned, e.secret.clone()))
        else {
            return;
        };
        let is_secret = secret.is_some();
        let shown = !is_secret || self.revealed == Some(id);
        let decoded = decode::decode_all(&text);
        if copy_decoded && let Some(d) = decoded.last() {
            self.copy_and_hide(&ctx, d.text.as_str(), is_secret);
        }

        let actions = egui::Panel::bottom("acciones").show_separator_line(false).frame(egui::Frame::new());
        actions.show(ui, |ui| {
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if widgets::primary(ui, tr("Copiar")).clicked() || copy {
                    self.copy_and_hide(&ctx, text.as_str(), is_secret);
                }
                ui.add_space(4.0);
                if is_secret {
                    let (g, tip) = if shown { (icon::EYE_OFF, tr("Tapar")) } else { (icon::EYE, tr("Mostrar")) };
                    if icon_button(ui, g, tip).clicked() {
                        self.revealed = (!shown).then_some(id);
                    }
                }
                let (g, tip) =
                    if pinned { (icon::UNPIN, tr("Soltar (Ctrl+P)")) } else { (icon::PIN, tr("Fijar (Ctrl+P)")) };
                if icon_button(ui, g, tip).clicked() {
                    lock(&self.core).toggle_pin(id);
                }
                let (color, tip) = if is_secret {
                    (pal().secret, tr("No es un secreto (Ctrl+M)"))
                } else {
                    (pal().text, tr("Marcar como secreto (Ctrl+M)"))
                };
                if icon_button_tinted(ui, icon::KEY, tip, color).clicked() {
                    lock(&self.core).toggle_secret(id);
                }
                if icon_button(ui, icon::BRACES, tr("Abrir en Decodificar")).clicked() {
                    self.decoder.open(&text, false);
                    self.go(Tab::Decode);
                }
                if icon_button(ui, icon::TRASH, tr("Borrar (Ctrl+D)")).clicked() {
                    self.delete(id);
                }
            });
        });

        egui::ScrollArea::vertical().id_salt("detalle").auto_shrink(false).show(ui, |ui| {
            let n = text.chars().count();
            let size = if n == 1 { tr("1 carácter").to_string() } else { trf("{} caracteres", &[&n]) };
            match &secret {
                Some(k) => {
                    let detail = egui::RichText::new(tr("Solo en memoria, nunca en el disco")).color(pal().secret);
                    widgets::headline(ui, icon::KEY, &capital(tr(k)), detail);
                }
                None => {
                    let (glyph, name) = kind(&text);
                    widgets::headline(ui, glyph, name, theme::dim(size));
                }
            }
            ui.add_space(6.0);
            if shown {
                widgets::code(ui, &text);
                for d in &decoded {
                    ui.add_space(6.0);
                    self.result(ui, &super::decode::label(&d.label), &d.text);
                }
            } else {
                widgets::code(ui, &mask(&text));
            }
        });
    }
}

/// Icono y nombre según lo que parece ser el texto. Se llama por cada fila: debe ser barato.
fn kind(text: &str) -> (&'static str, &'static str) {
    let t = text.trim();
    let one_word = !t.contains(char::is_whitespace);
    if one_word && (t.starts_with("http://") || t.starts_with("https://")) {
        return (icon::LINK, tr("Enlace"));
    }
    if one_word && t.len() <= 45 && t.split(['/', ':']).next().is_some_and(|h| h.parse::<std::net::Ipv4Addr>().is_ok())
    {
        return (icon::NETWORK, tr("Dirección IP"));
    }
    if one_word && t.len() <= 200 && tools::identify(t).is_some() {
        return (icon::HASH, "Hash");
    }
    if t.len() <= 4096 && !decode::decode_all(t).is_empty() {
        return (icon::BRACES, tr("Texto codificado"));
    }
    if t.starts_with(['{', '[', '<']) || t.contains("();") || t.contains("=> {") {
        return (icon::CODE, tr("Código"));
    }
    (icon::TEXT, tr("Texto"))
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

fn left(t: Instant) -> String {
    let s = t.saturating_duration_since(Instant::now()).as_secs();
    if s >= 60 { format!("{} min {:02} s", s / 60, s % 60) } else { format!("{s} s") }
}

fn ago(s: u64) -> String {
    match s {
        0..60 => tr("ahora").into(),
        60..3600 => trf("hace {} min", &[&(s / 60)]),
        3600..86_400 => trf("hace {} h", &[&(s / 3600)]),
        86_400..172_800 => tr("ayer").into(),
        _ => trf("hace {} días", &[&(s / 86_400)]),
    }
}

fn preview(text: &str) -> String {
    text.split_whitespace().take(20).collect::<Vec<_>>().join(" ").chars().take(120).collect()
}

/// Deja ver el principio solo si el texto es largo, para reconocerlo sin exponerlo.
fn mask(text: &str) -> String {
    let head: String =
        if text.chars().count() >= 16 { text.trim_start().chars().take(4).collect() } else { String::new() };
    format!("{head}••••••••")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn textos_de_fila() {
        assert_eq!(capital("contraseña"), "Contraseña");
        assert_eq!(kind("https://a.com/x").1, "Enlace");
        assert_eq!(kind("10.0.0.5:8080").1, "Dirección IP");
        assert_eq!(kind("8846f7eaee8fb117ad06bdd830b7586c").1, "Hash");
        assert_eq!(kind("dXN1YXJpbz1hZG1pbg==").1, "Texto codificado");
        assert_eq!(kind("hola a todos").1, "Texto");
        assert_eq!(ago(59), "ahora");
        assert_eq!(ago(7200), "hace 2 h");
        assert_eq!(ago(100_000), "ayer");
        assert_eq!(preview("a\n\n  b"), "a b");
        assert_eq!(mask("corta"), "••••••••");
        assert!(!mask("password=hunter22").contains("hunter"));
    }
}
