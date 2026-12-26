//! Cifrados clásicos y juegos de letras.
use super::*;

pub fn affine(i: &[u8], a: i64, b: i64) -> Vec<u8> {
    let f = |c: &u8| {
        let base = if c.is_ascii_lowercase() { b'a' } else { b'A' };
        if c.is_ascii_alphabetic() { base + (a * (c - base) as i64 + b).rem_euclid(26) as u8 } else { *c }
    };
    i.iter().map(f).collect()
}
fn affine_args(a: &Args) -> Result<(i64, i64), String> {
    let n = |i| a.s(i).trim().parse::<i64>().map_err(|_| "Los valores a y b deben ser enteros".to_string());
    Ok((n(0)?.rem_euclid(26), n(1)?.rem_euclid(26)))
}
pub fn affine_cipher_encode(i: &[u8], a: &Args) -> Out {
    let (x, y) = affine_args(a)?;
    Ok(affine(i, x, y))
}
pub fn affine_cipher_decode(i: &[u8], a: &Args) -> Out {
    let (x, y) = affine_args(a)?;
    let inv = (1..26).find(|n| n * x % 26 == 1).ok_or("El valor de a debe ser coprimo con 26")?;
    Ok(affine(i, inv, -inv * y))
}
pub fn atbash_cipher(i: &[u8], _: &Args) -> Out {
    Ok(affine(i, 25, 25))
}
fn vigenere(i: &[u8], a: &Args, sign: i64) -> Out {
    let k = a.s(0).to_lowercase();
    if k.is_empty() || !k.bytes().all(|b| b.is_ascii_lowercase()) {
        return err("La clave debe contener solo letras sin acento");
    }
    let mut n = 0;
    let f = |c: &u8| {
        if !c.is_ascii_alphabetic() {
            return *c;
        }
        n += 1;
        affine(&[*c], 1, sign * (k.as_bytes()[(n - 1) % k.len()] - b'a') as i64)[0]
    };
    Ok(i.iter().map(f).collect())
}
pub fn vigenere_encode(i: &[u8], a: &Args) -> Out {
    vigenere(i, a, 1)
}
pub fn vigenere_decode(i: &[u8], a: &Args) -> Out {
    vigenere(i, a, -1)
}
pub fn a1z26_cipher_encode(i: &[u8], a: &Args) -> Out {
    let n = i.iter().filter(|c| c.is_ascii_alphabetic()).map(|c| (c.to_ascii_lowercase() - 96).to_string());
    Ok(n.collect::<Vec<_>>().join(delim(a.s(0))).into())
}
pub fn a1z26_cipher_decode(i: &[u8], a: &Args) -> Out {
    let f = |t: &str| match t.trim().parse::<u8>() {
        Ok(n @ 1..=26) => Ok(96 + n),
        _ => err("Todos los números deben estar entre 1 y 26"),
    };
    text(i).split(delim(a.s(0))).filter(|t| !t.trim().is_empty()).map(f).collect()
}

fn rail_order(n: usize, a: &Args) -> Result<Vec<usize>, String> {
    let (k, o) = (a.n(0), a.n(1));
    if k < 2 || k as usize > n || o < 0 {
        return err("La clave debe ser 2 o más, sin superar la longitud del texto, y el desplazamiento, positivo");
    }
    let cycle = (k - 1) * 2;
    let on = |y: i64, x: i64| (y + x + o) % cycle == 0 || (y - x - o) % cycle == 0;
    Ok((0..k).flat_map(|y| (0..n).filter(move |x| on(y, *x as i64))).collect())
}
pub fn rail_fence_cipher_encode(i: &[u8], a: &Args) -> Out {
    let c: Vec<char> = text(i).chars().collect();
    Ok(rail_order(c.len(), a)?.into_iter().map(|x| c[x]).collect::<String>().into())
}
pub fn rail_fence_cipher_decode(i: &[u8], a: &Args) -> Out {
    let c: Vec<char> = text(i).chars().collect();
    let mut out = c.clone();
    rail_order(c.len(), a)?.into_iter().zip(&c).for_each(|(x, c)| out[x] = *c);
    Ok(out.into_iter().collect::<String>().into())
}
pub fn caesar_box_cipher(i: &[u8], a: &Args) -> Out {
    let h = a.n(0).clamp(1, 1 << 20) as usize;
    let c: Vec<char> = text(i).chars().filter(|c| *c != ' ').collect();
    Ok((0..h).flat_map(|r| c.iter().skip(r).step_by(h)).collect::<String>().into())
}

fn bifid(i: &[u8], a: &Args, encode: bool) -> Out {
    let key = a.s(0).to_uppercase().replace('J', "I");
    if !key.bytes().all(|b| b.is_ascii_uppercase()) {
        return err("La clave debe contener solo letras sin acento");
    }
    let mut sq = String::new();
    (key + "ABCDEFGHIKLMNOPQRSTUVWXYZ").chars().for_each(|c| {
        if !sq.contains(c) {
            sq.push(c);
        }
    });
    let s = text(i).replace('J', "I").replace('j', "i");
    let at: Vec<usize> = s.chars().filter_map(|c| sq.find(c.to_ascii_uppercase())).collect();
    let n = at.len();
    let mixed: Vec<usize> = if encode {
        let t: Vec<usize> = at.iter().map(|p| p / 5).chain(at.iter().map(|p| p % 5)).collect();
        t.chunks(2).map(|c| c[0] * 5 + c[1]).collect()
    } else {
        let t: Vec<usize> = at.iter().flat_map(|p| [p / 5, p % 5]).collect();
        (0..n).map(|j| t[j] * 5 + t[n + j]).collect()
    };
    let mut it = mixed.into_iter().map(|p| sq.as_bytes()[p] as char);
    let f = |c: char| match c {
        'a'..='z' => it.next().unwrap().to_ascii_lowercase(),
        'A'..='Z' => it.next().unwrap(),
        _ => c,
    };
    Ok(s.chars().map(f).collect::<String>().into())
}
pub fn bifid_cipher_encode(i: &[u8], a: &Args) -> Out {
    bifid(i, a, true)
}
pub fn bifid_cipher_decode(i: &[u8], a: &Args) -> Out {
    bifid(i, a, false)
}

pub fn cetacean_cipher_encode(i: &[u8], _: &Args) -> Out {
    let f = |u: u16| match u {
        32 => " ".to_string(),
        _ => format!("{u:016b}").replace('0', "E").replace('1', "e"),
    };
    Ok(text(i).encode_utf16().map(f).collect::<String>().into())
}
pub fn cetacean_cipher_decode(i: &[u8], _: &Args) -> Out {
    let bits: String = i
        .iter()
        .map(|c| {
            if *c == b' ' {
                "0000000000100000"
            } else if *c == b'e' {
                "1"
            } else {
                "0"
            }
        })
        .collect();
    let u: Vec<u16> = bits.as_bytes().chunks(16).map(|c| c.iter().fold(0, |a, b| a << 1 | (b - b'0') as u16)).collect();
    Ok(String::from_utf16_lossy(&u).into())
}
pub fn substitute(i: &[u8], a: &Args) -> Out {
    let (p, c) = (expand(a.s(0)), expand(a.s(1)));
    if p.len() != c.len() {
        return err(format!("Los dos alfabetos deben medir lo mismo ({} y {})", p.len(), c.len()));
    }
    let get = |x: char| p.iter().rposition(|y| *y == x).map(|n| c[n]);
    let f = |x: char| {
        if let Some(y) = get(x) {
            return y;
        }
        match a.b(2) {
            true if x.is_lowercase() => get(x.to_ascii_uppercase()).map_or(x, |y| y.to_ascii_lowercase()),
            true => get(x.to_ascii_lowercase()).map_or(x, |y| y.to_ascii_uppercase()),
            false => x,
        }
    };
    Ok(text(i).chars().map(f).collect::<String>().into())
}

// ── Bacon y Morse ──

const BACON: &str = "ABCDEFGHIKLMNOPQRSTUWXYZ";
pub fn bacon_cipher_encode(i: &[u8], a: &Args) -> Out {
    let full = a.s(0) == "Complete";
    let mut s = String::new();
    for c in text(i).chars() {
        let u = match c.to_ascii_uppercase() {
            'J' if !full => 'I',
            'V' if !full => 'U',
            u => u,
        };
        if c.is_ascii_alphabetic() {
            let n = if full { u as usize - 65 } else { BACON.find(u).unwrap() };
            s += &format!("{n:05b}");
        } else if a.b(2) {
            s.push(c);
        }
    }
    if a.b(3) {
        s = s
            .chars()
            .map(|c| {
                if c == '0' {
                    '1'
                } else if c == '1' {
                    '0'
                } else {
                    c
                }
            })
            .collect();
    }
    if !a.b(2) {
        s = s.as_bytes().chunks(5).map(text).collect::<Vec<_>>().join(" ");
    }
    if a.s(1) == "A/B" {
        s = s.replace('0', "A").replace('1', "B");
    }
    Ok(s.into())
}
pub fn bacon_cipher_decode(i: &[u8], a: &Args) -> Out {
    let s = text(i);
    let letters = |f: fn(char) -> Option<bool>| s.chars().filter_map(f).collect::<Vec<bool>>();
    let bits = match a.s(1) {
        "A/B" => letters(|c| match c {
            'A' | 'a' => Some(false),
            'B' | 'b' => Some(true),
            _ => None,
        }),
        "Case" => letters(|c| c.is_ascii_alphabetic().then(|| c.is_ascii_uppercase())),
        "0/1" => letters(|c| match c {
            '0' => Some(false),
            '1' => Some(true),
            _ => None,
        }),
        _ => s.split_whitespace().map(|w| w.chars().next().unwrap().to_ascii_uppercase() >= 'N').collect(),
    };
    let alpha: Vec<char> = if a.s(0) == "Complete" { ('A'..='Z').collect() } else { BACON.chars().collect() };
    let f = |c: &[bool]| alpha.get(c.iter().fold(0, |x, b| x << 1 | usize::from(*b ^ a.b(2)))).copied().unwrap_or('?');
    Ok(bits.chunks_exact(5).map(f).collect::<String>().into())
}
const MORSE: &[(char, &str)] = &[
    ('A', ".-"),
    ('B', "-..."),
    ('C', "-.-."),
    ('D', "-.."),
    ('E', "."),
    ('F', "..-."),
    ('G', "--."),
    ('H', "...."),
    ('I', ".."),
    ('J', ".---"),
    ('K', "-.-"),
    ('L', ".-.."),
    ('M', "--"),
    ('N', "-."),
    ('O', "---"),
    ('P', ".--."),
    ('Q', "--.-"),
    ('R', ".-."),
    ('S', "..."),
    ('T', "-"),
    ('U', "..-"),
    ('V', "...-"),
    ('W', ".--"),
    ('X', "-..-"),
    ('Y', "-.--"),
    ('Z', "--.."),
    ('1', ".----"),
    ('2', "..---"),
    ('3', "...--"),
    ('4', "....-"),
    ('5', "....."),
    ('6', "-...."),
    ('7', "--..."),
    ('8', "---.."),
    ('9', "----."),
    ('0', "-----"),
    ('.', ".-.-.-"),
    (',', "--..--"),
    (':', "---..."),
    (';', "-.-.-."),
    ('!', "-.-.--"),
    ('?', "..--.."),
    ('\'', ".----."),
    ('"', ".-..-."),
    ('/', "-..-."),
    ('-', "-....-"),
    ('+', ".-.-."),
    ('(', "-.--."),
    (')', "-.--.-"),
    ('@', ".--.-."),
    ('=', "-...-"),
    ('&', ".-..."),
    ('_', "..--.-"),
    ('$', "...-..-"),
    (' ', "......."),
];
pub fn to_morse_code(i: &[u8], a: &Args) -> Out {
    let (dash, dot) = a.s(0).split_once('/').unwrap_or(("-", "."));
    let letter = |c: char| {
        let m = MORSE.iter().find(|m| m.0 == c.to_ascii_uppercase()).map_or("", |m| m.1);
        m.chars().map(|c| if c == '-' { dash } else { dot }).collect::<String>()
    };
    let word = |w: &str| w.chars().map(letter).collect::<Vec<_>>().join(delim(a.s(1)));
    let line = |l: &str| l.split(' ').filter(|w| !w.is_empty()).map(word).collect::<Vec<_>>().join(delim(a.s(2)));
    Ok(text(i).lines().map(line).collect::<Vec<_>>().join("\n").into())
}
pub fn from_morse_code(i: &[u8], a: &Args) -> Out {
    let r = |p: &str| regex::Regex::new(p).unwrap();
    let s = r("(?i)-|‐|−|_|–|—|dash").replace_all(&text(i), "-").into_owned();
    let s = r(r"(?i)\.|·|dot").replace_all(&s, ".").into_owned();
    let word = |w: &str| {
        let f = |l: &str| MORSE.iter().find(|m| m.1 == l.trim()).map(|m| m.0);
        w.split(delim(a.s(0))).filter_map(f).collect::<String>()
    };
    Ok(s.split(delim(a.s(1))).map(word).collect::<Vec<_>>().join(" ").into())
}

const NATO: &str = "Alfa Bravo Charlie Delta Echo Foxtrot Golf Hotel India Juliett Kilo Lima Mike November Oscar Papa Quebec Romeo Sierra Tango Uniform Victor Whiskey X-ray Yankee Zulu";
const DIGITS: &str = "Zero One Two Three Four Five Six Seven Eight Nine";
pub fn convert_to_nato_alphabet(i: &[u8], _: &Args) -> Out {
    let f = |c: char| match c {
        'a'..='z' | 'A'..='Z' => NATO.split(' ').nth(c.to_ascii_uppercase() as usize - 65).unwrap().to_string() + " ",
        '0'..='9' => DIGITS.split(' ').nth(c as usize - 48).unwrap().to_string() + " ",
        ',' => "Comma ".into(),
        '/' => "Fraction bar ".into(),
        '.' => "Full stop ".into(),
        _ => c.to_string(),
    };
    Ok(text(i).chars().map(f).collect::<String>().into())
}
pub fn convert_leet_speak(i: &[u8], a: &Args) -> Out {
    const T: [(char, char); 5] = [('a', '4'), ('e', '3'), ('i', '1'), ('o', '0'), ('s', '5')];
    let to = a.s(0).starts_with("To");
    let f = |c: char| {
        let l = c.to_ascii_lowercase();
        T.iter()
            .chain(&[('t', '7')])
            .find(|t| if to { t.0 == l } else { t.1 == c })
            .map_or(c, |t| if to { t.1 } else { t.0 })
    };
    Ok(text(i).chars().map(f).collect::<String>().into())
}
pub fn rot8000(i: &[u8], _: &Args) -> Out {
    // Tramos de caracteres visibles del plano básico.
    const R: [(u32, u32); 9] = [
        (33, 127),
        (161, 5760),
        (5761, 8192),
        (8203, 8232),
        (8234, 8239),
        (8240, 8287),
        (8288, 12288),
        (12289, 55296),
        (57344, 65536),
    ];
    let total: u32 = R.iter().map(|r| r.1 - r.0).sum();
    let f = |c: char| {
        let (mut at, c32) = (0, c as u32);
        for r in R {
            if c32 >= r.0 && c32 < r.1 {
                let mut n = (at + c32 - r.0 + total / 2) % total;
                for q in R {
                    if n < q.1 - q.0 {
                        return char::from_u32(q.0 + n).unwrap_or(c);
                    }
                    n -= q.1 - q.0;
                }
            }
            at += r.1 - r.0;
        }
        c
    };
    Ok(text(i).chars().map(f).collect::<String>().into())
}

// ── LS47 ──

const LS47: &[u8; 49] = b"_abcdefghijklmnopqrstuvwxyz.0123456789,-+*/:?!'()";
struct Ls47([u8; 49]);
impl Ls47 {
    fn find(t: &[u8; 49], c: u8) -> Result<(usize, usize), String> {
        let p = t.iter().position(|x| *x == c).ok_or(format!("LS47 no incluye el carácter «{}»", c as char))?;
        Ok((p / 7, p % 7))
    }
    fn right(&mut self, row: usize, n: usize) {
        self.0[row * 7..row * 7 + 7].rotate_right(n % 7);
    }
    fn down(&mut self, col: usize, n: usize) {
        let mut c: [u8; 7] = std::array::from_fn(|r| self.0[r * 7 + col]);
        c.rotate_right(n % 7);
        (0..7).for_each(|r| self.0[r * 7 + col] = c[r]);
    }
    fn new(pass: &str) -> Result<Self, String> {
        let mut k = Ls47(*LS47);
        for (i, c) in pass.bytes().enumerate() {
            let (row, col) = Self::find(LS47, c)?;
            k.right(i % 7, col);
            k.down(i % 7, row);
        }
        Ok(k)
    }
    fn run(mut self, d: &[u8], encrypt: bool) -> Out {
        let (mut mp, mut out) = ((0, 0), Vec::new());
        for x in d {
            let at = Self::find(&self.0, *x)?;
            let mix = Self::find(LS47, self.0[mp.0 * 7 + mp.1])?;
            let to = match encrypt {
                true => ((at.0 + mix.0) % 7, (at.1 + mix.1) % 7),
                false => ((at.0 + 7 - mix.0) % 7, (at.1 + 7 - mix.1) % 7),
            };
            let y = self.0[to.0 * 7 + to.1];
            out.push(y);
            let (plain, c) = if encrypt { (at, y) } else { (to, *x) };
            self.right(plain.0, 1);
            let cp = Self::find(&self.0, c)?;
            self.down(cp.1, 1);
            let ix = Self::find(LS47, c)?;
            mp = ((mp.0 + ix.0) % 7, (mp.1 + ix.1) % 7);
        }
        Ok(out)
    }
}
pub fn ls47_encrypt(i: &[u8], a: &Args) -> Out {
    let mut pad = vec![0; a.n(1).clamp(0, 1000) as usize];
    getrandom::fill(&mut pad).map_err(|e| e.to_string())?;
    let mut d: Vec<u8> = pad.iter().map(|b| LS47[*b as usize % 49]).collect();
    d.extend(i);
    d.extend(b"---");
    d.extend(a.s(2).bytes());
    Ls47::new(a.s(0))?.run(&d, true)
}
pub fn ls47_decrypt(i: &[u8], a: &Args) -> Out {
    let d = Ls47::new(a.s(0))?.run(i, false)?;
    Ok(d.into_iter().skip(a.n(1).max(0) as usize).collect())
}
pub fn citrix_ctx1_encode(i: &[u8], _: &Args) -> Out {
    let mut t = 0;
    let f = |b: u8| {
        t ^= b ^ 0xa5;
        [(t >> 4) + 0x41, (t & 15) + 0x41]
    };
    Ok(text(i).encode_utf16().flat_map(u16::to_le_bytes).flat_map(f).collect())
}
pub fn citrix_ctx1_decode(i: &[u8], _: &Args) -> Out {
    let i = i.trim_ascii();
    if i.len() % 4 != 0 || !i.iter().all(|b| (0x41..=0x50).contains(b)) {
        return err("No es una contraseña CTX1");
    }
    let b: Vec<u8> = i.chunks(2).map(|c| (c[0] - 0x41) << 4 | (c[1] - 0x41)).collect();
    let p: Vec<u8> = (0..b.len()).map(|n| b[n] ^ 0xa5 ^ if n > 0 { b[n - 1] } else { 0 }).collect();
    Ok(String::from_utf16_lossy(&p.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()).into())
}
