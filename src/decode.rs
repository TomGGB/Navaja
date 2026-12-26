//! Decodificación automática de lo que se copia: JWT, Base64, URL y hex.
use crate::ops::OPS;
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE_NO_PAD};

#[derive(Debug, Clone, PartialEq)]
pub struct Decoded {
    pub label: String,
    pub text: String,
}

const MAX_INPUT: usize = 64 * 1024;
const MAX_DEPTH: usize = 4;

/// Devuelve todas las decodificaciones plausibles, siguiendo capas anidadas.
pub fn decode_all(input: &str) -> Vec<Decoded> {
    let mut out = Vec::new();
    if input.len() <= MAX_INPUT {
        walk(input.trim(), "", 0, &mut out);
    }
    out
}

fn walk(input: &str, prefix: &str, depth: usize, out: &mut Vec<Decoded>) {
    if depth >= MAX_DEPTH {
        return;
    }
    if let Some(text) = jwt(input) {
        out.push(Decoded { label: format!("{prefix}JWT (firma sin verificar)"), text });
        return;
    }
    let common = [("URL", url as Detector), ("HTML", html), ("Hex", hex), ("Base64", base64)];
    for (name, f) in common.into_iter().chain(SHAPES) {
        if let Some(text) = f(input) {
            let label = format!("{prefix}{name}");
            if out.iter().any(|d| d.text == text) {
                continue;
            }
            out.push(Decoded { label: label.clone(), text: text.clone() });
            walk(text.trim(), &format!("{label} → "), depth + 1, out);
        }
    }
}

type Detector = fn(&str) -> Option<String>;

/// Formatos con una forma inconfundible. Cada uno descarta barato lo que no le toca: se llama por fila.
const SHAPES: [(&str, Detector); 7] = [
    ("Gzip / Zlib", packed),
    ("Binario", binary),
    ("Decimal", decimal),
    ("Base32", base32),
    ("Escapes \\u", escapes),
    ("Morse", morse),
    ("Hexdump", hexdump),
];

fn run(op: &str, input: &[u8]) -> Option<String> {
    let op = OPS.iter().find(|o| o.name == op)?;
    printable(op.apply(input, &op.defaults()).ok()?)
}

/// Base64 o hex que por dentro está comprimido, como `SAMLRequest` o una cookie.
fn packed(s: &str) -> Option<String> {
    if s.len() < 16 {
        return None;
    }
    let bytes = hex_bytes(s).or_else(|| b64_bytes(s))?;
    match bytes.get(..2)? {
        [0x1f, 0x8b] => run("Gunzip", &bytes),
        [0x78, 0x01 | 0x5e | 0x9c | 0xda] => run("Zlib Inflate", &bytes),
        // Sin cabecera solo se acepta si sale XML, que es el caso de SAML.
        _ if bytes.len() < 32 << 10 => run("Raw Inflate", &bytes).filter(|t| t.starts_with('<')),
        _ => None,
    }
}

fn binary(s: &str) -> Option<String> {
    let digits = s.bytes().filter(|b| matches!(b, b'0' | b'1')).count();
    let only = s.bytes().all(|b| matches!(b, b'0' | b'1') || b.is_ascii_whitespace());
    if only && digits >= 16 && digits.is_multiple_of(8) { run("From Binary", s.as_bytes()) } else { None }
}

fn decimal(s: &str) -> Option<String> {
    if !s.bytes().all(|b| b.is_ascii_digit() || matches!(b, b' ' | b',' | b';' | b'\n')) {
        return None;
    }
    let numbers = s.split(|c: char| !c.is_ascii_digit()).filter(|t| !t.is_empty());
    let bytes: Vec<u8> = numbers.map(|t| t.parse().ok()).collect::<Option<_>>()?;
    // Una lista de números cualquiera no suele dar casi solo letras.
    let letters = bytes.iter().filter(|b| b.is_ascii_alphabetic() || **b == b' ').count();
    if bytes.len() >= 6 && letters * 4 >= bytes.len() * 3 { printable(bytes) } else { None }
}

fn base32(s: &str) -> Option<String> {
    let shape = s.len() >= 16
        && s.len().is_multiple_of(8)
        && s.trim_end_matches('=').bytes().all(|b| b.is_ascii_uppercase() || matches!(b, b'2'..=b'7'));
    if shape { run("From Base32", s.as_bytes()) } else { None }
}

fn escapes(s: &str) -> Option<String> {
    let mark = |m: &str, n: usize| {
        s.match_indices(m)
            .filter(|(i, _)| s.as_bytes().get(i + 2..i + 2 + n).is_some_and(|h| h.iter().all(u8::is_ascii_hexdigit)))
            .count()
    };
    if s.contains('\\') && mark("\\u", 4) + mark("\\x", 2) >= 2 { run("Unescape string", s.as_bytes()) } else { None }
}

fn morse(s: &str) -> Option<String> {
    let shape = s.bytes().all(|b| matches!(b, b'.' | b'-' | b' ' | b'/' | b'\n'))
        && s.contains('.')
        && s.contains('-')
        && s.split_whitespace().count() >= 3
        && s.split([' ', '/', '\n']).all(|l| l.len() <= 5);
    if shape { run("From Morse Code", s.as_bytes()) } else { None }
}

fn hexdump(s: &str) -> Option<String> {
    let first = s.split_whitespace().next()?.trim_end_matches(':');
    let shape = first.len() >= 7 && first.bytes().all(|b| b == b'0') && s.split_whitespace().count() > 4;
    if shape { run("From Hexdump", s.as_bytes()) } else { None }
}

fn printable(bytes: Vec<u8>) -> Option<String> {
    let s = String::from_utf8(bytes).ok()?;
    (!s.trim().is_empty() && !s.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))).then_some(s)
}

fn b64_bytes(s: &str) -> Option<Vec<u8>> {
    let clean: String = s.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    let std = clean.replace('-', "+").replace('_', "/");
    STANDARD.decode(&std).or_else(|_| STANDARD_NO_PAD.decode(&std)).ok()
}

fn base64(s: &str) -> Option<String> {
    // Menos de 8 caracteres produce demasiados falsos positivos con palabras normales.
    if s.len() < 8 {
        return None;
    }
    let bytes = b64_bytes(s)?;
    // PowerShell codifica en UTF-16LE: en texto latino, uno de cada dos bytes es cero.
    if bytes.len() >= 4 && bytes.len() % 2 == 0 && bytes.iter().skip(1).step_by(2).all(|b| *b == 0) {
        return printable(bytes.iter().step_by(2).copied().collect());
    }
    printable(bytes)
}

fn hex(s: &str) -> Option<String> {
    printable(hex_bytes(s)?)
}

fn hex_bytes(s: &str) -> Option<Vec<u8>> {
    let clean: String =
        s.replace("\\x", "").replace("0x", "").chars().filter(|c| !c.is_ascii_whitespace() && *c != ':').collect();
    if clean.len() < 6 || clean.len() % 2 != 0 || !clean.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(clean.as_bytes().chunks(2).map(|p| u8::from_str_radix(std::str::from_utf8(p).unwrap(), 16).unwrap()).collect())
}

fn url(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    let mut changed = false;
    while i < b.len() {
        let pair = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten();
        let byte = pair
            .filter(|p| p.iter().all(u8::is_ascii_hexdigit))
            .and_then(|p| u8::from_str_radix(std::str::from_utf8(p).ok()?, 16).ok());
        if let Some(v) = byte {
            out.push(v);
            i += 3;
            changed = true;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    if changed { printable(out) } else { None }
}

fn html(s: &str) -> Option<String> {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    let mut changed = false;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        // Ninguna entidad admitida supera los 10 caracteres.
        let end = rest.bytes().take(11).position(|b| b == b';');
        match end.and_then(|e| entity(&rest[1..e]).map(|c| (e, c))) {
            Some((e, c)) => {
                out.push(c);
                rest = &rest[e + 1..];
                changed = true;
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    if changed { printable(out.into_bytes()) } else { None }
}

fn entity(name: &str) -> Option<char> {
    if let Some(n) = name.strip_prefix('#') {
        let code = match n.strip_prefix(['x', 'X']) {
            Some(h) => u32::from_str_radix(h, 16).ok()?,
            None => n.parse().ok()?,
        };
        return char::from_u32(code);
    }
    Some(match name {
        "lt" => '<',
        "gt" => '>',
        "amp" => '&',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        _ => return None,
    })
}

fn jwt(s: &str) -> Option<String> {
    let s = s.strip_prefix("Bearer ").unwrap_or(s).trim();
    let parts: Vec<&str> = s.split('.').collect();
    if parts.len() != 3 {
        return None;
    }
    let json = |p: &str| -> Option<serde_json::Value> {
        serde_json::from_slice(&URL_SAFE_NO_PAD.decode(p.trim_end_matches('=')).ok()?).ok()
    };
    let (h, p) = (json(parts[0])?, json(parts[1])?);
    h.as_object()?.get("alg")?;
    Some(format!("{}\n{}", serde_json::to_string_pretty(&h).ok()?, serde_json::to_string_pretty(&p).ok()?))
}

pub fn to_base64(s: &str) -> String {
    STANDARD.encode(s)
}

/// Formato de `powershell -EncodedCommand`.
pub fn to_base64_utf16(s: &str) -> String {
    STANDARD.encode(s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>())
}

pub fn to_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

pub fn to_hex(s: &str) -> String {
    to_hex_bytes(s.as_bytes())
}

pub fn to_hex_bytes(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn to_url(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ida_y_vuelta() {
        let t = "admin' OR 1=1 -- ñandú";
        for enc in [to_base64(t), to_hex(t), to_url(t), to_html(t)] {
            assert!(decode_all(&enc).iter().any(|d| d.text == t), "{enc}");
        }
    }

    #[test]
    fn capas_anidadas() {
        let enc = to_url(&to_base64("usuario=admin"));
        let d = decode_all(&enc);
        assert!(d.iter().any(|d| d.text == "usuario=admin" && d.label == "URL → Base64"), "{d:?}");
    }

    #[test]
    fn powershell_utf16() {
        assert_eq!(to_base64_utf16("whoami"), "dwBoAG8AYQBtAGkA");
        assert_eq!(decode_all("dwBoAG8AYQBtAGkA")[0].text, "whoami");
    }

    #[test]
    fn jwt_valido() {
        let enc = |s: &str| URL_SAFE_NO_PAD.encode(s);
        let t = format!("{}.{}.firma", enc(r#"{"alg":"none"}"#), enc(r#"{"rol":"admin"}"#));
        let d = decode_all(&t);
        assert_eq!(d.len(), 1);
        assert!(d[0].text.contains("\"rol\": \"admin\"") && d[0].label.contains("sin verificar"));
    }

    #[test]
    fn formas_nuevas() {
        let enc = |op: &str, t: &str| {
            let o = OPS.iter().find(|o| o.name == op).unwrap();
            o.apply(t.as_bytes(), &o.defaults()).unwrap()
        };
        let texto = |b: Vec<u8>| String::from_utf8(b).unwrap();
        let t = "usuario=admin & rol=lector";
        for op in ["To Base32", "To Binary", "To Hexdump"] {
            let e = texto(enc(op, t));
            assert!(decode_all(&e).iter().any(|d| d.text == t), "{op}: {e} {:?}", decode_all(&e));
        }
        assert_eq!(decode_all("104 111 108 97 32 97 116 111 100 111 115")[0].text, "hola atodos");
        assert_eq!(decode_all(r"ho\u006ca \u00f1and\u00fa")[0].text, "hola ñandú");
        assert_eq!(decode_all("... --- ...")[0].text, "SOS");
        for op in ["Gzip", "Zlib Deflate"] {
            let e = STANDARD.encode(enc(op, t));
            assert!(decode_all(&to_url(&e)).iter().any(|d| d.text == t), "{op}");
        }
        let saml = "<samlp:AuthnRequest ID=\"x\" Destination=\"https://idp.ejemplo.com/sso\"/>";
        let e = STANDARD.encode(enc("Raw Deflate", saml));
        assert!(decode_all(&to_url(&e)).iter().any(|d| d.text == saml));
    }

    #[test]
    fn no_inventa_ni_falla() {
        for s in [
            "2026-12-26",
            "10.0.0.1",
            "80, 443, 8080",
            "1 2 3 4 5 6 7 8",
            "192 168 10 200 255 255",
            "...",
            "---",
            "- - -",
            "C:\\Users\\ana",
            "CONTRASENASEGURA",
            "00000000-0000-0000-0000-000000000000",
        ] {
            assert!(decode_all(s).is_empty(), "{s:?} -> {:?}", decode_all(s));
        }
        for s in
            ["", "hola", "hola mundo", "100%", "%", "%zz", "%ñ", "a.b.c", "a & b;", "&ñ;", "&", "\\x4", "contraseña"]
        {
            assert!(decode_all(s).is_empty(), "{s:?} -> {:?}", decode_all(s));
        }
    }
}
