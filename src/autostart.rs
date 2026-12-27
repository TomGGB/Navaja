//! Abrir Navaja al iniciar sesión: solo para el usuario actual y solo si lo activa.
use std::path::PathBuf;
use std::sync::LazyLock;

const NAME: &str = "Navaja";

/// Se toma al arrancar: tras actualizarse, Linux daría la ruta del archivo antiguo.
pub static EXE: LazyLock<PathBuf> = LazyLock::new(|| std::env::current_exe().unwrap_or_default());

pub fn enabled() -> bool {
    os::get(NAME).is_some_and(|v| v == os::entry(&EXE))
}

pub fn set(on: bool) -> Result<(), String> {
    let r = if on { os::put(NAME, &os::entry(&EXE)) } else { os::remove(NAME) };
    r.map_err(|e| format!("No se pudo cambiar el inicio automático: {e}"))
}

#[cfg(windows)]
mod os {
    use std::{io, path::Path, ptr::null_mut};
    use windows_sys::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
    };

    const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    fn check(code: u32) -> io::Result<()> {
        if code == 0 { Ok(()) } else { Err(io::Error::from_raw_os_error(code as i32)) }
    }

    pub fn entry(exe: &Path) -> String {
        format!("\"{}\"", exe.display())
    }

    pub fn get(name: &str) -> Option<String> {
        let mut buf = vec![0u16; 2048];
        let mut size = (buf.len() * 2) as u32;
        // SAFETY: textos terminados en cero y `size` es la capacidad del búfer en bytes.
        let code = unsafe {
            let (key, name) = (wide(KEY), wide(name));
            let out = buf.as_mut_ptr().cast();
            RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, null_mut(), out, &mut size)
        };
        check(code).ok()?;
        Some(String::from_utf16_lossy(&buf[..(size as usize / 2).saturating_sub(1)]))
    }

    pub fn put(name: &str, value: &str) -> io::Result<()> {
        let (key, name, value) = (wide(KEY), wide(name), wide(value));
        // SAFETY: textos terminados en cero y el tamaño es el de `value` en bytes.
        check(unsafe {
            let size = (value.len() * 2) as u32;
            RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ, value.as_ptr().cast(), size)
        })
    }

    pub fn remove(name: &str) -> io::Result<()> {
        // SAFETY: textos terminados en cero.
        check(unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(KEY).as_ptr(), wide(name).as_ptr()) })
    }
}

#[cfg(not(windows))]
mod os {
    use std::{fs, io, path::Path, path::PathBuf};

    fn file(name: &str) -> io::Result<PathBuf> {
        let var = |v| std::env::var_os(v).filter(|v| !v.is_empty()).map(PathBuf::from);
        let base = var("XDG_CONFIG_HOME").or_else(|| Some(var("HOME")?.join(".config")));
        let base = base.ok_or_else(|| io::Error::other("falta HOME"))?;
        Ok(base.join("autostart").join(format!("{}.desktop", name.to_lowercase())))
    }

    pub fn entry(exe: &Path) -> String {
        // Dentro de comillas, el formato .desktop exige escapar estos caracteres.
        let mut path = String::new();
        for c in exe.display().to_string().chars() {
            match c {
                '\\' => path.push_str(r"\\\\"),
                '"' | '`' | '$' => path.extend(['\\', '\\', c]),
                '%' => path.push_str("%%"),
                _ => path.push(c),
            }
        }
        format!("[Desktop Entry]\nType=Application\nName=Navaja\nExec=\"{path}\"\n")
    }

    pub fn get(name: &str) -> Option<String> {
        fs::read_to_string(file(name).ok()?).ok()
    }

    pub fn put(name: &str, value: &str) -> io::Result<()> {
        let f = file(name)?;
        fs::create_dir_all(f.parent().unwrap())?;
        fs::write(f, value)
    }

    pub fn remove(name: &str) -> io::Result<()> {
        fs::remove_file(file(name)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_activa_y_se_quita() {
        let name = format!("NavajaPrueba{}", std::process::id());
        assert_eq!(os::get(&name), None);
        let value = os::entry(std::path::Path::new("ruta con ñ/navaja"));
        os::put(&name, &value).unwrap();
        let read = os::get(&name);
        os::remove(&name).unwrap();
        assert_eq!(read, Some(value));
        assert_eq!(os::get(&name), None);
    }
}
