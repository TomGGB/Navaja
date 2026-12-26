use super::*;

fn op(n: &str) -> &'static Op {
    OPS.iter().find(|o| o.name == n).unwrap_or_else(|| panic!("no existe {n}"))
}
/// Ejecuta con los parámetros dados y, a partir de ahí, los predeterminados.
fn run(n: &str, input: &[u8], args: &[&str]) -> Out {
    let mut a = op(n).defaults();
    args.iter().enumerate().for_each(|(i, v)| a[i] = v.to_string());
    op(n).apply(input, &a)
}
fn show_text(n: &str, input: &str, args: &[&str]) -> String {
    text(&run(n, input.as_bytes(), args).unwrap_or_else(|e| panic!("{n}: {e}")))
}

/// Algunas operaciones separan los bytes con espacios; aquí la salida hex va siempre junta.
fn same_hex(a: &str, b: &str) -> bool {
    let c = |s: &str| s.replace(' ', "");
    c(a).bytes().all(|b| b.is_ascii_hexdigit()) && c(a) == c(b)
}

/// Vectores oficiales de CyberChef (Apache 2.0): entrada, receta y resultado esperado.
#[test]
fn cyberchef_vectors() {
    let v: serde_json::Value = serde_json::from_str(include_str!("vectores.json")).unwrap();
    let mut bad = vec![];
    for t in v.as_array().unwrap() {
        let input = t["i"].as_str().unwrap();
        let mut tries = vec![input.as_bytes().to_vec()];
        if input.chars().all(|c| (c as u32) < 256) {
            tries.push(latin1(input));
        }
        let mut last = Ok(vec![]);
        let ok = tries.into_iter().any(|start| {
            last = t["r"].as_array().unwrap().iter().try_fold(start, |d, r| {
                let r: Vec<String> =
                    r.as_array().unwrap().iter().map(|a| a.as_str().map_or(a.to_string(), str::to_string)).collect();
                let mut a = op(&r[0]).defaults();
                r[1..].iter().zip(&mut a).for_each(|(v, a)| *a = v.clone());
                op(&r[0]).apply(&d, &a)
            });
            match &last {
                Ok(b) => t["o"].as_str().is_none_or(|o| {
                    let l = b.iter().map(|b| *b as char).collect::<String>();
                    let e = t["e"].as_bool().unwrap_or(false);
                    !e && [text(b), l].iter().any(|s| s == o || same_hex(s, o))
                }),
                Err(_) => t["e"].as_bool().unwrap_or(false),
            }
        });
        if !ok {
            let got = last.map(|b| text(&b));
            bad.push(format!(
                "{}\n  {}\n  entrada  {:.300}\n  esperado {:.400}\n  obtenido {got:.400?}",
                t["n"], t["r"], t["i"], t["o"]
            ));
        }
    }
    assert!(bad.is_empty(), "{} fallos de {}\n{}", bad.len(), v.as_array().unwrap().len(), bad.join("\n"));
}

/// Lista los vectores en los que la operación rechaza la entrada (para clasificarlos).
#[test]
#[ignore]
fn list_errors() {
    let v: serde_json::Value = serde_json::from_str(include_str!("vectores.json")).unwrap();
    let mut out = vec![];
    for t in v.as_array().unwrap() {
        let r = t["r"].as_array().unwrap().iter().try_fold(t["i"].as_str().unwrap().as_bytes().to_vec(), |d, r| {
            let mut a = op(r[0].as_str().unwrap()).defaults();
            r.as_array().unwrap()[1..]
                .iter()
                .zip(&mut a)
                .for_each(|(v, a)| *a = v.as_str().map_or(v.to_string(), str::to_string));
            op(r[0].as_str().unwrap()).apply(&d, &a)
        });
        if r.is_err() {
            out.push(serde_json::json!([t["i"], t["r"]]).to_string());
        }
    }
    std::fs::write("target/err.json", serde_json::to_string(&out).unwrap()).unwrap();
}

/// Lo que se cifra o comprime vuelve a ser lo mismo, sea cual sea su longitud.
#[test]
fn round_trips() {
    let (k16, k32, iv8, iv16) = (
        "Hex|000102030405060708090a0b0c0d0e0f",
        format!("Hex|{}", "0f".repeat(32)),
        "Hex|0011223344556677",
        format!("Hex|{}", "a1".repeat(16)),
    );
    let des = "Hex|0123456789abcdef";
    let td = format!("Hex|{}", "0123456789abcdef".repeat(3));
    let hex_in = ["Hex", "Raw"];
    let mut pairs: Vec<(&str, &str, Vec<&str>, Vec<&str>)> = vec![
        ("To Base64", "From Base64", vec![], vec![]),
        ("To Base32", "From Base32", vec![], vec![]),
        ("To Base45", "From Base45", vec![], vec![]),
        ("To Base58", "From Base58", vec![], vec![]),
        ("To Base85", "From Base85", vec![], vec![]),
        ("To Base92", "From Base92", vec![], vec![]),
        ("To Hex", "From Hex", vec!["\\x"], vec![]),
        ("To Hexdump", "From Hexdump", vec![], vec![]),
        ("To Binary", "From Binary", vec![], vec![]),
        ("To Octal", "From Octal", vec![], vec![]),
        ("To Decimal", "From Decimal", vec!["Comma", "true"], vec![]),
        ("To COBS", "From COBS", vec![], vec![]),
        ("To Modhex", "From Modhex", vec![], vec![]),
        ("Raw Deflate", "Raw Inflate", vec![], vec![]),
        ("Raw Deflate", "Raw Inflate", vec!["None (Store)"], vec![]),
        ("Zlib Deflate", "Zlib Inflate", vec![], vec![]),
        ("Gzip", "Gunzip", vec!["Best", "a.txt", "nota"], vec![]),
        ("Bzip2 Compress", "Bzip2 Decompress", vec![], vec![]),
        ("LZMA Compress", "LZMA Decompress", vec![], vec![]),
        ("LZ4 Compress", "LZ4 Decompress", vec![], vec![]),
        ("Tar", "Untar", vec![], vec![]),
        ("Zip", "Unzip", vec![], vec![]),
        ("Zip", "Unzip", vec!["a.txt", "", "clave"], vec!["clave"]),
        ("RC4", "RC4", vec!["UTF8|clave", "Raw", "Hex"], vec!["UTF8|clave", "Hex", "Raw"]),
        ("RC4 Drop", "RC4 Drop", vec!["UTF8|clave", "Raw", "Hex"], vec!["UTF8|clave", "Hex", "Raw"]),
        ("CipherSaber2 Encrypt", "CipherSaber2 Decrypt", vec!["UTF8|clave"], vec!["UTF8|clave"]),
        ("XXTEA Encrypt", "XXTEA Decrypt", vec!["UTF8|clave"], vec!["UTF8|clave"]),
        ("XOR", "XOR", vec!["UTF8|clave"], vec!["UTF8|clave"]),
        ("NOT", "NOT", vec![], vec![]),
        ("Ascon Encrypt", "Ascon Decrypt", vec![k16, &iv16, "UTF8|datos"], vec![k16, &iv16, "UTF8|datos"]),
        ("ChaCha", "ChaCha", vec![&k32, iv8, "7", "20", "Raw", "Hex"], vec![&k32, iv8, "7", "20", "Hex", "Raw"]),
        ("Rabbit", "Rabbit", vec![k16, iv8, "Little", "Raw", "Hex"], vec![k16, iv8, "Little", "Hex", "Raw"]),
        ("AES Encrypt", "AES Decrypt", vec![&k32, &iv16, "CTR"], vec![&k32, &iv16, "16", "CTR"]),
        (
            "AES Encrypt",
            "AES Decrypt",
            vec![&k32, &iv16, "CBC", "Raw", "Hex", "Hex|", "Prepend"],
            vec![&k32, "Hex|", "16", "CBC", "Hex", "Raw", "Hex|", "Hex|", "From start"],
        ),
        ("RC2 Encrypt", "RC2 Decrypt", vec![k16, iv8], vec![k16, iv8]),
        ("RC6 Encrypt", "RC6 Decrypt", vec![k16, &iv16, "CTR"], vec![k16, &iv16, "CTR"]),
        ("PRESENT Encrypt", "PRESENT Decrypt", vec![k16, iv8], vec![k16, iv8]),
    ];
    for m in ["CBC", "CFB", "OFB", "CTR", "ECB"] {
        for (e, d, k, iv) in [
            ("DES Encrypt", "DES Decrypt", des, iv8),
            ("Triple DES Encrypt", "Triple DES Decrypt", &td, iv8),
            ("Blowfish Encrypt", "Blowfish Decrypt", k16, iv8),
            ("SM4 Encrypt", "SM4 Decrypt", k16, &iv16),
            ("Twofish Encrypt", "Twofish Decrypt", &k32, &iv16),
            ("XTEA Encrypt", "XTEA Decrypt", k16, iv8),
            ("TEA Encrypt", "TEA Decrypt", k16, iv8),
        ] {
            pairs.push((e, d, vec![k, iv, m, "Raw", "Hex"], [vec![k, iv, m], hex_in.to_vec()].concat()));
        }
    }
    for n in [1, 2, 7, 8, 15, 16, 17, 31, 64, 65, 255, 256, 300, 5000] {
        let mut x = 7u32;
        let d: Vec<u8> = (0..n)
            .map(|_| {
                x = x.wrapping_mul(1103515245).wrapping_add(12345);
                (x >> 16) as u8 % if n == 300 { 3 } else { 255 }
            })
            .collect();
        for (e, dec, ea, da) in &pairs {
            let c = run(e, &d, ea).unwrap_or_else(|m| panic!("{e} {n}: {m}"));
            let back = run(dec, &c, da).unwrap_or_else(|m| panic!("{dec} {ea:?} {n}: {m}"));
            assert_eq!(back, d, "{e} → {dec}, {n} bytes {ea:?}");
        }
    }
}

/// Ninguna operación puede bloquear la aplicación con lo que alguien haya copiado.
#[test]
fn hostile_input() {
    let long = "a".repeat(20_000);
    let nested = "[".repeat(5000);
    let inputs: Vec<&[u8]> = vec![
        b"",
        b"\0",
        b"\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff",
        "ñ€😀".as_bytes(),
        long.as_bytes(),
        nested.as_bytes(),
        b"{}",
        b"-1",
        b"99999999999999999999999999",
        b"0000000000000000000000",
        b"PK\x05\x06\0\0\0\0\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\0\0",
        b"((((((((",
        b"%%%",
        b"=?=?=?=",
    ];
    for o in OPS {
        for i in &inputs {
            let t = std::time::Instant::now();
            let _ = o.apply(i, &o.defaults());
            assert!(t.elapsed().as_secs() < 4, "{} tarda {:?} con {} bytes", o.name, t.elapsed(), i.len());
        }
    }
    let bomb = run("Gzip", &vec![0; 20 << 20], &[]).unwrap();
    assert!(run("Gunzip", &bomb, &[]).is_err());
}

/// Formatos sin prueba oficial: comprobados con valores conocidos.
#[test]
fn rebase_matches_known_numbers() {
    for n in [0u128, 1, 57, 58, 255, 256, 1 << 32, (1 << 64) - 1, 1 << 64, u128::MAX] {
        let bytes: Vec<u32> = n.to_be_bytes().iter().map(|b| *b as u32).collect();
        for to in [2u32, 10, 36, 58, 62, 65536] {
            let out = rebase(&bytes, 256, to);
            assert_eq!(out.iter().fold(0u128, |a, d| a.wrapping_mul(to as u128) + *d as u128), n, "{n} {to}");
            assert!(out.first() != Some(&0) && out.iter().all(|d| *d < to));
            let back = rebase(&out, to, 256).iter().fold(0u128, |a, d| a << 8 | *d as u128);
            assert_eq!(back, n);
        }
    }
}

#[test]
fn known_values() {
    let j = r#"{"user":"ana","n":[1,2.5,-3],"ok":true,"x":null,"o":{"a":[]}}"#;
    let compact = |s: String| serde_json::from_str::<serde_json::Value>(&s).unwrap().to_string();
    for (e, d, a) in [("AMF Encode", "AMF Decode", "AMF0"), ("AMF Encode", "AMF Decode", "AMF3")] {
        let b = run(e, j.as_bytes(), &[a]).unwrap();
        assert_eq!(compact(text(&run(d, &b, &[a]).unwrap())), j);
    }
    for (e, d) in [
        ("To MessagePack", "From MessagePack"),
        ("BSON serialise", "BSON deserialise"),
        ("JSON to YAML", "YAML to JSON"),
        ("PHP Serialize", "PHP Deserialize"),
    ] {
        if e != "PHP Serialize" {
            assert_eq!(compact(text(&run(d, &run(e, j.as_bytes(), &[]).unwrap(), &[]).unwrap())), j, "{e}");
        }
    }
    assert_eq!(
        show_text("HTML To Text", "<style>a{}</style><p>Hola&nbsp;<b>t&uacute;</b></p><p>x</p>", &[]),
        "Hola\u{a0}tú\nx"
    );
    assert_eq!(
        show_text("Parse URI", "https://a.b/c?x=1&y=%20z", &[]),
        "Protocol:\thttps:\nHostname:\ta.b\nPath name:\t/c\nArguments:\n\tx = 1\n\ty =  z"
    );
    assert!(
        show_text("Parse ASN.1 hex string", "300d06092a864886f70d01010b0500", &[])
            .contains("OBJECT IDENTIFIER 1.2.840.113549.1.1.11")
    );
    // La sal es fija, pero la fecha cambia: se comprueba con su propio decodificador.
    let t = run("Flask Session Sign", br#"{"user":"ana"}"#, &["UTF8|clave"]).unwrap();
    assert_eq!(compact(text(&run("Flask Session Decode", &t, &[]).unwrap())), r#"{"user":"ana"}"#);
    assert_eq!(show_text("Protobuf Decode", "\u{8}\u{1}", &[]), "{\n    \"1\": 1\n}");
}
