#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod autostart;
mod commands;
mod config;
mod core;
mod decode;
mod glass;
mod i18n;
mod instance;
mod ops;
mod secrets;
mod targets;
mod theme;
mod tools;
mod tray;
mod ui;
mod update;
mod vault;
mod widgets;
#[cfg(target_os = "linux")]
mod x11;

use eframe::egui;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};

fn main() -> Result<(), String> {
    let dir = config::dir()?;
    let instance::Role::Primary(guard, listener, token) = instance::acquire(&dir)? else {
        return Ok(());
    };
    std::sync::LazyLock::force(&autostart::EXE);
    update::clean();
    let (cfg, cfg_error) = config::load();
    i18n::set(&cfg.idioma);
    #[cfg(target_os = "linux")]
    if std::env::var_os("DISPLAY").is_none_or(|d| d.is_empty()) {
        eprintln!("{}", i18n::tr("Navaja necesita X11. En una sesión Wayland, instala o activa XWayland."));
        std::process::exit(1);
    }
    let mut core = core::Core::new(cfg.clone());
    core.error = cfg_error;
    let core = Arc::new(Mutex::new(core));
    let toggle = Arc::new(AtomicBool::new(false));

    // El gestor debe vivir en el hilo principal, que es el que procesa los mensajes.
    let mut hotkeys = app::Hotkeys::new();
    if let Err(e) = hotkeys.set(&cfg.atajo) {
        core::lock(&core).error = Some(e);
    }

    let (rgba, width, height) = tray::image();
    let viewport = egui::ViewportBuilder::default()
        .with_title("Navaja")
        .with_icon(egui::IconData { rgba, width, height })
        .with_app_id("navaja")
        .with_inner_size([1060.0, 760.0])
        .with_min_inner_size([960.0, 640.0])
        .with_decorations(false)
        .with_transparent(true)
        .with_taskbar(false)
        .with_always_on_top();
    let options = eframe::NativeOptions { viewport, centered: true, ..Default::default() };

    eframe::run_native(
        "Navaja",
        options,
        Box::new(move |cc| {
            #[cfg(windows)]
            remove_system_frame(cc);
            let ctx = cc.egui_ctx.clone();
            let request = {
                let (ctx, toggle) = (ctx.clone(), toggle.clone());
                move || {
                    toggle.store(true, Ordering::SeqCst);
                    ctx.request_repaint();
                }
            };
            let r = request.clone();
            global_hotkey::GlobalHotKeyEvent::set_event_handler(Some(move |e: global_hotkey::GlobalHotKeyEvent| {
                if e.state() == global_hotkey::HotKeyState::Pressed {
                    r();
                }
            }));
            std::thread::spawn(move || instance::listen(listener, token, request));

            let wake = ctx.clone();
            // Sin bandeja, como en algunos escritorios de Linux, todo lo demás funciona igual.
            let tray = tray::Tray::new(move || wake.request_repaint()).ok();

            let (tx, rx) = mpsc::channel();
            let shared = core.clone();
            let worker = std::thread::spawn(move || core::worker(shared, rx, move || ctx.request_repaint()));
            let mut app = app::App::new(&cc.egui_ctx, core, tx, worker, toggle, dir, hotkeys);
            app.tray = tray;
            #[cfg(target_os = "linux")]
            {
                app.x11 = x11::window(cc);
                app.x11.into_iter().for_each(x11::skip_taskbar);
            }
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| e.to_string())?;
    // Sin soltar el bloqueo, la copia nueva creería que ya hay otra abierta.
    drop(guard);
    if let Some(exe) = update::RESTART.get() {
        std::process::Command::new(exe).spawn().map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// egui pide a Windows una sombra para las ventanas sin marco, y con ella llega un borde rectangular
/// alrededor de toda la ventana. Aquí solo deben verse las islas, que ya dibujan su propia sombra.
#[cfg(windows)]
fn remove_system_frame(cc: &eframe::CreationContext<'_>) {
    use winit::platform::windows::{CornerPreference, WindowExtWindows};
    if let Some(w) = cc.winit_window() {
        w.set_undecorated_shadow(false);
        w.set_border_color(None);
        w.set_corner_preference(CornerPreference::DoNotRound);
    }
}
