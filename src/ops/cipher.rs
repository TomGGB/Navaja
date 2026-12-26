//! Cifrados de bloque y sus modos. Los algoritmos comunes vienen de RustCrypto.
use super::*;
use aes::cipher::{Array, BlockCipherDecrypt, BlockCipherEncrypt, KeyInit};

type F = Box<dyn Fn(&mut [u8])>;
struct Block {
    size: usize,
    enc: F,
    dec: F,
    /// RC6 y TEA cuentan desde el primer byte; el resto, desde el último.
    little_ctr: bool,
}

fn rc<C>(c: Result<C, String>) -> Result<Block, String>
where
    C: BlockCipherEncrypt + BlockCipherDecrypt + 'static,
{
    let c = std::rc::Rc::new(c?);
    let d = c.clone();
    Ok(Block {
        size: C::block_size(),
        enc: Box::new(move |b| c.encrypt_block(<&mut Array<u8, C::BlockSize>>::try_from(b).unwrap())),
        dec: Box::new(move |b| d.decrypt_block(<&mut Array<u8, C::BlockSize>>::try_from(b).unwrap())),
        little_ctr: false,
    })
}
fn new<C: KeyInit>(k: &[u8]) -> Result<C, String> {
    C::new_from_slice(k).map_err(|_| format!("La clave no puede medir {} bytes", k.len()))
}

fn aes_block(k: &[u8]) -> Result<Block, String> {
    match k.len() {
        16 => rc(new::<aes::Aes128>(k)),
        24 => rc(new::<aes::Aes192>(k)),
        32 => rc(new::<aes::Aes256>(k)),
        n => err(format!("La clave de AES debe medir 16, 24 o 32 bytes, no {n}")),
    }
}

fn pad(mut d: Vec<u8>, kind: &str, n: usize) -> Out {
    let rest = d.len() % n;
    let add = if rest == 0 && kind != "PKCS5" { 0 } else { n - rest };
    if add == 0 {
        return Ok(d);
    }
    match kind {
        "NO" => return err(format!("Sin relleno, la entrada debe ser múltiplo de {n} bytes")),
        "PKCS5" => d.extend(vec![add as u8; add]),
        "BIT" => {
            d.push(0x80);
            d.extend(vec![0; add - 1]);
        }
        "RANDOM" => {
            let mut r = vec![0; add];
            getrandom::fill(&mut r).map_err(|e| e.to_string())?;
            d.extend(r);
        }
        _ => d.extend(vec![0; add]),
    }
    Ok(d)
}
fn unpad(mut d: Vec<u8>, kind: &str, n: usize) -> Out {
    let bad = "No se pudo descifrar: revisa la clave, el IV y el modo";
    match kind {
        "PKCS5" if !d.is_empty() => {
            let p = *d.last().unwrap() as usize;
            if p == 0 || p > n || p > d.len() || d[d.len() - p..].iter().any(|b| *b as usize != p) {
                return err(bad);
            }
            d.truncate(d.len() - p);
        }
        "BIT" => match d.iter().rposition(|b| *b != 0) {
            Some(i) if d[i] == 0x80 => d.truncate(i),
            _ => return err(bad),
        },
        _ => {}
    }
    Ok(d)
}
fn xor(a: &mut [u8], b: &[u8]) {
    a.iter_mut().zip(b).for_each(|(a, b)| *a ^= b);
}
fn count(c: &mut [u8], little: bool) {
    let step = |b: &mut u8| {
        *b = b.wrapping_add(1);
        *b != 0
    };
    if little {
        c.iter_mut().any(step)
    } else {
        c.iter_mut().rev().any(step)
    };
}

fn crypt(b: &Block, mode: &str, iv: &[u8], d: Vec<u8>, encrypt: bool, padding: &str) -> Out {
    let n = b.size;
    if mode != "ECB" && iv.len() != n {
        return err(format!("El IV debe medir {n} bytes, no {}", iv.len()));
    }
    let mut iv = iv.to_vec();
    let blocky = matches!(mode, "ECB" | "CBC");
    let mut d = if encrypt && blocky { pad(d, padding, n)? } else { d };
    if !encrypt && blocky && d.len() % n != 0 {
        return err(format!("El texto cifrado debe ser múltiplo de {n} bytes"));
    }
    for c in d.chunks_mut(n) {
        match mode {
            "ECB" if encrypt => (b.enc)(c),
            "ECB" => (b.dec)(c),
            "CBC" if encrypt => {
                xor(c, &iv);
                (b.enc)(c);
                iv.copy_from_slice(c);
            }
            "CBC" => {
                let next = c.to_vec();
                (b.dec)(c);
                xor(c, &iv);
                iv = next;
            }
            "CFB" => {
                (b.enc)(&mut iv);
                let old = c.to_vec();
                xor(c, &iv);
                iv[..c.len()].copy_from_slice(if encrypt { c } else { &old });
            }
            "OFB" => {
                (b.enc)(&mut iv);
                xor(c, &iv);
            }
            "CTR" => {
                let mut k = iv.clone();
                (b.enc)(&mut k);
                xor(c, &k);
                count(&mut iv, b.little_ctr);
            }
            m => return err(format!("Modo desconocido: {m}")),
        }
    }
    if blocky && !encrypt { unpad(d, padding, n) } else { Ok(d) }
}

/// Caso habitual: clave, IV, modo, entrada y salida en los cinco primeros parámetros.
fn standard(i: &[u8], a: &Args, encrypt: bool, padding: &str, make: fn(&[u8]) -> Result<Block, String>) -> Out {
    let (mode, none) = a.s(2).split_once('/').map_or((a.s(2), false), |m| (m.0, true));
    let d = to_bytes(i, a.s(3))?;
    let b = make(&a.key(0)?)?;
    show(crypt(&b, mode, &a.key(1)?, d, encrypt, if none { "NO" } else { padding })?, a.s(4))
}

macro_rules! pair {
    ($e:ident, $d:ident, $make:expr) => {
        pub fn $e(i: &[u8], a: &Args) -> Out {
            standard(i, a, true, "PKCS5", $make)
        }
        pub fn $d(i: &[u8], a: &Args) -> Out {
            standard(i, a, false, "PKCS5", $make)
        }
    };
    ($e:ident, $d:ident, $make:expr, pad) => {
        pub fn $e(i: &[u8], a: &Args) -> Out {
            if i.is_empty() {
                return Ok(vec![]);
            }
            standard(i, a, true, a.s(5), $make)
        }
        pub fn $d(i: &[u8], a: &Args) -> Out {
            if i.is_empty() {
                return Ok(vec![]);
            }
            standard(i, a, false, a.s(5), $make)
        }
    };
}
pair!(des_encrypt, des_decrypt, |k| rc(new::<des::Des>(k)));
pair!(triple_des_encrypt, triple_des_decrypt, |k| match k.len() {
    // Con 16 bytes, la tercera clave repite la primera.
    16 => rc(new::<des::TdesEde3>(&[k, &k[..8]].concat())),
    _ => rc(new::<des::TdesEde3>(k)),
});
pair!(blowfish_encrypt, blowfish_decrypt, |k| rc(new::<blowfish::Blowfish>(k)));
pair!(sm4_encrypt, sm4_decrypt, |k| rc(new::<sm4::Sm4>(k)));
pair!(twofish_encrypt, twofish_decrypt, |k| rc(new::<twofish::Twofish>(k)), pad);
pair!(present_encrypt, present_decrypt, present, pad);
pair!(tea_encrypt, tea_decrypt, |k| tea(k, 32, false), pad);

pub fn xtea_encrypt(i: &[u8], a: &Args) -> Out {
    xtea(i, a, true)
}
pub fn xtea_decrypt(i: &[u8], a: &Args) -> Out {
    xtea(i, a, false)
}
fn xtea(i: &[u8], a: &Args, encrypt: bool) -> Out {
    if i.is_empty() {
        return Ok(vec![]);
    }
    let r = a.n(6);
    if !(1..=255).contains(&r) {
        return err("Las rondas deben estar entre 1 y 255");
    }
    let (b, d) = (tea(&a.key(0)?, r as u32, true)?, to_bytes(i, a.s(3))?);
    show(crypt(&b, a.s(2), &a.key(1)?, d, encrypt, a.s(5))?, a.s(4))
}
pub fn rc2_encrypt(i: &[u8], a: &Args) -> Out {
    rc2_run(i, a, true)
}
pub fn rc2_decrypt(i: &[u8], a: &Args) -> Out {
    rc2_run(i, a, false)
}
fn rc2_run(i: &[u8], a: &Args, encrypt: bool) -> Out {
    let (k, iv) = (a.key(0)?, a.key(1)?);
    if k.is_empty() || k.len() > 128 {
        return err("La clave debe medir entre 1 y 128 bytes");
    }
    let b = rc(Ok(rc2::Rc2::new_with_eff_key_len(&k, 128)))?;
    let d = to_bytes(i, a.s(2))?;
    show(crypt(&b, if iv.is_empty() { "ECB" } else { "CBC" }, &iv, d, encrypt, "PKCS5")?, a.s(3))
}

// ── AES ──

fn gmul(x: u128, y: u128) -> u128 {
    let (mut z, mut v) = (0, y);
    for i in (0..128).rev() {
        z ^= if x >> i & 1 == 1 { v } else { 0 };
        v = v >> 1 ^ if v & 1 == 1 { 0xe1 << 120 } else { 0 };
    }
    z
}
fn ghash(h: u128, aad: &[u8], d: &[u8]) -> u128 {
    let mut y = 0;
    for part in [aad, d] {
        for c in part.chunks(16) {
            let mut b = [0; 16];
            b[..c.len()].copy_from_slice(c);
            y = gmul(y ^ u128::from_be_bytes(b), h);
        }
    }
    gmul(y ^ ((aad.len() as u128 * 8) << 64) ^ (d.len() as u128 * 8), h)
}
/// Devuelve los datos y la etiqueta de autenticación.
fn gcm(b: &Block, iv: &[u8], aad: &[u8], mut d: Vec<u8>, encrypt: bool) -> (Vec<u8>, [u8; 16]) {
    let e = |n: u128| {
        let mut x = n.to_be_bytes();
        (b.enc)(&mut x);
        u128::from_be_bytes(x)
    };
    let h = e(0);
    let j = if iv.len() == 12 {
        let mut x = [0; 16];
        x[..12].copy_from_slice(iv);
        x[15] = 1;
        u128::from_be_bytes(x)
    } else {
        ghash(h, &[], iv)
    };
    let before = (!encrypt).then(|| ghash(h, aad, &d));
    let mut ctr = j as u32;
    for c in d.chunks_mut(16) {
        ctr = ctr.wrapping_add(1);
        xor(c, &e(j >> 32 << 32 | ctr as u128).to_be_bytes());
    }
    let s = before.unwrap_or_else(|| ghash(h, aad, &d));
    (d, (s ^ e(j)).to_be_bytes())
}
pub fn aes_encrypt(i: &[u8], a: &Args) -> Out {
    let (k, iv) = (a.key(0)?, a.key(1)?);
    let b = aes_block(&k)?;
    let (mode, none) = a.s(2).split_once('/').map_or((a.s(2), false), |m| (m.0, true));
    let d = to_bytes(i, a.s(3))?;
    if mode == "GCM" {
        let (d, tag) = gcm(&b, &iv, &a.key(5)?, d, true);
        let d = match a.s(6) {
            "Prepend" => [iv, d].concat(),
            "Append" => [d, iv].concat(),
            _ => d,
        };
        return Ok(format!("{}\n\nTag: {}", text(&show(d, a.s(4))?), hex(&tag, "")).into());
    }
    // Sin IV se usa uno de ceros, como hace CyberChef.
    let iv = if iv.is_empty() { vec![0; 16] } else { iv };
    let d = crypt(&b, mode, &iv, d, true, if none { "NO" } else { "PKCS5" })?;
    let d = match a.s(6) {
        "Prepend" if mode != "ECB" => [iv, d].concat(),
        "Append" if mode != "ECB" => [d, iv].concat(),
        _ => d,
    };
    show(d, a.s(4))
}
pub fn aes_decrypt(i: &[u8], a: &Args) -> Out {
    let b = aes_block(&a.key(0)?)?;
    let (mode, none) = a.s(3).split_once('/').map_or((a.s(3), false), |m| (m.0, true));
    let (mut iv, mut d) = (a.key(1)?, to_bytes(i, a.s(4))?);
    let n = a.n(2).max(0) as usize;
    if a.s(8) != "Off" && !a.s(8).is_empty() {
        if d.len() < n {
            return err("La entrada es más corta que el IV");
        }
        if a.s(8) == "From start" {
            let rest = d.split_off(n);
            iv = std::mem::replace(&mut d, rest);
        } else {
            iv = d.split_off(d.len() - n);
        }
    }
    if mode == "GCM" {
        let (d, tag) = gcm(&b, &iv, &a.key(7)?, d, false);
        let given = a.key(6)?;
        if given.is_empty() || given.len() > 16 || given != tag[..given.len()] {
            return err("La etiqueta GCM no coincide: revisa la clave, el IV y la etiqueta");
        }
        return show(d, a.s(5));
    }
    let iv = if iv.is_empty() { vec![0; 16] } else { iv };
    show(crypt(&b, mode, &iv, d, false, if none { "NO" } else { "PKCS5" })?, a.s(5))
}

pub fn aes_key_wrap(i: &[u8], a: &Args) -> Out {
    let (b, iv, d) = (aes_block(&a.key(0)?)?, a.key(1)?, to_bytes(i, a.s(2))?);
    if iv.len() != 8 || d.len() % 8 != 0 || d.len() < 16 {
        return err("El IV debe medir 8 bytes y la entrada, un múltiplo de 8 a partir de 16");
    }
    let mut x = [iv, d].concat();
    let n = x.len() / 8 - 1;
    for t in 1..=6 * n {
        let r = (t - 1) % n + 1;
        let mut w = [&x[..8], &x[r * 8..r * 8 + 8]].concat();
        (b.enc)(&mut w);
        xor(&mut w[..8], &(t as u64).to_be_bytes());
        x[..8].copy_from_slice(&w[..8]);
        x[r * 8..r * 8 + 8].copy_from_slice(&w[8..]);
    }
    show(x, a.s(3))
}
pub fn aes_key_unwrap(i: &[u8], a: &Args) -> Out {
    let (b, iv, mut x) = (aes_block(&a.key(0)?)?, a.key(1)?, to_bytes(i, a.s(2))?);
    if iv.len() != 8 || x.len() % 8 != 0 || x.len() < 24 {
        return err("El IV debe medir 8 bytes y la entrada, un múltiplo de 8 a partir de 24");
    }
    let n = x.len() / 8 - 1;
    for t in (1..=6 * n).rev() {
        let r = (t - 1) % n + 1;
        let mut w = [&x[..8], &x[r * 8..r * 8 + 8]].concat();
        xor(&mut w[..8], &(t as u64).to_be_bytes());
        (b.dec)(&mut w);
        x[..8].copy_from_slice(&w[..8]);
        x[r * 8..r * 8 + 8].copy_from_slice(&w[8..]);
    }
    if x[..8] != iv[..] {
        return err("El IV recuperado no coincide: revisa la clave");
    }
    show(x[8..].to_vec(), a.s(3))
}

// ── Fernet: AES-128-CBC con HMAC ──

fn fernet_key(a: &Args) -> Out {
    let k = data::base64_decode(a.s(0).trim(), "A-Za-z0-9-_=", true)?;
    if k.len() == 32 { Ok(k) } else { err("La clave Fernet debe ser de 32 bytes en Base64 para URL") }
}
pub fn fernet_encrypt(i: &[u8], a: &Args) -> Out {
    let k = fernet_key(a)?;
    let mut iv = [0; 16];
    getrandom::fill(&mut iv).map_err(|e| e.to_string())?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let d = crypt(&aes_block(&k[16..])?, "CBC", &iv, i.to_vec(), true, "PKCS5")?;
    let mut t = [vec![0x80], now.to_be_bytes().to_vec(), iv.to_vec(), d].concat();
    t.extend(stream::hmac("sha256", &k[..16], &t));
    Ok(data::base64_encode(&t, "A-Za-z0-9-_=").into())
}
pub fn fernet_decrypt(i: &[u8], a: &Args) -> Out {
    let k = fernet_key(a)?;
    let t = data::base64_decode(text(i).trim(), "A-Za-z0-9-_=", true)?;
    if t.len() < 57 || t[0] != 0x80 {
        return err("No es un token Fernet");
    }
    let (body, mac) = t.split_at(t.len() - 32);
    if stream::hmac("sha256", &k[..16], body) != mac {
        return err("La firma no coincide: revisa la clave");
    }
    crypt(&aes_block(&k[16..])?, "CBC", &body[9..25], body[25..].to_vec(), false, "PKCS5")
}

// ── TEA, XTEA y XXTEA ──

const DELTA: u32 = 0x9e37_79b9;
fn words(b: &[u8], little: bool) -> Vec<u32> {
    let f = if little { u32::from_le_bytes } else { u32::from_be_bytes };
    b.chunks_exact(4).map(|c| f(c.try_into().unwrap())).collect()
}
fn tea(k: &[u8], rounds: u32, x: bool) -> Result<Block, String> {
    if k.len() != 16 {
        return err(format!("La clave debe medir 16 bytes, no {}", k.len()));
    }
    let k: [u32; 4] = words(k, false).try_into().unwrap();
    let mix = |v: u32, a: u32, b: u32, s: u32| (v << 4).wrapping_add(a) ^ v.wrapping_add(s) ^ (v >> 5).wrapping_add(b);
    let xmix = |v: u32, s: u32, k: u32| (v << 4 ^ v >> 5).wrapping_add(v) ^ s.wrapping_add(k);
    let put = |b: &mut [u8], v: [u32; 2]| {
        b[..4].copy_from_slice(&v[0].to_be_bytes());
        b[4..].copy_from_slice(&v[1].to_be_bytes());
    };
    let enc = move |b: &mut [u8]| {
        let w = words(b, false);
        let (mut y, mut z, mut s) = (w[0], w[1], 0u32);
        for _ in 0..rounds {
            if x {
                y = y.wrapping_add(xmix(z, s, k[s as usize & 3]));
                s = s.wrapping_add(DELTA);
                z = z.wrapping_add(xmix(y, s, k[(s >> 11) as usize & 3]));
            } else {
                s = s.wrapping_add(DELTA);
                y = y.wrapping_add(mix(z, k[0], k[1], s));
                z = z.wrapping_add(mix(y, k[2], k[3], s));
            }
        }
        put(b, [y, z]);
    };
    let dec = move |b: &mut [u8]| {
        let w = words(b, false);
        let (mut y, mut z, mut s) = (w[0], w[1], DELTA.wrapping_mul(rounds));
        for _ in 0..rounds {
            if x {
                z = z.wrapping_sub(xmix(y, s, k[(s >> 11) as usize & 3]));
                s = s.wrapping_sub(DELTA);
                y = y.wrapping_sub(xmix(z, s, k[s as usize & 3]));
            } else {
                z = z.wrapping_sub(mix(y, k[2], k[3], s));
                y = y.wrapping_sub(mix(z, k[0], k[1], s));
                s = s.wrapping_sub(DELTA);
            }
        }
        put(b, [y, z]);
    };
    Ok(Block { size: 8, enc: Box::new(enc), dec: Box::new(dec), little_ctr: false })
}
fn xx_key(a: &Args) -> Result<Vec<u32>, String> {
    let mut k = a.key(0)?;
    k.resize(16, 0);
    Ok(words(&k, true))
}
fn xx_mix(z: u32, y: u32, s: u32, k: &[u32], p: usize, e: u32) -> u32 {
    (z >> 5 ^ y << 2).wrapping_add(y >> 3 ^ z << 4) ^ (s ^ y).wrapping_add(k[(p as u32 & 3 ^ e) as usize] ^ z)
}
pub fn xxtea_encrypt(i: &[u8], a: &Args) -> Out {
    if i.is_empty() {
        return Ok(vec![]);
    }
    let (k, mut d) = (xx_key(a)?, i.to_vec());
    d.resize(i.len().div_ceil(4) * 4, 0);
    let mut v = words(&d, true);
    v.push(i.len() as u32);
    let n = v.len();
    let (mut z, mut s) = (v[n - 1], 0u32);
    for _ in 0..6 + 52 / n {
        s = s.wrapping_add(DELTA);
        let e = s >> 2 & 3;
        for p in 0..n {
            v[p] = v[p].wrapping_add(xx_mix(z, v[(p + 1) % n], s, &k, p, e));
            z = v[p];
        }
    }
    Ok(v.into_iter().flat_map(u32::to_le_bytes).collect())
}
pub fn xxtea_decrypt(i: &[u8], a: &Args) -> Out {
    if i.is_empty() {
        return Ok(vec![]);
    }
    let (k, mut v) = (xx_key(a)?, words(i, true));
    let n = v.len();
    if n < 2 || i.len() % 4 != 0 {
        return err("La entrada debe ser múltiplo de 4 bytes, con 8 como mínimo");
    }
    let mut s = DELTA.wrapping_mul((6 + 52 / n) as u32);
    let mut y = v[0];
    while s != 0 {
        let e = s >> 2 & 3;
        for p in (0..n).rev() {
            v[p] = v[p].wrapping_sub(xx_mix(v[(p + n - 1) % n], y, s, &k, p, e));
            y = v[p];
        }
        s = s.wrapping_sub(DELTA);
    }
    let len = v.pop().unwrap() as usize;
    let mut out: Vec<u8> = v.into_iter().flat_map(u32::to_le_bytes).collect();
    if len > out.len() || out.len() - len > 3 {
        return err("No se pudo descifrar: revisa la clave");
    }
    out.truncate(len);
    Ok(out)
}

// ── RC6 y PRESENT ──

/// Palabras de 8 a 64 bits; basta con aritmética de 128.
fn rc6_block(key: &[u8], w: u32, r: usize) -> Block {
    let mask = (1u128 << w) - 1;
    let lg = w.ilog2();
    let shift = move |n: u128| (n & ((1 << lg) - 1)) as u32 % w;
    let rol = move |x: u128, n: u128| (x << shift(n) | x >> (w - shift(n))) & mask;
    let ror = move |x: u128, n: u128| (x >> shift(n) | x << (w - shift(n))) & mask;
    let bytes = (w / 8) as usize;
    let load = move |b: &[u8]| -> Vec<u128> {
        b.chunks(bytes).map(|c| c.iter().rev().fold(0, |a, b| a << 8 | *b as u128)).collect()
    };
    let store = move |b: &mut [u8], v: [u128; 4]| {
        for (c, v) in b.chunks_mut(bytes).zip(v) {
            c.copy_from_slice(&v.to_le_bytes()[..bytes]);
        }
    };
    let mut l = load(key);
    if l.is_empty() {
        l.push(0);
    }
    let (p, q) = (0xb7e1_5162_8aed_2a6a_u128 >> (64 - w) | 1, 0x9e37_79b9_7f4a_7c15_u128 >> (64 - w) | 1);
    let t = 2 * r + 4;
    let mut s: Vec<u128> = (0..t as u128).map(|i| (p + i * q) & mask).collect();
    let (mut a, mut b) = (0, 0);
    for n in 0..3 * t.max(l.len()) {
        let (i, j) = (n % t, n % l.len());
        s[i] = rol((s[i] + a + b) & mask, 3);
        a = s[i];
        l[j] = rol((l[j] + a + b) & mask, a + b);
        b = l[j];
    }
    let f = move |x: u128| rol(x.wrapping_mul(2 * x + 1) & mask, lg as u128);
    let s2 = s.clone();
    let enc = move |blk: &mut [u8]| {
        let v = load(blk);
        let (mut a, mut b, mut c, mut d) = (v[0], (v[1] + s[0]) & mask, v[2], (v[3] + s[1]) & mask);
        for i in 1..=r {
            let (t, u) = (f(b), f(d));
            a = (rol(a ^ t, u) + s[2 * i]) & mask;
            c = (rol(c ^ u, t) + s[2 * i + 1]) & mask;
            (a, b, c, d) = (b, c, d, a);
        }
        store(blk, [(a + s[2 * r + 2]) & mask, b, (c + s[2 * r + 3]) & mask, d]);
    };
    let sub = move |a: u128, b: u128| (a + mask + 1 - b) & mask;
    let dec = move |blk: &mut [u8]| {
        let s = &s2;
        let v = load(blk);
        let (mut a, mut b, mut c, mut d) = (sub(v[0], s[2 * r + 2]), v[1], sub(v[2], s[2 * r + 3]), v[3]);
        for i in (1..=r).rev() {
            (a, b, c, d) = (d, a, b, c);
            let (u, t) = (f(d), f(b));
            c = ror(sub(c, s[2 * i + 1]), t) ^ u;
            a = ror(sub(a, s[2 * i]), u) ^ t;
        }
        store(blk, [a, sub(b, s[0]), c, sub(d, s[1])]);
    };
    Block { size: bytes * 4, enc: Box::new(enc), dec: Box::new(dec), little_ctr: true }
}
pub fn rc6_encrypt(i: &[u8], a: &Args) -> Out {
    rc6(i, a, true)
}
pub fn rc6_decrypt(i: &[u8], a: &Args) -> Out {
    rc6(i, a, false)
}
fn rc6(i: &[u8], a: &Args, encrypt: bool) -> Out {
    let (w, r) = (a.n(6), a.n(7));
    if !(8..=64).contains(&w) || w % 8 != 0 || !(1..=255).contains(&r) {
        return err("La palabra debe medir de 8 a 64 bits, en múltiplos de 8, y las rondas ir de 1 a 255");
    }
    let d = to_bytes(i, a.s(3))?;
    if d.is_empty() {
        return Ok(vec![]);
    }
    let b = rc6_block(&a.key(0)?, w as u32, r as usize);
    let iv = a.key(1)?;
    let iv = if iv.is_empty() { vec![0; b.size] } else { iv };
    show(crypt(&b, a.s(2), &iv, d, encrypt, a.s(5))?, a.s(4))
}
fn present(k: &[u8]) -> Result<Block, String> {
    const S: [u64; 16] = [12, 5, 6, 11, 9, 0, 10, 13, 3, 14, 15, 8, 4, 7, 1, 2];
    let bits = match k.len() {
        10 | 16 => k.len() * 8,
        n => return err(format!("La clave de PRESENT debe medir 10 o 16 bytes, no {n}")),
    };
    let mask = u128::MAX >> (128 - bits);
    let mut r = k.iter().fold(0u128, |a, b| a << 8 | *b as u128);
    let mut keys = Vec::new();
    for i in 1..=32u128 {
        keys.push((r >> (bits - 64)) as u64);
        r = (r << 61 | r >> (bits - 61)) & mask;
        for n in 1..=if bits == 128 { 2 } else { 1 } {
            let at = bits - 4 * n;
            r = r & !(15 << at) | (S[(r >> at) as usize & 15] as u128) << at;
        }
        r ^= i << if bits == 128 { 62 } else { 15 };
    }
    let nibbles = |s: u64, t: &dyn Fn(u64) -> u64| (0..16).fold(0, |a, i| a | t(s >> (4 * i) & 15) << (4 * i));
    let at = |i: usize| if i == 63 { 63 } else { i * 16 % 63 };
    let k2 = keys.clone();
    let enc = move |b: &mut [u8]| {
        let mut s = u64::from_be_bytes(b[..].try_into().unwrap());
        for k in &keys[..31] {
            s = nibbles(s ^ k, &|n| S[n as usize]);
            s = (0..64).fold(0, |a, i| a | (s >> i & 1) << at(i));
        }
        b.copy_from_slice(&(s ^ keys[31]).to_be_bytes());
    };
    let dec = move |b: &mut [u8]| {
        let mut s = u64::from_be_bytes(b[..].try_into().unwrap()) ^ k2[31];
        for k in k2[..31].iter().rev() {
            s = (0..64).fold(0, |a, i| a | (s >> at(i) & 1) << i);
            s = nibbles(s, &|n| S.iter().position(|x| *x == n).unwrap() as u64) ^ k;
        }
        b.copy_from_slice(&s.to_be_bytes());
    };
    Ok(Block { size: 8, enc: Box::new(enc), dec: Box::new(dec), little_ctr: false })
}
