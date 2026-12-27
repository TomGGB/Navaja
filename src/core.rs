//! Estado compartido e hilo que vigila el portapapeles.
use crate::vault::{Entry, Project, Vault};
use crate::{config::Config, secrets};
use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use zeroize::Zeroizing;

/// Copias mayores a esto se ignoran (volcados, archivos completos).
const MAX_TEXT: usize = 256 * 1024;

pub enum Msg {
    Copy { text: String, secret: bool },
    Quit,
}

pub struct Core {
    pub vault: Option<Vault>,
    pub config: Config,
    pub dirty: bool,
    pub error: Option<String>,
    pub last_use: Instant,
    /// Pausa pedida por el usuario: lo que se copie mientras tanto no se guarda.
    pub paused: bool,
    /// Textos que hay que quitar del portapapeles del sistema al llegar su hora.
    clears: Vec<(Zeroizing<String>, Instant)>,
}

pub type Shared = Arc<Mutex<Core>>;

/// Un pánico en otro hilo no debe dejar la app inutilizable.
pub fn lock(s: &Shared) -> MutexGuard<'_, Core> {
    s.lock().unwrap_or_else(|e| e.into_inner())
}

impl Core {
    pub fn new(config: Config) -> Self {
        Core { vault: None, config, dirty: false, error: None, last_use: Instant::now(), paused: false, clears: vec![] }
    }

    fn ttl(&self) -> Duration {
        Duration::from_secs(self.config.segundos_secretos)
    }

    pub fn schedule_clear(&mut self, text: &str, now: Instant) {
        let at = now + self.ttl();
        self.clears.retain(|(t, _)| t.as_str() != text);
        self.clears.push((Zeroizing::new(text.to_string()), at));
    }

    /// Guarda un texto recién copiado en otra aplicación.
    pub fn capture(&mut self, text: &str, now: Instant) {
        if self.paused || self.vault.is_none() || text.trim().is_empty() || text.len() > MAX_TEXT {
            return;
        }
        let ttl = self.ttl();
        let max = self.config.max_historial;
        let detected = secrets::detect(text).map(String::from);
        let data = &mut self.vault.as_mut().unwrap().data;
        // Si ya existía, sube al principio y conserva sus marcas.
        let mut e = match data.entries.iter().position(|e| e.text == text) {
            Some(i) => data.entries.remove(i),
            None => {
                data.next_id += 1;
                Entry::new(data.next_id, text, detected)
            }
        };
        e.time = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let secret = e.secret.is_some();
        e.expires = (secret && !e.pinned).then(|| now + ttl);
        let schedule = e.expires.is_some();
        data.entries.insert(0, e);
        while data.entries.iter().filter(|e| !e.pinned).count() > max {
            let i = data.entries.iter().rposition(|e| !e.pinned).unwrap();
            data.entries.remove(i);
        }
        if schedule {
            self.schedule_clear(text, now);
        }
        self.dirty = true;
    }

    pub fn entry(&mut self, id: u64) -> Option<&mut Entry> {
        self.vault.as_mut()?.data.entries.iter_mut().find(|e| e.id == id)
    }

    /// Fijar un secreto evita que caduque, pero sigue sin guardarse en disco.
    pub fn toggle_pin(&mut self, id: u64) {
        let ttl = self.ttl();
        let Some(e) = self.entry(id) else { return };
        e.pinned = !e.pinned;
        e.expires = (e.secret.is_some() && !e.pinned).then(|| Instant::now() + ttl);
        let (text, pinned) = (Zeroizing::new(e.text.clone()), e.pinned);
        if pinned {
            self.clears.retain(|(t, _)| *t != text);
        }
        self.dirty = true;
    }

    pub fn toggle_secret(&mut self, id: u64) {
        let ttl = self.ttl();
        let now = Instant::now();
        let Some(e) = self.entry(id) else { return };
        let text = Zeroizing::new(e.text.clone());
        let is_secret = e.secret.is_none();
        e.secret = is_secret.then(|| "marcado a mano".to_string());
        e.expires = (is_secret && !e.pinned).then(|| now + ttl);
        if e.expires.is_some() {
            self.schedule_clear(&text, now);
        } else {
            self.clears.retain(|(t, _)| *t != text);
        }
        self.dirty = true;
    }

    /// Devuelve lo borrado y su posición, para poder deshacer.
    pub fn delete(&mut self, id: u64) -> Option<(usize, Entry)> {
        let entries = &mut self.vault.as_mut()?.data.entries;
        let i = entries.iter().position(|e| e.id == id)?;
        self.dirty = true;
        Some((i, entries.remove(i)))
    }

    pub fn restore(&mut self, index: usize, entry: Entry) {
        if let Some(v) = &mut self.vault {
            let entries = &mut v.data.entries;
            entries.insert(index.min(entries.len()), entry);
            self.dirty = true;
        }
    }

    pub fn set_var(&mut self, name: &str, value: String) {
        if let Some(p) = self.project_mut() {
            p.vars.insert(name.into(), value);
            self.dirty = true;
        }
    }

    pub fn project(&self) -> Option<&Project> {
        self.vault.as_ref().and_then(|v| v.data.projects.get(v.data.active))
    }

    pub fn project_mut(&mut self) -> Option<&mut Project> {
        self.vault.as_mut().and_then(|v| v.data.projects.get_mut(v.data.active))
    }

    /// Quita las entradas caducadas del historial.
    pub fn purge(&mut self, now: Instant) {
        if let Some(v) = &mut self.vault {
            let before = v.data.entries.len();
            v.data.entries.retain(|e| e.expires.is_none_or(|t| t > now));
            self.dirty |= v.data.entries.len() != before;
        }
    }

    fn clears_due(&self, now: Instant) -> bool {
        self.clears.iter().any(|(_, t)| *t <= now)
    }

    pub fn vars(&self) -> BTreeMap<String, String> {
        self.project().map(|p| p.vars.clone()).unwrap_or_default()
    }

    pub fn ensure_project(&mut self) {
        if let Some(v) = &mut self.vault {
            if v.data.projects.is_empty() {
                v.data.projects.push(new_project("General"));
                self.dirty = true;
            }
            v.data.active = v.data.active.min(v.data.projects.len() - 1);
        }
    }

    pub fn save_if_dirty(&mut self) {
        if !self.dirty {
            return;
        }
        let Some(v) = &self.vault else { return };
        match v.save() {
            Ok(()) => {
                self.dirty = false;
                self.error = None;
            }
            Err(e) => self.error = Some(e),
        }
    }

    /// Guarda y descarta la clave. Si no se pudo guardar, sigue abierta para no perder datos.
    pub fn lock_vault(&mut self) {
        self.save_if_dirty();
        if !self.dirty {
            self.vault = None;
        }
    }
}

pub fn new_project(name: &str) -> Project {
    let vars = ["ip", "dominio", "url", "puerto", "lhost", "lport", "usuario", "clave", "wordlist"];
    Project { name: name.into(), vars: vars.iter().map(|v| (v.to_string(), String::new())).collect(), targets: vec![] }
}

/// Bucle del portapapeles. Es el único hilo que lo toca.
pub fn worker(core: Shared, rx: Receiver<Msg>, notify: impl Fn()) {
    let mut cb = arboard::Clipboard::new().ok();
    // Lo que ya estaba copiado al arrancar no se captura.
    let mut last = Zeroizing::new(cb.as_mut().and_then(|c| c.get_text().ok()).unwrap_or_default());
    let mut seq = sequence();
    let mut last_save = Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_millis(300)) {
            Ok(Msg::Copy { text, secret }) => {
                let text = Zeroizing::new(text);
                match set_text(&mut cb, &text) {
                    Ok(()) => {
                        if secret {
                            lock(&core).schedule_clear(&text, Instant::now());
                        }
                        last = text;
                        seq = sequence();
                    }
                    Err(e) => lock(&core).error = Some(format!("No se pudo copiar: {e}")),
                }
                notify();
            }
            Ok(Msg::Quit) | Err(RecvTimeoutError::Disconnected) => {
                // Al salir no se deja ningún secreto pendiente en el portapapeles.
                let pending = std::mem::take(&mut lock(&core).clears);
                clear_if_present(&mut cb, &pending.iter().map(|(t, _)| t).collect::<Vec<_>>());
                lock(&core).save_if_dirty();
                return;
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
        if cb.is_none() {
            cb = arboard::Clipboard::new().ok();
        }

        let now = Instant::now();
        let new_seq = sequence();
        if new_seq.is_none() || new_seq != seq {
            if excluded() {
                seq = new_seq;
            } else {
                match cb.as_mut().map(|c| c.get_text()) {
                    Some(Ok(text)) => {
                        seq = new_seq;
                        if text != *last {
                            lock(&core).capture(&text, now);
                            last = Zeroizing::new(text);
                            notify();
                        }
                    }
                    // Ocupado por otra app: se reintenta en la siguiente vuelta.
                    Some(Err(arboard::Error::ClipboardOccupied)) | None => {}
                    Some(Err(_)) => seq = new_seq,
                }
            }
        }

        let mut c = lock(&core);
        c.purge(now);
        if c.clears_due(now) {
            let due: Vec<_> = c.clears.iter().filter(|(_, t)| *t <= now).map(|(t, _)| t.clone()).collect();
            drop(c);
            let done = clear_if_present(&mut cb, &due.iter().collect::<Vec<_>>());
            c = lock(&core);
            if done {
                c.clears.retain(|(_, t)| *t > now);
                last = Zeroizing::new(String::new());
                seq = sequence();
            }
            notify();
        }
        let idle = c.config.bloqueo_min * 60;
        if idle > 0 && c.vault.is_some() && c.last_use.elapsed().as_secs() >= idle {
            c.lock_vault();
            notify();
        }
        if c.dirty && last_save.elapsed() > Duration::from_secs(2) {
            c.save_if_dirty();
            last_save = Instant::now();
        }
    }
}

/// Vacía el portapapeles solo si aún contiene uno de los textos. `false` = reintentar.
fn clear_if_present(cb: &mut Option<arboard::Clipboard>, texts: &[&Zeroizing<String>]) -> bool {
    if texts.is_empty() {
        return true;
    }
    let Some(c) = cb else { return false };
    match c.get_text() {
        Ok(t) if texts.iter().any(|x| ***x == t) => c.clear().is_ok(),
        Err(arboard::Error::ClipboardOccupied) => false,
        _ => true,
    }
}

fn set_text(cb: &mut Option<arboard::Clipboard>, text: &str) -> Result<(), String> {
    let c = cb.as_mut().ok_or("portapapeles no disponible")?;
    let set = c.set();
    #[cfg(windows)]
    let set = {
        // Fuera del historial de Win+V y de la sincronización en la nube.
        use arboard::SetExtWindows;
        set.exclude_from_history().exclude_from_cloud()
    };
    #[cfg(target_os = "linux")]
    let set = {
        use arboard::SetExtLinux;
        set.exclude_from_history()
    };
    set.text(text).map_err(|e| e.to_string())
}

/// Contador de cambios de Windows; en Linux no existe y se compara el texto.
fn sequence() -> Option<u32> {
    #[cfg(windows)]
    return Some(unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() });
    #[cfg(not(windows))]
    None
}

/// Los gestores de contraseñas marcan así lo que no debe registrarse.
fn excluded() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::DataExchange::{IsClipboardFormatAvailable, RegisterClipboardFormatW};
        ["ExcludeClipboardContentFromMonitorProcessing", "Clipboard Viewer Ignore"].iter().any(|n| {
            let w: Vec<u16> = n.encode_utf16().chain([0]).collect();
            unsafe { IsClipboardFormatAvailable(RegisterClipboardFormatW(w.as_ptr())) != 0 }
        })
    }
    #[cfg(not(windows))]
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::tests::tmp;

    fn core(name: &str) -> (Core, std::path::PathBuf) {
        let p = tmp(name);
        let mut c = Core::new(Config { max_historial: 3, segundos_secretos: 60, ..Default::default() });
        c.vault = Some(Vault::create(&p, "prueba-123").unwrap());
        (c, p)
    }

    fn texts(c: &Core) -> Vec<String> {
        c.vault.as_ref().unwrap().data.entries.iter().map(|e| e.text.clone()).collect()
    }

    #[test]
    fn historial() {
        let (mut c, p) = core("hist");
        let now = Instant::now();
        for t in ["a", "b", "a", "  ", "c"] {
            c.capture(t, now);
        }
        assert_eq!(texts(&c), ["c", "a", "b"]);
        let b = c.vault.as_ref().unwrap().data.entries[2].id;
        c.toggle_pin(b);
        for t in ["d", "e", "f"] {
            c.capture(t, now);
        }
        assert_eq!(texts(&c), ["f", "e", "d", "b"], "lo fijado sobrevive al límite");
        c.paused = true;
        c.capture("en pausa", now);
        assert_eq!(texts(&c)[0], "f");
        c.paused = false;
        c.vault = None;
        c.capture("bloqueada", now);
        assert!(c.vault.is_none());
        std::fs::remove_file(p).unwrap();
    }

    #[test]
    fn secretos_caducan() {
        let (mut c, p) = core("sec");
        let now = Instant::now();
        c.capture("password=hunter22", now);
        c.capture("normal", now);
        c.purge(now + Duration::from_secs(59));
        assert_eq!(texts(&c).len(), 2);
        assert!(!c.clears_due(now + Duration::from_secs(59)));
        c.purge(now + Duration::from_secs(61));
        assert_eq!(texts(&c), ["normal"]);
        assert!(c.clears_due(now + Duration::from_secs(61)));
        std::fs::remove_file(p).unwrap();
    }

    #[test]
    fn borrar_y_deshacer() {
        let (mut c, p) = core("undo");
        for t in ["a", "b", "c"] {
            c.capture(t, Instant::now());
        }
        let id = c.vault.as_ref().unwrap().data.entries[1].id;
        let (i, e) = c.delete(id).unwrap();
        assert_eq!(texts(&c), ["c", "a"]);
        assert!(c.delete(id).is_none());
        c.restore(i, e);
        assert_eq!(texts(&c), ["c", "b", "a"]);
        std::fs::remove_file(p).unwrap();
    }

    #[test]
    fn marcar_y_fijar_secreto() {
        let (mut c, p) = core("marca");
        c.capture("normal", Instant::now());
        let id = c.vault.as_ref().unwrap().data.entries[0].id;
        let later = Instant::now() + Duration::from_secs(600);
        c.toggle_secret(id);
        assert!(c.clears_due(later));
        c.toggle_pin(id);
        assert!(!c.clears_due(later));
        c.purge(later);
        assert_eq!(texts(&c), ["normal"], "fijado no caduca");
        c.save_if_dirty();
        assert!(Vault::open(&p, "prueba-123").unwrap().data.entries.is_empty(), "pero no va a disco");
        std::fs::remove_file(p).unwrap();
    }
}
