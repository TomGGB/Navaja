//! Objetivos del proyecto: hosts, puertos y los comandos que les van.
use super::commands::category_icon;
use crate::app::{App, Tab, Undo};
use crate::core::lock;
use crate::i18n::{tr, trf};
use crate::targets::{self, Target, suggest};
use crate::theme::{self, icon};
use crate::vault::Project;
use crate::widgets::{self, Item, Row, primary};
use eframe::egui::{self, Ui};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

type Scan = Result<(Vec<Target>, bool), String>;

/// Lectura de un escaneo en otro hilo. `None`: se cerró el diálogo sin elegir archivo.
pub struct Import {
    project: String,
    result: Receiver<Option<Scan>>,
}

impl App {
    /// Lee un archivo de Nmap; sin ruta, la pide con el diálogo del sistema.
    pub fn import(&mut self, ctx: &egui::Context, path: Option<PathBuf>, frame: Option<&eframe::Frame>) {
        let Some(project) = lock(&self.core).project().map(|p| p.name.clone()) else { return };
        let mut dialog = rfd::FileDialog::new().set_title(tr("Importar Nmap")).add_filter("Nmap XML", &["xml"]);
        if let Some(f) = frame {
            // Sin dueño, el diálogo quedaría detrás: Navaja siempre va por encima.
            dialog = dialog.set_parent(f);
        }
        let (tx, result) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(path.or_else(|| dialog.pick_file()).map(|p| targets::read(&p)));
            ctx.request_repaint();
        });
        self.importing = Some(Import { project, result });
    }

    /// Recoge lo que haya terminado de leerse y atiende los archivos soltados sobre la ventana.
    pub fn poll_import(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()));
        if let Some(p) = dropped.filter(|_| self.importing.is_none()) {
            self.import(ctx, Some(p), None);
        }
        use std::sync::mpsc::TryRecvError::Empty;
        let done = match self.importing.as_ref().map(|i| i.result.try_recv()) {
            None | Some(Err(Empty)) => return,
            Some(r) => r.ok().flatten(),
        };
        let Some(import) = self.importing.take() else { return };
        match done {
            None => {}
            Some(Err(e)) => self.message = Some(e),
            Some(Ok((found, _))) if found.is_empty() => {
                self.message = Some("El escaneo no tiene hosts activos".into());
            }
            Some(Ok((found, partial))) => {
                let mut c = lock(&self.core);
                let data = c.vault.as_mut().map(|v| &mut v.data);
                // El proyecto pudo cambiar mientras tanto: los hosts van al que los pidió.
                let Some(p) = data.and_then(|d| d.projects.iter_mut().find(|p| p.name == import.project)) else {
                    return;
                };
                let (new, updated) = p.merge(found);
                if p.target().is_none() && p.var("ip").is_empty() {
                    p.choose(0, None);
                }
                c.dirty = true;
                drop(c);
                let text = trf("{} objetivos nuevos y {} actualizados", &[&new, &updated]);
                self.notify(&text);
                if partial {
                    self.message = Some("El escaneo estaba incompleto: se importó hasta el último host".into());
                }
                self.go(Tab::Project);
                self.show_targets = true;
            }
        }
    }

    /// Devuelve si hubo cambios que guardar.
    pub fn targets_ui(&mut self, ui: &mut Ui, p: &mut Project) -> bool {
        let mut dirty = false;
        let mut undo = None;
        widgets::bar(ui, |ui| {
            let r = ui.add(
                widgets::input(&mut self.new_target)
                    .hint_text(tr("IP, hosts o redes"))
                    .desired_width((ui.available_width() - 430.0).clamp(200.0, 340.0)),
            );
            if std::mem::take(&mut self.focus) {
                r.request_focus();
            }
            let typed = targets::from_text(&self.new_target);
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let add = ui.add_enabled(!typed.is_empty(), egui::Button::new(tr("Agregar"))).clicked();
            if (add || enter) && !typed.is_empty() {
                let last = typed.last().map(|t| t.ip.clone());
                p.merge(typed);
                if let Some(i) = p.targets.iter().position(|t| Some(&t.ip) == last.as_ref()) {
                    p.choose(i, None);
                }
                self.new_target.clear();
                self.focus = true;
                self.scroll = true;
                dirty = true;
            }
            let busy = self.importing.is_some();
            let text = if busy { tr("Leyendo…") } else { tr("Importar Nmap") };
            if ui.add_enabled(!busy, egui::Button::new(text)).clicked() {
                self.pick = true;
            }
            if p.targets.is_empty() {
                return;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::icon_button(ui, icon::TRASH, tr("Quitar todos")).clicked() {
                    undo = Some(std::mem::take(&mut p.targets));
                }
                if widgets::icon_button(ui, icon::COPY, tr("Copiar todas las direcciones")).clicked() {
                    let all: Vec<_> = p.targets.iter().map(|t| t.ip.as_str()).collect();
                    self.copy(all.join("\n"), false);
                }
            });
        });
        ui.add_space(4.0);
        if p.targets.is_empty() && undo.is_none() {
            let detail = tr("Escribe una dirección, importa un XML de Nmap o suéltalo sobre la ventana.");
            widgets::empty(ui, icon::TARGET, tr("Este proyecto no tiene objetivos"), detail);
            return dirty;
        }

        let rows: Vec<Row> = p
            .targets
            .iter()
            .map(|t| Row {
                icon: icon::NETWORK,
                main: if t.host.is_empty() { t.ip.clone() } else { format!("{}  {}", t.ip, t.host) },
                meta: if t.ports.is_empty() {
                    tr("Sin puertos conocidos").into()
                } else {
                    t.ports.iter().map(|p| p.num.to_string()).collect::<Vec<_>>().join(", ")
                },
                secret: false,
                pinned: false,
                mono_meta: !t.ports.is_empty(),
                header: None,
            })
            .collect();
        let active = p.target();
        let scroll = std::mem::take(&mut self.scroll);
        let (mut picked, mut port, mut open) = (None, None, None);
        widgets::split(
            ui,
            0.42,
            |ui| picked = widgets::list(ui, &rows, active, scroll).0,
            |ui| {
                widgets::card(ui, |ui| {
                    let Some(t) = active.and_then(|i| p.targets.get(i)) else {
                        let detail = tr("Sus datos pasarán a los comandos.");
                        return widgets::empty(ui, icon::TARGET, tr("Elige un objetivo"), detail);
                    };
                    let remove = self.target_ui(ui, t, p.var("puerto"), &mut port, &mut open);
                    if remove && let Some(i) = active {
                        let before = p.targets.clone();
                        p.targets.remove(i);
                        undo = Some(before);
                    }
                });
            },
        );
        if let Some(i) = picked.filter(|i| Some(*i) != active) {
            p.choose(i, None);
            dirty = true;
        }
        if let (Some(n), Some(i)) = (port, active) {
            p.choose(i, Some(n));
            dirty = true;
        }
        if let Some(name) = open {
            self.show_command(name);
        }
        if let Some(before) = undo {
            self.offer_undo(tr("Objetivos quitados"), Undo::Targets(p.name.clone(), before));
            dirty = true;
        }
        dirty
    }

    /// Detalle de un objetivo. Devuelve si hay que quitarlo.
    fn target_ui(
        &mut self,
        ui: &mut Ui,
        t: &Target,
        chosen: &str,
        port: &mut Option<usize>,
        open: &mut Option<&'static str>,
    ) -> bool {
        let detail = match t.ports.len() {
            0 => tr("Sin puertos conocidos").to_string(),
            1 => tr("1 puerto abierto").to_string(),
            n => trf("{} puertos abiertos", &[&n]),
        };
        let detail = if t.host.is_empty() { detail } else { format!("{}, {detail}", t.host) };
        let mut remove = false;
        widgets::headline_with(ui, icon::TARGET, &t.ip, theme::dim(detail), |ui| {
            remove = widgets::icon_button(ui, icon::TRASH, tr("Quitar")).clicked();
        });
        ui.add_space(6.0);
        let now = t.ports.iter().position(|p| p.num.to_string() == chosen);
        if !t.ports.is_empty() {
            let labels: Vec<String> = t.ports.iter().map(|p| p.label()).collect();
            let items: Vec<Item> = labels.iter().map(|l| Item { text: l, glyph: "", header: None }).collect();
            let height = (ui.available_height() * 0.48).min(items.len() as f32 * 34.0 + 2.0);
            let size = egui::vec2(ui.available_width(), height);
            ui.allocate_ui(size, |ui| *port = widgets::rail(ui, "puertos", &items, now, false));
            ui.add_space(8.0);
        }
        let current = now.map(|i| &t.ports[i]);
        let title = match current {
            Some(p) => trf("Comandos para {}", &[&format!("{}/{}", p.num, p.proto)]),
            None if t.ports.is_empty() => tr("Comandos para empezar").to_string(),
            None => tr("Elige un puerto para ver sus comandos").to_string(),
        };
        ui.add(egui::Label::new(theme::strong(title, 13.5)).truncate());
        // Los que el usuario quitó de su biblioteca tampoco se sugieren.
        let find = |n: &&str| self.commands.iter().find(|c| c.nombre == **n);
        let names: Vec<&str> = suggest(current).into_iter().filter(|n| find(n).is_some()).collect();
        let items: Vec<Item> = names
            .iter()
            .filter_map(find)
            .map(|c| Item { text: tr(&c.nombre), glyph: category_icon(&c.categoria), header: None })
            .collect();
        let id = format!("sugeridos {chosen}");
        if let Some(i) = widgets::rail(ui, &id, &items, None, false) {
            *open = suggest(current).into_iter().find(|n| *n == names[i]);
        }
        remove
    }

    /// Lleva a Comandos con uno ya elegido.
    fn show_command(&mut self, name: &str) {
        let Some(i) = self.commands.iter().position(|c| c.nombre == name) else { return };
        self.query.clear();
        self.category = None;
        self.go(Tab::Commands);
        self.selected = i;
    }

    /// Selector de objetivo que acompaña a los datos de un comando.
    pub fn target_select(&mut self, ui: &mut Ui, width: f32) {
        let mut c = lock(&self.core);
        let Some(p) = c.project_mut().filter(|p| !p.targets.is_empty()) else { return };
        let active = p.target();
        let now = active.map_or(tr("Elige un objetivo").to_string(), |i| p.targets[i].ip.clone());
        let mut picked = None;
        widgets::select(ui, "objetivo", &now, width, |ui| {
            for (i, t) in p.targets.iter().enumerate() {
                let text = if t.host.is_empty() { t.ip.clone() } else { format!("{}  {}", t.ip, t.host) };
                if ui.selectable_label(active == Some(i), text).clicked() {
                    picked = Some(i);
                }
            }
        });
        if let Some(i) = picked {
            p.choose(i, None);
            c.dirty = true;
        }
    }

    /// Franja que recuerda que nada se está guardando.
    pub fn paused_ui(&mut self, ui: &mut Ui) {
        if !lock(&self.core).paused {
            return;
        }
        widgets::banner(ui, icon::PAUSE, tr("Captura en pausa: lo que copies no se guarda"), |ui| {
            if primary(ui, tr("Reanudar")).clicked() {
                lock(&self.core).paused = false;
            }
        });
    }
}
