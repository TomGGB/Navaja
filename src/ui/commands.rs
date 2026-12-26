use crate::app::{App, Tab};
use crate::commands::{self, Command};
use crate::core::lock;
use crate::i18n::{tr, trf};
use crate::theme::{self, icon, pal};
use crate::widgets::{self, Item, Row, primary};
use eframe::egui::{self, Key, Modifiers, Ui};
use std::io::Write;

#[derive(Default)]
pub struct NewCommand {
    name: String,
    category: String,
    template: String,
}

impl App {
    pub fn commands_ui(&mut self, ui: &mut Ui) {
        if self.new_command.is_some() {
            return self.new_command_ui(ui);
        }
        let ctx = ui.ctx().clone();
        self.arrows(&ctx);
        let copy = std::cell::Cell::new(self.take_enter(&ctx, Modifiers::NONE));

        let found = self.found();
        let count = if found.len() == 1 { tr("1 comando").to_string() } else { trf("{} comandos", &[&found.len()]) };
        let keys = [
            ("Enter", tr("Copiar")),
            (tr("Flechas"), tr("Elegir")),
            ("Ctrl+E", tr("Rellenar datos")),
            ("Esc", tr("Ocultar")),
        ];
        widgets::footer(ui, &keys, &count);
        let mut create = false;
        ui.horizontal(|ui| {
            self.search(ui, tr("Buscar por nombre, herramienta o categoría"), ui.available_width() - 160.0);
            create = ui.add_sized([152.0, 42.0], egui::Button::new(tr("Nuevo comando")).corner_radius(14)).clicked();
        });
        if create {
            self.new_command = Some(NewCommand::default());
            self.focus = true;
            return;
        }
        ui.add_space(4.0);
        const RAIL: f32 = 188.0;
        let rect = ui.available_rect_before_wrap();
        let column =
            |r: egui::Rect| egui::UiBuilder::new().max_rect(r).layout(egui::Layout::top_down(egui::Align::Min));
        ui.scope_builder(column(rect.with_max_x(rect.left() + RAIL)), |ui| self.categories_ui(ui));
        ui.scope_builder(column(rect.with_min_x(rect.left() + RAIL + 10.0)), |ui| self.found_ui(ui, &found, copy));
    }

    fn categories_ui(&mut self, ui: &mut Ui) {
        let mut cats: Vec<String> = Vec::new();
        for c in &self.commands {
            if !cats.contains(&c.categoria) {
                cats.push(c.categoria.clone());
            }
        }
        let mut items = vec![Item { text: tr("Todo"), glyph: icon::TERMINAL, header: None }];
        items.extend(cats.iter().map(|c| Item { text: tr(c), glyph: category_icon(c), header: None }));
        let now = self.category.as_ref().map_or(Some(0), |k| cats.iter().position(|c| c == k).map(|p| p + 1));
        if let Some(p) = widgets::rail(ui, "categorías", &items, now, false) {
            self.category = p.checked_sub(1).map(|p| cats[p].clone());
            self.selected = 0;
            self.scroll = true;
            self.focus = true;
        }
    }

    fn found_ui(&mut self, ui: &mut Ui, found: &[usize], copy: std::cell::Cell<bool>) {
        if found.is_empty() {
            widgets::empty(
                ui,
                icon::SEARCH,
                tr("Ningún comando coincide"),
                tr("Prueba con otra palabra o crea el tuyo."),
            );
            let n = self.counts().0;
            ui.vertical_centered(|ui| {
                if self.category.is_some() && ui.button(tr("Buscar en todas las categorías")).clicked() {
                    self.category = None;
                }
                if n > 0 && ui.button(trf("Ver {} en Historial", &[&n])).clicked() {
                    self.go(Tab::History);
                }
            });
            return;
        }
        let rows: Vec<Row> = found
            .iter()
            .map(|i| {
                let c = &self.commands[*i];
                Row {
                    icon: category_icon(&c.categoria),
                    main: tr(&c.nombre).into(),
                    meta: c.comando.replace('\n', " "),
                    secret: false,
                    pinned: false,
                    mono_meta: true,
                    header: None,
                }
            })
            .collect();
        self.selected = self.selected.min(rows.len() - 1);
        let selected = self.selected;
        let scroll = std::mem::take(&mut self.scroll);
        let cmd = self.commands[found[selected]].clone();
        let mut picked = None;
        widgets::split(
            ui,
            0.47,
            |ui| {
                let (clicked, double) = widgets::list(ui, &rows, selected, scroll);
                picked = clicked;
                copy.set(copy.get() | double);
            },
            |ui| {
                widgets::card(ui, |ui| self.command_ui(ui, &cmd, copy.get()));
            },
        );
        if let Some(i) = picked {
            self.selected = i;
            self.focus = true;
        }
    }

    /// Comandos que pasan el filtro de categoría y la búsqueda.
    fn found(&self) -> Vec<usize> {
        (0..self.commands.len())
            .filter(|i| {
                let c = &self.commands[*i];
                self.category.as_ref().is_none_or(|k| *k == c.categoria) && c.matches(&self.query)
            })
            .collect()
    }

    fn command_ui(&mut self, ui: &mut Ui, cmd: &Command, copy: bool) {
        let ctx = ui.ctx().clone();
        let values = lock(&self.core).vars();
        let (text, missing) = commands::fill(&cmd.comando, &values);
        let names = commands::vars(&cmd.comando);
        // Ctrl+E lleva al primer dato que falta o, si están todos, al primero.
        let mut target = ui
            .input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::E))
            .then(|| missing.first().or(names.first()).cloned())
            .flatten();

        let actions = egui::Panel::bottom("acciones").show_separator_line(false).frame(egui::Frame::new());
        actions.show(ui, |ui| {
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if primary(ui, tr("Copiar")).clicked() || copy {
                    let secret = names.iter().any(|v| v == "clave") && !missing.iter().any(|v| v == "clave");
                    self.copy_and_hide(&ctx, text.as_str(), secret);
                }
                if widgets::icon_button(ui, icon::BRACES, tr("Abrir en Codificar")).clicked() {
                    self.decoder.open(&text, true);
                    self.go(Tab::Decode);
                }
                if !missing.is_empty() {
                    let t = egui::RichText::new(trf(
                        "Falta {}",
                        &[&missing.iter().map(|m| tr(m)).collect::<Vec<_>>().join(", ")],
                    ))
                    .color(pal().secret);
                    ui.add(egui::Label::new(t).truncate());
                }
            });
        });

        egui::ScrollArea::vertical().id_salt("detalle").auto_shrink(false).show(ui, |ui| {
            widgets::headline(ui, category_icon(&cmd.categoria), tr(&cmd.nombre), theme::dim(tr(&cmd.categoria)));
            ui.add_space(6.0);
            widgets::code_pieces(ui, &commands::pieces(&cmd.comando, &values));
            if names.is_empty() {
                return;
            }
            ui.add_space(8.0);
            let project = {
                let c = lock(&self.core);
                c.vault.as_ref().and_then(|v| v.data.projects.get(v.data.active)).map(|p| p.name.clone())
            };
            ui.label(theme::strong(trf("Datos de {}", &[&project.unwrap_or_default()]), 13.5));
            // Se editan aquí mismo y quedan guardados en el proyecto.
            egui::Grid::new("datos").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
                for n in &names {
                    let mut value = values.get(n).cloned().unwrap_or_default();
                    let l = ui.label(theme::dim(tr(n)));
                    let hint = Some(commands::default(&cmd.comando, n)).filter(|d| !d.is_empty());
                    let hint = hint.unwrap_or_else(|| super::project::example(n)).to_string();
                    let edit = widgets::input(&mut value).password(n == "clave").hint_text(hint);
                    let r = ui.add_sized([ui.available_width().max(170.0), 36.0], edit).labelled_by(l.id);
                    if target.as_ref() == Some(n) {
                        r.request_focus();
                        target = None;
                    }
                    if r.changed() {
                        lock(&self.core).set_var(n, value);
                    }
                    ui.end_row();
                }
            });
        });
    }

    fn new_command_ui(&mut self, ui: &mut Ui) {
        let focus = std::mem::take(&mut self.focus);
        let Some(n) = &mut self.new_command else { return };
        ui.set_max_width(640.0);
        widgets::headline(ui, icon::PLUS, tr("Nuevo comando"), theme::dim(tr("Se guarda en tu biblioteca")));
        ui.add_space(6.0);
        ui.label(tr("Nombre"));
        let r =
            ui.add(widgets::input(&mut n.name).hint_text(tr("Nmap: solo puertos web")).desired_width(f32::INFINITY));
        if focus {
            r.request_focus();
        }
        ui.label(tr("Categoría"));
        ui.add(widgets::input(&mut n.category).hint_text("Web").desired_width(f32::INFINITY));
        ui.label(tr("Comando"));
        ui.add(widgets::area(&mut n.template, "nmap -p 80,443 {{ip}}", 5));
        ui.label(theme::dim(tr("Escribe {{ip}}, {{dominio}} o cualquier otro nombre entre llaves para rellenarlo con los datos del proyecto.")));
        ui.add_space(8.0);
        let ready = !n.name.trim().is_empty() && !n.template.trim().is_empty();
        let (mut save, mut cancel) = (false, false);
        ui.horizontal(|ui| {
            ui.add_enabled_ui(ready, |ui| save = primary(ui, tr("Guardar comando")).clicked());
            cancel = ui.button(tr("Cancelar")).clicked();
        });
        if save {
            let category = n.category.trim();
            let cmd = Command {
                nombre: n.name.trim().into(),
                categoria: if category.is_empty() { "Propios".into() } else { category.into() },
                comando: n.template.trim().into(),
            };
            // Se añade al final para no tocar los comentarios ni el orden del archivo.
            let saved = std::fs::OpenOptions::new()
                .append(true)
                .create(true)
                .open(self.dir.join("comandos.toml"))
                .and_then(|mut f| f.write_all(commands::to_toml(&cmd).as_bytes()));
            match saved {
                Ok(()) => {
                    self.reload();
                    self.query = cmd.nombre;
                    self.category = None;
                    self.selected = 0;
                    self.notify("Comando guardado");
                    cancel = true;
                }
                Err(e) => self.message = Some(format!("No se pudo guardar el comando: {e}")),
            }
        }
        if cancel {
            self.new_command = None;
            self.focus = true;
        }
    }
}

fn category_icon(category: &str) -> &'static str {
    match category {
        "Reconocimiento" => icon::RADAR,
        "DNS" => icon::GLOBE,
        "Web" => icon::CODE,
        "Inyección" => icon::BUG,
        "TLS" => icon::SHIELD,
        "Contraseñas" => icon::KEY,
        "Red interna" => icon::NETWORK,
        "Active Directory" => icon::PEOPLE,
        "Linux" => icon::LINUX,
        "Windows" => icon::WINDOWS,
        "Transferencia" => icon::DOWNLOAD,
        "Pivoting" => icon::ARROWS,
        "Nube" => icon::CLOUD,
        "Móvil" => icon::PHONE,
        "Wi-Fi" => icon::WIFI,
        "Utilidades" => icon::WRENCH,
        "Reverse shells" => icon::BOLT,
        "Bind shells" => icon::PLUG,
        "Escucha" => icon::TARGET,
        "MSFVenom" => icon::PACKAGE,
        _ => icon::TERMINAL,
    }
}
