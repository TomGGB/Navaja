//! Estado de la interfaz, ventana y navegación. Cada pestaña vive en `ui/`.
use crate::commands::{self, Command};
use crate::core::{Msg, Shared, lock};
use crate::glass::{self, Glass};
use crate::i18n::{message, tr, trf};
use crate::targets::Target;
use crate::theme::{self, Palette, icon, pal};
use crate::tray::{Action, Tray};
use crate::ui::{Decoder, HistoryFilter, Import, NewCommand, Tools};
use crate::update::{self, State, Updater};
use crate::vault::{Entry, Vault};
use crate::{config, secrets, widgets};
use eframe::egui::viewport::ResizeDirection as Dir;
use eframe::egui::{self, Key, Modifiers, Rect, RichText, Sense, Ui, ViewportCommand as VC, vec2};
use global_hotkey::{GlobalHotKeyManager, hotkey::HotKey};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc::Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use zeroize::Zeroize;

const MIN_PASS: usize = 10;
const TOAST: Duration = Duration::from_millis(2500);
/// En X11, el propio atajo captura el teclado y quita el foco un instante antes de llegar.
const FOCUS_GRACE: Duration = Duration::from_millis(200);
/// Más tiempo cuando ofrece deshacer.
const TOAST_UNDO: Duration = Duration::from_secs(6);

#[derive(PartialEq, Clone, Copy, Debug)]
pub enum Tab {
    History,
    Commands,
    Decode,
    Tools,
    Project,
    Settings,
}

pub const TABS: [(Tab, &str, &str, Key); 6] = [
    (Tab::History, "Historial", icon::HISTORY, Key::Num1),
    (Tab::Commands, "Comandos", icon::TERMINAL, Key::Num2),
    (Tab::Decode, "Decodificar", icon::BRACES, Key::Num3),
    (Tab::Tools, "Herramientas", icon::WRENCH, Key::Num4),
    (Tab::Project, "Proyecto", icon::PROJECT, Key::Num5),
    (Tab::Settings, "Ajustes", icon::GEAR, Key::Num6),
];

/// Espacio transparente alrededor de las islas, para la sombra.
const MARGIN: f32 = 24.0;
const DOCK: f32 = 62.0;
const TAB_W: f32 = 88.0;

/// Atajo global activo. Debe vivir en el hilo principal.
pub struct Hotkeys {
    manager: Result<GlobalHotKeyManager, String>,
    current: Option<HotKey>,
}

impl Hotkeys {
    pub fn new() -> Self {
        Hotkeys { manager: GlobalHotKeyManager::new().map_err(|e| e.to_string()), current: None }
    }

    /// Cambia el atajo. Si el nuevo falla, conserva el anterior.
    pub fn set(&mut self, text: &str) -> Result<(), String> {
        let fail = |e: String| format!("No se pudo usar el atajo {text}: {e}. Elige otro en Ajustes.");
        let key: HotKey = text.parse().map_err(|e| fail(format!("{e}")))?;
        if self.current == Some(key) {
            return Ok(());
        }
        let m = self.manager.as_ref().map_err(|e| fail(e.clone()))?;
        m.register(key).map_err(|e| fail(e.to_string()))?;
        if let Some(old) = self.current.replace(key) {
            let _ = m.unregister(old);
        }
        Ok(())
    }
}

/// Lo que hace falta para deshacer un borrado.
pub enum Undo {
    Entry(usize, Entry),
    /// Contenido anterior de `comandos.toml`.
    Commands(String),
    /// Proyecto y sus objetivos anteriores.
    Targets(String, Vec<Target>),
}

struct Toast {
    text: String,
    born: Instant,
    until: Instant,
    undo: Option<Undo>,
}

pub struct App {
    pub core: Shared,
    tx: Sender<Msg>,
    worker: Option<JoinHandle<()>>,
    toggle: Arc<AtomicBool>,
    /// Desde cuándo la ventana no tiene el foco.
    lost_focus: Option<Instant>,
    #[cfg(target_os = "linux")]
    pub x11: Option<u32>,
    pub dir: PathBuf,
    pub hotkeys: Hotkeys,
    pub commands: Vec<Command>,
    /// Comandos incluidos que el usuario quitó.
    pub hidden: usize,
    pub tab: Tab,
    pub visible: bool,
    /// Pide enfocar el campo principal de la pestaña en el próximo cuadro.
    pub focus: bool,
    quitting: bool,
    pub query: String,
    pub selected: usize,
    pub scroll: bool,
    pub filter: HistoryFilter,
    pub revealed: Option<u64>,
    pub category: Option<String>,
    pub new_command: Option<NewCommand>,
    pub decoder: Decoder,
    pub tools: Tools,
    pub new_name: String,
    pub new_var: String,
    pub new_target: String,
    /// En Proyecto, muestra los objetivos en vez de los datos.
    pub show_targets: bool,
    pub importing: Option<Import>,
    /// Pide abrir el diálogo de archivos en cuanto termine el cuadro.
    pub pick: bool,
    pub tray: Option<Tray>,
    pub confirm_delete: bool,
    pub recording: bool,
    pass: String,
    pass2: String,
    pub message: Option<String>,
    toast: Option<Toast>,
    glass: Glass,
    /// Tema aplicado, para detectar cambios.
    dark: Option<bool>,
    shown_at: Instant,
    tab_at: Instant,
    pub updater: Updater,
}

impl App {
    pub fn new(
        ctx: &egui::Context,
        core: Shared,
        tx: Sender<Msg>,
        worker: JoinHandle<()>,
        toggle: Arc<AtomicBool>,
        dir: PathBuf,
        hotkeys: Hotkeys,
    ) -> Self {
        theme::fonts(ctx);
        let glass = Glass::new();
        glass.refresh(ctx);
        ctx.send_viewport_cmd(VC::ContentProtected(lock(&core).config.proteger_pantalla));
        let mut app = App {
            core,
            tx,
            worker: Some(worker),
            toggle,
            lost_focus: None,
            #[cfg(target_os = "linux")]
            x11: None,
            dir,
            hotkeys,
            commands: vec![],
            hidden: 0,
            tab: Tab::History,
            visible: true,
            focus: true,
            quitting: false,
            query: String::new(),
            selected: 0,
            scroll: false,
            filter: HistoryFilter::All,
            revealed: None,
            category: None,
            new_command: None,
            decoder: Decoder::default(),
            tools: Tools::default(),
            new_name: String::new(),
            new_var: String::new(),
            new_target: String::new(),
            show_targets: false,
            importing: None,
            pick: false,
            tray: None,
            confirm_delete: false,
            recording: false,
            pass: String::new(),
            pass2: String::new(),
            message: None,
            toast: None,
            glass,
            dark: None,
            shown_at: Instant::now(),
            tab_at: Instant::now(),
            updater: Updater::default(),
        };
        app.reload();
        app
    }

    pub fn reload(&mut self) {
        match config::read_or_create(&self.dir, "comandos.toml", commands::TEMPLATE)
            .and_then(|s| Ok((commands::library(&s)?, commands::hidden(&s))))
        {
            Ok((c, hidden)) => {
                self.message = None;
                self.commands = c;
                self.hidden = hidden;
            }
            Err(e) => {
                self.commands = commands::builtin();
                self.message = Some(format!("Revisa comandos.toml: {e}"));
            }
        }
    }

    fn show(&mut self, ctx: &egui::Context) {
        self.visible = true;
        self.shown_at = Instant::now();
        self.glass.refresh(ctx);
        self.query.clear();
        self.go(self.tab);
        lock(&self.core).last_use = Instant::now();
        ctx.send_viewport_cmd(VC::Visible(true));
        ctx.send_viewport_cmd(VC::Focus);
        #[cfg(target_os = "linux")]
        if let Some(w) = self.x11 {
            crate::x11::skip_taskbar(w);
        }
    }

    /// Atajo global o segunda instancia: oculta la ventana si se está usando y, si no, la trae al frente.
    fn attend_toggle(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().focused.unwrap_or(true)) {
            self.lost_focus = None;
        } else {
            self.lost_focus.get_or_insert_with(Instant::now);
        }
        if self.toggle.swap(false, Ordering::SeqCst) {
            let in_use = self.lost_focus.is_none_or(|t| t.elapsed() < FOCUS_GRACE);
            if self.visible && in_use {
                self.hide(ctx);
            } else {
                self.show(ctx);
            }
        }
    }

    pub fn hide(&mut self, ctx: &egui::Context) {
        self.visible = false;
        self.revealed = None;
        self.recording = false;
        self.pass.zeroize();
        self.pass2.zeroize();
        ctx.send_viewport_cmd(VC::Visible(false));
    }

    pub fn go(&mut self, tab: Tab) {
        if self.tab != tab {
            self.tab = tab;
            self.tab_at = Instant::now();
        }
        self.focus = true;
        self.selected = 0;
        self.scroll = true;
        self.revealed = None;
        self.recording = false;
        self.confirm_delete = false;
    }

    pub fn copy(&mut self, text: impl Into<String>, secret: bool) {
        let text = text.into();
        let secret = secret || secrets::detect(&text).is_some();
        let _ = self.tx.send(Msg::Copy { text, secret });
        self.notify(if secret { tr("Copiado. Se borrará solo del portapapeles") } else { tr("Copiado") });
    }

    /// Copia desde una lista: es el final del flujo, así que cede el paso a la otra ventana.
    pub fn copy_and_hide(&mut self, ctx: &egui::Context, text: impl Into<String>, secret: bool) {
        self.copy(text, secret);
        if lock(&self.core).config.ocultar_al_copiar {
            self.toast = None;
            self.hide(ctx);
        }
    }

    pub fn notify(&mut self, text: &str) {
        self.toast =
            Some(Toast { text: tr(text).into(), born: Instant::now(), until: Instant::now() + TOAST, undo: None });
    }

    pub fn delete(&mut self, id: u64) {
        let undo = lock(&self.core).delete(id);
        if let Some((i, e)) = undo {
            self.offer_undo(tr("Entrada borrada"), Undo::Entry(i, e));
        }
    }

    pub fn offer_undo(&mut self, text: &str, undo: Undo) {
        let now = Instant::now();
        self.toast = Some(Toast { text: text.into(), born: now, until: now + TOAST_UNDO, undo: Some(undo) });
    }

    fn undo(&mut self, u: Undo) {
        match u {
            Undo::Entry(i, e) => lock(&self.core).restore(i, e),
            Undo::Commands(file) => drop(self.save_commands(Ok(file))),
            Undo::Targets(name, targets) => {
                let mut c = lock(&self.core);
                let projects = c.vault.as_mut().map(|v| &mut v.data.projects);
                if let Some(p) = projects.and_then(|p| p.iter_mut().find(|p| p.name == name)) {
                    p.targets = targets;
                    c.dirty = true;
                }
            }
        }
    }

    /// Enter copia salvo que haya un botón enfocado, que entonces es quien lo recibe.
    pub fn take_enter(&self, ctx: &egui::Context, m: Modifiers) -> bool {
        let free = ctx.memory(|m| m.focused().is_none()) || ctx.text_edit_focused();
        free && ctx.input_mut(|i| i.consume_key(m, Key::Enter))
    }

    fn lock_now(&mut self) {
        lock(&self.core).lock_vault();
        self.forget();
    }

    /// Borra de la interfaz lo que pudiera quedar a la vista tras bloquear.
    fn forget(&mut self) {
        self.query.zeroize();
        self.decoder.clear();
        self.tools.clear();
        self.new_command = None;
        self.importing = None;
        self.new_target.zeroize();
        self.toast = None;
        self.revealed = None;
        self.focus = true;
    }

    fn quit(&mut self, ctx: &egui::Context) {
        self.quitting = true;
        ctx.send_viewport_cmd(VC::Close);
    }

    fn unlock_ui(&mut self, ui: &mut Ui) {
        let path = self.dir.join("boveda.nvj");
        let new = !path.exists();
        let (title, detail) = if new {
            (
                tr("Crea tu contraseña maestra"),
                tr("Cifra tu historial y tus proyectos. Si la olvidas, no se pueden recuperar."),
            )
        } else {
            (tr("Navaja está bloqueada"), tr("Mientras tanto no se guarda lo que copias."))
        };
        ui.vertical_centered(|ui| {
            ui.add_space(12.0);
            let (rect, _) = ui.allocate_exact_size(vec2(64.0, 64.0), Sense::hover());
            widgets::tile(ui, rect, icon::LOCK, pal().accent);
            ui.add_space(6.0);
            ui.label(theme::strong(title, 21.0));
            ui.label(theme::dim(detail));
            ui.add_space(10.0);
            let r =
                ui.add(widgets::input(&mut self.pass).password(true).hint_text(tr("Contraseña")).desired_width(300.0));
            if std::mem::take(&mut self.focus) {
                r.request_focus();
            }
            if new {
                let hint = tr("Repite la contraseña");
                ui.add(widgets::input(&mut self.pass2).password(true).hint_text(hint).desired_width(300.0));
            }
            ui.add_space(6.0);
            let enter = self.take_enter(ui.ctx(), Modifiers::NONE);
            if widgets::primary(ui, if new { tr("Crear bóveda") } else { tr("Desbloquear") }).clicked() || enter {
                self.unlock(&path, new);
            }
            if let Some(e) = &self.message {
                ui.label(RichText::new(message(e)).color(pal().error));
            }
        });
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
            ui.horizontal(|ui| {
                let ctx = ui.ctx().clone();
                ui.add_space(ui.available_width() / 2.0 - 42.0);
                if widgets::icon_button(ui, icon::MINUS, tr("Ocultar (Esc)")).clicked() {
                    self.hide(&ctx);
                }
                if widgets::icon_button(ui, icon::POWER, tr("Salir (Ctrl+Q)")).clicked() {
                    self.quit(&ctx);
                }
            });
        });
    }

    fn unlock(&mut self, path: &std::path::Path, new: bool) {
        if new && self.pass.chars().count() < MIN_PASS {
            self.message = Some(format!("La contraseña debe tener al menos {MIN_PASS} caracteres"));
            return;
        }
        if new && self.pass != self.pass2 {
            self.message = Some("Las contraseñas no coinciden".into());
            return;
        }
        match if new { Vault::create(path, &self.pass) } else { Vault::open(path, &self.pass) } {
            Ok(v) => {
                let mut c = lock(&self.core);
                c.vault = Some(v);
                c.last_use = Instant::now();
                c.ensure_project();
                self.message = None;
            }
            Err(e) => self.message = Some(e),
        }
        self.pass.zeroize();
        self.pass2.zeroize();
        self.focus = true;
    }

    /// Barra inferior: proyecto activo, pestañas y acciones, cada una en su isla.
    fn dock_ui(&mut self, ui: &mut Ui, area: Rect) {
        const GAP: f32 = 10.0;
        const PROJECT: f32 = 178.0;
        const ACTIONS: f32 = 138.0;
        let tabs_w = TAB_W * TABS.len() as f32 + 10.0;
        let total = PROJECT + tabs_w + ACTIONS + GAP * 2.0;
        let mut x = area.center().x - total / 2.0;
        let mut island = |w: f32| {
            let r = Rect::from_min_size(egui::pos2(x, area.top()), vec2(w, DOCK));
            x += w + GAP;
            r
        };
        let (project, tabs, actions) = (island(PROJECT), island(tabs_w), island(ACTIONS));
        for r in [project, tabs, actions] {
            self.glass.island(ui, r, 24);
            self.draggable(ui, r);
        }

        let inner = |r: Rect| {
            egui::UiBuilder::new()
                .max_rect(r.shrink2(vec2(10.0, 0.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center))
        };
        ui.scope_builder(inner(project), |ui| self.project_menu(ui));

        // El realce se desliza hasta la pestaña elegida.
        let index = TABS.iter().position(|t| t.0 == self.tab).unwrap_or(0);
        let glided = theme::glide(ui.ctx(), ui.scope_id().with("realce"), index as f32, 0.18);
        let cell = |i: f32| {
            Rect::from_min_size(tabs.min + vec2(5.0 + i * TAB_W, 5.0), vec2(TAB_W, DOCK - 10.0)).shrink2(vec2(1.0, 0.0))
        };
        ui.painter().rect_filled(cell(glided), 19, if pal().dark { pal().raised } else { egui::Color32::WHITE });
        let counts = self.counts();
        for (i, (tab, name, glyph, _)) in TABS.iter().enumerate() {
            // Al buscar, la insignia dice cuántos resultados hay en cada lista.
            let badge = match tab {
                Tab::History => counts.0,
                Tab::Commands => counts.1,
                _ => 0,
            };
            let id = ui.scope_id().with(("pestaña", i));
            let r = widgets::dock_tab(ui, cell(i as f32), id, glyph, tr(name), i == index, badge);
            if r.on_hover_text(format!("Ctrl+{}", i + 1)).clicked() {
                self.go(*tab);
            }
        }

        let ctx = ui.ctx().clone();
        ui.scope_builder(inner(actions), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if widgets::icon_button(ui, icon::LOCK, tr("Bloquear (Ctrl+L)")).clicked() {
                self.lock_now();
            }
            if widgets::icon_button(ui, icon::MINUS, tr("Ocultar (Esc)")).clicked() {
                self.hide(&ctx);
            }
            if widgets::icon_button(ui, icon::POWER, tr("Salir (Ctrl+Q)")).clicked() {
                self.quit(&ctx);
            }
        });
    }

    fn project_menu(&mut self, ui: &mut Ui) {
        let (names, active) = {
            let c = lock(&self.core);
            let Some(v) = &c.vault else { return };
            (v.data.projects.iter().map(|p| p.name.clone()).collect::<Vec<_>>(), v.data.active)
        };
        let p = pal();
        let mut job = egui::text::LayoutJob::default();
        let fmt =
            |font, color| egui::TextFormat { valign: egui::Align::Center, ..egui::TextFormat::simple(font, color) };
        job.append(icon::PROJECT, 0.0, fmt(theme::icon_font(19.0), p.accent));
        let name: String = names.get(active).map(|n| n.chars().take(12).collect()).unwrap_or_default();
        job.append(&name, 8.0, fmt(theme::strong_font(14.0), p.text));
        job.append(icon::CARET, 8.0, fmt(theme::icon_font(13.0), p.dim));
        let button =
            egui::Button::new(job).fill(egui::Color32::TRANSPARENT).min_size(vec2(156.0, 42.0)).corner_radius(16);
        let (r, _) = egui::containers::menu::MenuButton::from_button(button).ui(ui, |ui| {
            ui.set_min_width(190.0);
            for (i, n) in names.iter().enumerate() {
                let text = if i == active { theme::strong(n, 14.5).color(p.accent) } else { RichText::new(n) };
                if ui
                    .add(egui::Button::new(text).fill(egui::Color32::TRANSPARENT).min_size(vec2(190.0, 34.0)))
                    .clicked()
                {
                    let mut c = lock(&self.core);
                    if let Some(v) = &mut c.vault {
                        v.data.active = i;
                    }
                    c.dirty = true;
                }
            }
            ui.separator();
            if ui.add(egui::Button::new(tr("Editar proyectos")).min_size(vec2(190.0, 34.0))).clicked() {
                self.go(Tab::Project);
            }
        });
        r.on_hover_text(tr("Proyecto activo: sus datos rellenan los comandos"));
    }

    /// Cualquier zona libre de una isla sirve para mover la ventana.
    fn draggable(&self, ui: &Ui, rect: Rect) {
        let id = ui.scope_id().with(("mover", rect.min.x as i32, rect.min.y as i32));
        // También atrapa el clic, para que no cuente como clic fuera de las islas.
        if ui.interact(rect, id, Sense::CLICK | Sense::DRAG).drag_started() {
            ui.ctx().send_viewport_cmd(VC::StartDrag);
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context, unlocked: bool) {
        let key = |m, k| ctx.input_mut(|i| i.consume_key(m, k));
        if key(Modifiers::COMMAND, Key::Q) {
            self.quit(ctx);
        }
        if key(Modifiers::NONE, Key::Escape) {
            // Esc retrocede un paso: cierra el formulario, limpia la búsqueda y por último oculta.
            if self.new_command.take().is_some() {
                self.focus = true;
            } else if !self.query.is_empty() && matches!(self.tab, Tab::History | Tab::Commands) {
                self.query.clear();
                self.focus = true;
            } else {
                self.hide(ctx);
            }
        }
        if !unlocked {
            return;
        }
        for (tab, _, _, k) in TABS {
            if key(Modifiers::COMMAND, k) {
                self.go(tab);
            }
        }
        let i = TABS.iter().position(|t| t.0 == self.tab).unwrap_or(0);
        if key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Tab) {
            self.go(TABS[(i + TABS.len() - 1) % TABS.len()].0);
        } else if key(Modifiers::COMMAND, Key::Tab) {
            self.go(TABS[(i + 1) % TABS.len()].0);
        }
        if key(Modifiers::COMMAND, Key::L) {
            self.lock_now();
        }
        if key(Modifiers::COMMAND, Key::F) {
            // En Decodificar, el buscador es el de operaciones.
            *if self.tab == Tab::Decode { &mut self.decoder.searching } else { &mut self.focus } = true;
        }
    }

    /// Aviso breve: una isla que sube sobre el borde inferior del panel.
    fn toast_ui(&mut self, ui: &mut Ui, panel: Rect) {
        let Some(t) = &self.toast else { return };
        if t.until <= Instant::now() {
            self.toast = None;
            return;
        }
        let (text, can_undo) = (t.text.clone(), t.undo.is_some());
        let rise = theme::since(ui.ctx(), t.born, 0.22);
        let p = pal();
        let galley = ui.painter().layout_no_wrap(text, theme::strong_font(14.0), p.text);
        let w = galley.size().x + 58.0 + if can_undo { 104.0 } else { 0.0 };
        let center = egui::pos2(panel.center().x, panel.bottom() - 46.0 + (1.0 - rise) * 18.0);
        let rect = Rect::from_center_size(center, vec2(w, 46.0));
        let mut undo = false;
        egui::Area::new(egui::Id::unique("aviso")).order(egui::Order::Foreground).fixed_pos(rect.min).show(
            ui.ctx(),
            |ui| {
                ui.set_opacity(rise);
                let (rect, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
                ui.painter().rect_filled(rect, 23, p.solid);
                ui.painter().rect_stroke(rect, 23, egui::Stroke::new(1.0, p.line), egui::StrokeKind::Inside);
                let at = rect.left_center() + vec2(24.0, 0.0);
                ui.painter().text(at, egui::Align2::CENTER_CENTER, icon::CHECK, theme::icon_font(18.0), p.accent);
                ui.painter().galley(rect.left_center() + vec2(40.0, -galley.size().y / 2.0), galley, p.text);
                if can_undo {
                    let b =
                        Rect::from_min_max(rect.right_top() + vec2(-106.0, 6.0), rect.right_bottom() - vec2(7.0, 6.0));
                    undo = ui.put(b, egui::Button::new(tr("Deshacer")).corner_radius(17)).clicked();
                }
            },
        );
        if undo && let Some(u) = self.toast.take().and_then(|t| t.undo) {
            self.undo(u);
        }
    }

    fn error_ui(&mut self, ui: &mut Ui) {
        let error = lock(&self.core).error.clone();
        let Some(e) = self.message.clone().or(error).map(|e| message(&e)) else { return };
        egui::Frame::new().fill(pal().error.gamma_multiply(0.16)).corner_radius(14).inner_margin(8).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(4.0);
                ui.label(RichText::new(icon::WARNING).font(theme::icon_font(18.0)).color(pal().error));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::icon_button(ui, icon::CLOSE, tr("Cerrar")).clicked() {
                        self.message = None;
                        lock(&self.core).error = None;
                    }
                    let left = egui::Layout::left_to_right(egui::Align::Center);
                    ui.with_layout(left, |ui| ui.add(egui::Label::new(e).wrap()));
                });
            });
        });
        ui.add_space(4.0);
    }

    /// Versión nueva: avisa, y solo descarga si el usuario acepta.
    fn update_ui(&mut self, ui: &mut Ui) {
        let state = self.updater.state();
        let text = match &state {
            State::Available(r) => trf("Navaja {} está disponible. ¿Quieres descargarla e instalarla?", &[&r.version]),
            State::Downloading(n) => trf("Descargando la actualización: {} %", &[n]),
            State::Ready(v) => trf("Navaja {} está instalada. Reinicia para usarla.", &[v]),
            State::Failed(e) if self.updater.manual => message(e),
            _ => return,
        };
        let ctx = ui.ctx().clone();
        widgets::banner(ui, icon::DOWNLOAD, &text, |ui| match state {
            State::Available(r) => {
                if ui.button(tr("Ahora no")).clicked() {
                    self.updater.dismiss();
                }
                if ui.button(tr("Novedades")).clicked() {
                    self.open(&r.page);
                }
                if widgets::primary(ui, tr("Descargar y actualizar")).clicked() {
                    self.updater.install(&ctx, r);
                }
            }
            State::Ready(_) => {
                if ui.button(tr("Más tarde")).clicked() {
                    self.updater.dismiss();
                }
                if widgets::primary(ui, tr("Reiniciar ahora")).clicked() {
                    update::restart_on_exit();
                    self.quit(&ctx);
                }
            }
            State::Failed(_) if widgets::icon_button(ui, icon::CLOSE, tr("Cerrar")).clicked() => {
                self.updater.dismiss();
            }
            _ => {}
        });
    }

    /// Abre una carpeta o un enlace con el programa del sistema.
    pub fn open(&mut self, target: &str) {
        let program = if cfg!(windows) { "explorer" } else { "xdg-open" };
        if let Err(e) = std::process::Command::new(program).arg(target).spawn() {
            self.message = Some(format!("No se pudo abrir {target}: {e}"));
        }
    }

    /// La ventana no tiene bordes del sistema: los del conjunto de islas cambian su tamaño.
    fn resize_edges(&self, ui: &Ui, r: Rect) {
        use egui::CursorIcon as C;
        const T: f32 = 5.0;
        let edge = |x0, y0, x1, y1| Rect::from_min_max(egui::pos2(x0, y0), egui::pos2(x1, y1));
        let zones = [
            (edge(r.left() - T, r.top(), r.left() + T, r.bottom()), Dir::West, C::ResizeWest),
            (edge(r.right() - T, r.top(), r.right() + T, r.bottom()), Dir::East, C::ResizeEast),
            (edge(r.left(), r.top() - T, r.right(), r.top() + T), Dir::North, C::ResizeNorth),
            (edge(r.left(), r.bottom() - T, r.right(), r.bottom() + T), Dir::South, C::ResizeSouth),
            (Rect::from_center_size(r.left_top() + vec2(5.0, 5.0), vec2(20.0, 20.0)), Dir::NorthWest, C::ResizeNwSe),
            (
                Rect::from_center_size(r.right_bottom() - vec2(5.0, 5.0), vec2(20.0, 20.0)),
                Dir::SouthEast,
                C::ResizeNwSe,
            ),
        ];
        for (i, (rect, dir, cursor)) in zones.into_iter().enumerate() {
            let z = ui.interact(rect, ui.scope_id().with(("borde", i)), Sense::DRAG).on_hover_cursor(cursor);
            if z.drag_started() {
                ui.ctx().send_viewport_cmd(VC::BeginResize(dir));
            }
        }
    }

    /// Recalcula los colores si cambió el tema o el fondo de pantalla.
    fn update_theme(&mut self, ctx: &egui::Context) {
        let c = lock(&self.core).config.clone();
        theme::set_motion(c.animaciones && glass::animations_enabled());
        let dark = match c.tema {
            config::Tema::Oscuro => true,
            config::Tema::Claro => false,
            config::Tema::Auto => ctx.system_theme() != Some(egui::Theme::Light),
        };
        if self.glass.poll() || self.dark != Some(dark) {
            self.dark = Some(dark);
            theme::apply(ctx, Palette::new(dark, self.glass.accent()));
        }
    }

    fn draw(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.update_theme(&ctx);
        let mut unlocked = lock(&self.core).vault.is_some();
        // Mientras se graba un atajo, las teclas son para la grabación.
        if !self.recording {
            self.shortcuts(&ctx, unlocked);
            unlocked = lock(&self.core).vault.is_some();
        }
        if !unlocked && self.revealed.is_some() | !self.decoder.input.is_empty() | !self.query.is_empty() {
            self.forget(); // El bloqueo automático ocurre en otro hilo.
        }

        if unlocked {
            self.poll_import(&ctx);
        }

        let full = ui.max_rect();
        // Un clic en la zona transparente se comporta como un clic fuera: oculta la ventana.
        if ui.interact(full, ui.scope_id().with("fuera"), Sense::CLICK).clicked() {
            self.hide(&ctx);
        }
        // Al aparecer, todo sube unos píxeles mientras gana opacidad.
        let open = theme::since(&ctx, self.shown_at, 0.20);
        ui.set_opacity(open);
        let area = full.shrink(MARGIN).translate(vec2(0.0, (1.0 - open) * 16.0));
        let down = egui::Layout::top_down(egui::Align::Min);

        if !unlocked {
            let panel = Rect::from_center_size(area.center(), vec2(480.0, 430.0));
            self.glass.island(ui, panel, 28);
            self.draggable(ui, panel);
            let b = egui::UiBuilder::new().max_rect(panel.shrink(22.0)).layout(down);
            ui.scope_builder(b, |ui| self.unlock_ui(ui));
        } else {
            let panel = area.with_max_y(area.bottom() - DOCK - 12.0);
            self.glass.island(ui, panel, 28);
            self.draggable(ui, panel);
            let dock = area.with_min_y(area.bottom() - DOCK);
            self.dock_ui(ui, dock);

            let turn = theme::since(&ctx, self.tab_at, 0.18);
            let content = panel.shrink(18.0).translate(vec2(0.0, (1.0 - turn) * 10.0));
            let b = egui::UiBuilder::new().max_rect(content).layout(down).id_salt(self.tab as u8);
            ui.scope_builder(b, |ui| {
                ui.multiply_opacity(turn);
                self.error_ui(ui);
                self.update_ui(ui);
                self.paused_ui(ui);
                match self.tab {
                    Tab::History => self.history_ui(ui),
                    Tab::Commands => self.commands_ui(ui),
                    Tab::Decode => self.decode_ui(ui),
                    Tab::Tools => self.tools_ui(ui),
                    Tab::Project => self.project_ui(ui),
                    Tab::Settings => self.settings_ui(ui),
                }
            });
            self.toast_ui(ui, panel);
            self.resize_edges(ui, area);
        }
        if self.visible {
            // Mantiene al día la cuenta atrás de los secretos.
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }
}

impl eframe::App for App {
    // También corre con la ventana oculta, así que aquí se atiende el atajo global.
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.attend_toggle(ctx);
        for action in self.tray.as_ref().map(Tray::take).unwrap_or_default() {
            match action {
                Action::Open => self.show(ctx),
                Action::Pause => {
                    let mut c = lock(&self.core);
                    c.paused = !c.paused;
                }
                Action::Lock => self.lock_now(),
                Action::Quit => self.quit(ctx),
            }
        }
        if let Some(t) = &mut self.tray {
            let (paused, unlocked) = {
                let c = lock(&self.core);
                (c.paused, c.vault.is_some())
            };
            t.sync(paused, unlocked);
        }
        if self.visible && self.updater.due() && lock(&self.core).config.buscar_actualizaciones {
            self.updater.check(ctx, false);
        }
        // Alt+F4 oculta; para terminar está «Salir».
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting {
            ctx.send_viewport_cmd(VC::CancelClose);
            self.hide(ctx);
        }
    }

    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        self.draw(ui);
        if std::mem::take(&mut self.pick) {
            self.import(ui.ctx(), None, Some(frame));
        }
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        let _ = self.tx.send(Msg::Quit);
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

/// Dibuja cada pantalla en los seis idiomas, sin ventana, y busca textos cortados o encimados.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{core::Core, i18n};
    use egui::{Pos2, Shape};
    use std::collections::HashMap;

    struct Text {
        rect: Rect,
        clip: Rect,
        text: String,
        elided: bool,
    }

    fn texts(shape: &Shape, clip: Rect, out: &mut Vec<Text>) {
        match shape {
            Shape::Vec(v) => v.iter().for_each(|s| texts(s, clip, out)),
            Shape::Text(t) if !t.galley.text().trim().is_empty() => out.push(Text {
                rect: t.galley.rect.translate(t.pos.to_vec2()),
                clip,
                text: t.galley.text().to_string(),
                elided: t.galley.elided,
            }),
            _ => {}
        }
    }

    struct Bench {
        ctx: egui::Context,
        app: App,
        size: egui::Vec2,
        time: f64,
        problems: Vec<String>,
        /// Con imágenes, guarda cada pantalla que se indique con `shot`.
        shots: Option<Shots>,
        /// Nombre de la próxima imagen; vacío para no guardarla.
        only: &'static str,
    }

    /// Dibujante por software: permite ver la interfaz sin abrir ninguna ventana.
    struct Shots {
        prefix: String,
        dark: bool,
        textures: HashMap<egui::TextureId, ([usize; 2], Vec<egui::Color32>)>,
    }

    const SCALE: f32 = 1.0;

    impl Shots {
        fn learn(&mut self, delta: &egui::TexturesDelta) {
            for (id, d) in delta.set.iter().flat_map(|(id, all)| all.iter().map(move |d| (id, d))) {
                let egui::ImageData::Color(new) = &d.image;
                let [w, h] = new.resolution();
                let Some([x, y]) = d.pos else {
                    self.textures.insert(*id, ([w, h], new.pixels().to_vec()));
                    continue;
                };
                let (size, old) = self.textures.get_mut(id).unwrap();
                for row in 0..h {
                    let to = (y + row) * size[0] + x;
                    old[to..to + w].copy_from_slice(&new.pixels()[row * w..(row + 1) * w]);
                }
            }
        }

        fn save(&self, name: &str, size: egui::Vec2, prims: &[egui::ClippedPrimitive]) {
            let (w, h) = ((size.x * SCALE) as usize, (size.y * SCALE) as usize);
            let mut out = vec![[92.0f32, 104.0, 128.0]; w * h];
            for p in prims {
                let egui::epaint::Primitive::Mesh(m) = &p.primitive else { continue };
                let (size, pixels) = &self.textures[&m.texture_id];
                let clip = Rect::from_min_max(
                    (p.clip_rect.min.to_vec2() * SCALE).to_pos2(),
                    (p.clip_rect.max.to_vec2() * SCALE).to_pos2(),
                );
                for t in m.indices.chunks(3) {
                    let v = [0, 1, 2].map(|i| m.vertices[t[i] as usize]);
                    let q = v.map(|v| v.pos.to_vec2() * SCALE);
                    let cross = |a: egui::Vec2, b: egui::Vec2| a.x * b.y - a.y * b.x;
                    let whole = cross(q[1] - q[0], q[2] - q[0]);
                    if whole.abs() < 1e-6 {
                        continue;
                    }
                    let range = |f: fn(egui::Vec2) -> f32, lo: f32, hi: f32, max: usize| {
                        let a = q.iter().map(|v| f(*v)).fold(f32::MAX, f32::min).max(lo).max(0.0);
                        let b = q.iter().map(|v| f(*v)).fold(f32::MIN, f32::max).min(hi).min(max as f32);
                        (a - 0.5).ceil().max(0.0) as usize..(b - 0.5).ceil().max(0.0) as usize
                    };
                    for y in range(|v| v.y, clip.top(), clip.bottom(), h) {
                        for x in range(|v| v.x, clip.left(), clip.right(), w) {
                            let at = vec2(x as f32 + 0.5, y as f32 + 0.5);
                            let k = [
                                cross(q[1] - at, q[2] - at) / whole,
                                cross(q[2] - at, q[0] - at) / whole,
                                cross(q[0] - at, q[1] - at) / whole,
                            ];
                            // El borde compartido por dos triángulos cuenta una sola vez.
                            if k[0] < 0.0 || k[1] < 0.0 || k[2] <= 0.0 {
                                continue;
                            }
                            let mix = |f: &dyn Fn(usize) -> f32| (0..3).map(|i| f(i) * k[i]).sum::<f32>();
                            let texel = |uv: f32, n: usize| ((uv * n as f32) as usize).min(n - 1);
                            let (tx, ty) = (texel(mix(&|i| v[i].uv.x), size[0]), texel(mix(&|i| v[i].uv.y), size[1]));
                            let c = pixels[ty * size[0] + tx].to_array();
                            let part = |n: usize| mix(&|i| v[i].color.to_array()[n] as f32) * c[n] as f32 / 255.0;
                            let left = 1.0 - part(3) / 255.0;
                            let d = &mut out[y * w + x];
                            *d = [0, 1, 2].map(|n| part(n) + d[n] * left);
                        }
                    }
                }
            }
            let raw = out.iter().flat_map(|c| c.map(|v| v.clamp(0.0, 255.0) as u8)).collect();
            let img = image::RgbImage::from_raw(w as u32, h as u32, raw).unwrap();
            std::fs::create_dir_all("target/capturas").unwrap();
            img.save(format!("target/capturas/{}-{name}.png", self.prefix)).unwrap();
        }
    }

    impl Bench {
        /// `cut` admite puntos suspensivos: nombres de comandos o textos del usuario.
        fn check(&mut self, name: &str, cut: bool) {
            let mut shapes = vec![];
            for _ in 0..3 {
                self.time += 1.0;
                let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, self.size));
                let input = egui::RawInput { screen_rect, time: Some(self.time), ..Default::default() };
                let mut out = self.ctx.run_ui(input, |ui| self.app.draw(ui));
                if let Some(s) = &mut self.shots {
                    s.learn(&out.textures_delta);
                }
                out.textures_delta.clear();
                shapes = std::mem::take(&mut out.shapes);
            }
            let mut found = vec![];
            if let Some(s) = self.shots.as_ref().filter(|_| !self.only.is_empty()) {
                s.save(self.only, self.size, &self.ctx.tessellate(shapes.clone(), 1.0));
                self.only = "";
            }
            shapes.iter().for_each(|s| texts(&s.shape, s.clip_rect, &mut found));
            let mut report = |what: String| self.problems.push(format!("{name}: {what}"));
            for (i, t) in found.iter().enumerate() {
                let seen = t.rect.intersect(t.clip);
                if seen.height() < 2.0 || seen.width() < 0.0 {
                    continue;
                }
                // Los campos de texto se desplazan, y un SHA-512 no cabe en una línea.
                let field = crate::ops::OPS.iter().flat_map(|o| o.defaults()).any(|d| d.ends_with(&t.text));
                if field || t.text.len() == 128 {
                    continue;
                }
                if t.rect.right() > t.clip.right() + 1.5 || t.rect.left() < t.clip.left() - 1.5 {
                    report(format!("se corta «{}»", t.text));
                }
                if t.elided && !cut {
                    report(format!("no cabe «{}»", t.text));
                }
                for o in &found[i + 1..] {
                    let both = seen.intersect(o.rect.intersect(o.clip));
                    if both.width() > 2.0 && both.height() > 4.0 {
                        report(format!("«{}» pisa «{}»", o.text, t.text));
                    }
                }
            }
        }
    }

    /// Para mirar el diseño: `cargo test capturas -- --ignored` y abrir `target/capturas`.
    #[test]
    #[ignore = "genera imágenes"]
    fn capturas() {
        let jobs = [("es", true), ("de", false), ("fr", true), ("pt", false)].map(|(code, dark)| {
            std::thread::spawn(move || {
                let size = if dark { vec2(1060.0, 760.0) } else { vec2(960.0, 640.0) };
                let prefix = format!("{code}-{}", if dark { "oscuro" } else { "claro" });
                screens(code, size, Some(Shots { prefix, dark, textures: HashMap::new() }))
            })
        });
        jobs.into_iter().for_each(|j| drop(j.join().unwrap()));
    }

    #[test]
    fn nothing_overflows_in_any_language() {
        let sizes = [vec2(1060.0, 760.0), vec2(960.0, 640.0)];
        let jobs = i18n::LANGS.iter().flat_map(|l| sizes.map(|s| (l.0, s)));
        let jobs = jobs.map(|(code, size)| (code, size, std::thread::spawn(move || screens(code, size, None))));
        let mut all = vec![];
        for (code, size, job) in jobs.collect::<Vec<_>>() {
            all.extend(job.join().unwrap().into_iter().map(|p| format!("{code} {} {p}", size.x)));
        }
        assert!(all.is_empty(), "{} problemas:\n{}", all.len(), all.join("\n"));
    }

    #[test]
    fn el_atajo_alterna_aunque_quite_el_foco() {
        let ctx = egui::Context::default();
        let core = Arc::new(std::sync::Mutex::new(Core::new(config::Config::default())));
        let (tx, rx) = std::sync::mpsc::channel();
        let dir = std::env::temp_dir().join(format!("navaja-foco-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let hotkeys = Hotkeys { manager: Err(String::new()), current: None };
        let worker = std::thread::spawn(move || drop(rx));
        let mut app = App::new(&ctx, core, tx, worker, Default::default(), dir.clone(), hotkeys);
        let mut frame = |focused: bool, pressed: bool| {
            let mut input = egui::RawInput::default();
            input.viewports.entry(egui::ViewportId::ROOT).or_default().focused = Some(focused);
            app.toggle.store(pressed, Ordering::SeqCst);
            let mut out = ctx.run_ui(input, |ui| app.attend_toggle(ui.ctx()));
            out.textures_delta.clear();
            app.visible
        };
        assert!(frame(true, false));
        assert!(!frame(true, true), "con foco, oculta");
        assert!(frame(false, true), "oculta, la muestra");
        assert!(frame(true, false));
        assert!(!frame(false, true), "el atajo quitó el foco: aun así, oculta");
        std::thread::sleep(FOCUS_GRACE);
        assert!(frame(false, true));
        assert!(frame(false, true), "detrás de otra ventana, la trae al frente");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn screens(code: &str, size: egui::Vec2, shots: Option<Shots>) -> Vec<String> {
        let dir = std::env::temp_dir().join(format!("navaja-ui-{}-{code}-{}", std::process::id(), size.x));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        i18n::set(code);
        let ctx = egui::Context::default();
        let tema = if shots.as_ref().is_none_or(|s| s.dark) { config::Tema::Oscuro } else { config::Tema::Claro };
        let config = config::Config { tema, animaciones: false, buscar_actualizaciones: false, ..Default::default() };
        let core = Arc::new(std::sync::Mutex::new(Core::new(config)));
        let (tx, rx) = std::sync::mpsc::channel();
        let hotkeys = Hotkeys { manager: Err(String::new()), current: None };
        let worker = std::thread::spawn(move || drop(rx));
        let app = App::new(&ctx, core.clone(), tx, worker, Default::default(), dir.clone(), hotkeys);
        let mut b = Bench { ctx, app, size, time: 0.0, problems: vec![], shots, only: "" };

        b.app.message = Some("Contraseña incorrecta o archivo dañado".into());
        b.only = "1-crear";
        b.check("crear bóveda", false);
        let mut v = Vault::create(&dir.join("boveda.nvj"), "prueba-12345").unwrap();
        b.app.message = None;
        b.check("bloqueada", false);
        v.data.projects.push(crate::core::new_project("Cliente"));
        lock(&core).vault = Some(v);

        b.check("historial vacío", false);
        for f in [HistoryFilter::Pinned, HistoryFilter::Secrets] {
            b.app.filter = f;
            b.check("historial filtrado", false);
        }
        b.app.filter = HistoryFilter::All;
        for t in
            ["https://ejemplo.com/a", "dXN1YXJpbz1hZG1pbiZyb2w9dGVzdA==", "10.0.0.5", "password=Ficticia123", "hola"]
        {
            lock(&core).capture(t, Instant::now());
        }
        let id = lock(&core).vault.as_ref().unwrap().data.entries[0].id;
        lock(&core).toggle_pin(id);
        for i in 0..5 {
            b.app.selected = i;
            b.only = ["2-historial", "", "2-historial-secreto", "2-historial-codificado", ""][i];
            b.check("historial", false);
        }
        b.app.notify("Copiado. Se borrará solo del portapapeles");
        b.check("aviso", false);
        b.app.toast = None;

        b.app.go(Tab::Commands);
        for i in [0, 3, 40, 90, 250] {
            b.app.selected = i;
            b.only = if i == 40 {
                "3-comandos"
            } else if i == 250 {
                "3-comandos-shell"
            } else {
                ""
            };
            b.check("comandos", true);
        }
        b.app.query = "zzzz".into();
        b.app.category = Some("Web".into());
        b.check("comandos sin resultado", false);
        b.app.query.clear();
        b.app.category = None;
        b.app.new_command = Some(NewCommand::default());
        b.only = "3-nuevo";
        b.check("comando nuevo", false);
        let old = b.app.commands[0].clone();
        b.app.new_command = Some(NewCommand::edit(&old));
        b.only = "3-editar";
        b.check("editar comando", false);
        b.app.new_command = None;
        // Uno propio, uno cambiado y uno quitado.
        let changed = Command { comando: "nmap {{ip}}".into(), ..old.clone() };
        b.app.edit_file(|s| commands::store(s, Some(&old), &changed));
        b.app.edit_file(|s| commands::remove(s, "Whois: datos del dominio"));
        b.app.go(Tab::Commands);
        b.only = "3-modificado";
        b.check("comando cambiado", true);
        b.app.toast = None;

        b.app.go(Tab::Decode);
        for encode in [false, true] {
            b.app.decoder.encode = encode;
            for t in ["", "dXN1YXJpbz1hZG1pbiZyb2w9dGVzdA==", "!!"] {
                b.app.decoder.input = t.into();
                b.only = if encode || t.is_empty() {
                    ""
                } else if t == "!!" {
                    "4-desconocido"
                } else {
                    "4-automatico"
                };
                b.check("decodificar", true);
            }
        }
        for (i, op) in crate::ops::OPS.iter().enumerate() {
            b.app.decoder.choose(i);
            b.only = match op.name {
                "AES Decrypt" => "4-aes",
                "To Base64" => "4-base64",
                "From Hex" => "4-hex",
                _ => "",
            };
            b.check(op.name, true);
        }
        b.app.go(Tab::Tools);
        for i in 0..5 {
            b.app.tools.demo(i);
            b.only = ["5-hash", "5-contraseña", "5-subred", "5-fecha", "5-extraer"][i];
            b.check("herramientas", false);
        }
        b.app.go(Tab::Project);
        b.only = "6-proyecto";
        b.check("proyecto", false);
        b.app.show_targets = true;
        b.only = "6-sin-objetivos";
        b.check("sin objetivos", false);
        let found = crate::targets::parse(crate::targets::tests::SCAN).unwrap().0;
        lock(&core).project_mut().unwrap().merge(found);
        b.check("objetivo sin elegir", true);
        for (i, port) in [(0, None), (0, Some(1)), (1, Some(1))] {
            lock(&core).project_mut().unwrap().choose(i, port);
            b.only = ["6-objetivos", "6-objetivos-web"][i];
            b.check("objetivos", true);
        }
        b.app.go(Tab::Commands);
        lock(&core).paused = true;
        b.only = "3-con-objetivo";
        b.check("comando con objetivo", true);
        lock(&core).paused = false;
        b.app.go(Tab::Project);
        b.app.show_targets = false;
        lock(&core).vault.as_mut().unwrap().data.projects.push(crate::core::new_project("Otro"));
        b.app.confirm_delete = true;
        b.check("borrar proyecto", false);
        b.app.go(Tab::Settings);
        b.only = "7-ajustes";
        b.check("ajustes", false);
        for (i, s) in State::samples().into_iter().enumerate() {
            b.only = ["", "", "7-disponible", "", "7-lista", ""][i];
            b.app.updater.show(s);
            b.check("actualización", false);
        }
        let _ = std::fs::remove_dir_all(&dir);
        b.problems
    }
}
