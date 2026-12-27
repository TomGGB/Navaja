//! Archivo cifrado: Argon2id (64 MiB, 3 pasadas) + XChaCha20-Poly1305.
//! Formato: MAGIC(8) | sal(16) | nonce(24) | cifrado+tag. La cabecera va autenticada.
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use zeroize::{Zeroize, Zeroizing};

const MAGIC: &[u8; 8] = b"NAVAJA01";
const SALT: usize = 16;
const NONCE: usize = 24;
const HEADER: usize = 8 + SALT;

#[derive(Serialize, Deserialize, Clone)]
pub struct Entry {
    pub id: u64,
    pub text: String,
    /// Segundos Unix.
    pub time: u64,
    #[serde(default)]
    pub pinned: bool,
    /// Tipo de secreto. Las entradas con este campo nunca se guardan en disco.
    #[serde(skip)]
    pub secret: Option<String>,
    #[serde(skip)]
    pub expires: Option<std::time::Instant>,
}

impl Entry {
    pub fn new(id: u64, text: &str, secret: Option<String>) -> Self {
        Entry { id, text: text.into(), time: 0, pinned: false, secret, expires: None }
    }
}

impl Drop for Entry {
    fn drop(&mut self) {
        self.text.zeroize();
    }
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Project {
    pub name: String,
    pub vars: BTreeMap<String, String>,
    #[serde(default)]
    pub targets: Vec<crate::targets::Target>,
}

#[derive(Serialize, Deserialize, Default)]
pub struct Data {
    pub entries: Vec<Entry>,
    pub projects: Vec<Project>,
    pub active: usize,
    pub next_id: u64,
}

pub struct Vault {
    path: PathBuf,
    salt: [u8; SALT],
    key: Zeroizing<[u8; 32]>,
    pub data: Data,
}

fn derive(pass: &str, salt: &[u8]) -> Result<Zeroizing<[u8; 32]>, String> {
    let params = Params::new(64 * 1024, 3, 1, Some(32)).map_err(|e| e.to_string())?;
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(pass.as_bytes(), salt, key.as_mut())
        .map_err(|e| e.to_string())?;
    Ok(key)
}

fn cipher(key: &[u8; 32]) -> XChaCha20Poly1305 {
    XChaCha20Poly1305::new_from_slice(key).expect("clave de 32 bytes")
}

impl Vault {
    /// Crea una bóveda nueva. Se niega a pisar una existente.
    pub fn create(path: &Path, pass: &str) -> Result<Self, String> {
        if path.exists() {
            return Err("Ya existe una bóveda en esa ruta".into());
        }
        let mut salt = [0u8; SALT];
        getrandom::fill(&mut salt).map_err(|e| e.to_string())?;
        let v = Vault { path: path.into(), salt, key: derive(pass, &salt)?, data: Data::default() };
        v.save()?;
        Ok(v)
    }

    pub fn open(path: &Path, pass: &str) -> Result<Self, String> {
        let raw = std::fs::read(path).map_err(|e| format!("No se pudo leer la bóveda: {e}"))?;
        if raw.len() < HEADER + NONCE + 16 || &raw[..8] != MAGIC {
            return Err("El archivo no es una bóveda válida".into());
        }
        let salt: [u8; SALT] = raw[8..HEADER].try_into().unwrap();
        let nonce: [u8; NONCE] = raw[HEADER..HEADER + NONCE].try_into().unwrap();
        let key = derive(pass, &salt)?;
        let plain = cipher(&key)
            .decrypt(&XNonce::from(nonce), Payload { msg: &raw[HEADER + NONCE..], aad: &raw[..HEADER] })
            .map_err(|_| "Contraseña incorrecta o archivo dañado".to_string())?;
        let plain = Zeroizing::new(plain);
        let data = serde_json::from_slice(&plain).map_err(|e| format!("Contenido inválido: {e}"))?;
        Ok(Vault { path: path.into(), salt, key, data })
    }

    pub fn save(&self) -> Result<(), String> {
        // Los secretos se excluyen aquí, en el único punto que escribe a disco.
        let disk = Data {
            entries: self.data.entries.iter().filter(|e| e.secret.is_none()).cloned().collect(),
            projects: self.data.projects.clone(),
            active: self.data.active,
            next_id: self.data.next_id,
        };
        let plain = Zeroizing::new(serde_json::to_vec(&disk).map_err(|e| e.to_string())?);
        let mut nonce = [0u8; NONCE];
        getrandom::fill(&mut nonce).map_err(|e| e.to_string())?;
        let mut out = [MAGIC.as_slice(), &self.salt].concat();
        let ct = cipher(&self.key)
            .encrypt(&XNonce::from(nonce), Payload { msg: &plain, aad: &out })
            .map_err(|e| e.to_string())?;
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&ct);
        write_atomic(&self.path, &out).map_err(|e| format!("No se pudo guardar: {e}"))
    }
}

/// Escribe en un temporal y renombra, para no dejar el archivo a medias si se corta la luz.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let mut f = o.open(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("navaja-{}-{name}", std::process::id()));
        let _ = std::fs::remove_file(&p);
        p
    }

    #[test]
    fn ciclo_completo() {
        let p = tmp("ciclo");
        let mut v = Vault::create(&p, "correcta-123").unwrap();
        v.data.entries.push(Entry::new(1, "TEXTO_NORMAL", None));
        v.data.entries.push(Entry::new(2, "TEXTO_SECRETO", Some("x".into())));
        v.save().unwrap();
        let raw = std::fs::read(&p).unwrap();
        assert!(!raw.windows(12).any(|w| w == b"TEXTO_NORMAL"));

        let v2 = Vault::open(&p, "correcta-123").unwrap();
        assert_eq!(v2.data.entries.len(), 1, "el secreto no debe llegar a disco");
        assert_eq!(v2.data.entries[0].text, "TEXTO_NORMAL");

        assert!(Vault::open(&p, "incorrecta").is_err());
        assert!(Vault::create(&p, "otra").is_err(), "no debe pisar una bóveda");

        // Cualquier byte alterado (sal, nonce o contenido) debe rechazarse.
        for i in [9, HEADER + 1, raw.len() - 1] {
            let mut bad = raw.clone();
            bad[i] ^= 1;
            std::fs::write(&p, &bad).unwrap();
            assert!(Vault::open(&p, "correcta-123").is_err(), "byte {i}");
        }
        std::fs::write(&p, b"corto").unwrap();
        assert!(Vault::open(&p, "correcta-123").is_err());
        std::fs::remove_file(&p).unwrap();
    }
}
