//! Objetivos de un proyecto: hosts con sus puertos, importados de Nmap o escritos a mano.
use crate::vault::Project;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

/// Un barrido de una red /16 con versiones ronda los 50 MB.
const MAX_FILE: u64 = 128 << 20;

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
pub struct Port {
    pub num: u16,
    pub proto: String,
    #[serde(default)]
    pub service: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub tls: bool,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
pub struct Target {
    pub ip: String,
    #[serde(default)]
    pub host: String,
    /// `host` es el nombre que se escribió al escanear, no el del DNS inverso: sirve para la URL.
    #[serde(default)]
    pub vhost: bool,
    #[serde(default)]
    pub ports: Vec<Port>,
}

/// Lo que llega de un escaneo acaba en una terminal: solo se aceptan caracteres inofensivos en ella.
static SAFE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._:/-]*$").unwrap());

impl Port {
    pub fn is_web(&self) -> bool {
        // WinRM habla HTTP, pero no es un sitio.
        if self.proto != "tcp" || matches!(self.num, 5985 | 5986 | 47001) {
            return false;
        }
        self.service.starts_with("http")
            || self.service.is_empty() && matches!(self.num, 80 | 443 | 8000 | 8080 | 8443 | 8888)
    }

    fn is_tls(&self) -> bool {
        self.tls || self.service.starts_with("https") || matches!(self.num, 443 | 8443)
    }

    pub fn label(&self) -> String {
        [format!("{}/{}", self.num, self.proto), self.service.clone(), self.version.clone()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("  ")
    }
}

impl Target {
    fn url(&self, p: &Port) -> String {
        let host = if self.vhost && !self.host.is_empty() { &self.host } else { &self.ip };
        let host = if host.contains(':') { format!("[{host}]") } else { host.clone() };
        match (p.is_tls(), p.num) {
            (true, 443) => format!("https://{host}"),
            (true, n) => format!("https://{host}:{n}"),
            (false, 80) => format!("http://{host}"),
            (false, n) => format!("http://{host}:{n}"),
        }
    }

    /// Puertos TCP separados por comas, como los pide `nmap -p`.
    pub fn tcp(&self) -> String {
        let tcp = self.ports.iter().filter(|p| p.proto == "tcp").map(|p| p.num.to_string());
        tcp.collect::<Vec<_>>().join(",")
    }
}

impl Project {
    pub fn var(&self, name: &str) -> &str {
        self.vars.get(name).map_or("", |v| v.as_str())
    }

    /// El objetivo activo es, sin más, el que tiene la IP del proyecto.
    pub fn target(&self) -> Option<usize> {
        self.targets.iter().position(|t| t.ip == self.var("ip"))
    }

    /// Pone los datos del objetivo en el proyecto. Con un puerto, además lo elige.
    pub fn choose(&mut self, i: usize, port: Option<usize>) {
        let Some(t) = self.targets.get(i) else { return };
        let web = match port {
            Some(p) => t.ports.get(p).filter(|p| p.is_web()),
            None => t.ports.iter().find(|p| p.is_web()),
        };
        let url = web.map(|p| t.url(p));
        // Una URL de otro objetivo dirigiría los comandos al host equivocado; una escrita a mano se respeta.
        let old = self.var("url");
        let generated = self.targets.iter().any(|t| t.ports.iter().any(|p| t.url(p) == old));
        let ports = port.and_then(|p| t.ports.get(p)).map_or_else(|| t.tcp(), |p| p.num.to_string());
        let ip = t.ip.clone();
        if url.is_some() && (generated || old.is_empty() || port.is_some()) || port.is_none() && generated {
            self.vars.insert("url".into(), url.unwrap_or_default());
        }
        self.vars.insert("ip".into(), ip);
        self.vars.insert("puerto".into(), ports);
    }

    /// Suma objetivos sin perder lo que ya se sabía. Devuelve (nuevos, actualizados).
    pub fn merge(&mut self, found: Vec<Target>) -> (usize, usize) {
        let known = self.targets.len();
        let mut touched = std::collections::BTreeSet::new();
        for t in found {
            let Some(i) = self.targets.iter().position(|o| o.ip == t.ip) else {
                self.targets.push(t);
                continue;
            };
            touched.insert(i);
            let old = &mut self.targets[i];
            if !t.host.is_empty() && (t.vhost || !old.vhost) {
                (old.host, old.vhost) = (t.host, t.vhost);
            }
            for p in t.ports {
                match old.ports.iter_mut().find(|o| (o.num, &o.proto) == (p.num, &p.proto)) {
                    // Un escaneo rápido no borra la versión que dio uno detallado.
                    Some(o) if !p.version.is_empty() || o.version.is_empty() => *o = p,
                    Some(_) => {}
                    None => old.ports.push(p),
                }
            }
        }
        for t in &mut self.targets {
            t.ports.sort_by(|a, b| (&a.proto, a.num).cmp(&(&b.proto, b.num)));
        }
        (self.targets.len() - known, touched.range(..known).count())
    }
}

/// Direcciones escritas o pegadas: separadas por espacios, comas o líneas.
pub fn from_text(s: &str) -> Vec<Target> {
    s.split(|c: char| c.is_whitespace() || c == ',' || c == ';')
        .map(|w| w.trim_start_matches("https://").trim_start_matches("http://").trim_end_matches('/'))
        .filter(|w| SAFE.is_match(w))
        .map(|w| Target { ip: w.into(), ..Default::default() })
        .collect()
}

/// Lee un XML de Nmap (`-oX` o `-oA`). El segundo valor avisa de un escaneo interrumpido.
pub fn read(path: &std::path::Path) -> Result<(Vec<Target>, bool), String> {
    let fail = |e: std::io::Error| format!("No se pudo leer el archivo: {e}");
    if std::fs::metadata(path).map_err(fail)?.len() > MAX_FILE {
        return Err("El archivo es demasiado grande".into());
    }
    parse(&String::from_utf8_lossy(&std::fs::read(path).map_err(fail)?))
}

pub fn parse(xml: &str) -> Result<(Vec<Target>, bool), String> {
    let xml = xml.trim_start_matches('\u{feff}');
    if !xml.contains("<nmaprun") {
        return Err("No es un XML de Nmap. Genera uno con nmap -oX".into());
    }
    if let Ok(t) = hosts(xml) {
        return Ok((t, false));
    }
    // Si Nmap se interrumpe, el archivo queda sin cerrar: vale hasta el último host completo.
    let end = xml.rfind("</host>").ok_or("El XML de Nmap está dañado o no tiene hosts")? + "</host>".len();
    let t = hosts(&format!("{}</nmaprun>", &xml[..end]));
    t.map(|t| (t, true)).map_err(|_| "El XML de Nmap está dañado o no tiene hosts".into())
}

fn hosts(xml: &str) -> Result<Vec<Target>, roxmltree::Error> {
    let options = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let doc = roxmltree::Document::parse_with_options(xml, options)?;
    let mut out = Vec::new();
    for h in doc.root_element().children().filter(|n| n.has_tag_name("host")) {
        let tags = |name: &'static str| h.descendants().filter(move |n| n.has_tag_name(name));
        let status = tags("status").next();
        if status.and_then(|s| s.attribute("state")) == Some("down") {
            continue;
        }
        let ip = tags("address").filter(|a| a.attribute("addrtype") != Some("mac")).find_map(|a| a.attribute("addr"));
        let Some(ip) = ip.filter(|a| SAFE.is_match(a)) else { continue };
        let mut names: Vec<_> = tags("hostname")
            .filter_map(|n| Some((n.attribute("name")?, n.attribute("type") == Some("user"))))
            .filter(|n| SAFE.is_match(n.0) && n.0 != ip)
            .collect();
        names.sort_by_key(|n| !n.1);
        let ports: Vec<Port> = tags("port")
            .filter(|p| p.children().any(|s| s.has_tag_name("state") && s.attribute("state") == Some("open")))
            .filter_map(|p| {
                let s = p.children().find(|n| n.has_tag_name("service"));
                let get = |k| s.and_then(|s| s.attribute(k)).unwrap_or_default();
                let version = [get("product"), get("version")].join(" ");
                Some(Port {
                    num: p.attribute("portid")?.parse().ok()?,
                    proto: p.attribute("protocol").filter(|p| SAFE.is_match(p)).unwrap_or("tcp").into(),
                    service: get("name").into(),
                    version: version.trim().chars().take(120).collect(),
                    tls: get("tunnel") == "ssl",
                })
            })
            .collect();
        // Con -Pn, Nmap da por activas todas las direcciones aunque nadie responda.
        let assumed = status.and_then(|s| s.attribute("reason")) == Some("user-set");
        if ports.is_empty() && assumed {
            continue;
        }
        let (host, vhost) = names.first().map(|n| (n.0.to_string(), n.1)).unwrap_or_default();
        out.push(Target { ip: ip.into(), host, vhost, ports });
    }
    Ok(out)
}

/// Puertos, nombres de servicio y comandos de la biblioteca que les corresponden.
type Rule = (&'static [u16], &'static [&'static str], &'static [&'static str]);
const RULES: &[Rule] = &[
    (&[21], &["ftp"], &["FTP: descarga anónima"]),
    (&[22], &["ssh"], &["Hydra: SSH", "SSH: túnel SOCKS"]),
    (&[53], &["domain"], &["DNS: transferencia de zona", "dnsrecon: enumeración estándar", "DNS: resolución inversa"]),
    (
        &[88],
        &["kerberos-sec", "kerberos"],
        &[
            "Kerbrute: usuarios válidos",
            "Impacket: AS-REP roasting",
            "Impacket: Kerberoasting",
            "Impacket: pedir un TGT",
        ],
    ),
    (&[111, 2049], &["nfs", "rpcbind"], &["NFS: recursos exportados"]),
    (
        &[139, 445],
        &["microsoft-ds", "netbios-ssn"],
        &[
            "NetExec: enumerar SMB",
            "smbclient: listar recursos sin sesión",
            "enum4linux-ng: enumeración completa",
            "smbmap: permisos por recurso",
            "NetExec: usuarios por RID",
            "rpcclient: usuarios sin sesión",
            "Impacket: secretsdump",
            "Impacket: psexec",
        ],
    ),
    (&[161], &["snmp"], &["SNMP: comunidades habituales", "SNMP: recorrer todo"]),
    (
        &[389, 636, 3268, 3269],
        &["ldap", "ldaps", "ldapssl", "globalcatLDAP", "globalcatLDAPssl"],
        &[
            "ldapsearch: base del dominio",
            "ldapdomaindump: volcado del directorio",
            "ldapsearch: usuarios con SPN",
            "BloodHound: recolección remota",
            "Certipy: plantillas vulnerables",
        ],
    ),
    (&[1433], &["ms-sql-s"], &["NetExec: SQL Server"]),
    (&[3306], &["mysql"], &["MySQL: conectar"]),
    (&[3389], &["ms-wbt-server"], &["xfreerdp: escritorio remoto"]),
    (&[5985, 5986], &["wsman", "wsmans"], &["NetExec: WinRM", "evil-winrm: consola remota"]),
    (&[6379], &["redis"], &["Redis: información del servidor"]),
];
const WEB: &[&str] = &[
    "WhatWeb: tecnologías",
    "ffuf: directorios",
    "feroxbuster: recursivo",
    "Nuclei: severidad media o superior",
    "Nikto: revisión del servidor",
    "curl: cabeceras de respuesta",
    "curl: métodos permitidos",
];
const TLS: &[&str] = &["testssl: revisión completa", "sslscan: resumen", "OpenSSL: ver certificado"];
const PORT: &[&str] =
    &["Nmap: servicios y scripts por defecto", "Nmap: scripts de vulnerabilidades", "SearchSploit: buscar un programa"];
const HOST: &[&str] =
    &["Nmap: puertos TCP completos", "Nmap: servicios y scripts por defecto", "Nmap: UDP más comunes"];

/// Nombres de los comandos útiles para un puerto o, sin él, para el host.
pub fn suggest(port: Option<&Port>) -> Vec<&'static str> {
    let Some(p) = port else { return HOST.to_vec() };
    let mut out = Vec::new();
    for (ports, services, names) in RULES {
        if services.contains(&p.service.as_str()) || ports.contains(&p.num) {
            out.extend_from_slice(names);
        }
    }
    if p.is_web() {
        out.extend_from_slice(WEB);
    }
    if p.proto == "tcp" && p.is_tls() {
        out.extend_from_slice(TLS);
    }
    out.extend_from_slice(PORT);
    out
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub const SCAN: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE nmaprun>
<?xml-stylesheet href="file:///usr/share/nmap/nmap.xsl" type="text/xsl"?>
<nmaprun scanner="nmap" args="nmap -sV -oX a.xml 10.0.0.0/24">
<host><status state="up" reason="echo-reply"/><address addr="10.0.0.5" addrtype="ipv4"/><address addr="00:11:22:33:44:55" addrtype="mac"/>
<hostnames><hostname name="dc01.cliente.local" type="PTR"/></hostnames>
<ports><extraports state="closed" count="996"/>
<port protocol="tcp" portid="445"><state state="open"/><service name="microsoft-ds" product="Windows Server 2019" version="17763"/></port>
<port protocol="tcp" portid="88"><state state="open"/><service name="kerberos-sec"/></port>
<port protocol="tcp" portid="23"><state state="filtered"/><service name="telnet"/></port>
<port protocol="udp" portid="161"><state state="open"/><service name="snmp"/></port></ports></host>
<host><status state="up" reason="syn-ack"/><address addr="10.0.0.9" addrtype="ipv4"/>
<hostnames><hostname name="x;rm -rf" type="PTR"/><hostname name="app.cliente.com" type="user"/></hostnames>
<ports><port protocol="tcp" portid="22"><state state="open"/><service name="ssh" product="OpenSSH" version="8.9p1"/></port>
<port protocol="tcp" portid="8443"><state state="open"/><service name="http" tunnel="ssl" product="nginx"/></port></ports></host>
<host><status state="up" reason="user-set"/><address addr="10.0.0.10" addrtype="ipv4"/></host>
<host><status state="down"/><address addr="10.0.0.11" addrtype="ipv4"/></host>
<runstats/></nmaprun>"#;

    #[test]
    fn lee_nmap() {
        let (t, partial) = parse(SCAN).unwrap();
        assert!(!partial);
        assert_eq!(t.iter().map(|t| t.ip.as_str()).collect::<Vec<_>>(), ["10.0.0.5", "10.0.0.9"]);
        assert_eq!((t[0].host.as_str(), t[0].vhost, t[0].ports.len()), ("dc01.cliente.local", false, 3));
        assert_eq!((t[1].host.as_str(), t[1].vhost), ("app.cliente.com", true), "el nombre peligroso se descarta");
        assert_eq!(t[1].ports[1].label(), "8443/tcp  http  nginx");
        // Escaneo cortado a la mitad del segundo host.
        let cut = &SCAN[..SCAN.find("8443").unwrap()];
        let (t, partial) = parse(cut).unwrap();
        assert_eq!((t.len(), partial), (1, true));
        for bad in ["", "hola", "<nmaprun", "<nmaprun><host>"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    /// Un barrido grande debe leerse en segundos.
    #[test]
    fn escaneo_grande() {
        let start = SCAN.find("<host>").unwrap();
        let end = SCAN.find("<host><status state=\"up\" reason=\"syn-ack\"").unwrap();
        let mut xml = SCAN[..start].to_string();
        for i in 0..5000 {
            xml += &SCAN[start..end].replace("10.0.0.5", &format!("10.1.{}.{}", i / 256, i % 256));
        }
        xml += "</nmaprun>";
        let t = std::time::Instant::now();
        let mut p = crate::core::new_project("x");
        assert_eq!(p.merge(parse(&xml).unwrap().0), (5000, 0));
        assert!(t.elapsed().as_secs() < 10, "{:?}", t.elapsed());
    }

    #[test]
    fn elegir_rellena_los_datos() {
        let mut p = crate::core::new_project("x");
        assert_eq!(p.merge(parse(SCAN).unwrap().0), (2, 0));
        assert_eq!(p.target(), None);
        p.choose(1, None);
        assert_eq!((p.target(), p.var("puerto"), p.var("url")), (Some(1), "22,8443", "https://app.cliente.com:8443"));
        p.choose(1, Some(0));
        assert_eq!(p.var("puerto"), "22");
        p.choose(0, None);
        assert_eq!(
            (p.var("ip"), p.var("puerto"), p.var("url")),
            ("10.0.0.5", "88,445", ""),
            "sin la URL del otro host"
        );
        p.vars.insert("url".into(), "https://mia.com".into());
        p.choose(1, None);
        assert_eq!(p.var("url"), "https://mia.com", "la escrita a mano se respeta");
        p.choose(1, Some(1));
        assert_eq!(p.var("url"), "https://app.cliente.com:8443", "salvo al elegir un puerto web");
        p.choose(9, Some(9));
    }

    #[test]
    fn sumar_no_pierde_datos() {
        let mut p = crate::core::new_project("x");
        p.merge(parse(SCAN).unwrap().0);
        let mut quick = Target { ip: "10.0.0.9".into(), ..Default::default() };
        for num in [80, 22] {
            quick.ports.push(Port { num, proto: "tcp".into(), service: "x".into(), ..Default::default() });
        }
        assert_eq!(p.merge(vec![quick, Target { ip: "10.0.0.7".into(), ..Default::default() }]), (1, 1));
        let t = &p.targets[1];
        assert_eq!(t.tcp(), "22,80,8443");
        assert_eq!((t.host.as_str(), t.ports[0].version.as_str()), ("app.cliente.com", "OpenSSH 8.9p1"));
        let typed = from_text(" 10.0.0.1, 10.0.1.0/24\nhttps://a.com/ $(id) -oX ");
        assert_eq!(typed.iter().map(|t| t.ip.as_str()).collect::<Vec<_>>(), ["10.0.0.1", "10.0.1.0/24", "a.com"]);
    }

    #[test]
    fn sugerencias_existen() {
        let all = crate::commands::builtin();
        let names = RULES.iter().flat_map(|r| r.2).chain(WEB).chain(TLS).chain(PORT).chain(HOST);
        for n in names {
            assert!(all.iter().any(|c| c.nombre == *n), "{n}");
        }
        let web = Port { num: 8443, proto: "tcp".into(), service: "http".into(), ..Default::default() };
        assert!(suggest(Some(&web)).contains(&"sslscan: resumen"));
        assert!(!Port { num: 5985, ..web }.is_web());
    }
}
