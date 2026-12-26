use crate::app::App;
use crate::i18n::{message, tr, trf};
use crate::theme::{self, icon};
use crate::tools;
use crate::widgets::{self, primary};
use eframe::egui::{self, Ui};
use std::time::{SystemTime, UNIX_EPOCH};
use zeroize::Zeroize;

#[derive(PartialEq, Clone, Copy, Default)]
pub enum Tool {
    #[default]
    Hash,
    Password,
    Subnet,
    Date,
    Extract,
}

pub struct Tools {
    tool: Tool,
    hash: String,
    length: usize,
    symbols: bool,
    password: String,
    subnet: String,
    date: String,
    extract: String,
    defang: bool,
}

impl Default for Tools {
    fn default() -> Self {
        Tools {
            tool: Tool::Hash,
            hash: String::new(),
            length: 20,
            symbols: true,
            password: String::new(),
            subnet: String::new(),
            date: String::new(),
            extract: String::new(),
            defang: false,
        }
    }
}

impl Tools {
    #[cfg(test)]
    pub fn demo(&mut self, i: usize) {
        self.tool = [Tool::Hash, Tool::Password, Tool::Subnet, Tool::Date, Tool::Extract][i];
        self.hash = "8846f7eaee8fb117ad06bdd830b7586c".into();
        (self.subnet, self.date) = ("10.0.0.5/24".into(), "x".into());
        self.extract = "https://ejemplo.com ana@ejemplo.com 10.0.0.5".into();
    }

    pub fn clear(&mut self) {
        for s in [&mut self.hash, &mut self.password, &mut self.subnet, &mut self.date, &mut self.extract] {
            s.zeroize();
        }
    }
}

impl App {
    pub fn tools_ui(&mut self, ui: &mut Ui) {
        let options = [
            (Tool::Hash, "Hash"),
            (Tool::Password, tr("Contraseña")),
            (Tool::Subnet, tr("Subred")),
            (Tool::Date, tr("Fecha Unix")),
            (Tool::Extract, tr("Extraer datos")),
        ];
        if widgets::segmented(ui, &options, &mut self.tools.tool, ui.available_width()) {
            self.focus = true;
        }
        ui.add_space(4.0);
        egui::ScrollArea::vertical().id_salt(self.tools.tool as u8).auto_shrink(false).show(ui, |ui| {
            match self.tools.tool {
                Tool::Hash => self.hash_ui(ui),
                Tool::Password => self.password_ui(ui),
                Tool::Subnet => self.subnet_ui(ui),
                Tool::Date => self.date_ui(ui),
                Tool::Extract => self.extract_ui(ui),
            }
        });
    }

    fn focus_on(&mut self, r: &egui::Response) {
        if std::mem::take(&mut self.focus) {
            r.request_focus();
        }
    }

    fn hash_ui(&mut self, ui: &mut Ui) {
        let r = ui.add(widgets::area(
            &mut self.tools.hash,
            tr("Texto para calcular su hash, o un hash para identificarlo"),
            3,
        ));
        self.focus_on(&r);
        if self.tools.hash.is_empty() {
            return;
        }
        if let Some(kind) = tools::identify(&self.tools.hash) {
            widgets::group(ui, |ui| {
                let detail = theme::dim(tr("Entre paréntesis, el modo de hashcat"));
                widgets::headline(ui, icon::HASH, &trf("Parece {}", &[&message(kind)]), detail);
            });
        }
        self.rows(ui, Ok(tools::hashes(&self.tools.hash)));
    }

    fn password_ui(&mut self, ui: &mut Ui) {
        let t = &mut self.tools;
        if t.password.is_empty() {
            match tools::password(t.length, t.symbols) {
                Ok(p) => t.password = p,
                Err(e) => self.message = Some(format!("No se pudo generar la contraseña: {e}")),
            }
        }
        let password = self.tools.password.clone();
        widgets::group(ui, |ui| {
            let bits = tools::password_bits(self.tools.length, self.tools.symbols);
            let detail = theme::dim(trf("{} bits de entropía, sin caracteres que se confundan", &[&bits]));
            widgets::headline(ui, icon::KEY, tr("Contraseña aleatoria"), detail);
            ui.add_space(6.0);
            widgets::code(ui, &password);
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if primary(ui, tr("Copiar")).clicked() {
                    self.copy(password, true);
                }
                let again = egui::Button::new(tr("Generar otra")).corner_radius(14).min_size(egui::vec2(0.0, 38.0));
                if ui.add(again).clicked() {
                    self.tools.password.zeroize();
                }
            });
        });
        widgets::group(ui, |ui| {
            let t = &mut self.tools;
            let mut changed = false;
            ui.horizontal(|ui| {
                ui.label(tr("Longitud"));
                changed |= ui.add(egui::Slider::new(&mut t.length, 8..=64)).changed();
                ui.add_space(24.0);
                changed |= widgets::switch(ui, &mut t.symbols, tr("Incluir símbolos")).changed();
                ui.label(tr("Incluir símbolos"));
            });
            if changed {
                t.password.zeroize();
            }
        });
    }

    /// Tarjeta con filas «nombre, valor, copiar».
    fn rows(&mut self, ui: &mut Ui, result: Result<Vec<(&'static str, String)>, String>) {
        let rows = match result {
            Ok(rows) => rows,
            Err(e) => {
                ui.label(theme::dim(message(&e)));
                return;
            }
        };
        widgets::group(ui, |ui| {
            for (n, v) in rows {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(120.0, 38.0), egui::Sense::hover());
                    let font = egui::FontId::proportional(14.5);
                    ui.painter().text(rect.left_center(), egui::Align2::LEFT_CENTER, tr(n), font, theme::pal().dim);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if widgets::icon_button(ui, icon::COPY, tr("Copiar")).clicked() {
                            self.copy(v.as_str(), false);
                        }
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.add(egui::Label::new(egui::RichText::new(&v).monospace()).truncate());
                        });
                    });
                });
            }
        });
    }

    fn subnet_ui(&mut self, ui: &mut Ui) {
        let r = ui.add(widgets::input(&mut self.tools.subnet).hint_text("10.0.0.5/24").desired_width(300.0));
        self.focus_on(&r);
        ui.add_space(6.0);
        self.rows(ui, tools::subnet(&self.tools.subnet));
    }

    fn date_ui(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let r = ui.add(widgets::input(&mut self.tools.date).hint_text("1766774400").desired_width(300.0));
            self.focus_on(&r);
            if ui.button(tr("Ahora")).clicked() {
                let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
                self.tools.date = now.to_string();
            }
        });
        ui.add_space(6.0);
        self.rows(ui, tools::date(&self.tools.date));
    }

    fn extract_ui(&mut self, ui: &mut Ui) {
        let hint = tr("Pega una respuesta, un log o un correo para sacar sus URL, IP, correos y dominios");
        egui::ScrollArea::vertical().id_salt("texto").max_height(170.0).show(ui, |ui| {
            let r = ui.add(widgets::area(&mut self.tools.extract, hint, 7));
            self.focus_on(&r);
        });
        ui.horizontal(|ui| {
            let latest = self.latest();
            if ui.add_enabled(latest.is_some(), egui::Button::new(tr("Usar lo último copiado"))).clicked() {
                self.tools.extract = latest.unwrap_or_default();
            }
            ui.add_space(12.0);
            widgets::switch(ui, &mut self.tools.defang, tr("Neutralizar enlaces"));
            ui.label(tr("Neutralizar enlaces (hxxp, [.])"));
        });
        let found = tools::extract(&self.tools.extract, self.tools.defang);
        if found.is_empty() && !self.tools.extract.trim().is_empty() {
            ui.label(theme::dim(tr("No hay URL, IP, correos ni dominios en este texto.")));
        }
        for (n, v) in found {
            widgets::group(ui, |ui| self.result(ui, &format!("{}: {}", tr(n), v.len()), &v.join("\n")));
        }
    }
}
