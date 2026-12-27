//! Icono de la bandeja del sistema.
use crate::i18n::tr;
use std::sync::{Arc, Mutex};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Open,
    Pause,
    Lock,
    Quit,
}

const ACTIONS: [(Action, &str); 4] =
    [(Action::Open, "abrir"), (Action::Pause, "pausar"), (Action::Lock, "bloquear"), (Action::Quit, "salir")];

pub struct Tray {
    icon: TrayIcon,
    open: MenuItem,
    pause: CheckMenuItem,
    lock: MenuItem,
    quit: MenuItem,
    /// Lo que muestra ahora, para no repintarlo en cada cuadro.
    shown: Option<(&'static str, bool, bool)>,
    actions: Arc<Mutex<Vec<Action>>>,
}

pub fn image() -> (Vec<u8>, u32, u32) {
    let i = image::load_from_memory(include_bytes!("../assets/icono.png")).expect("icono válido").into_rgba8();
    let (w, h) = i.dimensions();
    (i.into_raw(), w, h)
}

impl Tray {
    /// Debe crearse en el hilo de la ventana. `wake` avisa a la interfaz de que hay algo que atender.
    pub fn new(wake: impl Fn() + Clone + Send + Sync + 'static) -> Result<Self, String> {
        let id = |a| ACTIONS.iter().find(|x| x.0 == a).unwrap().1;
        let open = MenuItem::with_id(id(Action::Open), "", true, None);
        let pause = CheckMenuItem::with_id(id(Action::Pause), "", true, false, None);
        let lock = MenuItem::with_id(id(Action::Lock), "", true, None);
        let quit = MenuItem::with_id(id(Action::Quit), "", true, None);
        let line = PredefinedMenuItem::separator();
        let menu = Menu::with_items(&[&open, &pause, &lock, &line, &quit]).map_err(|e| e.to_string())?;
        let (rgba, w, h) = image();
        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_icon(Icon::from_rgba(rgba, w, h).map_err(|e| e.to_string())?)
            .with_tooltip("Navaja")
            .with_title("Navaja")
            .build()
            .map_err(|e| e.to_string())?;

        let actions = Arc::new(Mutex::new(Vec::new()));
        let push = {
            let actions = actions.clone();
            move |a| {
                actions.lock().unwrap_or_else(|e| e.into_inner()).push(a);
                wake();
            }
        };
        let p = push.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
            if let Some(a) = ACTIONS.iter().find(|a| e.id == a.1) {
                p(a.0);
            }
        })));
        TrayIconEvent::set_event_handler(Some(move |e| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                push(Action::Open);
            }
        }));
        Ok(Tray { icon, open, pause, lock, quit, shown: None, actions })
    }

    pub fn take(&self) -> Vec<Action> {
        std::mem::take(&mut self.actions.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// Pone al día los textos y las marcas del menú.
    pub fn sync(&mut self, paused: bool, unlocked: bool) {
        let title: &'static str = crate::i18n::name();
        if self.shown.replace((title, paused, unlocked)) == Some((title, paused, unlocked)) {
            return;
        }
        self.open.set_text(tr("Abrir Navaja"));
        self.pause.set_text(tr("Pausar la captura"));
        self.pause.set_checked(paused);
        self.lock.set_text(tr("Bloquear"));
        self.lock.set_enabled(unlocked);
        self.quit.set_text(tr("Salir"));
        let state = if paused {
            tr("Captura en pausa")
        } else if unlocked {
            tr("Guardando lo que copias")
        } else {
            tr("Navaja está bloqueada")
        };
        let _ = self.icon.set_tooltip(Some(format!("Navaja: {state}")));
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    /// Crea el icono de verdad y le manda los mensajes que enviaría Windows.
    #[test]
    #[ignore = "muestra un icono un instante"]
    fn icono_real() {
        crate::i18n::set("es");
        let woken = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let w = woken.clone();
        let wake = move || {
            w.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        };
        let mut t = Tray::new(wake).unwrap();
        t.sync(true, false);
        assert!(t.pause.is_checked() && !t.lock.is_enabled());
        assert_eq!(t.open.text(), "Abrir Navaja");
        assert!(t.icon.rect().is_some(), "Windows no conoce el icono");
        let hwnd = t.icon.window_handle();
        let send = |m, w, l| unsafe { SendMessageW(hwnd, m, w, l) };
        // Clic izquierdo y, después, cada identificador posible de menú.
        const WM_USER_TRAYICON: u32 = 6002; // El que usa tray-icon para los eventos del icono.
        send(WM_USER_TRAYICON, 0, WM_LBUTTONUP as isize);
        assert_eq!(t.take(), [Action::Open]);
        t.sync(false, true);
        for id in 0..3000 {
            send(WM_COMMAND, id, 0);
        }
        assert_eq!(t.take(), [Action::Open, Action::Pause, Action::Lock, Action::Quit]);
        assert_eq!(woken.load(std::sync::atomic::Ordering::SeqCst), 5);
    }
}
