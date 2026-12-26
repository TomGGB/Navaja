//! Codificadores y decodificadores. Los nombres, los parámetros y el comportamiento siguen a CyberChef
//! (GCHQ, licencia Apache 2.0) para que los resultados coincidan; el código es propio y nativo.
mod cipher;
mod classic;
mod data;
mod pack;
mod parse;
mod stream;
mod table;

pub use table::OPS;

pub type Out = Result<Vec<u8>, String>;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Dir {
    Decode,
    Encode,
    Both,
}

/// Parámetro de una operación. El primer campo es siempre su nombre.
pub enum P {
    Text(&'static str, &'static str),
    /// Bytes escritos en uno de los formatos indicados. Se guarda como «formato|valor».
    Key(&'static str, &'static [&'static str], &'static str),
    Pick(&'static str, &'static [&'static str]),
    /// Texto libre con valores habituales para elegir.
    Preset(&'static str, &'static [(&'static str, &'static str)]),
    Num(&'static str, i64),
    Flag(&'static str, bool),
}

impl P {
    pub fn name(&self) -> &'static str {
        match self {
            P::Text(n, _) | P::Key(n, ..) | P::Pick(n, _) | P::Preset(n, _) | P::Num(n, _) | P::Flag(n, _) => n,
        }
    }

    pub fn default(&self) -> String {
        match self {
            P::Text(_, d) => d.to_string(),
            P::Key(_, f, d) => format!("{}|{d}", f[0]),
            P::Pick(_, o) => o[0].to_string(),
            P::Preset(_, o) => o[0].1.to_string(),
            P::Num(_, n) => n.to_string(),
            P::Flag(_, b) => b.to_string(),
        }
    }
}

pub struct Op {
    pub name: &'static str,
    pub group: &'static str,
    pub dir: Dir,
    /// La entrada natural son bytes: acepta hex o Base64 sin tener que indicarlo.
    pub binary: bool,
    pub params: &'static [P],
    pub run: fn(&[u8], &Args) -> Out,
}

impl Op {
    pub fn defaults(&self) -> Vec<String> {
        self.params.iter().map(P::default).collect()
    }

    /// Bytes de entrada con los que sigue respondiendo al instante.
    pub fn limit(&self) -> usize {
        match self.name {
            "To Base58"
            | "From Base58"
            | "To Base62"
            | "From Base62"
            | "To Base"
            | "From Base"
            | "Text-Integer Conversion" => 32 << 10,
            _ => 256 << 10,
        }
    }

    /// Nunca entra en pánico: la entrada puede ser cualquier cosa que alguien haya copiado.
    pub fn apply(&self, input: &[u8], args: &[String]) -> Out {
        std::panic::catch_unwind(|| (self.run)(input, &Args(args)))
            .unwrap_or_else(|_| Err("La entrada no es válida para esta operación".into()))
    }
}

/// Parámetros en el orden de `Op::params`.
pub struct Args<'a>(pub &'a [String]);

impl Args<'_> {
    pub fn s(&self, i: usize) -> &str {
        self.0.get(i).map_or("", String::as_str)
    }
    pub fn n(&self, i: usize) -> i64 {
        self.s(i).trim().parse().unwrap_or(0)
    }
    pub fn b(&self, i: usize) -> bool {
        self.s(i) == "true"
    }
    pub fn key(&self, i: usize) -> Out {
        let (f, v) = self.s(i).split_once('|').unwrap_or(("UTF8", self.s(i)));
        to_bytes(v.as_bytes(), f)
    }
}

pub fn err<T>(s: impl Into<String>) -> Result<T, String> {
    Err(s.into())
}

/// UTF-8 si lo es; si no, un carácter por byte.
pub fn text(b: &[u8]) -> String {
    std::str::from_utf8(b).map_or_else(|_| b.iter().map(|b| *b as char).collect(), str::to_string)
}

pub fn latin1(s: &str) -> Vec<u8> {
    s.chars().map(|c| c as u32 as u8).collect()
}

/// Interpreta la entrada de los cifrados según el formato elegido.
pub fn to_bytes(b: &[u8], format: &str) -> Out {
    let units = || text(b).encode_utf16().collect::<Vec<u16>>();
    Ok(match format {
        "Hex" => from_hex(&text(b)),
        "Base64" => data::base64_decode(&text(b), data::B64, true)?,
        "Decimal" => numbers(&text(b), 10)?,
        "Binary" => {
            let s: String = text(b).chars().filter(|c| matches!(c, '0' | '1')).collect();
            s.as_bytes().chunks(8).map(|c| c.iter().fold(0, |a, b| a << 1 | (b - b'0'))).collect()
        }
        "Latin1" => latin1(&text(b)),
        "UTF16" | "UTF16BE" => units().into_iter().flat_map(u16::to_be_bytes).collect(),
        "UTF16LE" => units().into_iter().flat_map(u16::to_le_bytes).collect(),
        "Integer" => text(b).trim().parse::<u64>().map_err(|e| e.to_string())?.to_le_bytes().to_vec(),
        _ => b.to_vec(),
    })
}

pub fn show(b: Vec<u8>, format: &str) -> Out {
    Ok(match format {
        "Hex" => hex(&b, "").into_bytes(),
        "Base64" => data::base64_encode(&b, data::B64).into_bytes(),
        _ => b,
    })
}

pub fn hex(b: &[u8], sep: &str) -> String {
    let mut s = String::with_capacity(b.len() * (2 + sep.len()));
    for (i, b) in b.iter().enumerate() {
        if i > 0 {
            s.push_str(sep);
        }
        for n in [b >> 4, b & 15] {
            s.push(char::from_digit(n as u32, 16).unwrap());
        }
    }
    s
}

/// Lee hex con cualquier separador, incluidos `0x` y `\x`.
pub fn from_hex(s: &str) -> Vec<u8> {
    let s = s.replace("0x", " ").replace("0X", " ").replace("\\x", " ");
    let d: Vec<u8> = s.chars().filter_map(|c| c.to_digit(16)).map(|d| d as u8).collect();
    d.chunks(2).map(|c| if c.len() == 2 { c[0] << 4 | c[1] } else { c[0] }).collect()
}

/// Bytes escritos como números separados por cualquier cosa.
pub fn numbers(s: &str, radix: u32) -> Out {
    s.split(|c: char| !c.is_digit(radix) && c != '-')
        .filter(|t| !t.is_empty())
        .map(|t| i64::from_str_radix(t, radix).map(|n| n as u8).map_err(|e| format!("{t}: {e}")))
        .collect()
}

pub fn delim(name: &str) -> &str {
    match name {
        "Space" => " ",
        "Percent" => "%",
        "Comma" => ",",
        "Semi-colon" => ";",
        "Colon" => ":",
        "Line feed" => "\n",
        "CRLF" => "\r\n",
        "Forward slash" => "/",
        "Backslash" => "\\",
        "None" => "",
        d => d,
    }
}

/// Expande rangos: `A-Z0-9` pasa a ser la lista completa. `\-` es un guion literal.
pub fn expand(s: &str) -> Vec<char> {
    let c: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        if i + 2 < c.len() && c[i + 1] == '-' && c[i] != '\\' && c[i] <= c[i + 2] {
            out.extend(c[i]..=c[i + 2]);
            i += 3;
        } else if i + 1 < c.len() && c[i] == '\\' && matches!(c[i + 1], '-' | '\\') {
            out.push(c[i + 1]);
            i += 2;
        } else {
            out.push(c[i]);
            i += 1;
        }
    }
    out
}

/// Cambia un número de base, sin límite de tamaño. Agrupa los dígitos en bloques de casi 32 bits: el
/// trabajo crece con el cuadrado de la entrada y así se divide por unas veinte veces.
pub fn rebase(digits: &[u32], from: u32, to: u32) -> Vec<u32> {
    let block = |base: u32| {
        let n = (1..).take_while(|n| (base as u64).pow(*n) <= 1 << 32).last().unwrap_or(1);
        (n as usize, (base as u64).pow(n))
    };
    let ((take, _), (width, limit)) = (block(from), block(to));
    let mut blocks: Vec<u64> = Vec::new();
    for chunk in digits.chunks(take) {
        let scale = (from as u64).pow(chunk.len() as u32);
        let mut carry = chunk.iter().fold(0u64, |a, d| a * from as u64 + *d as u64);
        for b in blocks.iter_mut() {
            carry += *b * scale;
            *b = carry % limit;
            carry /= limit;
        }
        while carry > 0 {
            blocks.push(carry % limit);
            carry /= limit;
        }
    }
    let mut out = Vec::with_capacity(blocks.len() * width);
    for mut b in blocks {
        for _ in 0..width {
            out.push((b % to as u64) as u32);
            b /= to as u64;
        }
    }
    out.truncate(out.iter().rposition(|d| *d != 0).map_or(0, |p| p + 1));
    out.reverse();
    out
}

pub fn json(b: &[u8]) -> Result<serde_json::Value, String> {
    serde_json::from_slice(b).map_err(|e| format!("El JSON no es válido: {e}"))
}

pub fn pretty(v: &serde_json::Value) -> Out {
    use serde::Serialize;
    let mut out = Vec::new();
    let f = serde_json::ser::PrettyFormatter::with_indent(b"    ");
    v.serialize(&mut serde_json::Serializer::with_formatter(&mut out, f)).map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(test)]
mod tests;
