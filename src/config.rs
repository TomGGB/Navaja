//! Rutas y configuración (`config.toml`).
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Tema {
    Auto,
    Claro,
    Oscuro,
}

#[derive(Deserialize, Clone, PartialEq, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub atajo: String,
    pub segundos_secretos: u64,
    pub max_historial: usize,
    pub bloqueo_min: u64,
    pub proteger_pantalla: bool,
    pub ocultar_al_copiar: bool,
    pub tema: Tema,
    pub animaciones: bool,
    /// «auto» o uno de los códigos de `i18n::LANGS`.
    pub idioma: String,
    pub buscar_actualizaciones: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            atajo: "ctrl+shift+space".into(),
            segundos_secretos: 180,
            max_historial: 500,
            bloqueo_min: 60,
            proteger_pantalla: true,
            ocultar_al_copiar: true,
            tema: Tema::Auto,
            animaciones: true,
            idioma: "auto".into(),
            buscar_actualizaciones: true,
        }
    }
}

impl Config {
    fn render(&self) -> String {
        format!(
            r#"# Configuración de Navaja. También se cambia desde la pestaña Ajustes.

# Atajo global. Ejemplos: "ctrl+shift+space", "ctrl+alt+V", "super+J"
atajo = {}

# Segundos que vive un secreto en el historial y en el portapapeles
segundos_secretos = {}

# Entradas no fijadas que se conservan
max_historial = {}

# Minutos sin abrir la ventana antes de bloquear la bóveda (0 = nunca)
bloqueo_min = {}

# Oculta la ventana en capturas y pantalla compartida (solo Windows)
proteger_pantalla = {}

# Oculta la ventana después de copiar desde Historial o Comandos
ocultar_al_copiar = {}

# "auto" sigue a Windows; también "claro" u "oscuro"
tema = "{}"

# Movimiento de la interfaz. Si Windows tiene las animaciones apagadas, no hay en ningún caso
animaciones = {}

# "auto" sigue al sistema; también "es", "en", "pt", "fr", "de" o "it"
idioma = {}

# Consulta en GitHub si hay una versión nueva. Nunca descarga nada sin preguntar
buscar_actualizaciones = {}
"#,
            toml::Value::String(self.atajo.clone()),
            self.segundos_secretos,
            self.max_historial,
            self.bloqueo_min,
            self.proteger_pantalla,
            self.ocultar_al_copiar,
            match self.tema {
                Tema::Auto => "auto",
                Tema::Claro => "claro",
                Tema::Oscuro => "oscuro",
            },
            self.animaciones,
            toml::Value::String(self.idioma.clone()),
            self.buscar_actualizaciones
        )
    }

    pub fn save(&self) -> Result<(), String> {
        std::fs::write(dir()?.join("config.toml"), self.render()).map_err(|e| format!("config.toml: {e}"))
    }
}

/// Carpeta de datos. `NAVAJA_DIR` permite un modo portátil.
pub fn dir() -> Result<PathBuf, String> {
    let d = match std::env::var_os("NAVAJA_DIR") {
        Some(d) => PathBuf::from(d),
        None => directories::ProjectDirs::from("", "", "Navaja")
            .ok_or("No se encontró la carpeta del usuario")?
            .data_local_dir()
            .to_path_buf(),
    };
    std::fs::create_dir_all(&d).map_err(|e| format!("{}: {e}", d.display()))?;
    Ok(d)
}

/// Lee un archivo editable y lo crea con su contenido inicial si falta.
pub fn read_or_create(dir: &Path, name: &str, default: &str) -> Result<String, String> {
    let p = dir.join(name);
    if !p.exists() {
        std::fs::write(&p, default).map_err(|e| format!("{name}: {e}"))?;
    }
    std::fs::read_to_string(&p).map_err(|e| format!("{name}: {e}"))
}

pub fn load() -> (Config, Option<String>) {
    match dir()
        .and_then(|d| read_or_create(&d, "config.toml", &Config::default().render()))
        .and_then(|s| toml::from_str(&s).map_err(|e| format!("config.toml: {e}")))
    {
        Ok(c) => (c, None),
        Err(e) => (Config::default(), Some(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guardar_y_leer_conserva_todo() {
        let c = Config {
            atajo: "ctrl+alt+V".into(),
            segundos_secretos: 7,
            max_historial: 8,
            bloqueo_min: 9,
            proteger_pantalla: false,
            ocultar_al_copiar: false,
            tema: Tema::Claro,
            animaciones: false,
            idioma: "pt".into(),
            buscar_actualizaciones: false,
        };
        assert_eq!(toml::from_str::<Config>(&c.render()).unwrap(), c);
        // Un config.toml de la versión 0.1, sin el campo nuevo, sigue siendo válido.
        let old = toml::from_str::<Config>("atajo = \"ctrl+shift+space\"\nbloqueo_min = 5").unwrap();
        assert!(old.ocultar_al_copiar && old.bloqueo_min == 5);
        for a in ["ctrl+shift+space", "ctrl+alt+V", "ctrl+1", "alt+F11"] {
            assert!(a.parse::<global_hotkey::hotkey::HotKey>().is_ok(), "{a}");
        }
    }
}
