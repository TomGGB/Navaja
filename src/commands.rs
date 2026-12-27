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

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Origin {
    #[default]
    Mine,
    Builtin,
    /// Uno incluido que el usuario cambió.
    Modified,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Command {
    pub nombre: String,
    #[serde(default)]
    pub categoria: String,
    #[serde(default)]
    pub comando: String,
    /// Quita de la lista el comando incluido con este nombre.
    #[serde(default)]
    pub oculto: bool,
    #[serde(skip)]
    pub origin: Origin,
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
    all.iter_mut().for_each(|c| c.origin = Origin::Builtin);
    for mut c in parse(user)? {
        let at = all.iter().position(|a| a.nombre == c.nombre);
        match at {
            Some(i) if c.oculto => drop(all.remove(i)),
            Some(i) => {
                c.origin = if all[i].origin == Origin::Mine { Origin::Mine } else { Origin::Modified };
                all[i] = c;
            }
            None if c.oculto => {}
            None => all.push(c),
        }
    }
    Ok(all)
}

/// Comandos incluidos que el usuario quitó.
pub fn hidden(user: &str) -> usize {
    parse(user).map_or(0, |all| all.iter().filter(|c| c.oculto).count())
}

fn is_builtin(name: &str) -> bool {
    builtin().iter().any(|c| c.nombre == name)
}

/// Quita del archivo los comandos que cumplan `f`. Lo demás, comentarios incluidos, queda igual.
fn drop_where(user: &str, f: impl Fn(&str, bool) -> bool) -> Result<String, String> {
    let mut doc: toml_edit::DocumentMut = user.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
    let Some(list) = doc.get_mut("comando").and_then(|c| c.as_array_of_tables_mut()) else {
        return Ok(user.to_string());
    };
    // Las tablas llevan delante los comentarios que las preceden; los de una borrada pasan a la siguiente.
    let mut kept = toml_edit::ArrayOfTables::new();
    let mut comments = String::new();
    for mut t in std::mem::take(list) {
        let name = t.get("nombre").and_then(|n| n.as_str()).unwrap_or_default();
        let hidden = t.get("oculto").and_then(|n| n.as_bool()).unwrap_or(false);
        let prefix = t.decor().prefix().and_then(|p| p.as_str()).unwrap_or_default().to_string();
        if f(name, hidden) {
            comments += prefix.trim_end_matches('\n');
            comments += if prefix.trim().is_empty() { "" } else { "\n" };
        } else {
            t.decor_mut().set_prefix(std::mem::take(&mut comments) + &prefix);
            kept.push(t);
        }
    }
    *list = kept;
    let mut out = doc.to_string();
    out += &comments;
    Ok(out)
}

fn check(user: String) -> Result<String, String> {
    library(&user).map(|_| user)
}

/// Guarda un comando nuevo o los cambios de `old`. Devuelve el archivo con el cambio.
pub fn store(user: &str, old: Option<&Command>, new: &Command) -> Result<String, String> {
    let same = old.is_some_and(|o| o.nombre == new.nombre);
    if !same && library(user)?.iter().any(|c| c.nombre == new.nombre) {
        return Err("Ya hay un comando con ese nombre".into());
    }
    let mut out = drop_where(user, |n, _| n == new.nombre || old.is_some_and(|o| o.nombre == n))?;
    if let Some(o) = old.filter(|o| !same && is_builtin(&o.nombre)) {
        out += &hide_mark(&o.nombre);
    }
    check(out + &to_toml(new))
}

/// Quita un comando de la lista. Los incluidos no se pueden borrar del programa: se ocultan.
pub fn remove(user: &str, name: &str) -> Result<String, String> {
    let mut out = drop_where(user, |n, _| n == name)?;
    if is_builtin(name) {
        out += &hide_mark(name);
    }
    check(out)
}

/// Devuelve un comando incluido a como venía.
pub fn restore(user: &str, name: &str) -> Result<String, String> {
    check(drop_where(user, |n, _| n == name)?)
}

pub fn unhide_all(user: &str) -> Result<String, String> {
    check(drop_where(user, |_, hidden| hidden)?)
}

fn quote(s: &str) -> String {
    toml::Value::String(s.to_string()).to_string()
}

fn hide_mark(name: &str) -> String {
    format!("\n[[comando]]\nnombre = {}\noculto = true\n", quote(name))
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
    let (name, category, text) = (quote(&c.nombre), quote(&c.categoria), quote(&c.comando));
    format!("\n[[comando]]\nnombre = {name}\ncategoria = {category}\ncomando = {text}\n")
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
            ..Default::default()
        };
        let all = parse(&format!("{TEMPLATE}{}", to_toml(&c))).unwrap();
        let last = all.last().unwrap();
        assert_eq!((&last.nombre, &last.comando), (&c.nombre, &c.comando));
    }

    #[test]
    fn editar_borrar_y_restaurar() {
        let find = |s: &str, n: &str| library(s).unwrap().into_iter().find(|c| c.nombre == n);
        let total = builtin().len();
        let new = |n: &str, c: &str| Command {
            nombre: n.into(),
            categoria: "Web".into(),
            comando: c.into(),
            ..Default::default()
        };
        let mine = |n: &str| format!("# nota de {n}{}", to_toml(&new(n, "uno")));
        let file = format!("{TEMPLATE}{}{}", mine("a"), mine("b"));

        // Uno propio: cambia él y nada más, y los comentarios siguen.
        let a = find(&file, "a").unwrap();
        let s = store(&file, Some(&a), &new("a2", "dos")).unwrap();
        assert!(find(&s, "a").is_none() && find(&s, "a2").unwrap().comando == "dos" && find(&s, "b").is_some());
        assert!(s.contains("# nota de a") && s.contains("# nota de b") && s.contains("# Tus comandos"), "{s}");
        assert!(store(&file, Some(&a), &new("b", "x")).is_err(), "no pisa a otro");
        let s = remove(&remove(&file, "a").unwrap(), "b").unwrap();
        assert_eq!(library(&s).unwrap().len(), total);
        assert!(s.contains("# Tus comandos") && s.contains("# nota de b"), "{s}");

        // Uno incluido: se modifica, se renombra, se oculta y vuelve.
        let old = library("").unwrap()[0].clone();
        let n = old.nombre.as_str();
        let s = store("", Some(&old), &new(n, "mío")).unwrap();
        let edited = find(&s, n).unwrap();
        assert_eq!((edited.origin, edited.comando.as_str()), (Origin::Modified, "mío"));
        assert_eq!(find(&restore(&s, n).unwrap(), n).unwrap().origin, Origin::Builtin);
        let s = store(&s, Some(&edited), &new("otro", "mío")).unwrap();
        assert!(find(&s, n).is_none() && find(&s, "otro").is_some());
        assert_eq!((library(&s).unwrap().len(), hidden(&s)), (total, 1));
        let s = remove(&store(&s, None, &new(n, "de vuelta")).unwrap(), n).unwrap();
        assert!(find(&s, n).is_none());
        assert_eq!(find(&unhide_all(&s).unwrap(), n).unwrap().comando, old.comando);
        assert!(store("roto = [", None, &a).is_err());
    }

    #[test]
    fn busqueda() {
        assert!(matches("SCAN nmap", "nmap Scan completo"));
        assert!(!matches("nmap udp", "nmap tcp"));
    }
}
