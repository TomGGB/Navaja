//! Actualizaciones desde GitHub. Consultar es automático si el usuario lo deja activado;
//! descargar e instalar solo ocurre cuando lo acepta.
use crate::decode::to_hex_bytes;
use eframe::egui;
use sha2::Digest;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

pub const REPO: &str = "TomGGB/Navaja";
const ASSET: &str = if cfg!(windows) { "navaja.exe" } else { "navaja-linux-x86_64" };
const EVERY: Duration = Duration::from_secs(24 * 3600);
const MAX_SIZE: u64 = 200 << 20;

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub page: String,
    url: String,
    sha256: String,
}

#[derive(Clone, Default)]
pub enum State {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    /// Porcentaje descargado.
    Downloading(u8),
    /// Ya está en disco: falta reiniciar.
    Ready(String),
    Failed(String),
}

#[derive(Default)]
pub struct Updater {
    state: Arc<Mutex<State>>,
    last: Option<Instant>,
    /// La última consulta la pidió el usuario: entonces sí se muestran los errores.
    pub manual: bool,
}

/// Ejecutable que hay que abrir al terminar, si el usuario pidió reiniciar.
pub static RESTART: OnceLock<PathBuf> = OnceLock::new();

fn lock(m: &Mutex<State>) -> MutexGuard<'_, State> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
impl State {
    pub fn samples() -> Vec<State> {
        let r = Release { version: "10.10.10".into(), page: String::new(), url: String::new(), sha256: String::new() };
        let failed = "No se pudo consultar GitHub: conexión rechazada";
        vec![
            State::Checking,
            State::UpToDate,
            State::Available(r),
            State::Downloading(42),
            State::Ready("10.10.10".into()),
            State::Failed(failed.into()),
        ]
    }
}

impl Updater {
    #[cfg(test)]
    pub fn show(&mut self, s: State) {
        self.manual = true;
        *lock(&self.state) = s;
    }

    pub fn state(&self) -> State {
        lock(&self.state).clone()
    }

    pub fn dismiss(&self) {
        *lock(&self.state) = State::Idle;
    }

    pub fn due(&self) -> bool {
        self.last.is_none_or(|t| t.elapsed() > EVERY) && matches!(self.state(), State::Idle | State::UpToDate)
    }

    pub fn check(&mut self, ctx: &egui::Context, manual: bool) {
        self.last = Some(Instant::now());
        self.manual = manual;
        self.run(ctx, State::Checking, |_| {
            Ok(match latest()? {
                Some(r) => State::Available(r),
                None => State::UpToDate,
            })
        });
    }

    pub fn install(&mut self, ctx: &egui::Context, r: Release) {
        self.manual = true;
        self.run(ctx, State::Downloading(0), move |progress| {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let bytes = download(&r, progress)?;
            replace(&exe, &bytes).map_err(|e| format!("No se pudo reemplazar el programa: {e}"))?;
            let _ = RESTART_PATH.set(exe);
            Ok(State::Ready(r.version))
        });
    }

    fn run(
        &self,
        ctx: &egui::Context,
        start: State,
        job: impl FnOnce(&dyn Fn(u8)) -> Result<State, String> + Send + 'static,
    ) {
        *lock(&self.state) = start;
        let (state, ctx) = (self.state.clone(), ctx.clone());
        std::thread::spawn(move || {
            let r = job(&|n| {
                *lock(&state) = State::Downloading(n);
                ctx.request_repaint();
            });
            *lock(&state) = r.unwrap_or_else(State::Failed);
            ctx.request_repaint();
        });
    }
}

/// La ruta se toma antes de reemplazar: después, el sistema puede dar la del archivo antiguo.
static RESTART_PATH: OnceLock<PathBuf> = OnceLock::new();

pub fn restart_on_exit() {
    if let Some(p) = RESTART_PATH.get() {
        let _ = RESTART.set(p.clone());
    }
}

fn agent(timeout: Duration) -> ureq::Agent {
    #[cfg(windows)]
    let tls = {
        // El TLS y los certificados de Windows: funciona también tras el proxy de una empresa.
        use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
        TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build()
    };
    #[cfg(not(windows))]
    let tls = ureq::tls::TlsConfig::default();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(true)
        .timeout_global(Some(timeout))
        .user_agent("navaja")
        .build()
        .into()
}

fn latest() -> Result<Option<Release>, String> {
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let fail = |e: ureq::Error| format!("No se pudo consultar GitHub: {e}");
    let mut r = match agent(Duration::from_secs(20)).get(&url).call() {
        // Todavía no hay ninguna versión publicada.
        Err(ureq::Error::StatusCode(404)) => return Ok(None),
        r => r.map_err(fail)?,
    };
    parse(&r.body_mut().read_to_string().map_err(fail)?, env!("CARGO_PKG_VERSION"))
}

fn numbers(v: &str) -> Option<[u64; 3]> {
    let mut n = v.trim().trim_start_matches('v').split('.').map(|p| p.parse().ok());
    let out = [n.next()??, n.next()??, n.next()??];
    n.next().is_none().then_some(out)
}

/// `None` si la publicada no es más nueva que la instalada.
fn parse(json: &str, current: &str) -> Result<Option<Release>, String> {
    let bad = || "La respuesta de GitHub no es la esperada".to_string();
    let v: serde_json::Value = serde_json::from_str(json).map_err(|_| bad())?;
    let tag = v["tag_name"].as_str().ok_or_else(bad)?;
    if numbers(tag).ok_or_else(bad)? <= numbers(current).ok_or_else(bad)? {
        return Ok(None);
    }
    let asset = v["assets"].as_array().and_then(|a| a.iter().find(|a| a["name"] == ASSET));
    let asset = asset.ok_or("La versión nueva no incluye un archivo para este sistema")?;
    let url = asset["browser_download_url"].as_str().ok_or_else(bad)?;
    let sha256 = asset["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).ok_or_else(bad)?;
    if !url.starts_with(&format!("https://github.com/{REPO}/releases/download/")) || sha256.len() != 64 {
        return Err(bad());
    }
    let version = tag.trim_start_matches('v').to_string();
    let page = format!("https://github.com/{REPO}/releases/tag/{tag}");
    Ok(Some(Release { version, page, url: url.into(), sha256: sha256.to_lowercase() }))
}

fn download(r: &Release, progress: &dyn Fn(u8)) -> Result<Vec<u8>, String> {
    let fail = |e: &dyn std::fmt::Display| format!("No se pudo descargar: {e}");
    let mut res = agent(Duration::from_secs(900)).get(&r.url).call().map_err(|e| fail(&e))?;
    let total = res.body().content_length().unwrap_or(0);
    let mut reader = res.body_mut().with_config().limit(MAX_SIZE).reader();
    let (mut out, mut buf, mut shown) = (Vec::new(), vec![0; 64 << 10], 0);
    loop {
        let n = reader.read(&mut buf).map_err(|e| fail(&e))?;
        if n == 0 {
            break;
        }
        out.extend_from_slice(&buf[..n]);
        let now = (out.len() as u64 * 100).checked_div(total).unwrap_or(0).min(100) as u8;
        if now != shown {
            shown = now;
            progress(now);
        }
    }
    verify(&out, &r.sha256)?;
    Ok(out)
}

fn verify(bytes: &[u8], sha256: &str) -> Result<(), String> {
    if to_hex_bytes(&sha2::Sha256::digest(bytes)) != sha256 {
        return Err("La descarga no coincide con su huella SHA-256. No se ha instalado nada.".into());
    }
    Ok(())
}

fn old(exe: &Path) -> PathBuf {
    exe.with_extension("anterior")
}

/// Cambia el ejecutable. Un programa en marcha no se puede sobrescribir en Windows, pero sí renombrar.
fn replace(exe: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let new = exe.with_extension("nueva");
    let result = (|| {
        std::fs::write(&new, bytes)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o755))?;
        }
        let _ = std::fs::remove_file(old(exe));
        std::fs::rename(exe, old(exe))?;
        std::fs::rename(&new, exe).inspect_err(|_| {
            let _ = std::fs::rename(old(exe), exe);
        })
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    result
}

/// Borra el ejecutable que dejó la última actualización.
pub fn clean() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(old(&exe));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, url: &str, digest: &str) -> String {
        serde_json::json!({"tag_name": tag, "assets": [{"name": ASSET, "browser_download_url": url, "digest": digest}]})
            .to_string()
    }

    #[test]
    fn only_newer_and_well_formed() {
        let url = format!("https://github.com/{REPO}/releases/download/v0.10.0/{ASSET}");
        let sum = format!("sha256:{}", "a".repeat(64));
        let r = parse(&release("v0.10.0", &url, &sum), "0.9.9").unwrap().unwrap();
        assert_eq!((r.version.as_str(), r.sha256.len()), ("0.10.0", 64));
        assert_eq!(parse(&release("v0.10.0", &url, &sum), "0.10.0").unwrap(), None);
        assert_eq!(parse(&release("v0.9.0", &url, &sum), "0.10.0").unwrap(), None);
        // Ni otro origen, ni sin huella, ni respuestas raras.
        assert!(parse(&release("v1.0.0", "https://ejemplo.com/navaja.exe", &sum), "0.1.0").is_err());
        assert!(parse(&release("v1.0.0", &url, ""), "0.1.0").is_err());
        assert!(parse(&release("v1.0.0-beta", &url, &sum), "0.1.0").is_err());
        assert!(parse("{}", "0.1.0").is_err());
        assert!(parse(r#"{"tag_name":"v9.0.0","assets":[]}"#, "0.1.0").is_err());
    }

    #[test]
    fn replaces_and_verifies() {
        assert!(verify(b"hola", "b221d9dbb083a7f33428d7c2a3c3198ae925614d70210e28716ccaa7cd4ddb79").is_ok());
        assert!(verify(b"holo", "b221d9dbb083a7f33428d7c2a3c3198ae925614d70210e28716ccaa7cd4ddb79").is_err());
        let d = std::env::temp_dir().join(format!("navaja-act-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let exe = d.join("navaja.exe");
        std::fs::write(&exe, b"vieja").unwrap();
        for v in [b"nueva1", b"nueva2"] {
            replace(&exe, v).unwrap();
            assert_eq!(std::fs::read(&exe).unwrap(), v);
        }
        assert_eq!(std::fs::read(old(&exe)).unwrap(), b"nueva1");
        assert!(!exe.with_extension("nueva").exists());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
