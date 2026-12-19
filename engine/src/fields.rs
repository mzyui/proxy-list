//! Low-level validation and sanitization helpers (port of utils/validators.js).

use crate::model::Proxy;

pub const VALID_TYPES: [&str; 4] = ["http", "https", "socks4", "socks5"];

pub fn is_valid_ip(ip: &str) -> bool {
    let ip = ip.trim();
    let parts: Vec<&str> = ip.split('.').collect();
    if parts.len() != 4 {
        return false;
    }
    parts.iter().all(|p| {
        // Match the JS regex: 1-3 digits, value <= 255, no sign/space.
        !p.is_empty()
            && p.len() <= 3
            && p.bytes().all(|b| b.is_ascii_digit())
            && p.parse::<u32>().map(|v| v <= 255).unwrap_or(false)
            // regex alternatives reject e.g. "001"? No: [01]?[0-9][0-9]? accepts
            // up to 3 digits starting 0/1, and 2[0-4]x / 25[0-5]. So "299" and
            // "199" differ: 199 ok, 299 not (already >255), "249" ok.
            && {
                let v: u32 = p.parse().unwrap_or(999);
                v <= 255
            }
    })
}

pub fn is_valid_port(port: i64) -> bool {
    (1..=65535).contains(&port)
}

pub fn is_valid_type(t: &str) -> bool {
    VALID_TYPES.contains(&t.trim().to_lowercase().as_str())
}

/// Strip control characters and collapse whitespace; drop <>"'`\ characters.
pub fn sanitize_string(value: Option<&str>, max_length: usize) -> String {
    let Some(value) = value else {
        return String::new();
    };
    let cleaned: String = value
        .chars()
        .map(|c| {
            if (c as u32) < 0x20 || c as u32 == 0x7f {
                ' '
            } else {
                c
            }
        })
        .filter(|c| !matches!(c, '<' | '>' | '"' | '\'' | '`' | '\\'))
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.chars().take(max_length).collect()
}

pub fn sanitize(value: Option<&str>) -> String {
    sanitize_string(value, 120)
}

pub fn normalize_type(raw: Option<&str>) -> Option<String> {
    let s = sanitize(raw).to_lowercase();
    // JS: replace(/\s*proxy\s*/g,'') then remove all whitespace.
    let mut stripped = String::new();
    let mut rest = s.as_str();
    while let Some(idx) = rest.find("proxy") {
        stripped.push_str(&rest[..idx]);
        rest = &rest[idx + 5..];
    }
    stripped.push_str(rest);
    let s: String = stripped.chars().filter(|c| !c.is_whitespace()).collect();
    if s.is_empty() {
        return None;
    }
    if s.contains("socks5") {
        Some("socks5".into())
    } else if s.contains("socks4") {
        Some("socks4".into())
    } else if s.contains("socks") {
        Some("socks5".into())
    } else if s.contains("https") || s == "ssl" || s == "yes" {
        Some("https".into())
    } else if s.contains("http") {
        Some("http".into())
    } else {
        None
    }
}

pub fn normalize_anonymity(raw: Option<&str>) -> Option<String> {
    let s = sanitize(raw).to_lowercase();
    if s.is_empty() {
        return None;
    }
    if s.contains("elite") || s.contains("high") {
        Some("elite".into())
    } else if is_non_anonymous(&s) || s.starts_with("non") {
        Some("transparent".into())
    } else if s.contains("anonymous") {
        Some("anonymous".into())
    } else if s.contains("transparent") || s.contains("none") || s.contains("no ") {
        Some("transparent".into())
    } else {
        None
    }
}

fn is_non_anonymous(s: &str) -> bool {
    // /\bnon[- ]?anonymous\b/
    for pat in ["non-anonymous", "non anonymous", "nonanonymous"] {
        if let Some(idx) = s.find(pat) {
            let before_ok = idx == 0
                || !s[..idx]
                    .chars()
                    .last()
                    .map(|c| c.is_alphanumeric() || c == '_')
                    .unwrap_or(false);
            let after = &s[idx + pat.len()..];
            let after_ok = after.is_empty()
                || !after
                    .chars()
                    .next()
                    .map(|c| c.is_alphanumeric() || c == '_')
                    .unwrap_or(false);
            if before_ok && after_ok {
                return true;
            }
        }
    }
    false
}

pub fn normalize_country(raw: Option<&str>) -> Option<String> {
    let s = sanitize(raw).to_uppercase();
    // /\b([A-Z]{2})\b/ — first standalone 2-letter token.
    let bytes = s.as_bytes();
    let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut i = 0;
    while i + 1 < bytes.len() {
        if bytes[i].is_ascii_uppercase()
            && bytes[i + 1].is_ascii_uppercase()
            && (i == 0 || !is_word(bytes[i - 1]))
            && (i + 2 >= bytes.len() || !is_word(bytes[i + 2]))
        {
            return Some(s[i..i + 2].to_string());
        }
        i += 1;
    }
    None
}

pub struct ProxyInput<'a> {
    pub ip: Option<&'a str>,
    pub port: Option<&'a str>,
    pub proxy_type: Option<&'a str>,
    pub country: Option<&'a str>,
    pub anonymity: Option<&'a str>,
    pub source: Option<&'a str>,
    pub response_time_ms: Option<f64>,
}

impl<'a> ProxyInput<'a> {
    pub fn new(ip: &'a str, port: &'a str, proxy_type: &'a str, source: &'a str) -> Self {
        Self {
            ip: Some(ip),
            port: Some(port),
            proxy_type: Some(proxy_type),
            country: None,
            anonymity: None,
            source: Some(source),
            response_time_ms: None,
        }
    }
}

/// Build a validated, normalized proxy record; None when input fails validation.
pub fn build_proxy(input: ProxyInput) -> Option<Proxy> {
    let clean_ip: String = sanitize_string(input.ip, 45)
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    if !is_valid_ip(&clean_ip) {
        return None;
    }
    let port_digits: String = input
        .port
        .unwrap_or("")
        .chars()
        .filter(|c| c.is_ascii_digit())
        .collect();
    // JS Number("") === 0, Number of huge digit strings may overflow f64 to
    // a non-integer-range value; parse as f64 then check integer range.
    let clean_port: f64 = if port_digits.is_empty() {
        0.0
    } else {
        port_digits.parse().unwrap_or(f64::INFINITY)
    };
    if clean_port.fract() != 0.0 || !is_valid_port(clean_port as i64) || clean_port > 65535.0 {
        return None;
    }
    let clean_type = normalize_type(input.proxy_type)?;
    if !is_valid_type(&clean_type) {
        return None;
    }
    let latency = match input.response_time_ms {
        Some(v) if v.is_finite() && (0.0..=600000.0).contains(&v) => Some(v.round() as i64),
        _ => None,
    };
    let source = sanitize_string(input.source, 40);
    Some(Proxy {
        ip: clean_ip,
        port: clean_port as u16,
        proxy_type: clean_type,
        country: normalize_country(input.country),
        anonymity: normalize_anonymity(input.anonymity),
        source: if source.is_empty() {
            "unknown".into()
        } else {
            source
        },
        last_checked: None,
        response_time_ms: latency,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ip_validation() {
        for ip in ["1.2.3.4", "255.255.255.255", "0.0.0.0", "192.168.1.1"] {
            assert!(is_valid_ip(ip), "{ip}");
        }
        for ip in ["256.1.1.1", "1.2.3", "1.2.3.4.5", "abc", "", "1.2.3.-4"] {
            assert!(!is_valid_ip(ip), "{ip}");
        }
    }

    #[test]
    fn port_validation() {
        for p in [1, 80, 8080, 65535] {
            assert!(is_valid_port(p));
        }
        for p in [0, -1, 65536] {
            assert!(!is_valid_port(p));
        }
    }

    #[test]
    fn type_validation() {
        for t in VALID_TYPES {
            assert!(is_valid_type(t));
        }
        assert!(!is_valid_type("ftp"));
    }

    #[test]
    fn sanitize_cases() {
        assert_eq!(
            sanitize(Some("  <script>alert(\"x\")</script> ")),
            "scriptalert(x)/script"
        );
        assert_eq!(sanitize(Some("a \n\t b")), "a b");
        assert_eq!(sanitize_string(Some(&"x".repeat(500)), 10).len(), 10);
        assert_eq!(sanitize(None), "");
    }

    #[test]
    fn normalize_types() {
        assert_eq!(normalize_type(Some("HTTP proxy")).as_deref(), Some("http"));
        assert_eq!(normalize_type(Some("https")).as_deref(), Some("https"));
        assert_eq!(normalize_type(Some("Socks5")).as_deref(), Some("socks5"));
        assert_eq!(normalize_type(Some("SOCKS 4")).as_deref(), Some("socks4"));
        assert_eq!(normalize_type(Some("socks")).as_deref(), Some("socks5"));
        assert_eq!(normalize_type(Some("garbage")), None);
        assert_eq!(normalize_type(Some("")), None);
    }

    #[test]
    fn normalize_anonymity_levels() {
        assert_eq!(
            normalize_anonymity(Some("elite proxy")).as_deref(),
            Some("elite")
        );
        assert_eq!(
            normalize_anonymity(Some("high anonymity")).as_deref(),
            Some("elite")
        );
        assert_eq!(
            normalize_anonymity(Some("anonymous")).as_deref(),
            Some("anonymous")
        );
        assert_eq!(
            normalize_anonymity(Some("transparent")).as_deref(),
            Some("transparent")
        );
        assert_eq!(normalize_anonymity(Some("whatever")), None);
    }

    #[test]
    fn normalize_countries() {
        assert_eq!(
            normalize_country(Some("us United States")).as_deref(),
            Some("US")
        );
        assert_eq!(normalize_country(Some("Germany")), None);
    }

    #[test]
    fn build_proxy_record() {
        let mut input = ProxyInput::new(" 1.2.3.4 ", "8080", "HTTP proxy", "test");
        input.country = Some("us");
        input.anonymity = Some("elite");
        let p = build_proxy(input).unwrap();
        assert_eq!(p.ip, "1.2.3.4");
        assert_eq!(p.port, 8080);
        assert_eq!(p.proxy_type, "http");
        assert_eq!(p.country.as_deref(), Some("US"));
        assert_eq!(p.anonymity.as_deref(), Some("elite"));
        assert_eq!(p.source, "test");
        assert_eq!(p.last_checked, None);
        assert_eq!(p.response_time_ms, None);
    }

    #[test]
    fn build_proxy_rejects() {
        assert!(build_proxy(ProxyInput::new("999.1.1.1", "80", "http", "t")).is_none());
        assert!(build_proxy(ProxyInput::new("1.2.3.4", "0", "http", "t")).is_none());
        assert!(build_proxy(ProxyInput::new("1.2.3.4", "80", "gopher", "t")).is_none());
    }

    #[test]
    fn build_proxy_source_and_latency() {
        let mut input = ProxyInput::new("1.2.3.4", "80", "http", "");
        assert_eq!(
            build_proxy(ProxyInput { ..input }).unwrap().source,
            "unknown"
        );
        input.response_time_ms = Some(1234.7);
        assert_eq!(build_proxy(input).unwrap().response_time_ms, Some(1235));
        for bad in [-5.0, 999999999.0, f64::NAN] {
            let mut i = ProxyInput::new("1.2.3.4", "8080", "http", "t");
            i.response_time_ms = Some(bad);
            assert_eq!(build_proxy(i).unwrap().response_time_ms, None);
        }
    }
}
