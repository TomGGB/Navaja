//! Idiomas de la interfaz. El texto en español del código es la clave; las traducciones están en
//! `assets/idiomas.tsv`. Si falta una, se muestra en español.
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::LazyLock;

/// Código y nombre, en el orden de las columnas del archivo.
pub const LANGS: [(&str, &str); 6] = [
    ("es", "Español"),
    ("en", "English"),
    ("pt", "Português"),
    ("fr", "Français"),
    ("de", "Deutsch"),
    ("it", "Italiano"),
];

thread_local! {
    /// Solo traduce el hilo de la interfaz.
    static LANG: Cell<usize> = const { Cell::new(0) };
}

static TABLE: LazyLock<HashMap<&str, Vec<&str>>> = LazyLock::new(|| {
    include_str!("../assets/idiomas.tsv")
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .map(|(k, v)| (k, v.split('\t').collect()))
        .collect()
});

/// Mensajes con huecos, para reconocer los que ya llegan rellenados.
static PATTERNS: LazyLock<Vec<(Vec<&str>, &str)>> =
    LazyLock::new(|| TABLE.keys().filter(|k| k.contains("{}")).map(|k| (k.split("{}").collect(), *k)).collect());

/// Elige el idioma. `auto` sigue al del sistema, o al inglés si no está entre los disponibles.
pub fn set(code: &str) {
    let find = |c: &str| LANGS.iter().position(|l| c.to_lowercase().starts_with(l.0));
    let i = find(code).unwrap_or_else(|| sys_locale::get_locale().and_then(|l| find(&l)).unwrap_or(1));
    LANG.set(i);
}

/// Nombre del idioma en uso.
pub fn name() -> &'static str {
    LANGS[LANG.get()].1
}

fn lookup(lang: usize, s: &str) -> Option<&'static str> {
    TABLE.get(s)?.get(lang.checked_sub(1)?).copied().filter(|t| !t.is_empty())
}

pub fn tr(s: &str) -> &str {
    lookup(LANG.get(), s).unwrap_or(s)
}

/// Traduce y rellena cada `{}` en orden.
pub fn trf(s: &str, values: &[&dyn std::fmt::Display]) -> String {
    fill(tr(s), values)
}

fn fill(template: &str, values: &[&dyn std::fmt::Display]) -> String {
    let mut parts = template.split("{}");
    let mut out = parts.next().unwrap_or_default().to_string();
    for (i, p) in parts.enumerate() {
        if let Some(v) = values.get(i) {
            out += &v.to_string();
        }
        out += p;
    }
    out
}

/// Traduce un mensaje ya compuesto, como los errores que llegan del resto del programa.
pub fn message(s: &str) -> String {
    let lang = LANG.get();
    if lang == 0 { s.to_string() } else { translate(lang, s) }
}

fn translate(lang: usize, s: &str) -> String {
    if let Some(t) = lookup(lang, s) {
        return t.to_string();
    }
    // Gana el patrón con más texto fijo: es el más concreto.
    let best =
        PATTERNS.iter().filter_map(|(parts, key)| captures(parts, s).map(|c| (key.len(), c, *key))).max_by_key(|m| m.0);
    match best.and_then(|(_, c, key)| Some((c, lookup(lang, key)?))) {
        Some((values, t)) => {
            let values: Vec<String> = values.into_iter().map(|v| translate(lang, v)).collect();
            fill(t, &values.iter().map(|v| v as &dyn std::fmt::Display).collect::<Vec<_>>())
        }
        None => s.to_string(),
    }
}

fn captures<'a>(parts: &[&str], s: &'a str) -> Option<Vec<&'a str>> {
    let mut rest = s.strip_prefix(parts[0])?;
    let mut out = Vec::new();
    for (i, p) in parts.iter().enumerate().skip(1) {
        let last = i == parts.len() - 1;
        let at = if last { rest.len().checked_sub(p.len()).filter(|_| rest.ends_with(p))? } else { rest.find(p)? };
        out.push(&rest[..at]);
        rest = &rest[at + p.len()..];
    }
    (!s.is_empty() && out.iter().all(|o| o.len() < s.len())).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use regex::Regex;

    /// Todo texto que pasa por `tr` debe estar en los seis idiomas y con los mismos huecos.
    #[test]
    fn nothing_untranslated() {
        let literal = Regex::new(r#"\b(?:tr|trf|N)\(\s*"((?:[^"\\]|\\.)*)""#).unwrap();
        let error =
            Regex::new(r#"(?:\berr\(|\bErr\(|ok_or\(|\|\| |=> |format!\()\s*"([^"\\]*\p{Ll}{2,} \p{Ll}{2,}[^"\\]*)""#)
                .unwrap();
        let (mut keys, mut errors) = (Vec::new(), Vec::new());
        let mut dirs = vec![std::path::PathBuf::from("src")];
        while let Some(d) = dirs.pop() {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                if e.path().is_dir() {
                    dirs.push(e.path());
                } else if !e.path().ends_with("i18n.rs") {
                    let s = std::fs::read_to_string(e.path()).unwrap_or_default();
                    let s = s.split("#[cfg(test)]\nmod tests {").next().unwrap();
                    if !e.path().ends_with("tests.rs") {
                        errors.extend(error.captures_iter(s).map(|c| c[1].to_string()));
                    }
                    keys.extend(literal.captures_iter(s).map(|c| c[1].replace("\\\"", "\"")));
                }
            }
        }
        assert!(keys.len() > 150, "{}", keys.len());
        // Los errores se redactan en su módulo y se traducen al mostrarlos.
        let hole = Regex::new(r"\{[^{}]*\}").unwrap();
        for m in errors.iter().filter(|m| !m.contains("JWT (") && !m.ends_with(' ')) {
            keys.push(hole.replace_all(m, "{}").replace("0x{}", "{}"));
        }
        keys.extend(crate::app::TABS.iter().map(|t| t.1.to_string()));
        keys.extend(crate::secrets::RULES.iter().filter(|r| r.0 != "JWT").map(|r| r.0.to_string()));
        let rows = [crate::tools::subnet("10.0.0.0/8"), crate::tools::date("0")];
        keys.extend(rows.into_iter().flat_map(|r| r.unwrap()).map(|r| r.0.to_string()));
        for op in crate::ops::OPS {
            keys.push(op.group.into());
            keys.extend(op.params.iter().map(|p| p.name().to_string()));
        }
        for c in crate::commands::builtin() {
            // Los nombres de las shells son técnicos y se dejan igual.
            if !crate::commands::NEUTRAL.contains(&c.categoria.as_str()) {
                keys.push(c.nombre.clone());
            }
            keys.push(c.categoria.clone());
            keys.extend(crate::commands::vars(&c.comando));
        }
        let missing: std::collections::BTreeSet<_> = keys.iter().filter(|k| !TABLE.contains_key(k.as_str())).collect();
        assert!(missing.is_empty(), "sin traducir: {missing:#?}");
    }

    #[test]
    fn table_is_consistent() {
        for (k, v) in TABLE.iter() {
            assert_eq!(v.len(), LANGS.len() - 1, "{k}");
            for t in v {
                assert!(!t.trim().is_empty(), "{k}");
                assert_eq!(t.matches("{}").count(), k.matches("{}").count(), "{k} / {t}");
            }
        }
    }

    #[test]
    fn composed_messages() {
        assert_eq!(translate(1, "La clave debe medir 16 bytes, no 5"), "The key must be 16 bytes, not 5");
        assert_eq!(translate(1, "algo sin traducción"), "algo sin traducción");
        assert_eq!(captures(&["a ", " b ", ""], "a 1 b 2"), Some(vec!["1", "2"]));
        assert_eq!(captures(&["", ""], "x"), None);
    }
}
