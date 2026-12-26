//! Instancia única. Abrir la app otra vez le pide a la que ya corre que se muestre.
use std::fs::{File, TryLockError};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::Path;
use std::time::Duration;

pub enum Role {
    /// Mantener el archivo abierto conserva el bloqueo.
    Primary(File, TcpListener, String),
    Secondary,
}

pub fn acquire(dir: &Path) -> Result<Role, String> {
    let err = |e: std::io::Error| format!("Instancia única: {e}");
    let lock = File::options().create(true).truncate(false).write(true).open(dir.join("navaja.lock")).map_err(err)?;
    let port_file = dir.join("navaja.port");
    match lock.try_lock() {
        Ok(()) => {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(err)?;
            let mut t = [0u8; 16];
            getrandom::fill(&mut t).map_err(|e| e.to_string())?;
            let token = crate::decode::to_hex(&t.iter().map(|b| (b % 26 + b'a') as char).collect::<String>());
            let port = listener.local_addr().map_err(err)?.port();
            std::fs::write(&port_file, format!("{port} {token}")).map_err(err)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&port_file, std::fs::Permissions::from_mode(0o600));
            }
            Ok(Role::Primary(lock, listener, token))
        }
        Err(TryLockError::WouldBlock) => {
            let s = std::fs::read_to_string(&port_file).map_err(err)?;
            let (port, token) = s.split_once(' ').ok_or("navaja.port dañado")?;
            let port: u16 = port.parse().map_err(|_| "navaja.port dañado")?;
            let mut c = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).map_err(err)?;
            c.write_all(token.as_bytes()).map_err(err)?;
            Ok(Role::Secondary)
        }
        Err(TryLockError::Error(e)) => Err(err(e)),
    }
}

/// Lo único que se puede pedir por este canal es alternar la ventana.
pub fn listen(listener: TcpListener, token: String, toggle: impl Fn()) {
    for mut c in listener.incoming().flatten() {
        let _ = c.set_read_timeout(Some(Duration::from_millis(500)));
        let mut buf = vec![0u8; token.len()];
        if c.read_exact(&mut buf).is_ok() && buf == token.as_bytes() {
            toggle();
        }
    }
}
