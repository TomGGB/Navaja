//! Pestañas de la aplicación.
mod commands;
mod decode;
mod history;
mod project;
mod settings;
mod targets;
mod tools;

pub use commands::NewCommand;
pub use decode::Decoder;
pub use history::HistoryFilter;
pub use targets::Import;
pub use tools::Tools;

use crate::app::App;
use crate::core::lock;
use crate::i18n::tr;
use crate::theme::{self, icon, icon_font, pal};
use crate::widgets;
use eframe::egui::{self, Key, Modifiers, RichText, Ui};

impl App {
    /// Buscador compartido por Historial y Comandos.
    fn search(&mut self, ui: &mut Ui, hint: &str, width: f32) {
        let glass = RichText::new(icon::SEARCH).font(icon_font(18.0)).color(pal().dim);
        let edit = widgets::input(&mut self.query)
            .prefix(glass)
            .font(egui::FontId::proportional(15.5))
            .hint_text(hint.to_string())
            .align(egui::Align2::LEFT_CENTER);
        let r = ui.add_sized([width, 42.0], edit);
        if std::mem::take(&mut self.focus) {
            r.request_focus();
        }
        if r.changed() {
            self.selected = 0;
            self.scroll = true;
        }
    }

    /// Mueve la selección con las flechas. Debe llamarse antes de dibujar el buscador.
    fn arrows(&mut self, ctx: &egui::Context) {
        let key = |k| ctx.input_mut(|i| i.count_and_consume_key(Modifiers::NONE, k));
        let (up, down) = (key(Key::ArrowUp), key(Key::ArrowDown));
        self.selected = (self.selected + down).saturating_sub(up);
        self.scroll |= up + down > 0;
    }

    /// Texto copiado más reciente, para usarlo como entrada en otras pestañas.
    fn latest(&self) -> Option<String> {
        lock(&self.core).vault.as_ref()?.data.entries.first().map(|e| e.text.clone())
    }

    /// Resultado con su título y un botón para copiarlo.
    fn result(&mut self, ui: &mut Ui, label: &str, value: &str) {
        ui.horizontal(|ui| {
            ui.label(theme::strong(label, 13.5));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::icon_button(ui, icon::COPY, tr("Copiar")).clicked() {
                    self.copy(value, false);
                }
            });
        });
        widgets::code(ui, value);
        ui.add_space(4.0);
    }
}
