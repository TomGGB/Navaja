//! Lo que winit no ofrece en X11.
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::time::Duration;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ClientMessageEvent, ConnectionExt, EventMask};

/// Identificador de la ventana, si es de X11.
pub fn window(cc: &eframe::CreationContext<'_>) -> Option<u32> {
    match cc.window_handle().ok()?.as_raw() {
        RawWindowHandle::Xlib(h) => u32::try_from(h.window).ok(),
        RawWindowHandle::Xcb(h) => Some(h.window.get()),
        _ => None,
    }
}

/// Saca la ventana de la barra de tareas. El gestor de ventanas lo olvida cada vez que se oculta, y solo
/// atiende la petición cuando la ventana ya está a la vista: por eso se espera y se repite.
pub fn skip_taskbar(window: u32) {
    std::thread::spawn(move || {
        for wait in [100, 400] {
            std::thread::sleep(Duration::from_millis(wait));
            // Es un detalle estético: si falla, no se molesta al usuario.
            let _ = request(window);
        }
    });
}

fn request(window: u32) -> Result<(), Box<dyn std::error::Error>> {
    let (conn, screen) = x11rb::connect(None)?;
    let atom = |name: &str| -> Result<u32, Box<dyn std::error::Error>> {
        Ok(conn.intern_atom(false, name.as_bytes())?.reply()?.atom)
    };
    // 1 = añadir el estado; el último 1 dice que lo pide la propia aplicación.
    let data = [1, atom("_NET_WM_STATE_SKIP_TASKBAR")?, 0, 1, 0];
    let event = ClientMessageEvent::new(32, window, atom("_NET_WM_STATE")?, data);
    let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
    conn.send_event(false, conn.setup().roots[screen].root, mask, event)?.check()?;
    Ok(())
}
