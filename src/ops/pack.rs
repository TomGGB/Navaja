//! Compresión y archivos. La salida está limitada: un archivo de pocos bytes puede expandirse a gigas.
use super::*;
use flate2::{Compression, GzBuilder, read, write};
use std::io::{Read, Write};

const LIMIT: u64 = 8 << 20;

fn unpack(r: impl Read, what: &str) -> Out {
    let mut out = Vec::new();
    let e = r.take(LIMIT + 1).read_to_end(&mut out);
    if out.len() as u64 > LIMIT {
        return err("El resultado supera los 8 MB");
    }
    match e {
        Err(e) if out.is_empty() => err(format!("No es {what} válido: {e}")),
        Err(e) => err(format!("Datos {what} dañados o incompletos: {e}")),
        Ok(_) => Ok(out),
    }
}
fn level(s: &str) -> Compression {
    if s.starts_with("None") { Compression::none() } else { Compression::best() }
}
fn io<T>(r: std::io::Result<T>) -> Result<T, String> {
    r.map_err(|e| e.to_string())
}
pub fn deflate(i: &[u8], l: &str) -> Out {
    let mut e = write::DeflateEncoder::new(Vec::new(), level(l));
    io(e.write_all(i))?;
    io(e.finish())
}
pub fn raw_deflate(i: &[u8], a: &Args) -> Out {
    deflate(i, a.s(0))
}
pub fn raw_inflate(i: &[u8], a: &Args) -> Out {
    unpack(read::DeflateDecoder::new(i.get(a.n(0).max(0) as usize..).unwrap_or(&[])), "Deflate")
}
pub fn zlib_deflate(i: &[u8], a: &Args) -> Out {
    let mut e = write::ZlibEncoder::new(Vec::new(), level(a.s(0)));
    io(e.write_all(i))?;
    io(e.finish())
}
pub fn zlib_inflate(i: &[u8], a: &Args) -> Out {
    unpack(read::ZlibDecoder::new(i.get(a.n(0).max(0) as usize..).unwrap_or(&[])), "Zlib")
}
pub fn gzip(i: &[u8], a: &Args) -> Out {
    let mut b = GzBuilder::new();
    if !a.s(1).is_empty() {
        b = b.filename(a.s(1).replace('\0', ""));
    }
    if !a.s(2).is_empty() {
        b = b.comment(a.s(2).replace('\0', ""));
    }
    let mut e = b.write(Vec::new(), level(a.s(0)));
    io(e.write_all(i))?;
    io(e.finish())
}
pub fn gunzip(i: &[u8], _: &Args) -> Out {
    unpack(read::MultiGzDecoder::new(i), "Gzip")
}
pub fn bzip2_compress(i: &[u8], a: &Args) -> Out {
    let mut e = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::new(a.n(0).clamp(1, 9) as u32));
    io(e.write_all(i))?;
    io(e.finish())
}
pub fn bzip2_decompress(i: &[u8], _: &Args) -> Out {
    unpack(bzip2::read::BzDecoder::new(i), "Bzip2")
}
/// Escribe en memoria hasta el límite.
struct Capped(Vec<u8>);
impl Write for Capped {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        if (self.0.len() + b.len()) as u64 > LIMIT {
            return Err(std::io::Error::other("El resultado supera los 8 MB"));
        }
        self.0.extend(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
pub fn lzma_compress(i: &[u8], _: &Args) -> Out {
    let mut out = Vec::new();
    io(lzma_rs::lzma_compress(&mut &i[..], &mut out))?;
    Ok(out)
}
pub fn lzma_decompress(i: &[u8], _: &Args) -> Out {
    let mut out = Capped(Vec::new());
    let r = if i.starts_with(b"\xfd7zXZ") {
        lzma_rs::xz_decompress(&mut &i[..], &mut out)
    } else {
        // El diccionario lo declara el propio archivo: sin tope podría pedir 4 GB.
        let o = lzma_rs::decompress::Options { memlimit: Some(64 << 20), ..Default::default() };
        lzma_rs::lzma_decompress_with_options(&mut &i[..], &mut out, &o)
    };
    r.map(|_| out.0).map_err(|e| format!("No es LZMA válido: {e:?}"))
}
pub fn lz4_compress(i: &[u8], _: &Args) -> Out {
    let mut out = vec![0x04, 0x22, 0x4d, 0x18, 0x40, 0x70, 0xdf];
    for c in i.chunks(4 << 20) {
        let p = lz4_flex::block::compress(c);
        let (n, d) = if p.len() < c.len() { (p.len() as u32, &p[..]) } else { (c.len() as u32 | 1 << 31, c) };
        out.extend(n.to_le_bytes());
        out.extend(d);
    }
    out.extend([0; 4]);
    Ok(out)
}
pub fn lz4_decompress(i: &[u8], _: &Args) -> Out {
    unpack(lz4_flex::frame::FrameDecoder::new(i), "LZ4")
}

// ── Zip y Tar ──

fn crc32(d: &[u8]) -> u32 {
    let mut c = flate2::Crc::new();
    c.update(d);
    c.sum()
}
struct ZipCrypto([u32; 3]);
impl ZipCrypto {
    fn new(p: &str) -> Self {
        let mut z = ZipCrypto([0x12345678, 0x23456789, 0x34567890]);
        p.bytes().for_each(|b| z.update(b));
        z
    }
    fn update(&mut self, b: u8) {
        fn crc(c: u32, b: u8) -> u32 {
            (0..8).fold((c ^ b as u32) & 0xff, |c, _| c >> 1 ^ if c & 1 == 1 { 0xedb88320 } else { 0 }) ^ c >> 8
        }
        self.0[0] = crc(self.0[0], b);
        self.0[1] = self.0[1].wrapping_add(self.0[0] & 0xff).wrapping_mul(134775813).wrapping_add(1);
        self.0[2] = crc(self.0[2], (self.0[1] >> 24) as u8);
    }
    fn run(&mut self, d: &[u8], encrypt: bool) -> Vec<u8> {
        d.iter()
            .map(|b| {
                let t = self.0[2] | 2;
                let o = b ^ (t.wrapping_mul(t ^ 1) >> 8) as u8;
                self.update(if encrypt { *b } else { o });
                o
            })
            .collect()
    }
}
pub fn zip(i: &[u8], a: &Args) -> Out {
    let (name, comment, pass) = (a.s(0).as_bytes(), a.s(1).as_bytes(), a.s(2));
    let store = a.s(3).starts_with("None");
    let (crc, mut d) = (crc32(i), if store { i.to_vec() } else { deflate(i, "")? });
    if !pass.is_empty() {
        let mut head = [0; 12];
        getrandom::fill(&mut head).map_err(|e| e.to_string())?;
        head[11] = (crc >> 24) as u8;
        d = ZipCrypto::new(pass).run(&[head.to_vec(), d].concat(), true);
    }
    let (n2, n4) = (|n: usize| (n as u16).to_le_bytes(), |n: usize| (n as u32).to_le_bytes());
    // Versión, indicadores, método, fecha fija (1-1-1980), CRC y tamaños: comunes a las dos cabeceras.
    let mut meta = vec![20, 0];
    meta.extend(n2(if pass.is_empty() { 0x800 } else { 0x801 }));
    meta.extend(n2(if store { 0 } else { 8 }));
    meta.extend([0, 0, 0x21, 0]);
    meta.extend(crc.to_le_bytes());
    meta.extend(n4(d.len()));
    meta.extend(n4(i.len()));
    meta.extend(n2(name.len()));
    meta.extend([0, 0]);
    let mut out = [b"PK\x03\x04", &meta[..], name, &d].concat();
    let start = out.len();
    out.extend([b"PK\x01\x02\x14\x00", &meta[..], &n2(comment.len()), &[0; 12], name, comment].concat());
    let size = out.len() - start;
    out.extend([b"PK\x05\x06\0\0\0\0\x01\0\x01\0", &n4(size)[..], &n4(start), &[0, 0]].concat());
    Ok(out)
}
/// Un solo archivo se muestra tal cual; varios, uno tras otro con su nombre.
fn files(f: Vec<(String, Vec<u8>)>) -> Out {
    if f.is_empty() {
        return err("El archivo está vacío");
    }
    if f.len() == 1 {
        return Ok(f.into_iter().next().unwrap().1);
    }
    let one = |(n, d): &(String, Vec<u8>)| {
        let body = std::str::from_utf8(d).map_or_else(|_| hex(&d[..d.len().min(4096)], " "), str::to_string);
        format!("### {n} ({} bytes)\n{body}", d.len())
    };
    Ok(f.iter().map(one).collect::<Vec<_>>().join("\n\n").into())
}
pub fn unzip(i: &[u8], a: &Args) -> Out {
    let bad = "No es un Zip válido";
    let u = |at: usize, n: usize| -> Result<usize, String> {
        let b = i.get(at..at + n).ok_or(bad)?;
        Ok(b.iter().rev().fold(0, |a, b| a << 8 | *b as usize))
    };
    let end = i.windows(4).rposition(|w| w == b"PK\x05\x06").ok_or(bad)?;
    let (count, mut at) = (u(end + 10, 2)?, u(end + 16, 4)?);
    let (mut out, mut total) = (Vec::new(), 0);
    for _ in 0..count {
        if u(at, 4)? != 0x02014b50 {
            return err(bad);
        }
        let (flags, method, crc, size) = (u(at + 8, 2)?, u(at + 10, 2)?, u(at + 16, 4)?, u(at + 20, 4)?);
        let (nl, xl, cl, local) = (u(at + 28, 2)?, u(at + 30, 2)?, u(at + 32, 2)?, u(at + 42, 4)?);
        let name = text(i.get(at + 46..at + 46 + nl).ok_or(bad)?);
        at += 46 + nl + xl + cl;
        if name.ends_with('/') {
            continue;
        }
        let data = local + 30 + u(local + 26, 2)? + u(local + 28, 2)?;
        let mut d = i.get(data..data + size).ok_or(bad)?.to_vec();
        if flags & 1 == 1 {
            if a.s(0).is_empty() {
                return err("El Zip está cifrado: escribe la contraseña");
            }
            if method == 99 || d.len() < 12 {
                return err("El cifrado AES de Zip no está admitido");
            }
            d = ZipCrypto::new(a.s(0)).run(&d, false).split_off(12);
        }
        d = match method {
            0 => d,
            8 => raw_inflate(&d, &Args(&[]))
                .map_err(|e| if flags & 1 == 1 { "Contraseña incorrecta".into() } else { e })?,
            m => return err(format!("Método de compresión no admitido: {m}")),
        };
        if crc32(&d) as usize != crc {
            return err(if flags & 1 == 1 { "Contraseña incorrecta" } else { "El CRC no coincide" });
        }
        total += d.len();
        if total as u64 > LIMIT {
            return err("El resultado supera los 8 MB");
        }
        out.push((name, d));
    }
    files(out)
}
pub fn tar(i: &[u8], a: &Args) -> Out {
    let mut h = vec![0u8; 512];
    let mut put = |at: usize, s: &str| h[at..at + s.len()].copy_from_slice(s.as_bytes());
    let name: String = a.s(0).chars().filter(char::is_ascii).take(99).collect();
    put(0, &name);
    put(100, "0000644\0");
    put(108, "0000000\0");
    put(116, "0000000\0");
    put(124, &format!("{:011o}\0", i.len()));
    put(136, "00000000000\0");
    put(148, "        0");
    put(257, "ustar\x0000");
    let sum: u32 = h.iter().map(|b| *b as u32).sum();
    h[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    h.extend(i);
    h.resize(h.len().div_ceil(512) * 512 + 1024, 0);
    Ok(h)
}
pub fn untar(i: &[u8], _: &Args) -> Out {
    let field = |b: &[u8]| text(b.split(|c| *c == 0).next().unwrap());
    let (mut at, mut out) = (0, Vec::new());
    while let Some(h) = i.get(at..at + 512).filter(|h| h[0] != 0) {
        let sum: u32 = h.iter().enumerate().map(|(n, b)| if (148..156).contains(&n) { 32 } else { *b as u32 }).sum();
        let oct = |r| usize::from_str_radix(field(&h[r]).trim(), 8).map_err(|_| "No es un Tar válido".to_string());
        if oct(148..156)? != sum as usize {
            return err("No es un Tar válido");
        }
        let size = oct(124..136)?;
        at += 512;
        let d = i.get(at..at.saturating_add(size)).ok_or("El Tar está incompleto")?;
        if matches!(h[156], 0 | b'0') {
            out.push((field(&h[..100]), d.to_vec()));
        }
        at += size.div_ceil(512) * 512;
    }
    files(out)
}

// ── LZString ──

const LZ64: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/=";
fn lz_bits(s: &[u16]) -> Vec<bool> {
    let mut out = Vec::new();
    let mut dict: std::collections::HashMap<Vec<u16>, usize> = Default::default();
    let mut fresh: std::collections::HashSet<u16> = Default::default();
    let (mut size, mut bits, mut left) = (3, 2, 2usize);
    let mut w: Vec<u16> = Vec::new();
    let put = |out: &mut Vec<bool>, v: usize, n: usize| out.extend((0..n).map(|b| v >> b & 1 == 1));
    let mut emit = |out: &mut Vec<bool>,
                    w: &Vec<u16>,
                    dict: &std::collections::HashMap<Vec<u16>, usize>,
                    fresh: &mut std::collections::HashSet<u16>| {
        let mut step = |bits: &mut usize| {
            left -= 1;
            if left == 0 {
                left = 1 << *bits;
                *bits += 1;
            }
        };
        if w.len() == 1 && fresh.remove(&w[0]) {
            let n = if w[0] < 256 { 8 } else { 16 };
            put(out, usize::from(n == 16), bits);
            put(out, w[0] as usize, n);
            step(&mut bits);
        } else {
            put(out, dict[w], bits);
        }
        step(&mut bits);
        bits
    };
    for c in s {
        if let std::collections::hash_map::Entry::Vacant(e) = dict.entry(vec![*c]) {
            e.insert(size);
            size += 1;
            fresh.insert(*c);
        }
        let mut wc = w.clone();
        wc.push(*c);
        if dict.contains_key(&wc) {
            w = wc;
        } else {
            emit(&mut out, &w, &dict, &mut fresh);
            dict.insert(wc, size);
            size += 1;
            w = vec![*c];
        }
    }
    let mut last = 2;
    if !w.is_empty() {
        last = emit(&mut out, &w, &dict, &mut fresh);
    }
    put(&mut out, 2, last);
    out
}
pub fn lzstring_compress(i: &[u8], a: &Args) -> Out {
    let bits = lz_bits(&text(i).encode_utf16().collect::<Vec<_>>());
    let per = match a.s(0) {
        "Base64" => 6,
        "UTF16" => 15,
        _ => 16,
    };
    // Siempre queda al menos un bit de cierre, aunque la longitud sea exacta.
    let n = bits.len() / per + 1;
    let u: Vec<u16> = (0..n)
        .map(|k| (0..per).fold(0, |v, b| v << 1 | u16::from(bits.get(k * per + b).copied().unwrap_or(false))))
        .collect();
    Ok(match per {
        6 => {
            let mut s: Vec<u8> = u.iter().map(|v| LZ64[*v as usize]).collect();
            s.resize(s.len().div_ceil(4) * 4, b'=');
            s
        }
        15 => u.iter().map(|v| char::from_u32(*v as u32 + 32).unwrap()).chain([' ']).collect::<String>().into(),
        _ => u.iter().flat_map(|v| v.to_be_bytes()).collect(),
    })
}
pub fn lzstring_decompress(i: &[u8], a: &Args) -> Out {
    let (v, per): (Vec<u32>, u32) = match a.s(0) {
        "Base64" => (i.iter().filter_map(|c| LZ64[..64].iter().position(|x| x == c)).map(|n| n as u32).collect(), 6),
        "UTF16" => (text(i).chars().map(|c| (c as u32).wrapping_sub(32)).collect(), 15),
        _ => (i.chunks_exact(2).map(|c| (c[0] as u32) << 8 | c[1] as u32).collect(), 16),
    };
    let mut p = 0;
    let mut get = |n: usize| -> Result<usize, String> {
        let mut r = 0;
        for b in 0..n {
            let w = v.get(p / per as usize).ok_or("Los datos LZString están incompletos")?;
            r |= ((w >> (per - 1 - p as u32 % per) & 1) as usize) << b;
            p += 1;
        }
        Ok(r)
    };
    let bad = || "Los datos LZString no son válidos".to_string();
    let first = match get(2)? {
        0 => get(8)?,
        1 => get(16)?,
        _ => return Ok(vec![]),
    };
    let mut dict: Vec<Vec<u16>> = vec![vec![]; 3];
    dict.push(vec![first as u16]);
    let mut w = dict[3].clone();
    let mut out = w.clone();
    let (mut left, mut bits) = (4usize, 3);
    loop {
        let mut c = get(bits)?;
        let mut step = |bits: &mut usize| {
            left -= 1;
            if left == 0 {
                left = 1 << *bits;
                *bits += 1;
            }
        };
        if c == 2 {
            return Ok(String::from_utf16_lossy(&out).into());
        }
        if c < 2 {
            dict.push(vec![get(8 << c)? as u16]);
            c = dict.len() - 1;
            step(&mut bits);
        }
        let e = match dict.get(c) {
            Some(e) => e.clone(),
            None if c == dict.len() => [&w[..], &w[..1]].concat(),
            None => return Err(bad()),
        };
        out.extend(&e);
        if out.len() as u64 > LIMIT {
            return err("El resultado supera los 8 MB");
        }
        w.push(e[0]);
        dict.push(w);
        step(&mut bits);
        w = e;
    }
}

// ── Formatos de Microsoft ──

fn copy_back(out: &mut Vec<u8>, back: usize, len: usize) -> Result<(), String> {
    let start = out.len().checked_sub(back).filter(|_| back > 0).ok_or("Los datos comprimidos no son válidos")?;
    if (out.len() + len) as u64 > LIMIT {
        return err("El resultado supera los 8 MB");
    }
    (0..len).for_each(|j| out.push(out[start + j]));
    Ok(())
}
struct Bytes<'a>(&'a [u8], usize);
impl Bytes<'_> {
    fn le(&mut self, n: usize) -> Result<usize, String> {
        let b = self.0.get(self.1..self.1 + n).ok_or("Los datos comprimidos están incompletos")?;
        self.1 += n;
        Ok(b.iter().rev().fold(0, |a, b| a << 8 | *b as usize))
    }
}
pub fn lznt1_decompress(i: &[u8], _: &Args) -> Out {
    let (mut b, mut out) = (Bytes(i, 0), Vec::new());
    while b.1 + 2 <= i.len() {
        let (h, start) = (b.le(2)?, out.len());
        if h & 0xfff == 0 {
            break;
        }
        let end = b.1 + (h & 0xfff) + 1;
        if h >> 15 == 0 {
            while b.1 < end {
                out.push(b.le(1)? as u8);
            }
        }
        while b.1 < end {
            let flags = b.le(1)?;
            for n in 0..8 {
                if b.1 >= end {
                    break;
                }
                if flags >> n & 1 == 0 {
                    out.push(b.le(1)? as u8);
                    continue;
                }
                let p = b.le(2)?;
                let (mut o, mut d) = ((out.len() - start).saturating_sub(1), 0);
                while o >= 16 {
                    o >>= 1;
                    d += 1;
                }
                copy_back(&mut out, (p >> (12 - d)) + 1, (p & 0xfff >> d) + 3)?;
            }
        }
    }
    Ok(out)
}
/// Longitud ampliada, común a las dos variantes de XPRESS.
fn long_len(b: &mut Bytes, short: usize) -> Result<usize, String> {
    let v = b.le(1)?;
    if v < 255 {
        return Ok(v + short);
    }
    Ok(3 + match b.le(2)? {
        0 => b.le(4)?,
        v => v,
    })
}
pub fn xpress_decompress(i: &[u8], _: &Args) -> Out {
    let (mut b, mut out, mut nibble) = (Bytes(i, 0), Vec::new(), None);
    let (mut flags, mut left) = (0, 0);
    loop {
        if left == 0 {
            flags = b.le(4)?;
            left = 32;
        }
        left -= 1;
        if flags >> left & 1 == 0 {
            out.push(b.le(1)? as u8);
            continue;
        }
        if b.1 >= i.len() {
            return Ok(out);
        }
        let m = b.le(2)?;
        let mut len = (m & 7) + 3;
        if m & 7 == 7 {
            let n = match nibble.take() {
                Some(v) => v,
                None => {
                    let v = b.le(1)?;
                    nibble = Some(v >> 4);
                    v & 15
                }
            };
            len = if n == 15 { long_len(&mut b, 25)? } else { n + 10 };
        }
        copy_back(&mut out, (m >> 3) + 1, len)?;
    }
}
pub fn xpress_lz77_huffman_decompress(i: &[u8], a: &Args) -> Out {
    let size = a.n(0).clamp(0, LIMIT as i64) as usize;
    let lens: Vec<usize> = i
        .get(..256)
        .ok_or("Falta la tabla Huffman")?
        .iter()
        .flat_map(|b| [*b as usize & 15, *b as usize >> 4])
        .collect();
    let mut table = Vec::with_capacity(1 << 15);
    for l in 1..=15 {
        for s in (0..512).filter(|s| lens[*s] == l) {
            table.extend(std::iter::repeat_n(s, 1 << (15 - l)));
        }
    }
    if table.len() != 1 << 15 {
        return err("La tabla Huffman no es válida");
    }
    let (mut b, mut out) = (Bytes(i, 256), Vec::new());
    let (mut acc, mut n) = (0u64, 0);
    while n < 32 {
        acc = acc << 16 | b.le(2)? as u64;
        n += 16;
    }
    while out.len() < size {
        let fill = |b: &mut Bytes, want: usize, acc: &mut u64, n: &mut usize| -> Result<(), String> {
            while *n < want {
                *acc = *acc << 16 | b.le(2)? as u64;
                *n += 16;
            }
            Ok(())
        };
        fill(&mut b, 15, &mut acc, &mut n)?;
        let s = table[(acc >> (n - 15)) as usize & 0x7fff];
        n -= lens[s];
        if s < 256 {
            out.push(s as u8);
            continue;
        }
        let (hb, mut len) = ((s - 256) >> 4, (s & 15) + 3);
        if len == 18 {
            len = long_len(&mut b, 18)?;
        }
        fill(&mut b, hb, &mut acc, &mut n)?;
        n -= hb;
        let back = (1 << hb) + ((acc >> n) as usize & ((1 << hb) - 1));
        copy_back(&mut out, back, len)?;
    }
    out.truncate(size);
    Ok(out)
}
