//! Bases numéricas, escapes y formatos de texto.
use super::*;
use regex::{Captures, Regex};
use std::collections::HashMap;
use std::sync::LazyLock;

pub const B64: &str = "A-Za-z0-9+/=";

fn re(s: &str) -> Regex {
    Regex::new(s).expect("expresión válida")
}

fn alphabet(s: &str, len: usize) -> Result<Vec<char>, String> {
    let a = expand(s);
    let mut u = a.clone();
    u.sort_unstable();
    u.dedup();
    if a.len() != len || u.len() != len {
        return err(format!("El alfabeto debe tener {len} caracteres distintos"));
    }
    Ok(a)
}

fn digits(s: &str, a: &[char], skip: bool) -> Result<Vec<u32>, String> {
    let map: HashMap<char, u32> = a.iter().enumerate().map(|(i, c)| (*c, i as u32)).collect();
    let mut out = Vec::with_capacity(s.len());
    for c in s.chars() {
        match map.get(&c) {
            Some(d) => out.push(*d),
            None if skip => {}
            None => return err(format!("Carácter fuera del alfabeto: {c}")),
        }
    }
    Ok(out)
}

/// Agrupa valores de `bits` bits en bytes y descarta el resto.
fn pack_bits(d: &[u32], bits: u32) -> Vec<u8> {
    let (mut acc, mut n, mut out) = (0u32, 0, Vec::with_capacity(d.len()));
    for v in d {
        acc = acc << bits | v;
        n += bits;
        while n >= 8 {
            n -= 8;
            out.push((acc >> n) as u8);
            acc &= (1 << n) - 1;
        }
    }
    out
}

fn unpack_bits(b: &[u8], bits: u32) -> Vec<u32> {
    let (mut acc, mut n, mut out) = (0u32, 0, Vec::with_capacity(b.len() * 2));
    for v in b {
        acc = acc << 8 | *v as u32;
        n += 8;
        while n >= bits {
            n -= bits;
            out.push(acc >> n);
            acc &= (1 << n) - 1;
        }
    }
    if n > 0 {
        out.push(acc << (bits - n));
    }
    out
}

/// Separa el carácter de relleno, si el alfabeto lo trae al final.
fn padded(s: &str, len: usize) -> Result<(Vec<char>, Option<char>), String> {
    let mut a = expand(s);
    let pad = (a.len() == len + 1).then(|| a.pop()).flatten();
    if a.len() != len {
        return err(format!("El alfabeto debe tener {len} caracteres, o {} con el de relleno", len + 1));
    }
    Ok((a, pad))
}

pub fn base64_encode(b: &[u8], alpha: &str) -> String {
    let Ok((a, pad)) = padded(alpha, 64) else { return String::new() };
    let mut s: String = unpack_bits(b, 6).iter().map(|d| a[*d as usize]).collect();
    if let Some(p) = pad {
        s.extend(std::iter::repeat_n(p, (3 - b.len() % 3) % 3));
    }
    s
}

pub fn base64_decode(s: &str, alpha: &str, skip: bool) -> Out {
    let (a, pad) = padded(alpha, 64)?;
    let s = match pad {
        Some(p) => s.replace(p, ""),
        None => s.to_string(),
    };
    Ok(pack_bits(&digits(&s, &a, skip)?, 6))
}

pub fn to_base64(i: &[u8], a: &Args) -> Out {
    padded(a.s(0), 64)?;
    Ok(base64_encode(i, a.s(0)).into())
}
pub fn from_base64(i: &[u8], a: &Args) -> Out {
    let s = text(i);
    if a.b(2) && s.len() % 4 != 0 {
        return err("La longitud no es múltiplo de 4");
    }
    base64_decode(&s, a.s(0), a.b(1))
}
pub fn to_base32(i: &[u8], a: &Args) -> Out {
    let (alpha, pad) = padded(a.s(0), 32)?;
    let mut s: String = unpack_bits(i, 5).iter().map(|d| alpha[*d as usize]).collect();
    if let Some(p) = pad {
        s.extend(std::iter::repeat_n(p, (8 - s.chars().count() % 8) % 8));
    }
    Ok(s.into())
}
pub fn from_base32(i: &[u8], a: &Args) -> Out {
    let (alpha, pad) = padded(a.s(0), 32)?;
    let s = pad.map_or(text(i), |p| text(i).replace(p, ""));
    Ok(pack_bits(&digits(&s, &alpha, a.b(1))?, 5))
}

/// Qué se vería en Base64 si el texto apareciera en medio de otros datos.
pub fn show_base64_offsets(i: &[u8], a: &Args) -> Out {
    let data = if a.s(2) == "Base64" { base64_decode(&text(i), B64, true)? } else { i.to_vec() };
    let mut out = String::new();
    for n in 0..3 {
        let full = base64_encode(&[vec![0; n], data.clone()].concat(), a.s(0));
        let end = match (data.len() + n) % 3 {
            0 => full.len(),
            1 => full.len().saturating_sub(3),
            _ => full.len().saturating_sub(2),
        };
        let start = [0, 2, 3][n].min(end);
        let (from, to) = if a.b(1) { (0, full.len()) } else { (start, end) };
        out += &format!("Offset {n}: {}\n", full.get(from..to).unwrap_or(""));
    }
    Ok(out.trim_end().into())
}

pub fn to_base45(i: &[u8], a: &Args) -> Out {
    let al = alphabet(a.s(0), 45)?;
    let mut s = String::new();
    for c in i.chunks(2) {
        let mut n = c.iter().fold(0usize, |a, b| a << 8 | *b as usize);
        for _ in 0..=c.len() {
            s.push(al[n % 45]);
            n /= 45;
        }
    }
    Ok(s.into())
}
pub fn from_base45(i: &[u8], a: &Args) -> Out {
    let d = digits(&text(i), &alphabet(a.s(0), 45)?, a.b(1))?;
    let mut out = Vec::new();
    for c in d.chunks(3) {
        let n = c.iter().rev().fold(0, |a, b| a * 45 + b);
        match c.len() {
            3 if n < 65536 => out.extend((n as u16).to_be_bytes()),
            2 if n < 256 => out.push(n as u8),
            _ => return err("Grupo de Base45 fuera de rango"),
        }
    }
    Ok(out)
}

pub fn to_base58(i: &[u8], a: &Args) -> Out {
    let al = alphabet(a.s(0), 58)?;
    let zeros = i.iter().take_while(|b| **b == 0).count();
    let d = rebase(&i.iter().map(|b| *b as u32).collect::<Vec<_>>(), 256, 58);
    Ok(std::iter::repeat_n(0, zeros).chain(d).map(|d| al[d as usize]).collect::<String>().into())
}
pub fn from_base58(i: &[u8], a: &Args) -> Out {
    let d = digits(&text(i), &alphabet(a.s(0), 58)?, a.b(1))?;
    let zeros = d.iter().take_while(|d| **d == 0).count();
    Ok(std::iter::repeat_n(0, zeros).chain(rebase(&d, 58, 256)).map(|b| b as u8).collect())
}
pub fn to_base62(i: &[u8], a: &Args) -> Out {
    let al = alphabet(a.s(0), 62)?;
    Ok(rebase(&i.iter().map(|b| *b as u32).collect::<Vec<_>>(), 256, 62)
        .iter()
        .map(|d| al[*d as usize])
        .collect::<String>()
        .into())
}
pub fn from_base62(i: &[u8], a: &Args) -> Out {
    let d = digits(&text(i), &alphabet(a.s(0), 62)?, true)?;
    Ok(rebase(&d, 62, 256).iter().map(|b| *b as u8).collect())
}

pub fn to_base85(i: &[u8], a: &Args) -> Out {
    let al = alphabet(a.s(0), 85)?;
    let standard = al[0] == '!' && al[84] == 'u';
    let mut s = String::new();
    for c in i.chunks(4) {
        let mut w = [0u8; 4];
        w[..c.len()].copy_from_slice(c);
        let mut n = u32::from_be_bytes(w) as usize;
        if standard && n == 0 {
            s.push('z');
            continue;
        }
        let mut d = [' '; 5];
        for x in d.iter_mut().rev() {
            *x = al[n % 85];
            n /= 85;
        }
        s.extend(&d[..c.len() + 1]);
    }
    Ok(if a.b(1) { format!("<~{s}~>") } else { s }.into())
}
pub fn from_base85(i: &[u8], a: &Args) -> Out {
    let al = alphabet(a.s(0), 85)?;
    let zero = a.s(2).chars().next().filter(|z| !al.contains(z));
    let s = text(i);
    let s = s.trim();
    let s = s.strip_prefix("<~").and_then(|s| s.strip_suffix("~>")).unwrap_or(s);
    let mut out = Vec::new();
    let mut group = Vec::new();
    let mut flush = |g: &mut Vec<u32>| {
        let n = g.len();
        if n > 0 {
            g.resize(5, 84);
            let v = g.iter().fold(0u64, |a, d| a * 85 + *d as u64) as u32;
            out.extend(&v.to_be_bytes()[..n - 1]);
            g.clear();
        }
    };
    for (n, c) in s.chars().enumerate() {
        if group.is_empty() && Some(c) == zero {
            group = vec![0; 5];
        } else if let Some(d) = al.iter().position(|x| *x == c) {
            group.push(d as u32);
        } else if !a.b(1) {
            return err(format!("Carácter no válido '{c}' en la posición {n}"));
        }
        if group.len() == 5 {
            flush(&mut group);
        }
    }
    flush(&mut group);
    Ok(out)
}

pub fn to_base92(i: &[u8], _: &Args) -> Out {
    let chr = |v: u32| match v {
        0 => b'!',
        1..=61 => b'#' + v as u8 - 1,
        _ => b'a' + v as u8 - 62,
    };
    let d = unpack_bits(i, 13);
    let left = (i.len() * 8) % 13;
    let mut out = Vec::new();
    for (n, v) in d.iter().enumerate() {
        if n + 1 == d.len() && left > 0 && left < 7 {
            out.push(chr(v >> 7));
        } else {
            out.extend([chr(v / 91), chr(v % 91)]);
        }
    }
    Ok(out)
}
pub fn from_base92(i: &[u8], _: &Args) -> Out {
    let ord = |c: u8| match c {
        b'!' => Ok(0),
        b'#'..=b'_' => Ok(c as u32 - 34),
        b'a'..=b'}' => Ok(c as u32 - 35),
        _ => Err(format!("{} no es un carácter de Base92", c as char)),
    };
    let (mut acc, mut n, mut out) = (0u32, 0, Vec::new());
    for c in i.chunks(2) {
        let (v, bits) = if c.len() == 2 { (ord(c[0])? * 91 + ord(c[1])?, 13) } else { (ord(c[0])?, 6) };
        acc = acc << bits | v;
        n += bits;
        while n >= 8 {
            n -= 8;
            out.push((acc >> n) as u8);
            acc &= (1 << n) - 1;
        }
    }
    Ok(out)
}

fn radix(a: &Args) -> Result<u32, String> {
    u32::try_from(a.n(0)).ok().filter(|r| (2..=36).contains(r)).ok_or("La base debe estar entre 2 y 36".into())
}
fn convert(s: &str, from: u32, to: u32) -> Result<String, String> {
    let s = s.trim();
    let (sign, s) = s.strip_prefix('-').map_or(("", s), |s| ("-", s));
    let d: Option<Vec<u32>> = s.chars().map(|c| c.to_digit(from)).collect();
    let d = d.filter(|d| !d.is_empty()).ok_or(format!("No es un número entero en base {from}"))?;
    let out: String = rebase(&d, from, to).iter().map(|d| char::from_digit(*d, to).unwrap()).collect();
    Ok(if out.is_empty() { "0".into() } else { format!("{sign}{out}") })
}
pub fn to_base(i: &[u8], a: &Args) -> Out {
    Ok(convert(&text(i), 10, radix(a)?)?.into())
}
pub fn from_base(i: &[u8], a: &Args) -> Out {
    let (s, r) = (text(i).replace(char::is_whitespace, ""), radix(a)?);
    let Some((int, frac)) = s.split_once('.') else { return Ok(convert(&s, r, 10)?.into()) };
    let mut v = 0.0;
    for c in frac.chars().rev() {
        v = (v + c.to_digit(r).ok_or("Dígito fuera de la base")? as f64) / r as f64;
    }
    Ok(format!("{}{}", convert(int, r, 10)?, v.to_string().trim_start_matches('0')).into())
}

pub fn to_hex(i: &[u8], a: &Args) -> Out {
    let item = |c: &[u8]| match a.s(0) {
        p @ ("0x" | "\\x" | "Percent") => {
            c.iter().map(|b| format!("{}{b:02x}", if p == "Percent" { "%" } else { p })).collect()
        }
        "0x with comma" => c.iter().map(|b| format!("0x{b:02x}")).collect::<Vec<_>>().join(","),
        d => hex(c, delim(d)),
    };
    let per = a.n(1).max(0) as usize;
    if per == 0 {
        return Ok(item(i).into());
    }
    let tail = if a.s(0) == "0x with comma" { "," } else { delim(a.s(0)).trim_matches([' ', '\n', '\r']) };
    let tail = if matches!(tail, "0x" | "\\x" | "%") { "" } else { tail };
    Ok(i.chunks(per).map(item).collect::<Vec<_>>().join(&format!("{tail}\n")).into())
}
pub fn from_hex_op(i: &[u8], _: &Args) -> Out {
    Ok(from_hex(&text(i)))
}
const MODHEX: &[u8] = b"cbdefghijklnrtuv";
pub fn to_modhex(i: &[u8], a: &Args) -> Out {
    let h = text(&to_hex(i, a)?);
    Ok(h.chars().map(|c| c.to_digit(16).map_or(c, |d| MODHEX[d as usize] as char)).collect::<String>().into())
}
pub fn from_modhex(i: &[u8], _: &Args) -> Out {
    let d: Vec<u8> =
        i.iter().filter_map(|c| MODHEX.iter().position(|m| *m == c.to_ascii_lowercase())).map(|d| d as u8).collect();
    Ok(d.chunks_exact(2).map(|c| c[0] << 4 | c[1]).collect())
}

pub fn to_hexdump(i: &[u8], a: &Args) -> Out {
    let w = a.n(0).clamp(1, 1024) as usize;
    let mut lines = Vec::new();
    for (n, c) in i.chunks(w).enumerate() {
        let mut h = format!("{:<1$}", hex(c, " "), w * 3);
        let mut at = format!("{:08x}", n * w);
        if a.b(1) {
            h = h.to_uppercase();
            at = at.to_uppercase();
        }
        let ascii: String = c
            .iter()
            .map(|b| match b {
                32..=126 => *b as char,
                0xa0..=0xac | 0xae..=0xff if !a.b(3) => *b as char,
                _ => '.',
            })
            .collect();
        lines.push(format!("{at}  {h} |{ascii}|"));
    }
    if a.b(2) && !i.is_empty() {
        lines.push(format!("{:08x}", i.len()));
    }
    Ok(lines.join("\n").into())
}
static DUMP: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"(?im)^\s*(?:[\dA-F]{4,16}h?:?)?[ \t]+((?:[\dA-F]{2} ){1,8}(?:[ \t]|[\dA-F]{2}-)(?:[\dA-F]{2} ){1,8}|(?:[\dA-F]{4} )+(?:[\dA-F]{2})?|(?:[\dA-F]{2} )*[\dA-F]{2})",
    )
});
pub fn from_hexdump(i: &[u8], _: &Args) -> Out {
    Ok(DUMP.captures_iter(&text(i)).flat_map(|c| from_hex(&c[1])).collect())
}

pub fn to_charcode(i: &[u8], a: &Args) -> Out {
    let base = a.n(1);
    if !(2..=36).contains(&base) {
        return err("La base debe estar entre 2 y 36");
    }
    let one = |c: char| {
        let n = c as u32;
        if base != 16 {
            return convert(&n.to_string(), 10, base as u32).unwrap_or_default();
        }
        let w = match n {
            0..256 => 2,
            256..65536 => 4,
            _ => 6,
        };
        format!("{n:0w$x}")
    };
    Ok(text(i).chars().map(one).collect::<Vec<_>>().join(delim(a.s(0))).into())
}
pub fn from_charcode(i: &[u8], a: &Args) -> Out {
    let base = a.n(1);
    if !(2..=36).contains(&base) {
        return err("La base debe estar entre 2 y 36");
    }
    let s = text(i);
    let mut parts: Vec<String> =
        s.split(delim(a.s(0))).map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect();
    // Hex seguido, sin separador.
    if base == 16 && parts.len() == 1 && parts[0].len() > 6 {
        parts = parts[0].as_bytes().chunks(2).map(text).collect();
    }
    parts
        .iter()
        .map(|p| {
            u32::from_str_radix(p, base as u32).ok().and_then(char::from_u32).ok_or(format!("Código no válido: {p}"))
        })
        .collect::<Result<String, _>>()
        .map(Into::into)
}
pub fn to_decimal(i: &[u8], a: &Args) -> Out {
    let f = |b: &u8| if a.b(1) { (*b as i8).to_string() } else { b.to_string() };
    Ok(i.iter().map(f).collect::<Vec<_>>().join(delim(a.s(0))).into())
}
pub fn from_decimal(i: &[u8], _: &Args) -> Out {
    numbers(&text(i), 10)
}
pub fn to_octal(i: &[u8], a: &Args) -> Out {
    Ok(i.iter().map(|b| format!("{b:o}")).collect::<Vec<_>>().join(delim(a.s(0))).into())
}
pub fn from_octal(i: &[u8], _: &Args) -> Out {
    numbers(&text(i).replace('\\', " "), 8)
}
pub fn to_binary(i: &[u8], a: &Args) -> Out {
    let w = a.n(1).clamp(1, 64) as usize;
    Ok(i.iter().map(|b| format!("{b:0w$b}")).collect::<Vec<_>>().join(delim(a.s(0))).into())
}
pub fn from_binary(i: &[u8], a: &Args) -> Out {
    let s: Vec<u8> = i.iter().filter(|c| matches!(c, b'0' | b'1')).map(|c| c - b'0').collect();
    Ok(s.chunks(a.n(0).clamp(1, 64) as usize).map(|c| c.iter().fold(0u64, |a, b| a << 1 | *b as u64) as u8).collect())
}
pub fn to_float(i: &[u8], a: &Args) -> Out {
    let size = if a.s(1).starts_with("Double") { 8 } else { 4 };
    if !i.len().is_multiple_of(size) {
        return err(format!("La entrada debe ser múltiplo de {size} bytes"));
    }
    let f = |c: &[u8]| {
        let mut c = c.to_vec();
        if a.s(0).starts_with("Little") {
            c.reverse();
        }
        let v = match size {
            4 => f32::from_be_bytes(c[..].try_into().unwrap()) as f64,
            _ => f64::from_be_bytes(c[..].try_into().unwrap()),
        };
        v.to_string()
    };
    Ok(i.chunks(size).map(f).collect::<Vec<_>>().join(delim(a.s(2))).into())
}
pub fn from_float(i: &[u8], a: &Args) -> Out {
    let mut out = Vec::new();
    for t in text(i).split(delim(a.s(2))).map(str::trim).filter(|t| !t.is_empty()) {
        let v: f64 = t.parse().map_err(|_| format!("Número no válido: {t}"))?;
        let mut b =
            if a.s(1).starts_with("Double") { v.to_be_bytes().to_vec() } else { (v as f32).to_be_bytes().to_vec() };
        if a.s(0).starts_with("Little") {
            b.reverse();
        }
        out.extend(b);
    }
    Ok(out)
}

fn bcd(name: &str) -> [u8; 10] {
    match name {
        "7 4 2 1" => [0, 1, 2, 3, 4, 5, 6, 8, 9, 10],
        "4 2 2 1" => [0, 1, 4, 5, 8, 9, 12, 13, 14, 15],
        "2 4 2 1" => [0, 1, 2, 3, 4, 11, 12, 13, 14, 15],
        "8 4 -2 -1" => [0, 7, 6, 5, 4, 11, 10, 9, 8, 15],
        "Excess-3" => [3, 4, 5, 6, 7, 8, 9, 10, 11, 12],
        "IBM 8 4 2 1" => [10, 1, 2, 3, 4, 5, 6, 7, 8, 9],
        _ => [0, 1, 2, 3, 4, 5, 6, 7, 8, 9],
    }
}
pub fn to_bcd(i: &[u8], a: &Args) -> Out {
    let (t, s) = (bcd(a.s(0)), text(i));
    let s = s.trim();
    let d = s.trim_start_matches(['-', '+']);
    if d.is_empty() || !d.bytes().all(|b| b.is_ascii_digit()) {
        return err("Escribe un número entero");
    }
    let mut n: Vec<u8> = d.bytes().map(|b| t[(b - b'0') as usize]).collect();
    if a.b(2) {
        if a.b(1) && n.len() % 2 == 0 {
            n.insert(0, t[0]);
        }
        n.push(if s.starts_with('-') { 13 } else { 12 });
    }
    let bytes: Vec<u8> =
        if a.b(1) { n.chunks(2).map(|c| c[0] << 4 | c.get(1).unwrap_or(&0)).collect() } else { n.clone() };
    if !a.b(1) {
        n = n.into_iter().flat_map(|n| [0, n]).collect();
    }
    Ok(match a.s(3) {
        "Nibbles" => n.iter().map(|n| format!("{n:04b}")).collect::<Vec<_>>().join(" ").into(),
        "Bytes" => bytes.iter().map(|n| format!("{n:08b}")).collect::<Vec<_>>().join(" ").into(),
        _ => bytes,
    })
}
pub fn from_bcd(i: &[u8], a: &Args) -> Out {
    let t = bcd(a.s(0));
    let mut n: Vec<u8> = if a.s(3) == "Raw" {
        i.iter().flat_map(|b| [b >> 4, b & 15]).collect()
    } else {
        let bits: Vec<u8> = i.iter().filter(|c| !c.is_ascii_whitespace()).copied().collect();
        if bits.iter().any(|b| !matches!(b, b'0' | b'1')) {
            return err("Escribe solo ceros y unos");
        }
        bits.chunks(4).map(|c| c.iter().fold(0, |a, b| a << 1 | (b - b'0'))).collect()
    };
    if !a.b(1) {
        n = n.iter().skip(1).step_by(2).copied().collect();
    }
    let mut s = String::new();
    if a.b(2) && matches!(n.pop(), Some(13 | 11)) {
        s.push('-');
    }
    for v in n {
        let d = t.iter().position(|x| *x == v).ok_or(format!("{v:04b} no pertenece a este esquema"))?;
        s.push((b'0' + d as u8) as char);
    }
    let neg = s.starts_with('-');
    let d = s.trim_start_matches('-').trim_start_matches('0');
    Ok(format!("{}{}", if neg { "-" } else { "" }, if d.is_empty() { "0" } else { d }).into())
}
pub fn text_integer_conversion(i: &[u8], a: &Args) -> Out {
    let s = text(i);
    let s = s.trim();
    let from_hex = s.strip_prefix("0x").or(s.strip_prefix("0X"));
    let numeric = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let (mut sign, mut d) = ("", Vec::new());
    if let Some(h) = from_hex.filter(|h| !h.is_empty() && h.bytes().all(|b| b.is_ascii_hexdigit())) {
        d = rebase(&h.chars().map(|c| c.to_digit(16).unwrap()).collect::<Vec<_>>(), 16, 256);
    } else if numeric(s.trim_start_matches(['+', '-'])) {
        sign = if s.starts_with('-') { "-" } else { "" };
        d = rebase(&s.chars().filter_map(|c| c.to_digit(10)).collect::<Vec<_>>(), 10, 256);
    } else if !s.is_empty() {
        let q = |q: char| s.len() > 1 && s.starts_with(q) && s.ends_with(q);
        let t = if q('"') || q('\'') { &s[1..s.len() - 1] } else { s };
        if t.chars().any(|c| c as u32 > 255) {
            return err("Solo admite caracteres de un byte");
        }
        d = latin1(t).into_iter().map(u32::from).collect();
    }
    let num = |base: u32| {
        let s: String = rebase(&d, 256, base).iter().map(|d| char::from_digit(*d, base).unwrap()).collect();
        if s.is_empty() { "0".to_string() } else { s }
    };
    Ok(match a.s(0) {
        "Decimal" => format!("{sign}{}", num(10)).into(),
        "Hexadecimal" => format!("{sign}0x{}", num(16)).into(),
        _ => d.iter().map(|d| *d as u8).collect(),
    })
}

// ── HTML, URL y escapes ──

type Entities = (HashMap<u32, &'static str>, HashMap<&'static str, u32>);
static ENTITIES: LazyLock<Entities> = LazyLock::new(|| {
    let (mut by_code, mut by_name) = (HashMap::new(), HashMap::new());
    for l in include_str!("../../assets/entidades.tsv").lines() {
        let (c, n) = l.split_once('\t').expect("tabla de entidades");
        let c = c.parse().expect("código");
        by_code.entry(c).or_insert(n);
        by_name.entry(n).or_insert(c);
    }
    (by_code, by_name)
});
pub fn entity(name: &str) -> Option<char> {
    ENTITIES.1.get(name).and_then(|c| char::from_u32(*c))
}
pub fn to_html_entity(i: &[u8], a: &Args) -> Out {
    let mut s = String::new();
    for c in text(i).chars() {
        let n = c as u32;
        let named = ENTITIES.0.get(&n);
        let plain = c.is_ascii_alphanumeric() || (c.is_ascii() && named.is_none());
        match a.s(1) {
            "Numeric entities" if a.b(0) || !plain => s += &format!("&#{n};"),
            "Hex entities" if a.b(0) || !plain => s += &format!("&#x{n:02x};"),
            "Named entities" if named.is_some() => s += &format!("&{};", named.unwrap()),
            "Named entities" if a.b(0) || n > 255 => s += &format!("&#{n};"),
            _ => s.push(c),
        }
    }
    Ok(s.into())
}
static ENTITY: LazyLock<Regex> = LazyLock::new(|| re(r"&(#?[a-zA-Z0-9]{1,31});?"));
pub fn from_html_entity(i: &[u8], _: &Args) -> Out {
    let s = text(i);
    let f = |c: &Captures| {
        let e = &c[1];
        let code = e.strip_prefix('#').map(|n| match n.strip_prefix(['x', 'X']) {
            Some(h) => u32::from_str_radix(h, 16).ok(),
            None => n.parse().ok(),
        });
        match code {
            Some(n) => n.and_then(char::from_u32),
            None if c[0].ends_with(';') => entity(e),
            None => None,
        }
        .map_or(c[0].to_string(), String::from)
    };
    Ok(ENTITY.replace_all(&s, f).into_owned().into())
}
pub fn url_encode(i: &[u8], a: &Args) -> Out {
    let keep = |b: u8| b.is_ascii_alphanumeric() || (!a.b(0) && b":/?#[]@!$&'()*+,;=%".contains(&b));
    Ok(i.iter()
        .map(|b| if keep(*b) { (*b as char).to_string() } else { format!("%{b:02X}") })
        .collect::<String>()
        .into())
}
static PERCENT: LazyLock<Regex> = LazyLock::new(|| re(r"%u([0-9a-fA-F]{4})|%([0-9a-fA-F]{2})"));
pub fn url_decode(i: &[u8], a: &Args) -> Out {
    let mut s = text(i);
    if a.b(0) {
        s = s.replace('+', " ");
    }
    let (mut out, mut at) = (Vec::new(), 0);
    for c in PERCENT.captures_iter(&s) {
        let m = c.get(0).unwrap();
        out.extend(&s.as_bytes()[at..m.start()]);
        match c.get(1) {
            Some(u) => {
                let ch = u32::from_str_radix(u.as_str(), 16).ok().and_then(char::from_u32).unwrap_or('\u{fffd}');
                out.extend(ch.to_string().bytes());
            }
            None => out.push(u8::from_str_radix(&c[2], 16).unwrap()),
        }
        at = m.end();
    }
    out.extend(&s.as_bytes()[at..]);
    Ok(out)
}
pub fn escape_unicode_characters(i: &[u8], a: &Args) -> Out {
    let w = a.n(2).clamp(0, 32) as usize;
    let mut s = String::new();
    for u in text(i).encode_utf16() {
        if !a.b(1) && (32..127).contains(&u) {
            s.push(u as u8 as char);
        } else if a.b(3) {
            s += &format!("{}{u:0w$X}", a.s(0));
        } else {
            s += &format!("{}{u:0w$x}", a.s(0));
        }
    }
    Ok(s.into())
}
pub fn unescape_unicode_characters(i: &[u8], a: &Args) -> Out {
    let r = match a.s(0) {
        "%u" => re(r"(?i)%u([a-f\d]{4})"),
        "U+" => re(r"(?i)U\+([a-f\d]{4,6})"),
        _ => re(r"(?i)\\u([a-f\d]{4})"),
    };
    let s = text(i);
    let (mut units, mut at): (Vec<u16>, _) = (Vec::new(), 0);
    for c in r.captures_iter(&s) {
        let m = c.get(0).unwrap();
        units.extend(s[at..m.start()].encode_utf16());
        let n = u32::from_str_radix(&c[1], 16).unwrap();
        match char::from_u32(n) {
            Some(ch) => units.extend(ch.encode_utf16(&mut [0; 2]).iter()),
            // Mitad de un par sustituto: se une con la siguiente.
            None => units.push(n as u16),
        }
        at = m.end();
    }
    units.extend(s[at..].encode_utf16());
    Ok(String::from_utf16_lossy(&units).into())
}
pub fn normalise_unicode(i: &[u8], a: &Args) -> Out {
    use unicode_normalization::UnicodeNormalization as N;
    let s = text(i);
    let c = s.chars();
    let s: String = match a.s(0) {
        "NFC" => N::nfc(c).collect(),
        "NFKD" => N::nfkd(c).collect(),
        "NFKC" => N::nfkc(c).collect(),
        _ => N::nfd(c).collect(),
    };
    Ok(s.into())
}
const SMART: &[(&str, &str)] = &[
    ("“”„‟″", "\""),
    ("‘’‚‛′", "'"),
    ("‐‑‒–", "-"),
    ("—―", "--"),
    ("…", "..."),
    ("©", "(c)"),
    ("®", "(r)"),
    ("™", "(tm)"),
    ("←", "<--"),
    ("→", "-->"),
    ("↑", "^"),
    ("↓", "v"),
    ("↔", "<->"),
    ("⇐", "<=="),
    ("⇒", "==>"),
    ("⇔", "<=>"),
    ("«", "<<"),
    ("»", ">>"),
    ("‹", "<"),
    ("›", ">"),
    ("×", "x"),
    ("÷", "/"),
    ("±", "+/-"),
    ("•", "*"),
    ("·", "."),
    ("\u{a0}\u{2002}\u{2003}\u{2009}\u{200a}", " "),
];
pub fn escape_smart_characters(i: &[u8], a: &Args) -> Out {
    let mut s = String::new();
    for c in text(i).chars() {
        if c.is_ascii() {
            s.push(c);
        } else if let Some((_, r)) = SMART.iter().find(|(k, _)| k.contains(c)) {
            s += r;
        } else if a.s(0) == "Include" {
            s.push(c);
        } else if a.s(0).starts_with("Replace") {
            s.push('.');
        }
    }
    Ok(s.into())
}
pub fn escape_string(i: &[u8], a: &Args) -> Out {
    let (all, minimal, js) = (a.s(0) == "Everything", a.s(0) == "Minimal", a.b(2));
    let quote = match a.s(1) {
        "Double" => '"',
        "Backtick" => '`',
        _ => '\'',
    };
    let quote = if js { '"' } else { quote };
    let mut s = String::new();
    let up = |h: String| if a.b(4) { h.to_uppercase() } else { h };
    let chars: Vec<char> = text(i).chars().collect();
    for (n, c) in chars.iter().enumerate() {
        let c = *c;
        let simple = match c {
            '\u{8}' => Some("\\b"),
            '\t' => Some("\\t"),
            '\n' => Some("\\n"),
            '\u{c}' => Some("\\f"),
            '\r' => Some("\\r"),
            '\\' => Some("\\\\"),
            _ => None,
        };
        let digit_next = chars.get(n + 1).is_some_and(|c| c.is_ascii_digit());
        if let Some(e) = simple {
            s += e;
        } else if c == quote {
            s.push('\\');
            s.push(c);
        } else if c == '\0' && !js && !digit_next && !all {
            s += "\\0";
        } else if (all && !matches!(c, '"' | '\'' | '`'))
            || !(c.is_ascii_graphic() || c == ' ' || (minimal && c > '\u{a0}'))
        {
            let v = c as u32;
            if v > 0xffff && a.b(3) && !js {
                s += &format!("\\u{{{}}}", up(format!("{v:x}")));
            } else if v < 256 && !js {
                s += &format!("\\x{}", up(format!("{v:02x}")));
            } else {
                for u in c.encode_utf16(&mut [0; 2]) {
                    s += &format!("\\u{}", up(format!("{u:04x}")));
                }
            }
        } else if all {
            s.push('\\');
            s.push(c);
        } else {
            s.push(c);
        }
    }
    Ok(if js { format!("\"{s}\"") } else { s }.into())
}
static BACKSLASH: LazyLock<Regex> =
    LazyLock::new(|| re(r#"(?s)\\(?:u\{([0-9a-fA-F]{1,6})\}|u([0-9a-fA-F]{4})|x([0-9a-fA-F]{2})|([0-7]{1,3})|(.))"#));
pub fn unescape(s: &str) -> String {
    let (mut units, mut at): (Vec<u16>, _) = (Vec::new(), 0);
    for c in BACKSLASH.captures_iter(s) {
        let m = c.get(0).unwrap();
        units.extend(s[at..m.start()].encode_utf16());
        at = m.end();
        let code = [(1, 16), (2, 16), (3, 16), (4, 8)]
            .iter()
            .find_map(|(g, r)| c.get(*g).map(|m| u32::from_str_radix(m.as_str(), *r).unwrap()));
        let code = code.unwrap_or_else(|| match c[5].chars().next().unwrap() {
            'a' => 7,
            'n' => 10,
            'r' => 13,
            't' => 9,
            'b' => 8,
            'v' => 11,
            'f' => 12,
            o => o as u32,
        });
        match char::from_u32(code) {
            Some(ch) => units.extend(ch.encode_utf16(&mut [0; 2]).iter()),
            None => units.push(code as u16),
        }
    }
    units.extend(s[at..].encode_utf16());
    String::from_utf16_lossy(&units)
}
pub fn unescape_string(i: &[u8], _: &Args) -> Out {
    Ok(unescape(&text(i)).into())
}

pub fn to_quoted_printable(i: &[u8], _: &Args) -> Out {
    let (mut out, mut line) = (String::new(), 0);
    let mut n = 0;
    while n < i.len() {
        let b = i[n];
        if b == b'\r' && i.get(n + 1) == Some(&b'\n') || b == b'\n' {
            out += "\r\n";
            line = 0;
            n += if b == b'\r' { 2 } else { 1 };
            continue;
        }
        let end = matches!(i.get(n + 1), None | Some(b'\r' | b'\n'));
        let plain = (33..=126).contains(&b) && b != b'=' || matches!(b, b' ' | b'\t') && !end;
        let t = if plain { (b as char).to_string() } else { format!("={b:02X}") };
        if line + t.len() > 75 {
            out += "=\r\n";
            line = 0;
        }
        line += t.len();
        out += &t;
        n += 1;
    }
    Ok(out.into())
}
fn qp(s: &[u8]) -> Vec<u8> {
    let (mut out, mut n) = (Vec::new(), 0);
    while n < s.len() {
        let h = |b: Option<&u8>| b.and_then(|b| (*b as char).to_digit(16));
        if s[n] == b'='
            && let (Some(a), Some(b)) = (h(s.get(n + 1)), h(s.get(n + 2)))
        {
            out.push((a << 4 | b) as u8);
            n += 3;
        } else {
            out.push(s[n]);
            n += 1;
        }
    }
    out
}
pub fn from_quoted_printable(i: &[u8], _: &Args) -> Out {
    let s = re(r"=[ \t]*(\r\n|\n|\r|$)").replace_all(&text(i), "").into_owned();
    Ok(qp(s.as_bytes()))
}
static WORD: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)=\?([^?]+)\?([bq])\?([^?]*)\?="));
pub fn mime_decoding(i: &[u8], _: &Args) -> Out {
    let s = text(i).replace("\r\n", "\n");
    let (mut out, mut at, mut after) = (String::new(), 0, false);
    for c in WORD.captures_iter(&s) {
        let m = c.get(0).unwrap();
        let gap = &s[at..m.start()];
        // El espacio entre dos palabras codificadas no cuenta.
        if !(after && gap.trim().is_empty()) {
            out += gap;
        }
        let raw = match c[2].eq_ignore_ascii_case("b") {
            true => base64_decode(&c[3], B64, true)?,
            false => qp(c[3].replace('_', " ").as_bytes()),
        };
        let enc = encoding_rs::Encoding::for_label(c[1].as_bytes()).ok_or(format!("Juego desconocido: {}", &c[1]))?;
        out += &enc.decode_without_bom_handling(&raw).0;
        at = m.end();
        after = true;
    }
    Ok((out + &s[at..]).into())
}

// ── Punycode (RFC 3492) ──

fn adapt(mut d: u32, n: u32, first: bool) -> u32 {
    d = if first { d / 700 } else { d / 2 };
    d += d / n;
    let mut k = 0;
    while d > 455 {
        d /= 35;
        k += 36;
    }
    k + 36 * d / (d + 38)
}
fn puny_encode(s: &str) -> String {
    let c: Vec<u32> = s.chars().map(|c| c as u32).collect();
    let mut out: String = s.chars().filter(char::is_ascii).collect();
    let basic = out.len() as u32;
    if basic > 0 {
        out.push('-');
    }
    let (mut n, mut delta, mut bias, mut h) = (128u32, 0u32, 72u32, basic);
    while (h as usize) < c.len() {
        let m = *c.iter().filter(|c| **c >= n).min().unwrap();
        delta = delta.saturating_add((m - n).saturating_mul(h + 1));
        n = m;
        for x in &c {
            delta += u32::from(*x < n);
            if *x == n {
                let (mut q, mut k) = (delta, 36);
                loop {
                    let t = k.max(bias + 1).saturating_sub(bias).clamp(1, 26);
                    let t = if k <= bias { 1 } else { t };
                    let d = if q < t { q } else { t + (q - t) % (36 - t) };
                    out.push(if d < 26 { b'a' + d as u8 } else { b'0' + d as u8 - 26 } as char);
                    if q < t {
                        break;
                    }
                    q = (q - t) / (36 - t);
                    k += 36;
                }
                bias = adapt(delta, h + 1, h == basic);
                delta = 0;
                h += 1;
            }
        }
        delta += 1;
        n += 1;
    }
    out
}
fn puny_decode(s: &str) -> Result<String, String> {
    let bad = || "Punycode no válido".to_string();
    let (base, ext) = s.rsplit_once('-').unwrap_or(("", s));
    let mut out: Vec<char> = base.chars().collect();
    let (mut n, mut i, mut bias) = (128u32, 0u32, 72u32);
    let mut it = ext.chars().peekable();
    while it.peek().is_some() {
        let (old, mut w, mut k) = (i, 1u32, 36u32);
        loop {
            let c = it.next().ok_or_else(bad)?.to_ascii_lowercase();
            let d = match c {
                'a'..='z' => c as u32 - 97,
                '0'..='9' => c as u32 - 22,
                _ => return Err(bad()),
            };
            i = d.checked_mul(w).and_then(|x| i.checked_add(x)).ok_or_else(bad)?;
            let t = if k <= bias { 1 } else { (k - bias).min(26) };
            if d < t {
                break;
            }
            w = w.checked_mul(36 - t).ok_or_else(bad)?;
            k += 36;
        }
        let len = out.len() as u32 + 1;
        bias = adapt(i - old, len, old == 0);
        n = n.checked_add(i / len).ok_or_else(bad)?;
        i %= len;
        out.insert(i as usize, char::from_u32(n).ok_or_else(bad)?);
        i += 1;
    }
    Ok(out.into_iter().collect())
}
pub fn to_punycode(i: &[u8], a: &Args) -> Out {
    let s = text(i);
    if !a.b(0) {
        return Ok(puny_encode(&s).into());
    }
    let f = |p: &str| if p.is_ascii() { p.to_string() } else { format!("xn--{}", puny_encode(&p.to_lowercase())) };
    Ok(s.split('.').map(f).collect::<Vec<_>>().join(".").into())
}
pub fn from_punycode(i: &[u8], a: &Args) -> Out {
    let s = text(i);
    let s = s.trim();
    if !a.b(0) {
        return Ok(puny_decode(s.strip_prefix("xn--").unwrap_or(s))?.into());
    }
    let f = |p: &str| p.strip_prefix("xn--").map_or(Ok(p.to_string()), puny_decode);
    Ok(s.split('.').map(f).collect::<Result<Vec<_>, _>>()?.join(".").into())
}

// ── Otros formatos de texto ──

pub fn to_hex_content(i: &[u8], a: &Args) -> Out {
    let sep = if a.b(1) { " " } else { "" };
    if a.s(0) == "All chars" {
        return Ok(format!("|{}|", hex(i, sep)).into());
    }
    let special = |b: &u8| !(b.is_ascii_alphanumeric() || *b == b' ' && !a.s(0).contains("spaces"));
    let mut s = String::new();
    for g in i.chunk_by(|x, y| special(x) == special(y)) {
        s += &if special(&g[0]) { format!("|{}|", hex(g, sep)) } else { text(g) };
    }
    Ok(s.into())
}
pub fn from_hex_content(i: &[u8], _: &Args) -> Out {
    let s = text(i);
    let (mut out, mut at) = (Vec::new(), 0);
    for c in re(r"(?i)\|([a-f\d ]{2,})\|").captures_iter(&s) {
        let m = c.get(0).unwrap();
        out.extend(&s.as_bytes()[at..m.start()]);
        out.extend(from_hex(&c[1]));
        at = m.end();
    }
    out.extend(&s.as_bytes()[at..]);
    Ok(out)
}
pub fn change_ip_format(i: &[u8], a: &Args) -> Out {
    let f = |l: &str| -> Result<String, String> {
        let l = l.trim();
        let num = |r| u32::from_str_radix(l, r).map_err(|_| format!("Dirección no válida: {l}"));
        let ip = match a.s(0) {
            "Decimal" => num(10)?,
            "Octal" => num(8)?,
            "Hex" => {
                let b = from_hex(l);
                u32::from_be_bytes(b.try_into().map_err(|_| format!("Dirección no válida: {l}"))?)
            }
            _ => l.parse::<std::net::Ipv4Addr>().map_err(|_| format!("Dirección no válida: {l}"))?.into(),
        };
        Ok(match a.s(1) {
            "Decimal" => ip.to_string(),
            "Octal" => format!("0{ip:o}"),
            "Hex" => format!("{ip:08x}"),
            _ => std::net::Ipv4Addr::from(ip).to_string(),
        })
    };
    Ok(text(i).lines().filter(|l| !l.is_empty()).map(f).collect::<Result<Vec<_>, _>>()?.join("\n").into())
}
pub fn swap_endianness(i: &[u8], a: &Args) -> Out {
    let (d, w) = (to_bytes(i, a.s(0))?, a.n(1).clamp(1, 1 << 16) as usize);
    let f = |c: &[u8]| {
        let mut c = c.to_vec();
        if a.b(2) {
            c.resize(w, 0);
        }
        c.reverse();
        c
    };
    let out: Vec<u8> = d.chunks(w).flat_map(f).collect();
    Ok(if a.s(0) == "Hex" { hex(&out, " ").into() } else { out })
}
const BRAILLE: &str = " A1B'K2L@CIF/MSP\"E3H9O6R^DJG>NTQ,*5<-U8V.%[$+X!&;:4\\0Z7(_?W]#Y)=";
pub fn to_braille(i: &[u8], _: &Args) -> Out {
    let f = |c: char| match BRAILLE.find(c.to_ascii_uppercase()) {
        Some(n) => char::from_u32(0x2800 + n as u32).unwrap(),
        None => c,
    };
    Ok(text(i).chars().map(f).collect::<String>().into())
}
pub fn from_braille(i: &[u8], _: &Args) -> Out {
    let f = |c: char| match c as u32 {
        n @ 0x2800..=0x283f => BRAILLE.as_bytes()[n as usize - 0x2800] as char,
        _ => c,
    };
    Ok(text(i).chars().map(f).collect::<String>().into())
}
pub fn caret_m_decode(i: &[u8], _: &Args) -> Out {
    let s = i;
    let (mut out, mut n) = (Vec::new(), 0);
    while n < s.len() {
        let caret = |c: u8, max: u8| match c {
            b'?' => Some(127),
            64.. if c <= max => Some(c.wrapping_sub(64)),
            _ => None,
        };
        let rest = &s[n..];
        if let [b'M', b'-', b'^', c, ..] = rest {
            match caret(*c, 95) {
                Some(v) => out.push(v + 128),
                None => out.extend([b'M', b'-', b'^', *c]),
            }
            n += 4;
        } else if let [b'M', b'-', c @ 32..=126, ..] = rest {
            out.push(c + 128);
            n += 3;
        } else if let [b'^', c, ..] = rest
            && let Some(v) = caret(*c, 126)
        {
            out.push(v);
            n += 2;
        } else {
            out.push(s[n]);
            n += 1;
        }
    }
    Ok(out)
}
pub fn to_cobs(i: &[u8], _: &Args) -> Out {
    if i.is_empty() {
        return Ok(vec![]);
    }
    let mut out = vec![0];
    let mut code = 0;
    for (n, b) in i.iter().enumerate() {
        if *b != 0 {
            out.push(*b);
        }
        if *b == 0 || (out.len() - code == 255 && n + 1 < i.len()) {
            out[code] = (out.len() - code) as u8;
            code = out.len();
            out.push(0);
        }
    }
    out[code] = (out.len() - code) as u8;
    Ok(out)
}
pub fn from_cobs(i: &[u8], _: &Args) -> Out {
    let (mut out, mut n) = (Vec::new(), 0);
    while n < i.len() {
        let c = i[n] as usize;
        if c == 0 {
            return err("COBS no admite bytes nulos");
        }
        out.extend(i.get(n + 1..n + c).ok_or("El bloque COBS está incompleto")?);
        n += c;
        if c < 255 && n < i.len() {
            out.push(0);
        }
    }
    Ok(out)
}
pub fn to_case_insensitive_regex(i: &[u8], _: &Args) -> Out {
    let c: Vec<char> = text(i).chars().collect();
    let mut s = String::new();
    for (n, ch) in c.iter().enumerate() {
        let dash = |k: Option<usize>| k.and_then(|k| c.get(k)) == Some(&'-');
        if ch.is_ascii_alphabetic() && !dash(n.checked_sub(1)) && !dash(Some(n + 1)) {
            s += &format!("[{}{}]", ch.to_ascii_lowercase(), ch.to_ascii_uppercase());
        } else {
            s.push(*ch);
        }
    }
    let at = |m: &str, n: usize| m.chars().nth(n).unwrap();
    type Rule = (&'static str, fn(&str, &dyn Fn(&str, usize) -> char) -> String);
    let rules: [Rule; 9] = [
        ("[A-Z]-[A-Z]|[a-z]-[a-z]", |m, at| {
            let (a, b) = (at(m, 0), at(m, 2));
            let (u, l) = (char::to_ascii_uppercase, char::to_ascii_lowercase);
            format!("{}-{}{}-{}", u(&a), u(&b), l(&a), l(&b))
        }),
        ("[A-Z]-[a-z]", |m, at| format!("A-{}{m}{}-z", at(m, 2).to_ascii_uppercase(), at(m, 0).to_ascii_lowercase())),
        (r"\\?[ -@]-[A-Z]", |m, at| format!("{m}a-{}", at(m, 2).to_ascii_lowercase())),
        (r"\\?[ -@]-\\?[\[-`]", |m, _| format!("{m}a-z")),
        (r"[A-Z]-\\?[\[-`]", |m, at| format!("{m}{}-z", at(m, 0).to_ascii_lowercase())),
        (r"\\?[\[-`]-\\?[{-~]", |m, _| format!("{m}A-Z")),
        (r"[a-z]-\\?[{-~]", |m, at| format!("{m}{}-Z", at(m, 0).to_ascii_uppercase())),
        (r"\\?[ -@]-[a-z]", |m, at| format!("{}-z", at(m, 0))),
        (r"\\?[\[-`]-[a-z]", |m, at| format!("A-{}{m}", at(m, 2).to_ascii_uppercase())),
    ];
    for (r, f) in rules {
        s = re(r).replace_all(&s, |c: &Captures| f(&c[0], &at)).into_owned();
    }
    Ok(s.into())
}
pub fn from_case_insensitive_regex(i: &[u8], _: &Args) -> Out {
    let f = |c: &Captures| if c[1].eq_ignore_ascii_case(&c[2]) { c[1].to_string() } else { c[0].to_string() };
    Ok(re("(?i)\\[([a-z])([a-z])\\]").replace_all(&text(i), f).into_owned().into())
}
pub fn remove_null_bytes(i: &[u8], _: &Args) -> Out {
    Ok(i.iter().filter(|b| **b != 0).copied().collect())
}
pub fn reverse(i: &[u8], a: &Args) -> Out {
    Ok(match a.s(0) {
        "Character" => text(i).chars().rev().collect::<String>().into(),
        "Line" => text(i).lines().rev().collect::<Vec<_>>().join("\n").into(),
        _ => i.iter().rev().copied().collect(),
    })
}

// ── Juegos de caracteres ──

const LABELS: &[(&str, &str)] = &[
    ("Windows-1250", "windows-1250"),
    ("Windows-1251", "windows-1251"),
    ("Windows-1252", "windows-1252"),
    ("Windows-1253", "windows-1253"),
    ("Windows-1254", "windows-1254"),
    ("Windows-1255", "windows-1255"),
    ("Windows-1256", "windows-1256"),
    ("Windows-1257", "windows-1257"),
    ("Windows-1258", "windows-1258"),
    ("ISO-8859-2", "iso-8859-2"),
    ("ISO-8859-5", "iso-8859-5"),
    ("ISO-8859-7", "iso-8859-7"),
    ("ISO-8859-15", "iso-8859-15"),
    ("KOI8-R", "koi8-r"),
    ("KOI8-U", "koi8-u"),
    ("IBM866", "ibm866"),
    ("Macintosh", "macintosh"),
    ("Shift_JIS", "shift_jis"),
    ("EUC-JP", "euc-jp"),
    ("ISO-2022-JP", "iso-2022-jp"),
    ("EUC-KR", "euc-kr"),
    ("GBK", "gbk"),
    ("GB18030", "gb18030"),
    ("Big5", "big5"),
];
pub const CHARSETS: &[&str] = &[
    "UTF-8 (65001)",
    "UTF-7 (65000)",
    "UTF-16LE (1200)",
    "UTF-16BE (1201)",
    "UTF-32LE (12000)",
    "UTF-32BE (12001)",
    "ISO-8859-1",
    "IBM EBCDIC International (500)",
    "IBM EBCDIC US-Canada (37)",
    "Windows-1250",
    "Windows-1251",
    "Windows-1252",
    "Windows-1253",
    "Windows-1254",
    "Windows-1255",
    "Windows-1256",
    "Windows-1257",
    "Windows-1258",
    "ISO-8859-2",
    "ISO-8859-5",
    "ISO-8859-7",
    "ISO-8859-15",
    "KOI8-R",
    "KOI8-U",
    "IBM866",
    "Macintosh",
    "Shift_JIS",
    "EUC-JP",
    "ISO-2022-JP",
    "EUC-KR",
    "GBK",
    "GB18030",
    "Big5",
];
/// Tablas EBCDIC 500 y 37, en ese orden: el carácter Latin-1 de cada byte.
static EBCDIC: &[u8; 512] = include_bytes!("../../assets/ebcdic.bin");
fn encoding(name: &str) -> Option<&'static encoding_rs::Encoding> {
    LABELS.iter().find(|l| l.0 == name).and_then(|l| encoding_rs::Encoding::for_label(l.1.as_bytes()))
}
fn charset_encode(s: &str, name: &str) -> Out {
    Ok(match name.split(' ').next().unwrap_or("") {
        "UTF-8" => s.into(),
        "UTF-16LE" => s.encode_utf16().flat_map(u16::to_le_bytes).collect(),
        "UTF-16BE" => s.encode_utf16().flat_map(u16::to_be_bytes).collect(),
        "UTF-32LE" => s.chars().flat_map(|c| (c as u32).to_le_bytes()).collect(),
        "UTF-32BE" => s.chars().flat_map(|c| (c as u32).to_be_bytes()).collect(),
        "UTF-7" => {
            let direct = |c: &char| c.is_ascii_alphanumeric() || " \t\r\n'(),-./:?".contains(*c);
            let c: Vec<char> = s.chars().collect();
            let mut out = String::new();
            for g in c.chunk_by(|a, b| direct(a) == direct(b)) {
                let t: String = g.iter().collect();
                if direct(&g[0]) {
                    out += &t;
                } else if t == "+" {
                    out += "+-";
                } else {
                    let b: Vec<u8> = t.encode_utf16().flat_map(u16::to_be_bytes).collect();
                    out += &format!("+{}-", base64_encode(&b, "A-Za-z0-9+/"));
                }
            }
            out.into()
        }
        "ISO-8859-1" => s.chars().map(|c| u8::try_from(c as u32).unwrap_or(b'?')).collect(),
        "IBM" => {
            let t = &EBCDIC[if name.contains("500") { 0 } else { 256 }..][..256];
            s.chars().map(|c| t.iter().position(|b| *b as u32 == c as u32).unwrap_or(0x6f) as u8).collect()
        }
        _ => encoding(name).ok_or("Juego de caracteres desconocido")?.encode(s).0.into_owned(),
    })
}
fn charset_decode(b: &[u8], name: &str) -> Result<String, String> {
    let u16s = |f: fn([u8; 2]) -> u16| {
        String::from_utf16_lossy(&b.chunks_exact(2).map(|c| f([c[0], c[1]])).collect::<Vec<_>>())
    };
    let u32s = |f: fn([u8; 4]) -> u32| {
        b.chunks_exact(4).map(|c| char::from_u32(f([c[0], c[1], c[2], c[3]])).unwrap_or('\u{fffd}')).collect::<String>()
    };
    Ok(match name.split(' ').next().unwrap_or("") {
        "UTF-8" => String::from_utf8_lossy(b).into_owned(),
        "UTF-16LE" => u16s(u16::from_le_bytes),
        "UTF-16BE" => u16s(u16::from_be_bytes),
        "UTF-32LE" => u32s(u32::from_le_bytes),
        "UTF-32BE" => u32s(u32::from_be_bytes),
        "UTF-7" => {
            let f = |c: &Captures| {
                if c[1].is_empty() {
                    return "+".to_string();
                }
                let b = base64_decode(&c[1], "A-Za-z0-9+/", true).unwrap_or_default();
                let u: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
                String::from_utf16_lossy(&u)
            };
            re(r"\+([A-Za-z0-9+/]*)-?").replace_all(&text(b), f).into_owned()
        }
        "ISO-8859-1" => b.iter().map(|b| *b as char).collect(),
        "IBM" => {
            let t = &EBCDIC[if name.contains("500") { 0 } else { 256 }..][..256];
            b.iter().map(|b| t[*b as usize] as char).collect()
        }
        _ => {
            let e = encoding(name).ok_or("Juego de caracteres desconocido")?;
            e.decode_without_bom_handling(b).0.into_owned()
        }
    })
}
pub fn encode_text(i: &[u8], a: &Args) -> Out {
    charset_encode(&text(i), a.s(0))
}
pub fn decode_text(i: &[u8], a: &Args) -> Out {
    Ok(charset_decode(i, a.s(0))?.into())
}
pub fn text_encoding_brute_force(i: &[u8], a: &Args) -> Out {
    let mut s = String::new();
    for c in CHARSETS {
        let v = if a.s(0) == "Encode" { text(&charset_encode(&text(i), c)?) } else { charset_decode(i, c)? };
        s += &format!("{c}: {}\n", v.replace(['\n', '\r', '\0'], " "));
    }
    Ok(s.trim_end().into())
}

// ── Bech32 (BIP 173 y 350) ──

const BECH: &str = "qpzry9x8gf2tvdw0s3jn54khce6mua7l";
fn polymod(v: impl Iterator<Item = u32>) -> u32 {
    v.fold(1, |c, v| {
        let g = [0x3b6a57b2, 0x26508e6d, 0x1ea119fa, 0x3d4233dd, 0x2a1462b3];
        let mut x = (c & 0x1ffffff) << 5 ^ v;
        for (n, g) in g.iter().enumerate() {
            x ^= if c >> 25 >> n & 1 == 1 { *g } else { 0 };
        }
        x
    })
}
fn hrp_values(h: &str) -> impl Iterator<Item = u32> + '_ {
    h.bytes().map(|b| b as u32 >> 5).chain([0]).chain(h.bytes().map(|b| b as u32 & 31))
}
pub fn to_bech32(i: &[u8], a: &Args) -> Out {
    let hrp = a.s(0).to_lowercase();
    if hrp.is_empty() || !hrp.bytes().all(|b| (33..=126).contains(&b)) {
        return err("El prefijo (HRP) no es válido");
    }
    let data = to_bytes(i, a.s(2))?;
    let segwit = a.s(3).contains("SegWit");
    let mut five = Vec::new();
    let mut m = a.s(1) == "Bech32m";
    if segwit {
        let v = a.n(4);
        if !(0..=16).contains(&v) {
            return err("La versión debe estar entre 0 y 16");
        }
        if !(2..=40).contains(&data.len()) || (v == 0 && !matches!(data.len(), 20 | 32)) {
            return err("La longitud del programa SegWit no es válida");
        }
        m = v > 0;
        five.push(v as u32);
    }
    five.extend(unpack_bits(&data, 5));
    let k = if m { 0x2bc830a3 } else { 1 };
    let sum = polymod(hrp_values(&hrp).chain(five.iter().copied()).chain([0; 6])) ^ k;
    five.extend((0..6).map(|n| sum >> (5 * (5 - n)) & 31));
    let out = format!("{hrp}1{}", five.iter().map(|d| BECH.as_bytes()[*d as usize] as char).collect::<String>());
    if out.len() > 90 && segwit {
        return err("El resultado supera los 90 caracteres");
    }
    Ok(out.into())
}
pub fn from_bech32(i: &[u8], a: &Args) -> Out {
    let s = text(i);
    let s = s.trim();
    if s.is_empty() {
        return Ok(vec![]);
    }
    if s.to_lowercase() != s && s.to_uppercase() != s {
        return err("No se pueden mezclar mayúsculas y minúsculas");
    }
    let s = s.to_lowercase();
    let (hrp, d) = s.rsplit_once('1').filter(|(h, d)| !h.is_empty() && d.len() >= 6).ok_or("No es Bech32")?;
    if !hrp.bytes().all(|b| (33..=126).contains(&b)) {
        return err("El prefijo (HRP) no es válido");
    }
    let d = digits(d, &BECH.chars().collect::<Vec<_>>(), false)?;
    let kind = match polymod(hrp_values(hrp).chain(d.iter().copied())) {
        1 => "Bech32",
        0x2bc830a3 => "Bech32m",
        _ => return err("La suma de verificación no coincide"),
    };
    if a.s(0).starts_with("Bech32") && a.s(0) != kind {
        return err(format!("La suma corresponde a {kind}"));
    }
    let d = &d[..d.len() - 6];
    // Una dirección SegWit lleva la versión en el primer grupo de 5 bits.
    let exact = |b: &[u32]| {
        let extra = b.len() * 5 % 8;
        extra < 5 && b.last().is_none_or(|l| l & ((1 << extra) - 1) == 0)
    };
    let segwit = matches!(hrp, "bc" | "tb" | "ltc" | "tltc" | "bcrt")
        && d.first().is_some_and(|v| *v <= 16 && (*v == 0) == (kind == "Bech32"))
        && exact(&d[1..])
        && match (d.len() - 1) * 5 / 8 {
            20 | 32 => true,
            n => (2..=40).contains(&n) && d[0] > 0,
        };
    let body = if segwit { &d[1..] } else { d };
    if !exact(body) {
        return err("El relleno no es válido");
    }
    let bytes = pack_bits(body, 5);
    let full = if segwit { [vec![d[0] as u8], bytes.clone()].concat() } else { bytes.clone() };
    Ok(match a.s(1) {
        "Raw" => full,
        "Bitcoin scriptPubKey" if segwit => {
            let op = if d[0] == 0 { 0 } else { 0x50 + d[0] as u8 };
            hex(&[vec![op, bytes.len() as u8], bytes].concat(), "").into()
        }
        "HRP: Hex" => format!("{hrp}: {}", hex(&full, "")).into(),
        "JSON" => {
            let v = serde_json::json!({"hrp": hrp, "encoding": kind, "data": hex(&full, "")});
            serde_json::to_vec_pretty(&v).unwrap()
        }
        _ => hex(&full, "").into(),
    })
}
