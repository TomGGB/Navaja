//! Formatos estructurados: JSON y derivados, serialización binaria, fechas, direcciones y marcado.
use super::*;
use regex::{Captures, Regex};
use serde_json::{Map, Value, json};

fn re(s: &str) -> Regex {
    Regex::new(s).expect("expresión válida")
}
/// Los números sin decimales se muestran como enteros.
fn number(f: f64) -> Value {
    if f.fract() == 0.0 && f.abs() < 9e15 { json!(f as i64) } else { json!(f) }
}

/// Lectura secuencial de datos binarios.
struct Reader<'a> {
    d: &'a [u8],
    at: usize,
    depth: usize,
}
impl<'a> Reader<'a> {
    fn new(d: &'a [u8]) -> Self {
        Reader { d, at: 0, depth: 0 }
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self.at.checked_add(n).filter(|e| *e <= self.d.len());
        let b =
            &self.d[self.at..end.ok_or(format!("Los datos terminan antes de tiempo (posición {})", self.d.len()))?];
        self.at += n;
        Ok(b)
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn be(&mut self, n: usize) -> Result<u64, String> {
        Ok(self.take(n)?.iter().fold(0, |a, b| a << 8 | *b as u64))
    }
    fn le(&mut self, n: usize) -> Result<u64, String> {
        Ok(self.take(n)?.iter().rev().fold(0, |a, b| a << 8 | *b as u64))
    }
    fn str(&mut self, n: usize) -> Result<String, String> {
        Ok(text(self.take(n)?))
    }
    fn f64(&mut self) -> Result<Value, String> {
        Ok(number(f64::from_bits(self.be(8)?)))
    }
    fn end(&self) -> bool {
        self.at >= self.d.len()
    }
    /// Impide agotar la pila con datos anidados a propósito.
    fn nested<T>(&mut self, f: impl FnOnce(&mut Self) -> Result<T, String>) -> Result<T, String> {
        self.depth += 1;
        if self.depth > 100 {
            return err("Hay demasiados niveles anidados");
        }
        let r = f(self);
        self.depth -= 1;
        r
    }
    fn varint(&mut self) -> Result<u64, String> {
        let mut v = 0u64;
        for n in 0..10 {
            let b = self.u8()?;
            v |= (b as u64 & 0x7f) << (7 * n);
            if b < 128 {
                return Ok(v);
            }
        }
        err("El número VarInt es demasiado largo")
    }
}
fn bytes_value(b: &[u8]) -> Value {
    std::str::from_utf8(b).map_or_else(|_| json!(hex(b, "")), |s| json!(s))
}
fn key(v: Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), str::to_string)
}

// ── CSV, YAML y tablas ──

fn csv(s: &str, a: &Args) -> Vec<Vec<String>> {
    let (cells, rows) = (data::unescape(a.s(0)), data::unescape(a.s(1)));
    let (mut out, mut row, mut cell, mut quoted) = (vec![], vec![], String::new(), false);
    let mut it = s.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = it.next() {
        if c == '"' {
            if quoted && it.peek() == Some(&'"') {
                cell.push('"');
                it.next();
            } else {
                quoted = !quoted;
            }
        } else if !quoted && cells.contains(c) {
            row.push(std::mem::take(&mut cell));
        } else if !quoted && rows.contains(c) {
            row.push(std::mem::take(&mut cell));
            out.push(std::mem::take(&mut row));
            if it.peek().is_some_and(|n| *n != c && rows.contains(*n)) {
                it.next();
            }
        } else {
            cell.push(c);
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        out.push(row);
    }
    out
}
pub fn csv_to_json(i: &[u8], a: &Args) -> Out {
    let rows = csv(&text(i), a);
    if a.s(2) != "Array of dictionaries" {
        return pretty(&json!(rows));
    }
    let Some((h, rows)) = rows.split_first() else { return Ok(b"[]".to_vec()) };
    let f = |r: &Vec<String>| h.iter().zip(r).map(|(k, v)| (k.clone(), json!(v))).collect::<Map<_, _>>();
    pretty(&json!(rows.iter().map(f).collect::<Vec<_>>()))
}
fn flatten(v: &Value, path: String, out: &mut Map<String, Value>) {
    let join = |k: &str| if path.is_empty() { k.to_string() } else { format!("{path}.{k}") };
    match v {
        Value::Object(m) if !m.is_empty() => m.iter().for_each(|(k, v)| flatten(v, join(k), out)),
        Value::Array(l) if !l.is_empty() => {
            l.iter().enumerate().for_each(|(n, v)| flatten(v, join(&n.to_string()), out))
        }
        v => {
            out.insert(path, v.clone());
        }
    }
}
pub fn json_to_csv(i: &[u8], a: &Args) -> Out {
    let (cd, rd) = (data::unescape(a.s(0)), data::unescape(a.s(1)));
    let v = json(i)?;
    let cell = |v: &Value| {
        let s = key(v.clone()).replace('"', "\"\"");
        if s.contains(&cd) || s.contains(&rd) || s.contains(['\n', '\r', '"']) { format!("\"{s}\"") } else { s }
    };
    let nested = |v: &Value| v.is_object() || v.is_array();
    let list = v.as_array().cloned().unwrap_or(vec![v.clone()]);
    let line = |r: Vec<String>| r.join(&cd) + &rd;
    let Some(first) = list.first() else { return Ok(vec![]) };
    if let Value::Array(_) = first
        && list.iter().all(|r| r.as_array().is_some_and(|r| !r.iter().any(nested)))
    {
        return Ok(list
            .iter()
            .map(|r| line(r.as_array().unwrap().iter().map(cell).collect()))
            .collect::<String>()
            .into());
    }
    let header = |m: &Map<String, Value>| m.keys().cloned().collect::<Vec<_>>();
    let flat = !list.iter().all(|r| r.as_object().is_some_and(|m| !m.values().any(nested)));
    let list: Vec<Map<String, Value>> = if flat {
        let mut m = Map::new();
        flatten(&v, String::new(), &mut m);
        vec![m]
    } else {
        list.iter().map(|r| r.as_object().unwrap().clone()).collect()
    };
    let h = header(&list[0]);
    let mut s = line(h.iter().map(|k| cell(&json!(k))).collect());
    for r in &list {
        s += &line(h.iter().map(|k| r.get(k).map_or("undefined".into(), cell)).collect());
    }
    Ok(s.into())
}
pub fn to_table(i: &[u8], a: &Args) -> Out {
    let rows = csv(&text(i), a);
    if a.s(3) == "HTML" {
        let esc = |s: &String| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
        let line = |r: &Vec<String>, t| {
            format!("  <tr>{}</tr>\n", r.iter().map(|c| format!("<{t}>{}</{t}>", esc(c))).collect::<String>())
        };
        let body: String =
            rows.iter().enumerate().map(|(n, r)| line(r, if n == 0 && a.b(2) { "th" } else { "td" })).collect();
        return Ok(format!("<table>\n{body}</table>").into());
    }
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    let wide = |c: usize| rows.iter().filter_map(|r| r.get(c)).map(|s| s.chars().count()).max().unwrap_or(0);
    let w: Vec<usize> = (0..cols).map(wide).collect();
    let line = |r: &Vec<String>| {
        let f = |(c, w): (usize, &usize)| format!(" {:<w$} |", r.get(c).map_or("", String::as_str), w = w);
        format!("|{}\n", w.iter().enumerate().map(f).collect::<String>())
    };
    let rule = |cross: &str| format!("{cross}{}\n", w.iter().map(|w| "-".repeat(w + 2) + cross).collect::<String>());
    let md = a.s(3) == "Markdown";
    let mut s = if md { String::new() } else { rule("+") };
    for (n, r) in rows.iter().enumerate() {
        s += &line(r);
        if n == 0 && (md || a.b(2)) {
            s += &if md { line(&w.iter().map(|w| "-".repeat(*w)).collect()) } else { rule("+") };
        }
    }
    Ok(if md { s } else { s + &rule("+") }.into())
}
pub fn yaml_to_json(i: &[u8], _: &Args) -> Out {
    pretty(&serde_yaml_ng::from_slice::<Value>(i).map_err(|e| format!("El YAML no es válido: {e}"))?)
}
pub fn json_to_yaml(i: &[u8], _: &Args) -> Out {
    serde_yaml_ng::to_string(&json(i)?).map(Into::into).map_err(|e| e.to_string())
}

// ── MessagePack y CBOR ──

fn head(out: &mut Vec<u8>, n: usize, small: Option<(u8, usize)>, wide: [u8; 3]) {
    match (small, n) {
        (Some((base, max)), n) if n <= max => out.push(base | n as u8),
        (_, n) if n < 256 && wide[0] > 0 => out.extend([wide[0], n as u8]),
        (_, n) if n < 65536 => {
            out.push(wide[1]);
            out.extend((n as u16).to_be_bytes());
        }
        _ => {
            out.push(wide[2]);
            out.extend((n as u32).to_be_bytes());
        }
    }
}
fn msgpack(v: &Value, out: &mut Vec<u8>) {
    match v {
        Value::Null => out.push(0xc0),
        Value::Bool(b) => out.push(0xc2 + *b as u8),
        Value::Number(n) => match (n.as_i64(), n.as_f64()) {
            (Some(n @ 0..=127), _) => out.push(n as u8),
            (Some(n @ -32..0), _) => out.push(n as u8),
            (Some(n), _) if (0..1 << 32).contains(&n) => head(out, n as usize, None, [0xcc, 0xcd, 0xce]),
            (Some(n), _) if (-128..0).contains(&n) => out.extend([0xd0, n as u8]),
            (Some(n), _) if (-32768..0).contains(&n) => {
                out.extend([vec![0xd1], (n as i16).to_be_bytes().to_vec()].concat())
            }
            (Some(n), _) => out.extend([vec![0xd3], n.to_be_bytes().to_vec()].concat()),
            (_, f) => out.extend([vec![0xcb], f.unwrap_or(0.0).to_be_bytes().to_vec()].concat()),
        },
        Value::String(s) => {
            head(out, s.len(), Some((0xa0, 31)), [0xd9, 0xda, 0xdb]);
            out.extend(s.bytes());
        }
        Value::Array(l) => {
            head(out, l.len(), Some((0x90, 15)), [0, 0xdc, 0xdd]);
            l.iter().for_each(|v| msgpack(v, out));
        }
        Value::Object(m) => {
            head(out, m.len(), Some((0x80, 15)), [0, 0xde, 0xdf]);
            for (k, v) in m {
                msgpack(&json!(k), out);
                msgpack(v, out);
            }
        }
    }
}
pub fn to_messagepack(i: &[u8], _: &Args) -> Out {
    let mut out = Vec::new();
    if !i.is_empty() {
        msgpack(&json(i)?, &mut out);
    }
    Ok(out)
}
fn list(r: &mut Reader, n: usize, f: fn(&mut Reader) -> Result<Value, String>) -> Result<Value, String> {
    r.nested(|r| (0..n).map(|_| f(r)).collect::<Result<Vec<_>, _>>().map(Value::Array))
}
fn map(r: &mut Reader, n: usize, f: fn(&mut Reader) -> Result<Value, String>) -> Result<Value, String> {
    r.nested(|r| (0..n).map(|_| Ok((key(f(r)?), f(r)?))).collect::<Result<Map<_, _>, String>>().map(Value::Object))
}
fn unmsgpack(r: &mut Reader) -> Result<Value, String> {
    let t = r.u8()?;
    let sign = |v: u64, n: usize| ((v << (64 - 8 * n)) as i64) >> (64 - 8 * n);
    Ok(match t {
        0..=0x7f => json!(t),
        0x80..=0x8f => map(r, t as usize & 15, unmsgpack)?,
        0x90..=0x9f => list(r, t as usize & 15, unmsgpack)?,
        0xa0..=0xbf => json!(r.str(t as usize & 31)?),
        0xc0 => Value::Null,
        0xc2 | 0xc3 => json!(t == 0xc3),
        0xc4..=0xc6 => {
            let n = r.be(1 << (t - 0xc4))? as usize;
            json!(hex(r.take(n)?, ""))
        }
        0xca => number(f32::from_bits(r.be(4)? as u32) as f64),
        0xcb => r.f64()?,
        0xcc..=0xcf => json!(r.be(1 << (t - 0xcc))?),
        0xd0..=0xd3 => {
            let n = 1 << (t - 0xd0);
            json!(sign(r.be(n)?, n))
        }
        0xc7..=0xc9 | 0xd4..=0xd8 => {
            let n = if t < 0xd0 { r.be(1 << (t - 0xc7))? as usize } else { 1 << (t - 0xd4) };
            json!({"type": r.u8()? as i8, "data": hex(r.take(n)?, "")})
        }
        0xd9..=0xdb => {
            let n = r.be(1 << (t - 0xd9))? as usize;
            json!(r.str(n)?)
        }
        0xdc | 0xdd => {
            let n = r.be(2 << (t - 0xdc))? as usize;
            list(r, n, unmsgpack)?
        }
        0xde | 0xdf => {
            let n = r.be(2 << (t - 0xde))? as usize;
            map(r, n, unmsgpack)?
        }
        0xe0..=0xff => json!(t as i8),
        _ => return err(format!("Tipo desconocido: 0x{t:02x}")),
    })
}
fn whole(i: &[u8], f: fn(&mut Reader) -> Result<Value, String>) -> Out {
    if i.is_empty() {
        return Ok(vec![]);
    }
    let mut r = Reader::new(i);
    let v = f(&mut r)?;
    if !r.end() {
        return err(format!("Sobran {} bytes al final", i.len() - r.at));
    }
    pretty(&v)
}
pub fn from_messagepack(i: &[u8], _: &Args) -> Out {
    whole(i, unmsgpack)
}
fn cbor_head(out: &mut Vec<u8>, major: u8, n: u64) {
    let m = major << 5;
    match n {
        0..24 => out.push(m | n as u8),
        24..256 => out.extend([m | 24, n as u8]),
        256..65536 => out.extend([&[m | 25][..], &(n as u16).to_be_bytes()].concat()),
        65536..0x1_0000_0000 => out.extend([&[m | 26][..], &(n as u32).to_be_bytes()].concat()),
        _ => out.extend([&[m | 27][..], &n.to_be_bytes()].concat()),
    }
}
fn cbor(v: &Value, out: &mut Vec<u8>) {
    match v {
        Value::Null => out.push(0xf6),
        Value::Bool(b) => out.push(0xf4 + *b as u8),
        Value::Number(n) => match (n.as_u64(), n.as_i64()) {
            (Some(n), _) => cbor_head(out, 0, n),
            (_, Some(n)) => cbor_head(out, 1, !n as u64),
            _ => {
                let f = n.as_f64().unwrap_or(0.0);
                match (half(f), f as f32 as f64 == f) {
                    (Some(h), _) => out.extend([&[0xf9][..], &h.to_be_bytes()].concat()),
                    (_, true) => out.extend([&[0xfa][..], &(f as f32).to_be_bytes()].concat()),
                    _ => out.extend([&[0xfb][..], &f.to_be_bytes()].concat()),
                }
            }
        },
        Value::String(s) => {
            cbor_head(out, 3, s.len() as u64);
            out.extend(s.bytes());
        }
        Value::Array(l) => {
            cbor_head(out, 4, l.len() as u64);
            l.iter().for_each(|v| cbor(v, out));
        }
        Value::Object(m) => {
            cbor_head(out, 5, m.len() as u64);
            // Orden canónico: primero las claves más cortas.
            let mut p: Vec<_> = m.iter().collect();
            p.sort_by_key(|(k, _)| (k.len(), *k));
            for (k, v) in p {
                cbor(&json!(k), out);
                cbor(v, out);
            }
        }
    }
}
fn from_half(h: u16) -> f64 {
    let (s, e, m) = (if h >> 15 == 1 { -1.0 } else { 1.0 }, (h >> 10 & 31) as i32, (h & 1023) as f64);
    s * match e {
        0 => m * 2f64.powi(-24),
        31 if m == 0.0 => f64::INFINITY,
        31 => f64::NAN,
        _ => (1.0 + m / 1024.0) * 2f64.powi(e - 15),
    }
}
/// Media precisión, solo si el valor cabe sin pérdida.
fn half(f: f64) -> Option<u16> {
    let b = (f as f32).to_bits();
    let e = (b >> 23 & 255) as i32 - 112;
    let h = (b >> 16 & 0x8000) as u16 | (e.clamp(0, 31) as u16) << 10 | (b >> 13 & 1023) as u16;
    (from_half(h) == f).then_some(h)
}
fn uncbor(r: &mut Reader) -> Result<Value, String> {
    let t = r.u8()?;
    let (major, info) = (t >> 5, t & 31);
    let n = match info {
        0..24 => info as u64,
        24..28 => r.be(1 << (info - 24))?,
        31 if (2..=5).contains(&major) => u64::MAX,
        _ => return err(format!("Cabecera desconocida: 0x{t:02x}")),
    };
    // Longitud indefinida: los elementos siguen hasta el byte 0xff.
    let more = |r: &mut Reader, k: usize| match n {
        u64::MAX if r.d.get(r.at) == Some(&0xff) => {
            r.at += 1;
            false
        }
        u64::MAX => true,
        n => (k as u64) < n,
    };
    Ok(match major {
        0 => json!(n),
        1 => i64::try_from(n).map_or(json!(-1.0 - n as f64), |n| json!(-1 - n)),
        2 | 3 if n == u64::MAX => r.nested(|r| {
            let mut s = String::new();
            while more(r, 0) {
                s += &key(uncbor(r)?);
            }
            Ok(json!(s))
        })?,
        2 => json!(hex(r.take(n as usize)?, "")),
        3 => json!(r.str(n as usize)?),
        4 => r.nested(|r| {
            let mut l = vec![];
            while more(r, l.len()) {
                l.push(uncbor(r)?);
            }
            Ok(json!(l))
        })?,
        5 => r.nested(|r| {
            let (mut m, mut k) = (Map::new(), 0);
            while more(r, k) {
                m.insert(key(uncbor(r)?), uncbor(r)?);
                k += 1;
            }
            Ok(json!(m))
        })?,
        6 => r.nested(uncbor)?,
        _ => match info {
            20 | 21 => json!(info == 21),
            22 | 23 => Value::Null,
            25 => number(from_half(n as u16)),
            26 => number(f32::from_bits(n as u32) as f64),
            27 => number(f64::from_bits(n)),
            _ => json!(n),
        },
    })
}
pub fn cbor_encode(i: &[u8], _: &Args) -> Out {
    let mut out = vec![];
    cbor(&json(i)?, &mut out);
    Ok(out)
}
pub fn cbor_decode(i: &[u8], _: &Args) -> Out {
    whole(i, uncbor)
}

// ── BSON ──

fn bson_doc(items: &mut dyn Iterator<Item = (String, &Value)>) -> Out {
    let mut d = Vec::new();
    for (k, v) in items {
        let (t, body) = match v {
            Value::Null => (10, vec![]),
            Value::Bool(b) => (8, vec![*b as u8]),
            Value::Number(n) => match n.as_i64() {
                Some(n) if i32::try_from(n).is_ok() => (16, (n as i32).to_le_bytes().to_vec()),
                Some(n) => (18, n.to_le_bytes().to_vec()),
                None => (1, n.as_f64().unwrap_or(0.0).to_le_bytes().to_vec()),
            },
            Value::String(s) => (2, [&(s.len() as u32 + 1).to_le_bytes(), s.as_bytes(), &[0]].concat()),
            Value::Array(l) => (4, bson_doc(&mut l.iter().enumerate().map(|(n, v)| (n.to_string(), v)))?),
            Value::Object(m) => (3, bson_doc(&mut m.iter().map(|(k, v)| (k.clone(), v)))?),
        };
        if k.contains('\0') {
            return err("Las claves no pueden contener bytes nulos");
        }
        d.push(t);
        d.extend(k.bytes().chain([0]));
        d.extend(body);
    }
    Ok([&(d.len() as u32 + 5).to_le_bytes(), &d[..], &[0]].concat())
}
pub fn bson_serialise(i: &[u8], _: &Args) -> Out {
    if i.is_empty() {
        return Ok(vec![]);
    }
    let v = json(i)?;
    bson_doc(&mut v.as_object().ok_or("BSON necesita un objeto JSON")?.iter().map(|(k, v)| (k.clone(), v)))
}
fn unbson(r: &mut Reader, array: bool) -> Result<Value, String> {
    let end = r.at + r.le(4)? as usize;
    let mut m = Map::new();
    loop {
        let t = r.u8()?;
        if t == 0 {
            break;
        }
        let n = r.d[r.at..].iter().position(|b| *b == 0).ok_or("Falta el final de una clave")?;
        let k = r.str(n)?;
        r.at += 1;
        let v = match t {
            1 => number(f64::from_bits(r.le(8)?)),
            2 | 13 | 14 => {
                let n = (r.le(4)? as usize).checked_sub(1).ok_or("Texto con longitud no válida")?;
                let s = r.str(n)?;
                r.at += 1;
                json!(s)
            }
            3 | 4 => r.nested(|r| unbson(r, t == 4))?,
            5 => {
                let n = r.le(4)? as usize;
                r.u8()?;
                json!(data::base64_encode(r.take(n)?, data::B64))
            }
            6 | 10 => Value::Null,
            7 => json!(hex(r.take(12)?, "")),
            8 => json!(r.u8()? != 0),
            9 => json!(iso(r.le(8)? as i64)),
            16 => json!(r.le(4)? as i32),
            17 | 18 => json!(r.le(8)? as i64),
            _ => return err(format!("Tipo BSON no admitido: 0x{t:02x}")),
        };
        m.insert(k, v);
    }
    if r.at != end {
        return err("La longitud del documento BSON no coincide");
    }
    Ok(if array { Value::Array(m.into_iter().map(|(_, v)| v).collect()) } else { Value::Object(m) })
}
pub fn bson_deserialise(i: &[u8], _: &Args) -> Out {
    if i.is_empty() {
        return Ok(vec![]);
    }
    serde_json::to_vec_pretty(&unbson(&mut Reader::new(i), false)?).map_err(|e| e.to_string())
}

// ── Rison ──

fn rison_id(s: &str) -> bool {
    let bad = |c: char| " '!:(),*@$".contains(c);
    !s.is_empty() && !s.contains(bad) && !s.starts_with(|c: char| c == '-' || c.is_ascii_digit())
}
fn rison(v: &Value) -> String {
    match v {
        Value::Null => "!n".into(),
        Value::Bool(b) => if *b { "!t" } else { "!f" }.into(),
        Value::Number(n) => n.to_string().replace('+', ""),
        Value::String(s) if rison_id(s) => s.clone(),
        Value::String(s) => format!("'{}'", s.replace('!', "!!").replace('\'', "!'")),
        Value::Array(l) => format!("!({})", l.iter().map(rison).collect::<Vec<_>>().join(",")),
        Value::Object(m) => format!("({})", rison_pairs(m)),
    }
}
fn rison_pairs(m: &Map<String, Value>) -> String {
    let mut p: Vec<_> = m.iter().collect();
    p.sort_by_key(|p| p.0);
    p.iter().map(|(k, v)| format!("{}:{}", rison(&json!(k)), rison(v))).collect::<Vec<_>>().join(",")
}
pub fn rison_encode(i: &[u8], a: &Args) -> Out {
    let v = json(i)?;
    Ok(match a.s(0) {
        "Encode Object" => rison_pairs(v.as_object().ok_or("La entrada debe ser un objeto JSON")?),
        "Encode Array" => {
            v.as_array().ok_or("La entrada debe ser una lista JSON")?.iter().map(rison).collect::<Vec<_>>().join(",")
        }
        "Encode URI" => {
            let ok = |b: u8| b.is_ascii_alphanumeric() || b"-_.~!*'(),:@$/".contains(&b);
            let f = |b: u8| if ok(b) { (b as char).to_string() } else { format!("%{b:02X}") };
            rison(&v).bytes().map(f).collect::<String>().replace("%20", "+")
        }
        _ => rison(&v),
    }
    .into())
}
fn unrison(c: &mut std::iter::Peekable<std::vec::IntoIter<char>>, depth: usize) -> Result<Value, String> {
    let bad = || "El texto Rison no es válido".to_string();
    if depth > 100 {
        return err("Hay demasiados niveles anidados");
    }
    let items = |c: &mut std::iter::Peekable<std::vec::IntoIter<char>>, pairs: bool| {
        let (mut l, mut m) = (vec![], Map::new());
        if c.next_if_eq(&')').is_some() {
            return Ok(if pairs { json!(m) } else { json!(l) });
        }
        loop {
            let v = unrison(c, depth + 1)?;
            if pairs {
                c.next_if_eq(&':').ok_or_else(bad)?;
                m.insert(key(v), unrison(c, depth + 1)?);
            } else {
                l.push(v);
            }
            match c.next() {
                Some(',') => {}
                Some(')') => return Ok(if pairs { json!(m) } else { json!(l) }),
                _ => return Err(bad()),
            }
        }
    };
    match c.next().ok_or_else(bad)? {
        '(' => items(c, true),
        '!' => match c.next() {
            Some('t') => Ok(json!(true)),
            Some('f') => Ok(json!(false)),
            Some('n') => Ok(Value::Null),
            Some('(') => items(c, false),
            _ => Err(bad()),
        },
        '\'' => {
            let mut s = String::new();
            loop {
                match c.next().ok_or_else(bad)? {
                    '\'' => return Ok(json!(s)),
                    '!' => s.push(c.next().ok_or_else(bad)?),
                    x => s.push(x),
                }
            }
        }
        x if !" '!:(),*@$".contains(x) => {
            let mut s = x.to_string();
            while let Some(x) = c.next_if(|x| !" '!:(),*@$".contains(*x)) {
                s.push(x);
            }
            let num = s.starts_with(|c: char| c == '-' || c.is_ascii_digit());
            if num { serde_json::from_str(&s).map_err(|_| bad()) } else { Ok(json!(s)) }
        }
        _ => Err(bad()),
    }
}
pub fn rison_decode(i: &[u8], a: &Args) -> Out {
    let s = text(i);
    let s = match a.s(0) {
        "Decode Object" => format!("({})", s.trim()),
        "Decode Array" => format!("!({})", s.trim()),
        _ => s.trim().to_string(),
    };
    let mut c = s.chars().collect::<Vec<_>>().into_iter().peekable();
    let v = unrison(&mut c, 0)?;
    if c.next().is_some() {
        return err("Sobra texto al final");
    }
    pretty(&v)
}

// ── PHP ──

fn php(v: &Value) -> String {
    let pairs = |p: Vec<(String, &Value)>| {
        format!("a:{}:{{{}}}", p.len(), p.iter().map(|(k, v)| format!("{k}{}", php(v))).collect::<String>())
    };
    match v {
        Value::Null => "N;".into(),
        Value::Bool(b) => format!("b:{};", *b as u8),
        Value::Number(n) if n.is_f64() => format!("d:{n};"),
        Value::Number(n) => format!("i:{n};"),
        Value::String(s) => format!("s:{}:\"{s}\";", s.len()),
        Value::Array(l) => pairs(l.iter().enumerate().map(|(n, v)| (format!("i:{n};"), v)).collect()),
        Value::Object(m) => {
            // JavaScript, y por tanto CyberChef, recorre antes las claves numéricas.
            let mut p: Vec<_> = m.iter().collect();
            p.sort_by_key(|(k, _)| k.parse::<u32>().map_or(u64::MAX, |n| n as u64));
            pairs(p.into_iter().map(|(k, v)| (php(&json!(k)), v)).collect())
        }
    }
}
pub fn php_serialize(i: &[u8], _: &Args) -> Out {
    Ok(php(&json(i)?).into())
}
fn unphp(r: &mut Reader, strict: bool) -> Result<String, String> {
    let until = |r: &mut Reader, c: u8| {
        let n = r.d[r.at..].iter().position(|b| *b == c).ok_or("Los datos terminan antes de tiempo")?;
        let s = r.str(n)?;
        r.at += 1;
        Ok::<_, String>(s)
    };
    let expect = |r: &mut Reader, s: &str| {
        let at = r.at;
        if r.take(s.len())? == s.as_bytes() { Ok(()) } else { err(format!("Se esperaba «{s}» en la posición {at}")) }
    };
    let string = |r: &mut Reader| {
        let n = until(r, b':')?.parse().map_err(|_| "Longitud no válida")?;
        expect(r, "\"")?;
        let s = r.str(n)?;
        expect(r, "\"")?;
        Ok::<_, String>(if strict { json!(s).to_string() } else { format!("\"{s}\"") })
    };
    let kind = r.u8()?.to_ascii_lowercase();
    expect(r, if kind == b'n' { ";" } else { ":" })?;
    Ok(match kind {
        b'n' => "null".into(),
        b'i' | b'd' => until(r, b';')?,
        b'b' => (until(r, b';')?.trim() != "0").to_string(),
        b's' => {
            let s = string(r)?;
            expect(r, ";")?;
            s
        }
        b'a' | b'o' => {
            let class = if kind == b'o' { Some(string(r)?) } else { None };
            if class.is_some() {
                expect(r, ":")?;
            }
            let n: usize = until(r, b':')?.parse().map_err(|_| "Longitud no válida")?;
            expect(r, "{")?;
            let mut p: Vec<String> = class.map(|c| format!("\"__class\": {c}")).into_iter().collect();
            for _ in 0..n {
                let k = r.nested(|r| unphp(r, strict))?;
                let v = r.nested(|r| unphp(r, strict))?;
                let quote = strict && !k.starts_with('"');
                p.push(if quote { format!("\"{k}\": {v}") } else { format!("{k}: {v}") });
            }
            expect(r, "}")?;
            format!("{{{}}}", p.join(","))
        }
        k => return err(format!("Tipo PHP desconocido: {}", k as char)),
    })
}
pub fn php_deserialize(i: &[u8], a: &Args) -> Out {
    Ok(unphp(&mut Reader::new(i), a.b(0))?.into())
}

// ── Avro ──

struct Avro(std::collections::HashMap<String, Value>);
impl Avro {
    fn names(&mut self, s: &Value) {
        if let Some(n) = s["name"].as_str().filter(|_| matches!(s["type"].as_str(), Some("record" | "enum" | "fixed")))
        {
            self.0.insert(n.into(), s.clone());
            if let Some(ns) = s["namespace"].as_str() {
                self.0.insert(format!("{ns}.{n}"), s.clone());
            }
        }
        match s {
            Value::Array(l) => l.iter().for_each(|s| self.names(s)),
            Value::Object(_) => ["type", "items", "values", "fields"].iter().for_each(|k| self.names(&s[*k])),
            _ => {}
        }
    }
    fn long(r: &mut Reader) -> Result<i64, String> {
        let n = r.varint()?;
        Ok((n >> 1) as i64 ^ -((n & 1) as i64))
    }
    fn len(r: &mut Reader) -> Result<usize, String> {
        usize::try_from(Self::long(r)?).map_err(|_| "Longitud no válida".into())
    }
    fn blocks(r: &mut Reader, mut f: impl FnMut(&mut Reader) -> Result<(), String>) -> Result<(), String> {
        loop {
            let n = Self::long(r)?;
            if n == 0 {
                return Ok(());
            }
            if n < 0 {
                Self::long(r)?;
            }
            for _ in 0..n.unsigned_abs() {
                if r.end() {
                    return err("Los datos terminan antes de tiempo");
                }
                f(r)?;
            }
        }
    }
    fn read(&self, s: &Value, r: &mut Reader) -> Result<Value, String> {
        if let Value::Array(u) = s {
            let n = Self::len(r)?;
            let t = u.get(n).ok_or("Unión no válida")?;
            let v = r.nested(|r| self.read(t, r))?;
            // Como CyberChef: los valores de una unión van etiquetados con su tipo.
            let name = t["name"].as_str().or(t["type"].as_str()).or(t.as_str()).unwrap_or("");
            return Ok(if v.is_null() { v } else { json!({name: v}) });
        }
        let t = s.as_str().unwrap_or_else(|| s["type"].as_str().unwrap_or(""));
        Ok(match t {
            "null" => Value::Null,
            "boolean" => json!(r.u8()? != 0),
            "int" | "long" => json!(Self::long(r)?),
            "float" => number(f32::from_bits(r.le(4)? as u32) as f64),
            "double" => number(f64::from_bits(r.le(8)?)),
            "bytes" => {
                let n = Self::len(r)?;
                bytes_value(r.take(n)?)
            }
            "string" => {
                let n = Self::len(r)?;
                json!(r.str(n)?)
            }
            "fixed" => bytes_value(r.take(s["size"].as_u64().unwrap_or(0) as usize)?),
            "enum" => s["symbols"][Self::len(r)?].clone(),
            "array" => {
                let mut l = vec![];
                r.nested(|r| Self::blocks(r, |r| self.read(&s["items"], r).map(|v| l.push(v))))?;
                json!(l)
            }
            "map" => {
                let mut m = Map::new();
                r.nested(|r| {
                    Self::blocks(r, |r| {
                        let n = Self::len(r)?;
                        m.insert(r.str(n)?, self.read(&s["values"], r)?);
                        Ok(())
                    })
                })?;
                json!(m)
            }
            "record" => r.nested(|r| {
                let f = |f: &Value| Ok((f["name"].as_str().unwrap_or("").to_string(), self.read(&f["type"], r)?));
                s["fields"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(f)
                    .collect::<Result<Map<_, _>, String>>()
                    .map(Value::Object)
            })?,
            "" => r.nested(|r| self.read(&s["type"], r))?,
            n => {
                let d = self.0.get(n).ok_or(format!("Tipo Avro desconocido: {n}"))?;
                r.nested(|r| self.read(d, r))?
            }
        })
    }
}
pub fn avro_to_json(i: &[u8], a: &Args) -> Out {
    let mut r = Reader::new(i);
    if r.take(4)? != b"Obj\x01" {
        return err("No es un archivo Avro");
    }
    let mut meta = Map::new();
    Avro::blocks(&mut r, |r| {
        let n = Avro::len(r)?;
        let k = r.str(n)?;
        let n = Avro::len(r)?;
        meta.insert(k, json!(r.str(n)?));
        Ok(())
    })?;
    let schema = json(meta.get("avro.schema").and_then(Value::as_str).ok_or("Falta el esquema")?.as_bytes())?;
    let codec = meta.get("avro.codec").and_then(Value::as_str).unwrap_or("null").to_string();
    let mut names = Avro(Default::default());
    names.names(&schema);
    let sync = r.take(16)?;
    let mut out = vec![];
    while !r.end() {
        let (n, size) = (Avro::len(&mut r)?, Avro::len(&mut r)?);
        let raw = r.take(size)?;
        let d = match codec.as_str() {
            "null" => raw.to_vec(),
            "deflate" => pack::raw_inflate(raw, &Args(&[]))?,
            c => return err(format!("Compresión Avro no admitida: {c}")),
        };
        let mut b = Reader::new(&d);
        for _ in 0..n.min(1 << 20) {
            out.push(names.read(&schema, &mut b)?);
        }
        if r.take(16)? != sync {
            return err("El archivo Avro está dañado");
        }
    }
    if !a.b(0) {
        return Ok(out.iter().map(|v| format!("{v}\n")).collect::<String>().into());
    }
    pretty(&if out.len() == 1 { out.remove(0) } else { json!(out) })
}

// ── AMF ──

#[derive(Default)]
struct Amf {
    strings: Vec<String>,
    objects: Vec<Value>,
    traits: Vec<(bool, bool, Vec<String>)>,
}
impl Amf {
    fn zero(&mut self, r: &mut Reader) -> Result<Value, String> {
        let t = r.u8()?;
        let short = |r: &mut Reader| {
            let n = r.be(2)? as usize;
            r.str(n)
        };
        Ok(match t {
            0 => r.f64()?,
            1 => json!(r.u8()? != 0),
            2 => json!(short(r)?),
            3 | 8 | 16 => r.nested(|r| {
                let mut m = Map::new();
                if t == 8 {
                    r.take(4)?;
                } else if t == 16 {
                    m.insert("__class".into(), json!(short(r)?));
                }
                loop {
                    let k = short(r)?;
                    if k.is_empty() && r.d.get(r.at) == Some(&9) {
                        r.at += 1;
                        return Ok(json!(m));
                    }
                    m.insert(k, self.zero(r)?);
                }
            })?,
            5 | 6 | 13 => Value::Null,
            7 => json!({"__ref": r.be(2)?}),
            10 => r.nested(|r| {
                let n = r.be(4)?;
                (0..n).map(|_| self.zero(r)).collect::<Result<Vec<_>, _>>().map(Value::Array)
            })?,
            11 => {
                let ms = f64::from_bits(r.be(8)?);
                r.take(2)?;
                json!(iso(ms as i64))
            }
            12 | 15 => {
                let n = r.be(4)? as usize;
                json!(r.str(n)?)
            }
            17 => self.three(r)?,
            _ => return err(format!("Tipo AMF0 desconocido: {t}")),
        })
    }
    fn u29(r: &mut Reader) -> Result<usize, String> {
        let mut v = 0;
        for n in 0..4 {
            let b = r.u8()? as usize;
            if n == 3 {
                return Ok(v << 8 | b);
            }
            v = v << 7 | b & 127;
            if b < 128 {
                break;
            }
        }
        Ok(v)
    }
    fn text(&mut self, r: &mut Reader) -> Result<String, String> {
        let n = Self::u29(r)?;
        if n & 1 == 0 {
            return self.strings.get(n >> 1).cloned().ok_or("Referencia AMF3 no válida".into());
        }
        let s = r.str(n >> 1)?;
        if !s.is_empty() {
            self.strings.push(s.clone());
        }
        Ok(s)
    }
    fn three(&mut self, r: &mut Reader) -> Result<Value, String> {
        let t = r.u8()?;
        if (7..=12).contains(&t) {
            let n = Self::u29(r)?;
            if n & 1 == 0 {
                return self.objects.get(n >> 1).cloned().ok_or("Referencia AMF3 no válida".into());
            }
            let at = self.objects.len();
            self.objects.push(Value::Null);
            let v = r.nested(|r| self.complex(t, n >> 1, r))?;
            self.objects[at] = v.clone();
            return Ok(v);
        }
        Ok(match t {
            0 | 1 => Value::Null,
            2 | 3 => json!(t == 3),
            4 => json!(((Self::u29(r)? as i32) << 3) >> 3),
            5 => r.f64()?,
            6 => json!(self.text(r)?),
            _ => return err(format!("Tipo AMF3 desconocido: {t}")),
        })
    }
    fn complex(&mut self, t: u8, n: usize, r: &mut Reader) -> Result<Value, String> {
        let mut m = Map::new();
        match t {
            7 | 11 => return Ok(json!(r.str(n)?)),
            8 => return Ok(json!(iso(f64::from_bits(r.be(8)?) as i64))),
            12 => return Ok(json!(hex(r.take(n)?, ""))),
            9 => {
                loop {
                    let k = self.text(r)?;
                    if k.is_empty() {
                        break;
                    }
                    m.insert(k, self.three(r)?);
                }
                let l = (0..n).map(|_| self.three(r)).collect::<Result<Vec<_>, _>>()?;
                if m.is_empty() {
                    return Ok(json!(l));
                }
                l.into_iter().enumerate().for_each(|(n, v)| {
                    m.insert(n.to_string(), v);
                });
            }
            _ => {
                let (ext, dynamic, names) = if n & 1 == 0 {
                    self.traits.get(n >> 1).cloned().ok_or("Referencia AMF3 no válida")?
                } else {
                    let class = self.text(r)?;
                    if !class.is_empty() {
                        m.insert("__class".into(), json!(class));
                    }
                    let names = (0..n >> 3).map(|_| self.text(r)).collect::<Result<Vec<_>, _>>()?;
                    self.traits.push((n >> 1 & 1 == 1, n >> 2 & 1 == 1, names));
                    self.traits.last().unwrap().clone()
                };
                if ext {
                    return self.three(r);
                }
                for k in names {
                    m.insert(k, self.three(r)?);
                }
                while let Some(k) = dynamic.then(|| self.text(r)).transpose()?.filter(|k| !k.is_empty()) {
                    m.insert(k, self.three(r)?);
                }
            }
        }
        Ok(json!(m))
    }
}
fn amf0(v: &Value, out: &mut Vec<u8>) {
    let short = |s: &str, out: &mut Vec<u8>| {
        out.extend((s.len() as u16).to_be_bytes());
        out.extend(s.bytes());
    };
    match v {
        Value::Null => out.push(5),
        Value::Bool(b) => out.extend([1, *b as u8]),
        Value::Number(n) => out.extend([&[0][..], &n.as_f64().unwrap_or(0.0).to_be_bytes()].concat()),
        Value::String(s) if s.len() < 65536 => {
            out.push(2);
            short(s, out);
        }
        Value::String(s) => out.extend([&[12][..], &(s.len() as u32).to_be_bytes(), s.as_bytes()].concat()),
        Value::Array(l) => {
            out.push(10);
            out.extend((l.len() as u32).to_be_bytes());
            l.iter().for_each(|v| amf0(v, out));
        }
        Value::Object(m) => {
            out.push(3);
            for (k, v) in m {
                short(k, out);
                amf0(v, out);
            }
            out.extend([0, 0, 9]);
        }
    }
}
fn amf3(v: &Value, out: &mut Vec<u8>) {
    fn u29(n: usize, out: &mut Vec<u8>) {
        let hi = |s: u32| (n >> s) as u8 | 128;
        match n {
            0..0x80 => out.push(n as u8),
            0x80..0x4000 => out.extend([hi(7), n as u8 & 127]),
            0x4000..0x20_0000 => out.extend([hi(14), hi(7), n as u8 & 127]),
            _ => out.extend([hi(22), hi(15), hi(8), n as u8]),
        }
    }
    fn txt(s: &str, out: &mut Vec<u8>) {
        u29(s.len() << 1 | 1, out);
        out.extend(s.bytes());
    }
    match v {
        Value::Null => out.push(1),
        Value::Bool(b) => out.push(2 + *b as u8),
        Value::Number(n) => match n.as_i64() {
            Some(n) if (-(1 << 28)..1 << 28).contains(&n) => {
                out.push(4);
                u29(n as usize & 0x1fff_ffff, out);
            }
            _ => out.extend([&[5][..], &n.as_f64().unwrap_or(0.0).to_be_bytes()].concat()),
        },
        Value::String(s) => {
            out.push(6);
            txt(s, out);
        }
        Value::Array(l) => {
            out.push(9);
            u29(l.len() << 1 | 1, out);
            out.push(1);
            l.iter().for_each(|v| amf3(v, out));
        }
        Value::Object(m) => {
            out.extend([10, 0x0b, 1]);
            for (k, v) in m {
                txt(k, out);
                amf3(v, out);
            }
            out.push(1);
        }
    }
}
pub fn amf_encode(i: &[u8], a: &Args) -> Out {
    let mut out = vec![];
    if a.s(0) == "AMF0" {
        amf0(&json(i)?, &mut out)
    } else {
        amf3(&json(i)?, &mut out)
    }
    Ok(out)
}
pub fn amf_decode(i: &[u8], a: &Args) -> Out {
    let (mut r, mut m) = (Reader::new(i), Amf::default());
    pretty(&if a.s(0) == "AMF0" { m.zero(&mut r)? } else { m.three(&mut r)? })
}

// ── Protobuf, VarInt y TLV ──

fn protobuf(d: &[u8], depth: usize) -> Result<Value, String> {
    if depth > 60 {
        return err("Hay demasiados niveles anidados");
    }
    let mut r = Reader::new(d);
    let mut m: std::collections::BTreeMap<u64, Vec<Value>> = Default::default();
    while !r.end() {
        let at = r.at;
        let t = r.varint()?;
        let v = match t & 7 {
            0 => json!(r.varint()?),
            1 => json!(r.le(8)?),
            2 => {
                let n = r.varint()? as usize;
                let b = r.take(n)?;
                // Un submensaje y un texto se codifican igual: se prueba primero como mensaje.
                protobuf(b, depth + 1).unwrap_or_else(|_| bytes_value(b))
            }
            5 => json!(r.le(4)?),
            t => return err(format!("Tipo desconocido 0x{t:x} en la posición {at}")),
        };
        m.entry(t >> 3).or_default().push(v);
    }
    let one = |mut v: Vec<Value>| if v.len() == 1 { v.remove(0) } else { json!(v) };
    Ok(Value::Object(m.into_iter().map(|(k, v)| (k.to_string(), one(v))).collect()))
}
pub fn protobuf_decode(i: &[u8], _: &Args) -> Out {
    pretty(&protobuf(i, 0)?)
}
pub fn varint_encode(i: &[u8], _: &Args) -> Out {
    let mut n: u128 = text(i).trim().parse().map_err(|_| "Escribe un número entero positivo")?;
    let mut out = vec![];
    while n > 127 {
        out.push(n as u8 | 128);
        n >>= 7;
    }
    out.push(n as u8);
    Ok(out)
}
pub fn varint_decode(i: &[u8], _: &Args) -> Out {
    let n = i.iter().take_while(|b| **b > 127).count() + 1;
    if n > i.len() || n > 18 {
        return err("El número VarInt está incompleto");
    }
    Ok(i[..n].iter().rev().fold(0u128, |a, b| a << 7 | *b as u128 & 127).to_string().into())
}
pub fn parse_tlv(i: &[u8], a: &Args) -> Out {
    let (k, l) = (a.n(0).clamp(0, 8) as usize, a.n(1).clamp(0, 8) as usize);
    if k + l == 0 {
        return err("El tipo o la longitud deben ocupar al menos un byte");
    }
    let (mut at, mut out) = (0, vec![]);
    let next = |at: &mut usize| {
        *at += 1;
        i.get(*at - 1).copied().unwrap_or(0) as usize
    };
    let slice = |at: &mut usize, n: usize| {
        let from = (*at).min(i.len());
        *at = at.saturating_add(n);
        i[from..(*at).min(i.len())].to_vec()
    };
    while at < i.len() {
        let mut m = Map::new();
        if k > 0 {
            m.insert("key".into(), json!(slice(&mut at, k)));
        }
        let n = if a.b(2) {
            match next(&mut at) {
                n if n < 128 => n,
                n => (0..(n & 127).min(8)).fold(0, |v, _| v << 8 | next(&mut at)),
            }
        } else {
            (0..l).fold(0, |v, b| v | next(&mut at) << (8 * b))
        };
        m.insert("length".into(), json!(n));
        m.insert("value".into(), json!(slice(&mut at, n)));
        out.push(m);
    }
    pretty(&json!(out))
}

// ── ASN.1, PEM y OID ──

fn oid(b: &[u8]) -> String {
    let (mut v, mut n) = (vec![], 0u64);
    for x in b {
        n = n << 7 | *x as u64 & 127;
        if *x < 128 {
            if v.is_empty() {
                let f = (n / 40).min(2);
                v.push(f);
                n -= f * 40;
            }
            v.push(n);
            n = 0;
        }
    }
    v.iter().map(u64::to_string).collect::<Vec<_>>().join(".")
}
fn asn1(r: &mut Reader, end: usize, level: usize, max: usize, out: &mut String) -> Result<(), String> {
    if level > 40 {
        return err("Hay demasiados niveles anidados");
    }
    while r.at < end {
        let t = r.u8()?;
        if t & 31 == 31 {
            while r.u8()? > 127 {}
        }
        let n = match r.u8()? {
            n if n < 128 => n as usize,
            n if n & 127 > 0 && n & 127 <= 4 => r.be(n as usize & 127)? as usize,
            _ => return err("Longitud ASN.1 no admitida"),
        };
        let start = r.at;
        let b = r.take(n)?;
        let short = |b: &[u8]| {
            if b.len() > max { format!("{}… ({} bytes)", hex(&b[..max], ""), b.len()) } else { hex(b, "") }
        };
        let (name, v) = match t {
            0x01 => ("BOOLEAN", if b == [0] { "FALSE" } else { "TRUE" }.into()),
            0x02 => ("INTEGER", short(b)),
            0x03 => ("BIT STRING", short(b)),
            0x04 => ("OCTET STRING", short(b)),
            0x05 => ("NULL", String::new()),
            0x06 => ("OBJECT IDENTIFIER", oid(b)),
            0x0a => ("ENUMERATED", short(b)),
            0x0c => ("UTF8String", text(b)),
            0x13 => ("PrintableString", text(b)),
            0x14 => ("TeletexString", text(b)),
            0x16 => ("IA5String", text(b)),
            0x17 => ("UTCTime", text(b)),
            0x18 => ("GeneralizedTime", text(b)),
            0x1e => ("BMPString", text(&to_utf8(b))),
            0x30 => ("SEQUENCE", String::new()),
            0x31 => ("SET", String::new()),
            _ if t & 0x20 == 0 => ("", short(b)),
            _ => ("", String::new()),
        };
        let name = if name.is_empty() { format!("[{}]", t & 31) } else { name.into() };
        *out += &format!("{}{name}{}{v}\n", "  ".repeat(level), if v.is_empty() { "" } else { " " });
        if t & 0x20 != 0 {
            r.at = start;
            asn1(r, start + n, level + 1, max, out)?;
        }
        if r.at > end {
            return err("Un elemento ASN.1 se sale de su contenedor");
        }
    }
    Ok(())
}
fn to_utf8(b: &[u8]) -> Vec<u8> {
    String::from_utf16_lossy(&b.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>()).into()
}
pub fn parse_asn_1_hex_string(i: &[u8], a: &Args) -> Out {
    let s = text(i);
    let d = if s.contains("-----BEGIN") { pem(&s)?.concat() } else { from_hex(&s) };
    let d = d.get(a.n(0).max(0) as usize..).unwrap_or(&[]);
    let mut out = String::new();
    asn1(&mut Reader::new(d), d.len(), 0, a.n(1).max(1) as usize, &mut out)?;
    Ok(out.trim_end().into())
}
fn pem(s: &str) -> Result<Vec<Vec<u8>>, String> {
    let mut out = vec![];
    for c in re("-----BEGIN ([A-Z][A-Z0-9 ]+[A-Z0-9])-----").captures_iter(s) {
        let body = &s[c.get(0).unwrap().end()..];
        let end = body.find(&format!("-----END {}-----", &c[1])).ok_or(format!("Falta el cierre de {}", &c[1]))?;
        out.push(data::base64_decode(&body[..end], data::B64, true)?);
    }
    Ok(out)
}
pub fn pem_to_hex(i: &[u8], _: &Args) -> Out {
    Ok(pem(&text(i))?.iter().map(|b| hex(b, "")).collect::<Vec<_>>().join("\n").into())
}
pub fn hex_to_pem(i: &[u8], a: &Args) -> Out {
    let b = data::base64_encode(&from_hex(&text(i)), data::B64);
    let lines: Vec<String> = b.as_bytes().chunks(64).map(text).collect();
    Ok(format!("-----BEGIN {0}-----\r\n{1}\r\n-----END {0}-----\r\n", a.s(0), lines.join("\r\n")).into())
}
pub fn hex_to_object_identifier(i: &[u8], _: &Args) -> Out {
    Ok(oid(&from_hex(&text(i))).into())
}
pub fn object_identifier_to_hex(i: &[u8], _: &Args) -> Out {
    let n: Result<Vec<u64>, _> = text(i).trim().split('.').map(str::parse).collect();
    let n = n.ok().filter(|n| n.len() > 1 && n[0] < 3).ok_or("Escribe un OID, por ejemplo 1.2.840.113549")?;
    let mut out = vec![];
    for v in [&[n[0] * 40 + n[1]], &n[2..]].concat() {
        let k = (1..10).find(|k| v >> (7 * k) == 0).unwrap_or(10);
        out.extend((0..k).rev().map(|j| (v >> (7 * j)) as u8 & 127 | if j > 0 { 128 } else { 0 }));
    }
    Ok(hex(&out, "").into())
}

// ── Red ──

pub fn dechunk_http_response(i: &[u8], _: &Args) -> Out {
    let (mut out, mut at) = (vec![], 0);
    while let Some(n) = i[at..].iter().position(|b| *b == b'\n') {
        let l = text(&i[at..at + n]);
        let l = l.split(';').next().unwrap().trim();
        let size = usize::from_str_radix(l, 16).map_err(|_| format!("Tamaño de bloque no válido: {l}"))?;
        at += n + 1;
        if size == 0 {
            break;
        }
        out.extend(i.get(at..at.saturating_add(size)).ok_or("Falta parte de un bloque")?);
        at += size;
        at += i[at..]
            .iter()
            .take(2)
            .take_while(|b| matches!(b, b'\r' | b'\n'))
            .position(|b| *b == b'\n')
            .map_or(0, |p| p + 1);
    }
    Ok(out)
}
pub fn parse_uri(i: &[u8], _: &Args) -> Out {
    let s = text(i);
    let c = re(r"(?s)^(?:([A-Za-z][\w+.-]*:)(?://)?)?(?:([^/?#@]*)@)?([^/?#:]*|\[[^\]]*\])(?::(\d+))?([^?#]*)(?:\?([^#]*))?(#.*)?$")
        .captures(s.trim())
        .ok_or("No es una dirección válida")?;
    let dec = |s: &str| data::url_decode(s.as_bytes(), &Args(&["true".into()])).map(|b| text(&b)).unwrap_or_default();
    let mut out = String::new();
    for (n, l) in [(1, "Protocol:\t"), (2, "Auth:\t\t"), (3, "Hostname:\t"), (4, "Port:\t\t"), (5, "Path name:\t")] {
        if let Some(m) = c.get(n).filter(|m| !m.is_empty()) {
            out += &format!("{l}{}\n", m.as_str());
        }
    }
    if let Some(q) = c.get(6).filter(|m| !m.is_empty()) {
        let p: Vec<(String, String)> = q
            .as_str()
            .split('&')
            .map(|p| p.split_once('=').unwrap_or((p, "")))
            .map(|(k, v)| (dec(k), dec(v)))
            .collect();
        let w = p.iter().map(|p| p.0.chars().count()).max().unwrap_or(0);
        out += "Arguments:\n";
        for (k, v) in p {
            out += &if v.is_empty() { format!("\t{k}\n") } else { format!("\t{k:<w$} = {v}\n") };
        }
    }
    if let Some(h) = c.get(7) {
        out += &format!("Hash:\t\t{}\n", h.as_str());
    }
    Ok(out.trim_end().into())
}
pub fn encode_netbios_name(i: &[u8], a: &Args) -> Out {
    if i.len() > 16 {
        return err("Un nombre NetBIOS tiene 16 caracteres como máximo");
    }
    let mut d = i.to_vec();
    d.resize(16, 32);
    Ok(d.iter().flat_map(|b| [(b >> 4).wrapping_add(a.n(0) as u8), (b & 15).wrapping_add(a.n(0) as u8)]).collect())
}
pub fn decode_netbios_name(i: &[u8], a: &Args) -> Out {
    let o = a.n(0) as u8;
    let mut d: Vec<u8> = i.chunks_exact(2).map(|c| c[0].wrapping_sub(o) << 4 | c[1].wrapping_sub(o) & 15).collect();
    while d.last() == Some(&32) {
        d.pop();
    }
    Ok(d)
}
const URL: &str = r#"(?i)[a-z]+://[-\w]+(?:\.\w[-\w]*)+(?::\d+)?(?:/[^.!,?"<>\[\]{}\s\x7F-\u{FF}]*(?:[.!,?]+[^.!,?"<>\[\]{}\s\x7F-\u{FF}]+)*)?"#;
pub fn defang_url(i: &[u8], a: &Args) -> Out {
    let f = |s: &str| {
        let mut s = s.to_string();
        if a.b(0) {
            s = s.replace('.', "[.]");
        }
        if a.b(1) {
            s = re("(?i)http").replace_all(&s, "hxxp").into_owned();
        }
        if a.b(2) {
            s = s.replace("://", "[://]");
        }
        s
    };
    let s = text(i);
    if a.s(3) == "Everything" {
        return Ok(f(&s).into());
    }
    let mut s = re(URL).replace_all(&s, |c: &Captures| f(&c[0])).into_owned();
    if a.s(3).starts_with("Valid") {
        s = re(r"(?i)\b(?:(?:xn--)?[a-z0-9]+(?:-[a-z0-9]+)*\.)+[a-z]{2,63}\b")
            .replace_all(&s, |c: &Captures| f(&c[0]))
            .into_owned();
    }
    Ok(s.into())
}
pub fn fang_url(i: &[u8], a: &Args) -> Out {
    let mut s = text(i);
    if a.b(0) {
        s = s.replace("[.]", ".").replace("[dot]", ".");
    }
    if a.b(1) {
        s = s.replace("hxxp", "http");
    }
    if a.b(2) {
        s = s.replace("[://]", "://");
    }
    Ok(s.into())
}

// ── Mayúsculas, marcado y guiones ──

fn words(s: &str) -> Vec<String> {
    re(r"[A-Z]+(?:[^\w]|_|$|\d)|[A-Z]?[a-z]+|[A-Z]+|\d+|[^\x00-\x7f]+")
        .find_iter(&re(r"([A-Z]+)([A-Z][a-z])").replace_all(s, "$1 $2"))
        .flat_map(|m| {
            let t = m.as_str().trim_end_matches(|c: char| c.is_ascii() && !c.is_ascii_alphanumeric() || c == '_');
            // La regla de las siglas puede arrastrar un dígito que es otra palabra.
            match t.char_indices().next_back() {
                Some((n, c)) if c.is_ascii_digit() && n > 0 && !t.as_bytes()[0].is_ascii_digit() => {
                    vec![&t[..n], &t[n..]]
                }
                _ => vec![t],
            }
        })
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}
fn case(i: &[u8], a: &Args, f: fn(&str) -> String) -> Out {
    let s = text(i);
    if !a.b(0) {
        return Ok(f(&s).into());
    }
    // Solo identificadores: no toca lo que está entre comillas.
    let r = re(r#"(?i)\\"|"(?:\\"|[^"])*"|(\b[a-z0-9\-_]+\b)"#);
    Ok(r.replace_all(&s, |c: &Captures| c.get(1).map_or(c[0].to_string(), |m| f(m.as_str()))).into_owned().into())
}
pub fn to_snake_case(i: &[u8], a: &Args) -> Out {
    case(i, a, |s| words(s).join("_"))
}
pub fn to_kebab_case(i: &[u8], a: &Args) -> Out {
    case(i, a, |s| words(s).join("-"))
}
pub fn to_camel_case(i: &[u8], a: &Args) -> Out {
    case(i, a, |s| {
        let up = |w: &String| w[..1].to_uppercase() + &w[1..];
        let w = words(s);
        w.iter().enumerate().map(|(n, w)| if n == 0 || !w.is_ascii() { w.clone() } else { up(w) }).collect()
    })
}
pub fn to_upper_case(i: &[u8], a: &Args) -> Out {
    let r = match a.s(0) {
        "Word" => r"\b\w",
        "Sentence" => r"(?:\.|^)\s*\b\w",
        "Paragraph" => r"(?:\n|^)\s*\b\w",
        _ => return Ok(text(i).to_uppercase().into()),
    };
    Ok(re(r).replace_all(&text(i), |c: &Captures| c[0].to_uppercase()).into_owned().into())
}
pub fn to_lower_case(i: &[u8], _: &Args) -> Out {
    Ok(text(i).to_lowercase().into())
}
pub fn remove_ansi_escape_codes(i: &[u8], _: &Args) -> Out {
    Ok(re(r"\x1B\[[0-?]*[ -/]*[@-~]").replace_all(&text(i), "").into_owned().into())
}
pub fn html_to_text(i: &[u8], _: &Args) -> Out {
    let mut s = text(i);
    for (r, t) in [
        (r"(?is)<!--.*?-->|<(script|style|head)\b.*?</(script|style|head)\s*>", ""),
        (r"\s+", " "),
        (r"(?i)<br\s*/?>|</(p|div|tr|li|h[1-6]|table|ul|ol|section|article)\s*>", "\n"),
        (r"(?i)</t[dh]\s*>", "\t"),
        (r"(?s)<[^>]*>", ""),
        (r"[ \t]*\n[ \t]*", "\n"),
        (r"\n{3,}", "\n\n"),
    ] {
        s = re(r).replace_all(&s, t).into_owned();
    }
    data::from_html_entity(s.trim().as_bytes(), &Args(&[]))
}
static SCRIPT: &[u8; 384] = include_bytes!("../../assets/msscript.bin");
pub fn microsoft_script_decoder(i: &[u8], _: &Args) -> Out {
    const TURN: &[u8; 64] = b"0120121221210212021200122102122100212120200120210212001220012021";
    let s = text(i);
    let Some(c) = re(r"#@~\^.{6}==(.+).{6}==\^#~@").captures(&s) else { return err("No hay un guion codificado") };
    let s = c[1].replace("@&", "\n").replace("@#", "\r").replace("@*", ">").replace("@!", "<").replace("@$", "@");
    let mut n = 0;
    let f = |c: char| {
        let b = c as usize;
        if b < 128 {
            n += 1;
        }
        let coded = b == 9 || (32..128).contains(&b) && !matches!(c, '<' | '>' | '@');
        if coded { SCRIPT[b * 3 + (TURN[(n - 1) % 64] - b'0') as usize] as char } else { c }
    };
    Ok(s.chars().map(f).collect::<String>().into())
}

// ── Fechas ──

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
/// Año, mes y día a partir de los días transcurridos desde 1970.
fn civil(days: i64) -> (i64, usize, i64) {
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m as usize, doy - (153 * mp + 2) / 5 + 1)
}
fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400));
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}
fn clock(ms: i64) -> (i64, String) {
    let t = ms.rem_euclid(86_400_000) / 1000;
    (ms.div_euclid(86_400_000), format!("{:02}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60))
}
fn iso(ms: i64) -> String {
    let (d, t) = clock(ms);
    let (y, m, d) = civil(d);
    format!("{y:04}-{m:02}-{d:02}T{t}.{:03}Z", ms.rem_euclid(1000))
}
fn long_date(ms: i64) -> String {
    let (d, t) = clock(ms);
    let (y, m, day) = civil(d);
    let w = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"][d.rem_euclid(7) as usize];
    format!("{w} {day} {} {y} {t}", MONTHS[m - 1])
}
/// Cuántas unidades caben en un segundo.
fn unit(s: &str) -> i128 {
    match s.chars().next() {
        Some('M') if s.starts_with("Milli") => 1_000,
        Some('M') => 1_000_000,
        Some('N') => 1_000_000_000,
        _ => 1,
    }
}
pub fn from_unix_timestamp(i: &[u8], a: &Args) -> Out {
    let (n, u) = (text(i).trim().parse::<f64>().map_err(|_| "Escribe un número")?, unit(a.s(0)));
    let ms = n * 1000.0 / u as f64;
    if ms.abs() > 8.64e15 {
        return err("La fecha está fuera de rango: revisa la unidad");
    }
    let ms = ms.floor() as i64;
    let frac = if u == 1 { String::new() } else { format!(".{:03}", ms.rem_euclid(1000)) };
    Ok(format!("{}{frac} UTC", long_date(ms)).into())
}
fn parse_date(s: &str) -> Option<i64> {
    let zone = r"\s*(?:Z|UTC|GMT|([+-])(\d{2}):?(\d{2}))?$";
    let time = r"(?:[T ,]+(\d{1,2}):(\d{2})(?::(\d{2})(?:[.,](\d{1,3})\d*)?)?)?";
    let a = re(&format!(r"(?i)^(\d{{4}})-?(\d{{2}})-?(\d{{2}}){time}{zone}"));
    let b = re(&format!(r"(?i)^(?:[a-z]+,?\s+)?(\d{{1,2}})[\s-]([a-z]{{3,9}})[\s-](\d{{4}}){time}{zone}"));
    let n = |c: &Captures, i: usize| c.get(i).map_or(0, |m| m.as_str().parse::<i64>().unwrap_or(0));
    let (y, m, d, c) = if let Some(c) = a.captures(s) {
        (n(&c, 1), n(&c, 2), n(&c, 3), c)
    } else {
        let c = b.captures(s)?;
        let l = c[2].to_lowercase();
        let m = MONTHS.iter().position(|m| m.to_lowercase().starts_with(&l))? as i64 + 1;
        (n(&c, 3), m, n(&c, 1), c)
    };
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || n(&c, 4) > 23 || n(&c, 5) > 59 || n(&c, 6) > 59 {
        return None;
    }
    let ms = c.get(7).map_or(0, |m| format!("{:0<3}", m.as_str()).parse().unwrap_or(0));
    let off = (n(&c, 9) * 60 + n(&c, 10)) * if c.get(8).is_some_and(|m| m.as_str() == "-") { -60 } else { 60 };
    Some((days(y, m, d) * 86400 + n(&c, 4) * 3600 + n(&c, 5) * 60 + n(&c, 6) - off) * 1000 + ms)
}
pub fn to_unix_timestamp(i: &[u8], a: &Args) -> Out {
    let ms = parse_date(text(i).trim()).ok_or("Fecha no reconocida. Prueba con 2026-01-31 14:30:00")?;
    let n = (ms as i128 * unit(a.s(0))).div_euclid(1000);
    Ok(if a.b(1) { format!("{n} ({} UTC)", long_date(ms)) } else { n.to_string() }.into())
}
const EPOCH: i128 = 116_444_736_000_000_000;
fn swap_hex(s: &str) -> String {
    let s = if s.len() % 2 == 1 { format!("0{s}") } else { s.to_string() };
    s.as_bytes().chunks(2).rev().map(text).collect()
}
pub fn windows_filetime_to_unix_timestamp(i: &[u8], a: &Args) -> Out {
    let s = text(i).trim().to_string();
    let n = match a.s(1) {
        "Hex (little endian)" => i128::from_str_radix(&swap_hex(&s), 16),
        "Hex (big endian)" => i128::from_str_radix(s.trim_start_matches("0x"), 16),
        _ => s.parse(),
    };
    let n = n.map_err(|_| "El número no es válido en este formato")? - EPOCH;
    // Un filetime cuenta décimas de microsegundo.
    let (v, per) = (n.unsigned_abs() * unit(a.s(0)) as u128, 10_000_000);
    let frac = format!("{:07}", v % per);
    let frac = frac.trim_end_matches('0');
    let dot = if frac.is_empty() { "" } else { "." };
    Ok(format!("{}{}{dot}{frac}", if n < 0 { "-" } else { "" }, v / per).into())
}
pub fn unix_timestamp_to_windows_filetime(i: &[u8], a: &Args) -> Out {
    let n: i128 = text(i).trim().parse().map_err(|_| "Escribe un número entero")?;
    let n = n.checked_mul(10_000_000).ok_or("El número es demasiado grande")? / unit(a.s(0)) + EPOCH;
    Ok(match a.s(1) {
        "Hex (little endian)" => swap_hex(&format!("{n:x}")),
        "Hex (big endian)" => format!("{n:x}"),
        _ => n.to_string(),
    }
    .into())
}
