//! Plantillas de comandos con variables `{{nombre}}`.
use crate::i18n::tr;
use regex::Regex;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::LazyLock;

/// Biblioteca incluida: viene con cada versión y no se copia al disco.
const BUILTIN: [&str; 2] = [include_str!("../comandos.toml"), include_str!("../revshells.toml")];

/// Categorías cuyos comandos llevan nombres técnicos, iguales en todos los idiomas.
#[cfg(test)]
pub const NEUTRAL: [&str; 1] = ["Reverse shells"];

/// Contenido inicial del archivo del usuario.
pub const TEMPLATE: &str = r#"# Tus comandos. Se suman a los que trae Navaja; si uno tiene el mismo nombre, manda el tuyo.
# Tras editar este archivo, pulsa «Recargar» en Ajustes.
# {{ip}}, {{dominio}}, {{url}}... se rellenan con el proyecto activo. {{shell:/bin/bash}} propone un valor.
#
# [[comando]]
# nombre = "Nmap: solo puertos web"
# categoria = "Web"
# comando = '''nmap -p 80,443 {{ip}}'''
"#;

#[derive(Deserialize, Clone, Debug)]
pub struct Command {
    pub nombre: String,
    #[serde(default)]
    pub categoria: String,
    pub comando: String,
}

impl Command {
    pub fn matches(&self, query: &str) -> bool {
        matches(
            query,
            &format!(
                "{} {} {} {} {}",
                self.nombre,
                tr(&self.nombre),
                self.categoria,
                tr(&self.categoria),
                self.comando
            ),
        )
    }
}

#[derive(Deserialize)]
struct File {
    #[serde(default)]
    comando: Vec<Command>,
}

static VAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{\{\s*([\w-]+)\s*(?::([^{}]*))?\}\}").unwrap());

pub fn parse(s: &str) -> Result<Vec<Command>, String> {
    toml::from_str::<File>(s).map(|f| f.comando).map_err(|e| e.to_string())
}

pub fn builtin() -> Vec<Command> {
    BUILTIN.iter().flat_map(|s| parse(s).expect("biblioteca válida")).collect()
}

/// La biblioteca incluida más la del usuario.
pub fn library(user: &str) -> Result<Vec<Command>, String> {
    let mut all = builtin();
    for c in parse(user)? {
        match all.iter_mut().find(|a| a.nombre == c.nombre) {
            Some(a) => *a = c,
            None => all.push(c),
        }
    }
    Ok(all)
}

/// Valor que la plantilla propone para una variable.
pub fn default<'a>(template: &'a str, name: &str) -> &'a str {
    VAR.captures_iter(template).find(|c| &c[1] == name).and_then(|c| c.get(2)).map_or("", |m| m.as_str())
}

pub fn vars(template: &str) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for c in VAR.captures_iter(template) {
        if !v.iter().any(|x| x == &c[1]) {
            v.push(c[1].to_string());
        }
    }
    v
}

/// Rellena la plantilla. Devuelve también las variables sin valor, que quedan visibles.
pub fn fill(template: &str, values: &BTreeMap<String, String>) -> (String, Vec<String>) {
    let mut missing = Vec::new();
    let mut text = String::new();
    for (piece, name) in pieces(template, values) {
        text += &piece;
        missing.extend(name.filter(|n| !missing.contains(n)));
    }
    (text, missing)
}

/// Parte la plantilla en trozos ya rellenados. Los que son una variable sin valor llevan su nombre.
pub fn pieces(template: &str, values: &BTreeMap<String, String>) -> Vec<(String, Option<String>)> {
    let mut out = Vec::new();
    let mut end = 0;
    for c in VAR.captures_iter(template) {
        let m = c.get(0).unwrap();
        out.push((template[end..m.start()].to_string(), None));
        match values.get(&c[1]).filter(|v| !v.is_empty()) {
            Some(v) => out.push((v.clone(), None)),
            None => out.push(match c.get(2).filter(|d| !d.is_empty()) {
                Some(d) => (d.as_str().to_string(), None),
                None => (m.as_str().to_string(), Some(c[1].to_string())),
            }),
        }
        end = m.end();
    }
    out.push((template[end..].to_string(), None));
    out
}

/// Bloque TOML para añadir un comando al final de la biblioteca.
pub fn to_toml(c: &Command) -> String {
    let s = |v: &str| toml::Value::String(v.to_string()).to_string();
    format!("\n[[comando]]\nnombre = {}\ncategoria = {}\ncomando = {}\n", s(&c.nombre), s(&c.categoria), s(&c.comando))
}

/// Todos los términos deben aparecer, en cualquier orden y sin distinguir mayúsculas.
pub fn matches(query: &str, haystack: &str) -> bool {
    let h = haystack.to_lowercase();
    query.to_lowercase().split_whitespace().all(|t| h.contains(t))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rellena_e_informa_faltantes() {
        let v = BTreeMap::from([("ip".into(), "10.0.0.5".into()), ("puerto".into(), String::new())]);
        let (t, m) = fill("nc {{ip}} {{ puerto }} {{ip}} {x}", &v);
        assert_eq!(t, "nc 10.0.0.5 {{ puerto }} 10.0.0.5 {x}");
        assert_eq!(m, ["puerto"]);
    }

    #[test]
    fn valor_literal_sin_reexpandir() {
        let v = BTreeMap::from([("a".into(), "$1{{b}}".into()), ("b".into(), "no".into())]);
        assert_eq!(fill("{{a}}", &v).0, "$1{{b}}");
    }

    #[test]
    fn biblioteca_incluida_valida() {
        let c = builtin();
        assert!(c.len() > 150, "{}", c.len());
        assert!(c.iter().all(|c| !c.categoria.is_empty() && !c.comando.trim().is_empty()));
        let mut names: Vec<_> = c.iter().map(|c| &c.nombre).collect();
        names.sort();
        assert!(names.windows(2).all(|w| w[0] != w[1]), "nombres repetidos");
        assert!(parse(TEMPLATE).unwrap().is_empty());
        // El del usuario sustituye al incluido con el mismo nombre.
        let mine = to_toml(&Command { comando: "propio".into(), ..c[0].clone() });
        let all = library(&mine).unwrap();
        assert_eq!((all.len(), all[0].comando.as_str()), (c.len(), "propio"));
    }

    #[test]
    fn valor_propuesto() {
        let t = "{{shell:/bin/bash}} {{ip}} {{shell}}";
        assert_eq!(vars(t), ["shell", "ip"]);
        assert_eq!(default(t, "shell"), "/bin/bash");
        assert_eq!(fill("{{shell:/bin/bash}}", &BTreeMap::new()), ("/bin/bash".into(), vec![]));
        let v = BTreeMap::from([("shell".to_string(), "sh".to_string())]);
        assert_eq!(fill("{{shell:/bin/bash}}", &v).0, "sh");
    }

    #[test]
    fn trozos_equivalen_a_rellenar() {
        let v = BTreeMap::from([("ip".to_string(), "10.0.0.5".to_string())]);
        let t = "nc {{ip}} {{puerto}} ñ";
        let p = pieces(t, &v);
        assert_eq!(p.iter().map(|x| x.0.as_str()).collect::<String>(), fill(t, &v).0);
        assert_eq!(p.iter().filter(|x| x.1.is_some()).count(), 1);
    }

    #[test]
    fn comando_nuevo_sobrevive_al_archivo() {
        let c = Command {
            nombre: "Con \"comillas\" y ñ".into(),
            categoria: "Web".into(),
            comando: "echo '''a''' \\d \"{{ip}}\"\nsegunda línea".into(),
        };
        let all = parse(&format!("{TEMPLATE}{}", to_toml(&c))).unwrap();
        let last = all.last().unwrap();
        assert_eq!((&last.nombre, &last.comando), (&c.nombre, &c.comando));
    }

    #[test]
    fn busqueda() {
        assert!(matches("SCAN nmap", "nmap Scan completo"));
        assert!(!matches("nmap udp", "nmap tcp"));
    }
}
