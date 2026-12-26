//! Lógica de la pestaña Herramientas. Todo se calcula en local.
use crate::decode::to_hex_bytes;
use regex::Regex;
use sha2::Digest;
use std::net::Ipv4Addr;
use std::sync::LazyLock;

pub fn hashes(text: &str) -> Vec<(&'static str, String)> {
    let b = text.as_bytes();
    let utf16: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    vec![
        ("MD5", to_hex_bytes(&md5::Md5::digest(b))),
        ("SHA-1", to_hex_bytes(&sha1::Sha1::digest(b))),
        ("SHA-256", to_hex_bytes(&sha2::Sha256::digest(b))),
        ("SHA-512", to_hex_bytes(&sha2::Sha512::digest(b))),
        ("NTLM", to_hex_bytes(&md4::Md4::digest(&utf16))),
    ]
}

/// Tipos de hash posibles según la forma, con su modo de hashcat.
pub fn identify(s: &str) -> Option<&'static str> {
    let s = s.trim();
    let prefixes = [
        ("$2", "bcrypt (3200)"),
        ("$6$", "sha512crypt (1800)"),
        ("$5$", "sha256crypt (7400)"),
        ("$1$", "md5crypt (500)"),
        ("$apr1$", "Apache MD5 (1600)"),
        ("$P$", "phpass, WordPress (400)"),
        ("$argon2", "Argon2 (34000)"),
        ("$krb5tgs$23$", "Kerberos TGS-REP (13100)"),
        ("$krb5asrep$23$", "Kerberos AS-REP (18200)"),
        ("$DCC2$", "Domain Cached Credentials 2 (2100)"),
    ];
    if let Some((_, n)) = prefixes.iter().find(|(p, _)| s.starts_with(p)) {
        return Some(n);
    }
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    match s.len() {
        32 => Some("NTLM (1000) o MD5 (0)"),
        40 => Some("SHA-1 (100)"),
        64 => Some("SHA-256 (1400)"),
        96 => Some("SHA-384 (10800)"),
        128 => Some("SHA-512 (1700)"),
        _ => None,
    }
}

const ALNUM: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
const SYMBOLS: &[u8] = b"!#%&*+-=?@_";

pub fn password(len: usize, symbols: bool) -> Result<String, String> {
    let set = alphabet(symbols);
    // Se descartan los bytes sobrantes para que todos los caracteres sean igual de probables.
    let limit = 256 - 256 % set.len();
    let mut out = String::with_capacity(len);
    let mut buf = [0u8; 64];
    while out.len() < len {
        getrandom::fill(&mut buf).map_err(|e| e.to_string())?;
        for b in buf.iter().map(|b| *b as usize).filter(|b| *b < limit).take(len - out.len()) {
            out.push(set[b % set.len()] as char);
        }
    }
    Ok(out)
}

fn alphabet(symbols: bool) -> Vec<u8> {
    if symbols { [ALNUM, SYMBOLS].concat() } else { ALNUM.to_vec() }
}

pub fn password_bits(len: usize, symbols: bool) -> u32 {
    (len as f64 * (alphabet(symbols).len() as f64).log2()) as u32
}

pub fn subnet(s: &str) -> Result<Vec<(&'static str, String)>, String> {
    let (ip, prefix) = s.trim().split_once('/').ok_or("Escribe una red con su prefijo, por ejemplo 10.0.0.5/24")?;
    let ip: Ipv4Addr = ip.trim().parse().map_err(|_| "La dirección IPv4 no es válida")?;
    let prefix: u32 = prefix.trim().parse().ok().filter(|p| *p <= 32).ok_or("El prefijo debe estar entre 0 y 32")?;
    let mask = u32::MAX.checked_shl(32 - prefix).unwrap_or(0);
    let net = u32::from(ip) & mask;
    let last = net | !mask;
    let total = 1u64 << (32 - prefix);
    // En /31 y /32 no hay dirección de red ni de difusión reservadas (RFC 3021).
    let (first_host, last_host, hosts) = if prefix >= 31 { (net, last, total) } else { (net + 1, last - 1, total - 2) };
    let a = |n: u32| Ipv4Addr::from(n).to_string();
    Ok(vec![
        ("Red", format!("{}/{prefix}", a(net))),
        ("Máscara", a(mask)),
        ("Primer host", a(first_host)),
        ("Último host", a(last_host)),
        ("Difusión", a(last)),
        ("Hosts", hosts.to_string()),
    ])
}

/// Días desde 1970 a (año, mes, día) y viceversa. Algoritmo de Howard Hinnant.
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, doy - (153 * mp + 2) / 5 + 1)
}

fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

pub fn format_utc(secs: i64) -> String {
    let (y, m, d) = civil(secs.div_euclid(86_400));
    let t = secs.rem_euclid(86_400);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
}

static DATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(\d{4})-(\d{1,2})-(\d{1,2})(?:[T ](\d{1,2}):(\d{2})(?::(\d{2}))?(?:\.\d+)?)?Z?$").unwrap()
});

/// Acepta segundos o milisegundos Unix, o una fecha UTC.
pub fn date(s: &str) -> Result<Vec<(&'static str, String)>, String> {
    let s = s.trim();
    let bad = "Escribe segundos Unix o una fecha como 2026-12-26 18:30";
    let secs = if let Ok(n) = s.parse::<i64>() {
        // A partir de 12 dígitos se interpreta como milisegundos.
        let n = if n.unsigned_abs() >= 100_000_000_000 { n.div_euclid(1000) } else { n };
        if n.unsigned_abs() > 253_402_300_799 {
            return Err("La fecha está fuera de rango".into());
        }
        n
    } else {
        let c = DATE.captures(s).ok_or(bad)?;
        let n = |i: usize| c.get(i).map_or(0, |m| m.as_str().parse::<i64>().unwrap_or(0));
        let (y, m, d) = (n(1), n(2), n(3));
        // Ida y vuelta: descarta fechas imposibles como el 31 de febrero.
        if !(1..=12).contains(&m) || civil(days(y, m, d)) != (y, m, d) || n(4) > 23 || n(5) > 59 || n(6) > 59 {
            return Err("Esa fecha no existe".into());
        }
        days(y, m, d) * 86_400 + n(4) * 3600 + n(5) * 60 + n(6)
    };
    Ok(vec![
        ("Fecha UTC", format_utc(secs)),
        ("Segundos Unix", secs.to_string()),
        ("Milisegundos", (secs * 1000).to_string()),
    ])
}

static PATTERNS: LazyLock<[(&str, Regex); 4]> = LazyLock::new(|| {
    [
        ("URL", Regex::new(r#"(?i)\bhttps?://[^\s"'<>\\)]+"#).unwrap()),
        ("IPv4", Regex::new(r"\b\d{1,3}(?:\.\d{1,3}){3}\b").unwrap()),
        ("Correos", Regex::new(r"(?i)\b[a-z0-9._%+-]+@[a-z0-9.-]+\.[a-z]{2,}\b").unwrap()),
        ("Dominios", Regex::new(r"(?i)\b(?:[a-z0-9](?:[a-z0-9-]*[a-z0-9])?\.)+[a-z]{2,}\b").unwrap()),
    ]
});

/// Extrae indicadores únicos, en orden de aparición.
pub fn extract(text: &str, defang: bool) -> Vec<(&'static str, Vec<String>)> {
    PATTERNS
        .iter()
        .map(|(name, re)| {
            let mut found: Vec<String> = Vec::new();
            for m in re.find_iter(text) {
                let v = m.as_str().trim_end_matches(['.', ',', ';']);
                if *name == "IPv4" && v.parse::<Ipv4Addr>().is_err() {
                    continue;
                }
                let v = if defang { v.replacen("http", "hxxp", 1).replace('.', "[.]") } else { v.to_string() };
                if !found.contains(&v) {
                    found.push(v);
                }
            }
            (*name, found)
        })
        .filter(|(_, v)| !v.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_conocidos() {
        let h = hashes("password");
        assert_eq!(h[0].1, "5f4dcc3b5aa765d61d8327deb882cf99");
        assert_eq!(h[1].1, "5baa61e4c9b93f3f0682250b6cf8331b7ee68fd8");
        assert_eq!(h[2].1, "5e884898da28047151d0e56f8dc6292773603d0d6aabbdd62a11ef721d1542d8");
        assert_eq!(h[4].1, "8846f7eaee8fb117ad06bdd830b7586c");
        assert_eq!(identify(&h[4].1), Some("NTLM (1000) o MD5 (0)"));
        assert_eq!(identify("hola"), None);
    }

    #[test]
    fn contrasenas() {
        let p = password(40, true).unwrap();
        assert_eq!(p.len(), 40);
        assert_ne!(p, password(40, true).unwrap());
        assert!(password(64, false).unwrap().bytes().all(|b| b.is_ascii_alphanumeric()));
    }

    #[test]
    fn subredes() {
        let v = |s| subnet(s).unwrap().into_iter().map(|x| x.1).collect::<Vec<_>>();
        assert_eq!(
            v("10.0.0.77/26"),
            ["10.0.0.64/26", "255.255.255.192", "10.0.0.65", "10.0.0.126", "10.0.0.127", "62"]
        );
        assert_eq!(v("1.2.3.4/32")[5], "1");
        assert_eq!(v("1.2.3.4/0")[5], "4294967294");
        for s in ["10.0.0.1", "10.0.0.1/33", "300.0.0.1/8", ""] {
            assert!(subnet(s).is_err(), "{s}");
        }
    }

    #[test]
    fn fechas() {
        let v = |s| date(s).unwrap();
        assert_eq!(v("0")[0].1, "1970-01-01 00:00:00");
        assert_eq!(v("951782400")[0].1, "2000-02-29 00:00:00");
        assert_eq!(v("1700000000123")[1].1, "1700000000");
        assert_eq!(v("2023-11-14T22:13:20Z")[1].1, "1700000000");
        assert_eq!(v("-1")[0].1, "1969-12-31 23:59:59");
        for s in ["", "hola", "2026-02-31", "2026-13-01", "2026-01-01 25:00", "9223372036854775807"] {
            assert!(date(s).is_err(), "{s}");
        }
    }

    #[test]
    fn extraccion() {
        let t = "Ver https://a.ejemplo.com/x?y=1. Host 10.0.0.5, 999.1.1.1 y ana@ejemplo.com; 10.0.0.5";
        let e = extract(t, false);
        assert_eq!(e[0].1, ["https://a.ejemplo.com/x?y=1"]);
        assert_eq!(e[1].1, ["10.0.0.5"]);
        assert_eq!(e[2].1, ["ana@ejemplo.com"]);
        assert_eq!(extract(t, true)[0].1, ["hxxps://a[.]ejemplo[.]com/x?y=1"]);
        assert!(extract("nada", false).is_empty());
    }
}
