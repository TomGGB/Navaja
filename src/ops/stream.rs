//! Cifrados de flujo, Ascon, firmas y XOR.
use super::*;
use sha2::Digest;

pub fn hmac(alg: &str, key: &[u8], d: &[u8]) -> Vec<u8> {
    let h = |b: &[u8]| -> Vec<u8> {
        match alg {
            "sha1" => sha1::Sha1::digest(b).to_vec(),
            "sha384" => sha2::Sha384::digest(b).to_vec(),
            "sha512" => sha2::Sha512::digest(b).to_vec(),
            _ => sha2::Sha256::digest(b).to_vec(),
        }
    };
    let n = if matches!(alg, "sha384" | "sha512") { 128 } else { 64 };
    let mut k = if key.len() > n { h(key) } else { key.to_vec() };
    k.resize(n, 0);
    let with = |p: u8| k.iter().map(|b| b ^ p).collect::<Vec<u8>>();
    h(&[with(0x5c), h(&[with(0x36), d.to_vec()].concat())].concat())
}

struct Rc4([u8; 256], u8, u8);
impl Rc4 {
    fn new(k: &[u8], rounds: usize) -> Self {
        let mut s: [u8; 256] = std::array::from_fn(|i| i as u8);
        let mut j = 0u8;
        for _ in 0..rounds {
            for i in 0..256 {
                j = j.wrapping_add(s[i]).wrapping_add(k[i % k.len()]);
                s.swap(i, j as usize);
            }
        }
        Rc4(s, 0, 0)
    }
    fn next(&mut self) -> u8 {
        self.1 = self.1.wrapping_add(1);
        self.2 = self.2.wrapping_add(self.0[self.1 as usize]);
        self.0.swap(self.1 as usize, self.2 as usize);
        self.0[self.0[self.1 as usize].wrapping_add(self.0[self.2 as usize]) as usize]
    }
}
fn rc4_run(i: &[u8], a: &Args, drop: i64) -> Out {
    let k = a.key(0)?;
    if k.is_empty() {
        return err("Escribe una clave");
    }
    let mut r = Rc4::new(&k, 1);
    (0..drop.clamp(0, 1 << 20) * 4).for_each(|_| {
        r.next();
    });
    let out = to_bytes(i, a.s(1))?.iter().map(|b| b ^ r.next()).collect();
    show(out, a.s(2))
}
pub fn rc4(i: &[u8], a: &Args) -> Out {
    rc4_run(i, a, 0)
}
pub fn rc4_drop(i: &[u8], a: &Args) -> Out {
    rc4_run(i, a, a.n(3))
}
pub fn ciphersaber2_encrypt(i: &[u8], a: &Args) -> Out {
    let mut iv = [0; 10];
    getrandom::fill(&mut iv).map_err(|e| e.to_string())?;
    let mut r = Rc4::new(&[a.key(0)?, iv.to_vec()].concat(), a.n(1).clamp(1, 1000) as usize);
    Ok(iv.into_iter().chain(i.iter().map(|b| b ^ r.next())).collect())
}
pub fn ciphersaber2_decrypt(i: &[u8], a: &Args) -> Out {
    let (iv, d) = i.split_at_checked(10).ok_or("Faltan los 10 bytes del IV")?;
    let mut r = Rc4::new(&[a.key(0)?, iv.to_vec()].concat(), a.n(1).clamp(1, 1000) as usize);
    Ok(d.iter().map(|b| b ^ r.next()).collect())
}

// ── Salsa20 y ChaCha ──

fn le(b: &[u8]) -> Vec<u32> {
    b.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect()
}
fn sigma(k: &[u8]) -> Vec<u32> {
    le(if k.len() == 32 { b"expand 32-byte k" } else { b"expand 16-byte k" })
}
fn salsa_rounds(x: &mut [u32; 16], rounds: i64) {
    let mut q = |a: usize, b: usize, c: usize, d: usize| {
        x[b] ^= x[a].wrapping_add(x[d]).rotate_left(7);
        x[c] ^= x[b].wrapping_add(x[a]).rotate_left(9);
        x[d] ^= x[c].wrapping_add(x[b]).rotate_left(13);
        x[a] ^= x[d].wrapping_add(x[c]).rotate_left(18);
    };
    for _ in 0..rounds / 2 {
        for (a, b, c, d) in [(0, 4, 8, 12), (5, 9, 13, 1), (10, 14, 2, 6), (15, 3, 7, 11)] {
            q(a, b, c, d);
        }
        for (a, b, c, d) in [(0, 1, 2, 3), (5, 6, 7, 4), (10, 11, 8, 9), (15, 12, 13, 14)] {
            q(a, b, c, d);
        }
    }
}
fn salsa_state(k: &[u8], mid: [u32; 4]) -> [u32; 16] {
    let (s, lo, hi) = (sigma(k), le(&k[..16]), le(&k[k.len() - 16..]));
    [s[0], lo[0], lo[1], lo[2], lo[3], s[1], mid[0], mid[1], mid[2], mid[3], s[2], hi[0], hi[1], hi[2], hi[3], s[3]]
}
fn chacha_rounds(x: &mut [u32; 16], rounds: i64) {
    for _ in 0..rounds / 2 {
        for (a, b, c, d) in [
            (0, 4, 8, 12),
            (1, 5, 9, 13),
            (2, 6, 10, 14),
            (3, 7, 11, 15),
            (0, 5, 10, 15),
            (1, 6, 11, 12),
            (2, 7, 8, 13),
            (3, 4, 9, 14),
        ] {
            for (r1, r2) in [(16, 12), (8, 7)] {
                x[a] = x[a].wrapping_add(x[b]);
                x[d] = (x[d] ^ x[a]).rotate_left(r1);
                x[c] = x[c].wrapping_add(x[d]);
                x[b] = (x[b] ^ x[c]).rotate_left(r2);
            }
        }
    }
}
fn keystream(d: Vec<u8>, start: u64, block: impl Fn(u64) -> [u32; 16], rounds: impl Fn(&mut [u32; 16])) -> Vec<u8> {
    let mut d = d;
    for (n, c) in d.chunks_mut(64).enumerate() {
        let s = block(start.wrapping_add(n as u64));
        let mut x = s;
        rounds(&mut x);
        let k = x.iter().zip(s).flat_map(|(a, b)| a.wrapping_add(b).to_le_bytes());
        c.iter_mut().zip(k).for_each(|(a, b)| *a ^= b);
    }
    d
}
fn salsa_args(a: &Args, nonces: &[usize]) -> Result<(Vec<u8>, Vec<u8>), String> {
    let (k, mut n) = (a.key(0)?, a.key(1)?);
    if !matches!(k.len(), 16 | 32) {
        return err(format!("La clave debe medir 16 o 32 bytes, no {}", k.len()));
    }
    if a.s(1).starts_with("Integer") {
        n.resize(*nonces.last().unwrap(), 0);
    }
    if !nonces.contains(&n.len()) {
        return err(format!("El nonce debe medir {nonces:?} bytes, no {}", n.len()));
    }
    Ok((k, n))
}
pub fn salsa20(i: &[u8], a: &Args) -> Out {
    let (k, n) = salsa_args(a, &[8])?;
    let (n, r) = (le(&n), a.n(3));
    let f = |c: u64| salsa_state(&k, [n[0], n[1], c as u32, (c >> 32) as u32]);
    show(keystream(to_bytes(i, a.s(4))?, a.n(2) as u64, f, |x| salsa_rounds(x, r)), a.s(5))
}
pub fn xsalsa20(i: &[u8], a: &Args) -> Out {
    let (k, n) = salsa_args(a, &[24])?;
    let (n, r) = (le(&n), a.n(3));
    let mut x = salsa_state(&k, [n[0], n[1], n[2], n[3]]);
    salsa_rounds(&mut x, r);
    let sub: Vec<u8> = [0, 5, 10, 15, 6, 7, 8, 9].iter().flat_map(|j| x[*j].to_le_bytes()).collect();
    let f = |c: u64| salsa_state(&sub, [n[4], n[5], c as u32, (c >> 32) as u32]);
    show(keystream(to_bytes(i, a.s(4))?, a.n(2) as u64, f, |x| salsa_rounds(x, r)), a.s(5))
}
pub fn chacha(i: &[u8], a: &Args) -> Out {
    let (k, n) = salsa_args(a, &[8, 12])?;
    let (n, r) = (le(&n), a.n(3));
    let f = |c: u64| {
        let mut s = [sigma(&k), le(&k[..16]), le(&k[k.len() - 16..]), vec![c as u32]].concat();
        if n.len() == 2 {
            s.push((c >> 32) as u32);
        }
        s.extend(&n);
        s.try_into().unwrap()
    };
    show(keystream(to_bytes(i, a.s(4))?, a.n(2) as u64, f, |x| chacha_rounds(x, r)), a.s(5))
}

// ── Rabbit (RFC 4503) ──

struct Rabbit {
    x: [u32; 8],
    c: [u32; 8],
    b: u32,
}
impl Rabbit {
    fn step(&mut self) {
        const A: [u32; 3] = [0x4d34d34d, 0xd34d34d3, 0x34d34d34];
        for j in 0..8 {
            let t = self.c[j] as u64 + A[j % 3] as u64 + self.b as u64;
            self.b = (t >> 32) as u32;
            self.c[j] = t as u32;
        }
        let g: [u32; 8] = std::array::from_fn(|j| {
            let s = self.x[j].wrapping_add(self.c[j]) as u64;
            ((s * s) ^ ((s * s) >> 32)) as u32
        });
        self.x = std::array::from_fn(|j| {
            let (p, q) = (g[(j + 7) % 8], g[(j + 6) % 8]);
            if j % 2 == 0 {
                g[j].wrapping_add(p.rotate_left(16)).wrapping_add(q.rotate_left(16))
            } else {
                g[j].wrapping_add(p.rotate_left(8)).wrapping_add(q)
            }
        });
    }
}
pub fn rabbit(i: &[u8], a: &Args) -> Out {
    let (mut k, mut iv, little) = (a.key(0)?, a.key(1)?, a.s(2) == "Little");
    if k.len() != 16 || !matches!(iv.len(), 0 | 8) {
        return err("La clave debe medir 16 bytes, y el IV 8 o ninguno");
    }
    if !little {
        k.reverse();
        iv.reverse();
    }
    let k: Vec<u32> = k.chunks(2).map(|c| (c[1] as u32) << 8 | c[0] as u32).collect();
    let w = |a: usize, b: usize| k[a % 8] << 16 | k[b % 8];
    let mut r = Rabbit {
        x: std::array::from_fn(|j| if j % 2 == 0 { w(j + 1, j) } else { w(j + 5, j + 4) }),
        c: std::array::from_fn(|j| if j % 2 == 0 { w(j + 4, j + 5) } else { w(j, j + 1) }),
        b: 0,
    };
    (0..4).for_each(|_| r.step());
    (0..8).for_each(|j| r.c[j] ^= r.x[(j + 4) % 8]);
    if iv.len() == 8 {
        let v = le(&iv);
        let (i0, i2) = (v[0], v[1]);
        let four = [i0, i2 & 0xffff_0000 | i0 >> 16, i2, i2 << 16 | i0 & 0xffff];
        (0..8).for_each(|j| r.c[j] ^= four[j % 4]);
        (0..4).for_each(|_| r.step());
    }
    let mut d = to_bytes(i, a.s(3))?;
    for c in d.chunks_mut(16) {
        r.step();
        let x = &r.x;
        let mut s: Vec<u8> = [
            x[0] ^ x[5] >> 16 ^ x[3] << 16,
            x[2] ^ x[7] >> 16 ^ x[5] << 16,
            x[4] ^ x[1] >> 16 ^ x[7] << 16,
            x[6] ^ x[3] >> 16 ^ x[1] << 16,
        ]
        .iter()
        .flat_map(|w| w.to_le_bytes())
        .collect();
        if !little {
            s.reverse();
            s = s[16 - c.len()..].to_vec();
        }
        c.iter_mut().zip(s).for_each(|(a, b)| *a ^= b);
    }
    show(d, a.s(4))
}

// ── Ascon-AEAD128 (NIST SP 800-232) ──

fn ascon_p(s: &mut [u64; 5], rounds: u64) {
    for r in 12 - rounds..12 {
        s[2] ^= 0xf0 - r * 0x10 + r;
        s[0] ^= s[4];
        s[4] ^= s[3];
        s[2] ^= s[1];
        let t: [u64; 5] = std::array::from_fn(|i| s[i] ^ (!s[(i + 1) % 5] & s[(i + 2) % 5]));
        *s = t;
        s[1] ^= s[0];
        s[0] ^= s[4];
        s[3] ^= s[2];
        s[2] = !s[2];
        for (x, (a, b)) in s.iter_mut().zip([(19, 28), (61, 39), (1, 6), (10, 17), (7, 41)]) {
            *x ^= x.rotate_right(a) ^ x.rotate_right(b);
        }
    }
}
fn ascon(k: &[u8], n: &[u8], ad: &[u8], d: &[u8], encrypt: bool) -> (Vec<u8>, Vec<u8>) {
    let w = |b: &[u8]| b.iter().rev().fold(0u64, |a, b| a << 8 | *b as u64);
    let (k0, k1) = (w(&k[..8]), w(&k[8..]));
    let mut s = [0x0000_1000_808c_0001, k0, k1, w(&n[..8]), w(&n[8..])];
    ascon_p(&mut s, 12);
    s[3] ^= k0;
    s[4] ^= k1;
    let absorb = |s: &mut [u64; 5], c: &[u8]| {
        for (i, b) in c.iter().enumerate() {
            s[i / 8] ^= (*b as u64) << (8 * (i % 8));
        }
        if c.len() < 16 {
            s[c.len() / 8] ^= 1 << (8 * (c.len() % 8));
        }
    };
    if !ad.is_empty() {
        for c in ad.chunks(16) {
            absorb(&mut s, c);
            ascon_p(&mut s, 8);
        }
        if ad.len() % 16 == 0 {
            absorb(&mut s, &[]);
            ascon_p(&mut s, 8);
        }
    }
    s[4] ^= 1 << 63;
    let mut out = Vec::with_capacity(d.len());
    let mut parts: Vec<&[u8]> = d.chunks(16).collect();
    if d.len() % 16 == 0 {
        parts.push(&[]);
    }
    for (n, c) in parts.iter().enumerate() {
        let o: Vec<u8> = c.iter().enumerate().map(|(i, b)| b ^ (s[i / 8] >> (8 * (i % 8))) as u8).collect();
        absorb(&mut s, if encrypt { c } else { &o });
        out.extend(o);
        if n + 1 < parts.len() {
            ascon_p(&mut s, 8);
        }
    }
    s[2] ^= k0;
    s[3] ^= k1;
    ascon_p(&mut s, 12);
    (out, [(s[3] ^ k0).to_le_bytes(), (s[4] ^ k1).to_le_bytes()].concat())
}
/// Clave, nonce y datos asociados.
fn ascon_args(a: &Args) -> Result<[Vec<u8>; 3], String> {
    let (k, n) = (a.key(0)?, a.key(1)?);
    if k.len() != 16 || n.len() != 16 {
        return err("La clave y el nonce deben medir 16 bytes");
    }
    Ok([k, n, a.key(2)?])
}
pub fn ascon_encrypt(i: &[u8], a: &Args) -> Out {
    let [k, n, ad] = ascon_args(a)?;
    let (d, tag) = ascon(&k, &n, &ad, &to_bytes(i, a.s(3))?, true);
    show([d, tag].concat(), a.s(4))
}
pub fn ascon_decrypt(i: &[u8], a: &Args) -> Out {
    let [k, n, ad] = ascon_args(a)?;
    let d = to_bytes(i, a.s(3))?;
    let (d, tag) = d.split_at_checked(d.len().wrapping_sub(16)).ok_or("Falta la etiqueta de 16 bytes")?;
    let (out, t) = ascon(&k, &n, &ad, d, false);
    if t != tag {
        return err("La etiqueta no coincide: revisa la clave, el nonce y los datos asociados");
    }
    show(out, a.s(4))
}

// ── XOR y fuerza bruta ──

fn xor_with(i: &[u8], mut k: Vec<u8>, scheme: &str, keep_null: bool) -> Vec<u8> {
    if k.is_empty() {
        k.push(0);
    }
    let n = k.len();
    let f = |(j, o): (usize, &u8)| {
        let key = if scheme == "Cascade" { *i.get(j + 1).unwrap_or(&0) } else { k[j % n] };
        if keep_null && (*o == 0 || *o == key) {
            return *o;
        }
        let x = o ^ key;
        match scheme {
            "Input differential" => k[j % n] = *o,
            "Output differential" => k[j % n] = x,
            _ => {}
        }
        x
    };
    i.iter().enumerate().map(f).collect()
}
pub fn xor(i: &[u8], a: &Args) -> Out {
    Ok(xor_with(i, a.key(0)?, a.s(1), a.b(2)))
}
fn one_line(b: &[u8]) -> String {
    let f = |c: char| match c {
        '\n' => "\\n".to_string(),
        '\r' => "\\r".to_string(),
        '\t' => "\\t".to_string(),
        c if c.is_control() => ".".to_string(),
        c => c.to_string(),
    };
    text(b).chars().map(f).collect()
}
fn sample(i: &[u8], len: i64, from: i64) -> &[u8] {
    let from = (from.max(0) as usize).min(i.len());
    &i[from..(from + len.max(0) as usize).min(i.len())]
}
fn candidate(out: &mut String, b: &[u8], crib: &str, label: String) {
    let s = one_line(b);
    if s.to_lowercase().contains(&crib.to_lowercase()) {
        *out += &format!("{label}{s}\n");
    }
}
pub fn xor_brute_force(i: &[u8], a: &Args) -> Out {
    let n = a.n(0);
    if !(1..=2).contains(&n) {
        return err("La clave puede medir 1 o 2 bytes");
    }
    let (s, mut out) = (sample(i, a.n(1), a.n(2)), String::new());
    for k in 1..1u32 << (8 * n) {
        let r = xor_with(s, k.to_be_bytes()[4 - n as usize..].to_vec(), a.s(3), a.b(4));
        let label = if a.b(5) { format!("Key = {k:0w$x}: ", w = 2 * n as usize) } else { String::new() };
        if a.b(6) && one_line(&r).to_lowercase().contains(&a.s(7).to_lowercase()) {
            out += &format!("{label}{}\n", hex(&r, " "));
        } else if !a.b(6) {
            candidate(&mut out, &r, a.s(7), label);
        }
    }
    Ok(out.trim_end().into())
}
fn rot(b: u8, low: bool, up: bool, num: bool, n: i64) -> u8 {
    let f = |base: u8, m: i64| base + (b as i64 - base as i64 + n).rem_euclid(m) as u8;
    match b {
        b'a'..=b'z' if low => f(b'a', 26),
        b'A'..=b'Z' if up => f(b'A', 26),
        b'0'..=b'9' if num => f(b'0', 10),
        _ => b,
    }
}
fn rot_ascii(b: u8, n: i64) -> u8 {
    if (33..=126).contains(&b) { 33 + (b as i64 - 33 + n).rem_euclid(94) as u8 } else { b }
}
pub fn rot13(i: &[u8], a: &Args) -> Out {
    Ok(i.iter().map(|b| rot(*b, a.b(0), a.b(1), a.b(2), a.n(3) % 260)).collect())
}
pub fn rot47(i: &[u8], a: &Args) -> Out {
    Ok(i.iter().map(|b| rot_ascii(*b, a.n(0) % 94)).collect())
}
pub fn rot13_brute_force(i: &[u8], a: &Args) -> Out {
    let (s, mut out) = (sample(i, a.n(3), a.n(4)), String::new());
    for n in 1..26 {
        let r: Vec<u8> = s.iter().map(|b| rot(*b, a.b(0), a.b(1), a.b(2), n)).collect();
        candidate(&mut out, &r, a.s(6), if a.b(5) { format!("Amount = {n:2}: ") } else { String::new() });
    }
    Ok(out.trim_end().into())
}
pub fn rot47_brute_force(i: &[u8], a: &Args) -> Out {
    let (s, mut out) = (sample(i, a.n(0), a.n(1)), String::new());
    for n in 1..94 {
        let r: Vec<u8> = s.iter().map(|b| rot_ascii(*b, n)).collect();
        candidate(&mut out, &r, a.s(3), if a.b(2) { format!("Amount = {n:2}: ") } else { String::new() });
    }
    Ok(out.trim_end().into())
}
pub fn not(i: &[u8], _: &Args) -> Out {
    Ok(i.iter().map(|b| !b).collect())
}
pub fn bit_shift_left(i: &[u8], a: &Args) -> Out {
    Ok(i.iter().map(|b| b << a.n(0).clamp(0, 7)).collect())
}
pub fn bit_shift_right(i: &[u8], a: &Args) -> Out {
    let n = a.n(0).clamp(0, 7);
    let f = |b: &u8| if a.s(1).starts_with("Arith") { b >> n ^ b & 0x80 } else { b >> n };
    Ok(i.iter().map(f).collect())
}

// ── Tokens firmados ──

fn b64url(b: &[u8]) -> String {
    data::base64_encode(b, "A-Za-z0-9-_")
}
pub fn jwt_sign(i: &[u8], a: &Args) -> Out {
    let (body, alg) = (json(i)?, a.s(1));
    let mut head = serde_json::json!({"alg": if alg == "None" { "none" } else { alg }, "typ": "JWT"});
    let extra = if a.s(2).trim().is_empty() { serde_json::json!({}) } else { json(a.s(2).as_bytes())? };
    for (k, v) in extra.as_object().ok_or("La cabecera debe ser un objeto JSON")? {
        head[k] = v.clone();
    }
    let t = format!("{}.{}", b64url(head.to_string().as_bytes()), b64url(body.to_string().as_bytes()));
    let sign = match alg {
        "None" => String::new(),
        a if !a.starts_with("HS") => return err("Solo se admiten HS256, HS384, HS512 y None"),
        _ => b64url(&hmac(&alg.replace("HS", "sha"), a.s(0).as_bytes(), t.as_bytes())),
    };
    Ok(format!("{t}.{sign}").into())
}
pub fn jwt_decode(i: &[u8], _: &Args) -> Out {
    let s = text(i);
    let s = s.trim();
    let s = s.strip_prefix("Bearer ").unwrap_or(s);
    let p: Vec<&str> = s.split('.').collect();
    if p.len() != 3 {
        return err("Un JWT tiene tres partes separadas por puntos");
    }
    json(&data::base64_decode(p[0], "A-Za-z0-9-_", true)?)?;
    pretty(&json(&data::base64_decode(p[1], "A-Za-z0-9-_", true)?)?)
}
pub fn flask_session_decode(i: &[u8], a: &Args) -> Out {
    let s = text(i);
    let s = s.trim();
    // Un punto inicial indica que el contenido está comprimido con zlib.
    let (zip, s) = s.strip_prefix('.').map_or((false, s), |s| (true, s));
    let p: Vec<&str> = s.split('.').collect();
    if p.len() != 3 {
        return err("Una sesión de Flask tiene tres partes: datos, fecha y firma");
    }
    let mut d = data::base64_decode(p[0], "A-Za-z0-9-_", true)?;
    if zip {
        d = pack::zlib_inflate(&d, &Args(&[]))?;
    }
    let v = json(&d)?;
    if !a.b(0) {
        return pretty(&v);
    }
    let t = data::base64_decode(p[1], "A-Za-z0-9-_", true)?.iter().fold(0u64, |a, b| a << 8 | *b as u64);
    pretty(&serde_json::json!({"payload": v, "timestamp": t}))
}
pub fn flask_session_sign(i: &[u8], a: &Args) -> Out {
    let (k, salt, alg) = (a.key(0)?, a.key(1)?, a.s(2));
    if k.is_empty() {
        return err("Escribe la clave secreta");
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) as u32;
    let t = format!("{}.{}", b64url(json(i)?.to_string().as_bytes()), b64url(&now.to_be_bytes()));
    let sign = hmac(alg, &hmac(alg, &k, &salt), t.as_bytes());
    Ok(format!("{t}.{}", b64url(&sign)).into())
}
