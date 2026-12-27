use crate::app::App;
use crate::autostart;
use crate::commands;
use crate::config::Tema;
use crate::core::lock;
use crate::i18n::{self, LANGS, message, tr, trf};
use crate::theme::{self, icon, pal};
use crate::update::State;
use crate::widgets;
use eframe::egui::{self, DragValue, Event, Key, Ui, ViewportCommand as VC};

impl App {
    pub fn settings_ui(&mut self, ui: &mut Ui) {
        let before = lock(&self.core).config.clone();
        let mut c = before.clone();
        if self.recording
            && let Some(k) = recorded(ui.ctx())
        {
            self.recording = false;
            if let Some(k) = k {
                match self.hotkeys.set(&k) {
                    Ok(()) => {
                        c.atajo = k;
                        self.message = None;
                        lock(&self.core).error = None;
                        self.notify("Atajo cambiado");
                    }
                    Err(e) => self.message = Some(e),
                }
            }
        }

        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            section(ui, tr("Uso"));
            widgets::group(ui, |ui| {
                let recording = self.recording;
                let detail = if recording {
                    tr("Pulsa la combinación, o Esc para cancelar")
                } else {
                    tr("Funciona desde cualquier programa")
                };
                setting(ui, icon::TERMINAL, tr("Atajo para abrir Navaja"), detail, |ui| {
                    let text = if recording { tr("Esperando…").to_string() } else { pretty(&c.atajo) };
                    let color = if recording { pal().secret } else { pal().text };
                    let b = egui::Button::new(theme::strong(text, 14.0).color(color)).min_size(egui::vec2(190.0, 36.0));
                    if ui.add(b).on_hover_text(tr("Cambiar")).clicked() {
                        self.recording = true;
                    }
                });
                let title = tr("Abrir al iniciar sesión");
                setting(ui, icon::POWER, title, tr("Escribes la contraseña y queda lista"), |ui| {
                    let mut on = autostart::enabled();
                    let before = on;
                    widgets::switch(ui, &mut on, title);
                    if on != before
                        && let Err(e) = autostart::set(on)
                    {
                        self.message = Some(e);
                    }
                });
                setting(ui, icon::COPY, tr("Ocultar al copiar"), tr("Vuelves al programa donde estabas"), |ui| {
                    widgets::switch(ui, &mut c.ocultar_al_copiar, tr("Ocultar al copiar"));
                });
                setting(ui, icon::HISTORY, tr("Entradas que se conservan"), tr("Sin contar las fijadas"), |ui| {
                    ui.add(DragValue::new(&mut c.max_historial).range(10..=5000).speed(5));
                });
            });
            section(ui, tr("Privacidad"));
            widgets::group(ui, |ui| {
                setting(ui, icon::KEY, tr("Borrar los secretos"), tr("Del historial y del portapapeles"), |ui| {
                    ui.add(
                        DragValue::new(&mut c.segundos_secretos)
                            .range(5..=3600)
                            .prefix(tr("tras "))
                            .suffix(tr(" segundos")),
                    );
                });
                setting(ui, icon::LOCK, tr("Bloquear por inactividad"), tr("0 para no bloquear nunca"), |ui| {
                    ui.add(
                        DragValue::new(&mut c.bloqueo_min).range(0..=1440).prefix(tr("tras ")).suffix(tr(" minutos")),
                    );
                });
                if cfg!(windows) {
                    let detail = tr("No aparece en capturas ni videollamadas");
                    setting(ui, icon::EYE_OFF, tr("Ocultar al compartir pantalla"), detail, |ui| {
                        widgets::switch(ui, &mut c.proteger_pantalla, tr("Ocultar al compartir pantalla"));
                    });
                }
            });
            section(ui, tr("Aspecto"));
            widgets::group(ui, |ui| {
                setting(ui, icon::EYE, tr("Tema"), tr("Los colores salen de tu fondo de pantalla"), |ui| {
                    let options = [(Tema::Auto, tr("Auto")), (Tema::Claro, tr("Claro")), (Tema::Oscuro, tr("Oscuro"))];
                    widgets::segmented(ui, &options, &mut c.tema, 250.0);
                });
                setting(
                    ui,
                    icon::TRANSLATE,
                    tr("Idioma"),
                    tr("Los nombres de las operaciones se quedan en inglés"),
                    |ui| {
                        let name = LANGS.iter().find(|l| l.0 == c.idioma).map_or(tr("El del sistema"), |l| l.1);
                        widgets::select(ui, "idioma", name, 190.0, |ui| {
                            ui.selectable_value(&mut c.idioma, "auto".into(), tr("El del sistema"));
                            for (code, name) in LANGS {
                                ui.selectable_value(&mut c.idioma, code.into(), name);
                            }
                        });
                    },
                );
                setting(ui, icon::RADAR, tr("Animaciones"), tr("Se apagan si Windows las tiene apagadas"), |ui| {
                    widgets::switch(ui, &mut c.animaciones, tr("Animaciones"));
                });
            });
            section(ui, tr("Actualizaciones"));
            widgets::group(ui, |ui| {
                let detail = tr("Solo consulta GitHub. Nada se descarga sin preguntarte");
                setting(ui, icon::DOWNLOAD, tr("Buscar una vez al día"), detail, |ui| {
                    widgets::switch(ui, &mut c.buscar_actualizaciones, tr("Buscar una vez al día"));
                });
                let state = self.updater.state();
                let detail = match &state {
                    State::Checking => tr("Consultando…").to_string(),
                    State::UpToDate => tr("Tienes la última versión").to_string(),
                    State::Available(r) => trf("La versión {} está disponible", &[&r.version]),
                    State::Failed(e) => message(e),
                    _ => trf("Versión {}", &[&env!("CARGO_PKG_VERSION")]),
                };
                setting(ui, icon::CLOUD, tr("Buscar ahora"), &detail, |ui| {
                    let busy = matches!(state, State::Checking | State::Downloading(_) | State::Ready(_));
                    if ui.add_enabled(!busy, egui::Button::new(tr("Buscar"))).clicked() {
                        self.updater.check(ui.ctx(), true);
                    }
                });
            });
            section(ui, tr("Archivos"));
            widgets::group(ui, |ui| {
                setting(ui, icon::PROJECT, tr("Carpeta de datos"), tr("Bóveda, comandos y ajustes"), |ui| {
                    if ui.button(tr("Abrir")).clicked() {
                        self.open(&self.dir.display().to_string());
                    }
                });
                setting(ui, icon::BRACES, tr("Biblioteca de comandos"), tr("Vuelve a leer comandos.toml"), |ui| {
                    if ui.button(tr("Recargar")).clicked() {
                        self.reload();
                        if self.message.is_none() {
                            self.notify("Comandos recargados");
                        }
                    }
                });
                if self.hidden > 0 {
                    let detail = trf("Quitaste {} de los que trae Navaja", &[&self.hidden]);
                    setting(ui, icon::RESTORE, tr("Comandos quitados"), &detail, |ui| {
                        if ui.button(tr("Restaurar")).clicked() && self.edit_file(commands::unhide_all).is_some() {
                            self.notify("Comandos restaurados");
                        }
                    });
                }
            });
            let about = trf("Navaja {}. Los cambios se guardan solos.", &[&env!("CARGO_PKG_VERSION")]);
            ui.label(theme::dim(about).size(12.5));
        });

        if c != before {
            if c.proteger_pantalla != before.proteger_pantalla {
                ui.ctx().send_viewport_cmd(VC::ContentProtected(c.proteger_pantalla));
            }
            if c.idioma != before.idioma {
                i18n::set(&c.idioma);
            }
            if let Err(e) = c.save() {
                self.message = Some(format!("No se pudieron guardar los ajustes. {e}"));
            }
            lock(&self.core).config = c;
        }
    }
}

fn section(ui: &mut Ui, title: &str) {
    ui.add_space(4.0);
    ui.label(theme::strong(title, 13.5).color(pal().dim));
}

/// Una opción: icono, nombre y explicación a la izquierda; el control a la derecha.
fn setting(ui: &mut Ui, glyph: &str, title: &str, detail: &str, control: impl FnOnce(&mut Ui)) {
    let (row, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 46.0), egui::Sense::hover());
    // El control reserva su sitio primero; el texto usa lo que quede.
    let right = egui::Layout::right_to_left(egui::Align::Center);
    let used = ui.scope_builder(egui::UiBuilder::new().max_rect(row).layout(right), control).response.rect;
    let text = row.with_max_x(used.left() - 12.0).with_min_y(row.top() + 1.0);
    ui.scope_builder(egui::UiBuilder::new().max_rect(text), |ui| {
        widgets::headline(ui, glyph, title, theme::dim(detail));
    });
}

/// `None` si aún no hay tecla; `Some(None)` si se canceló.
fn recorded(ctx: &egui::Context) -> Option<Option<String>> {
    ctx.input_mut(|i| {
        let found = i.events.iter().find_map(|e| match e {
            Event::Key { key, pressed: true, modifiers: m, .. } => {
                if *key == Key::Escape {
                    return Some(None);
                }
                // Sin Ctrl o Alt, el atajo le robaría una tecla normal a todos los programas.
                (m.ctrl || m.alt).then(|| Some(combine(m.ctrl, m.alt, m.shift, key.name())))
            }
            _ => None,
        });
        i.events.retain(|e| !matches!(e, Event::Key { .. } | Event::Text(_)));
        found
    })
}

fn combine(ctrl: bool, alt: bool, shift: bool, key: &str) -> String {
    let mut s = String::new();
    for (on, n) in [(ctrl, "ctrl+"), (alt, "alt+"), (shift, "shift+")] {
        if on {
            s.push_str(n);
        }
    }
    s + key
}

fn pretty(hotkey: &str) -> String {
    let name = |k: &str| match k.trim().to_lowercase().as_str() {
        "ctrl" | "control" => "Ctrl".to_string(),
        "shift" => tr("Mayús").to_string(),
        "alt" => "Alt".to_string(),
        "super" | "meta" | "cmd" => "Windows".to_string(),
        "space" => tr("Espacio").to_string(),
        _ => k.trim().trim_start_matches("Key").to_string(),
    };
    hotkey.split('+').map(name).collect::<Vec<_>>().join(" + ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atajos_grabados_son_validos() {
        for k in [Key::Space, Key::A, Key::Num1, Key::F5, Key::ArrowUp, Key::Comma] {
            let s = combine(true, false, true, k.name());
            assert!(s.parse::<global_hotkey::hotkey::HotKey>().is_ok(), "{s}");
        }
        assert_eq!(pretty("ctrl+shift+space"), "Ctrl + Mayús + Espacio");
        assert_eq!(pretty("ctrl+alt+KeyV"), "Ctrl + Alt + V");
    }
}
