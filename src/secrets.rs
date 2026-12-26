//! Detección heurística de secretos. Puede fallar: por eso también se marcan a mano (Ctrl+M).
use regex::RegexSet;
use std::sync::LazyLock;

pub const RULES: &[(&str, &str)] = &[
    ("JWT", r"\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{4,}\.[A-Za-z0-9_-]*"),
    ("clave privada", r"-----BEGIN [A-Z ]*PRIVATE KEY"),
    ("clave AWS", r"\b(AKIA|ASIA)[A-Z0-9]{16}\b"),
    ("token GitHub", r"\b(gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,})"),
    ("token GitLab", r"\bglpat-[A-Za-z0-9_-]{16,}"),
    ("token Slack", r"\bxox[abeoprs]-[A-Za-z0-9-]{10,}"),
    ("clave Google", r"\bAIza[A-Za-z0-9_-]{35}"),
    ("clave de API", r"\bsk[-_][A-Za-z0-9_-]{16,}"),
    ("cabecera de sesión", r"(?im)^\s*(authorization|proxy-authorization|cookie|set-cookie|x-api-key)\s*:\s*\S+"),
    ("token Bearer", r"(?i)\bbearer\s+[A-Za-z0-9._~+/-]{16,}"),
    (
        "contraseña",
        r#"(?i)(password|passwd|pwd|contraseña|clave|secret|api_?key|access_token|refresh_token)["']?\s*[:=]\s*["']?[^\s"'&]{4,}"#,
    ),
    ("hash NTLM", r"(?i)\b[a-f0-9]{32}:[a-f0-9]{32}\b"),
    ("URL con credenciales", r"(?i)\b[a-z][a-z0-9+.-]*://[^\s/:@]+:[^\s/@]+@"),
];

static SET: LazyLock<RegexSet> = LazyLock::new(|| RegexSet::new(RULES.iter().map(|r| r.1)).expect("reglas válidas"));

pub fn detect(text: &str) -> Option<&'static str> {
    SET.matches(text).iter().next().map(|i| RULES[i].0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detecta() {
        for (s, k) in [
            ("eyJhbGciOiJIUzI1NiJ9.eyJhIjoxfQ.abc", "JWT"),
            ("-----BEGIN RSA PRIVATE KEY-----", "clave privada"),
            ("AKIAIOSFODNN7EXAMPLE", "clave AWS"),
            ("GET / HTTP/1.1\r\nHost: a\r\nCookie: sid=1", "cabecera de sesión"),
            ("password=hunter22", "contraseña"),
            (r#"{"password": "hunter22"}"#, "contraseña"),
            ("aad3b435b51404eeaad3b435b51404ee:31d6cfe0d16ae931b73c59d7e0c089c0", "hash NTLM"),
            ("ftp://user:pass@host/", "URL con credenciales"),
        ] {
            assert_eq!(detect(s), Some(k), "{s}");
        }
    }

    #[test]
    fn texto_normal_no() {
        for s in ["hola mundo", "nmap -sV 10.0.0.1", "https://a.com:8080/x?y=1", "ver la clave del problema"] {
            assert_eq!(detect(s), None, "{s}");
        }
    }
}
