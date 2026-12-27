use crate::app::App;
use crate::core::{lock, new_project};
use crate::i18n::tr;
use crate::theme::{self, icon, pal};
use crate::widgets::{self, primary};
use eframe::egui::{self, Ui};

/// Ejemplo que se muestra en el campo vacío de cada dato.
pub fn example(name: &str) -> &str {
    match name {
        "ip" => "10.10.10.5",
        "dominio" => "cliente.com",
        "url" => "https://cliente.com",
        "puerto" => "443",
        "lhost" => tr("Tu IP"),
        "lport" => tr("Tu puerto"),
        "usuario" => "admin",
        "wordlist" => "/usr/share/wordlists/…",
        _ => "",
    }
}

impl App {
    pub fn project_ui(&mut self, ui: &mut Ui) {
        let shared = self.core.clone();
        // Las acciones que vuelven a tomar el candado se aplican al soltarlo.
        let mut note = None;
        {
            let mut guard = lock(&shared);
            let core = &mut *guard;
            let Some(v) = &mut core.vault else { return };
            let data = &mut v.data;
            let mut dirty = false;
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                widgets::bar(ui, |ui| {
                    ui.add(
                        widgets::input(&mut self.new_name)
                            .hint_text(tr("Nombre del cliente o proyecto"))
                            .desired_width(300.0),
                    );
                    let name = self.new_name.trim().to_string();
                    let free = !name.is_empty() && data.projects.iter().all(|p| p.name != name);
                    if ui.add_enabled(free, egui::Button::new(tr("Crear proyecto"))).clicked() {
                        data.projects.push(new_project(&name));
                        data.active = data.projects.len() - 1;
                        self.new_name.clear();
                        self.focus = true;
                        dirty = true;
                        note = Some("Proyecto creado y activo");
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let views = [(false, tr("Datos")), (true, tr("Objetivos"))];
                        if widgets::segmented(ui, &views, &mut self.show_targets, 230.0) {
                            self.focus = true;
                            self.scroll = true;
                        }
                    });
                });
                ui.add_space(4.0);
                let active = data.active;
                if self.show_targets {
                    dirty |= self.targets_ui(ui, &mut data.projects[active]);
                    return;
                }
                widgets::group(ui, |ui| {
                    let detail = theme::dim(tr("Estos datos rellenan los comandos. Se guardan cifrados."));
                    widgets::headline(ui, icon::PROJECT, &data.projects[active].name, detail);
                    ui.add_space(8.0);
                    let mut remove = None;
                    // Orden de uso, no alfabético; los datos propios van al final.
                    const ORDER: [&str; 9] =
                        ["ip", "dominio", "url", "puerto", "usuario", "clave", "lhost", "lport", "wordlist"];
                    let vars = &mut data.projects[active].vars;
                    let mut names: Vec<String> = vars.keys().cloned().collect();
                    names.sort_by_key(|n| ORDER.iter().position(|o| o == n).unwrap_or(ORDER.len()));
                    // Dentro de la rejilla, el ancho disponible aún no se conoce.
                    let width = (ui.available_width() - 190.0).max(240.0);
                    egui::Grid::new("vars").num_columns(3).spacing([16.0, 8.0]).show(ui, |ui| {
                        for k in names {
                            let Some(val) = vars.get_mut(&k) else { continue };
                            let l = ui.label(theme::dim(tr(&k)));
                            let edit = widgets::input(val).password(k == "clave").hint_text(example(&k));
                            let r = ui.add_sized([width, 36.0], edit).labelled_by(l.id);
                            if std::mem::take(&mut self.focus) {
                                r.request_focus();
                            }
                            dirty |= r.changed();
                            // Los habituales no se quitan: solo se dejan vacíos.
                            if !ORDER.contains(&k.as_str()) && ui.button(tr("Quitar")).clicked() {
                                remove = Some(k);
                            }
                            ui.end_row();
                        }
                    });
                    if let Some(k) = remove {
                        vars.remove(&k);
                        dirty = true;
                    }
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.add(
                            widgets::input(&mut self.new_var)
                                .hint_text(tr("Otro dato, por ejemplo token"))
                                .desired_width(300.0),
                        );
                        let n = self.new_var.trim().to_string();
                        let valid = !n.is_empty() && n.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-');
                        if ui.add_enabled(valid, egui::Button::new(tr("Agregar dato"))).clicked() {
                            vars.entry(n).or_default();
                            self.new_var.clear();
                            dirty = true;
                        }
                    });
                });
                if data.projects.len() > 1 {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if !self.confirm_delete {
                            self.confirm_delete = ui.button(tr("Eliminar proyecto")).clicked();
                            return;
                        }
                        ui.label(egui::RichText::new(tr("Se borrarán todos sus datos.")).color(pal().error));
                        if primary(ui, tr("Eliminar proyecto")).clicked() {
                            data.projects.remove(active);
                            data.active = active.min(data.projects.len() - 1);
                            self.confirm_delete = false;
                            dirty = true;
                            note = Some("Proyecto eliminado");
                        }
                        if ui.button(tr("Conservar")).clicked() {
                            self.confirm_delete = false;
                        }
                    });
                }
            });
            core.dirty |= dirty;
        }
        if let Some(n) = note {
            self.notify(n);
        }
    }
}
