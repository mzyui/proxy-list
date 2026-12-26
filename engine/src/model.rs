use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Proxy {
    pub ip: String,
    pub port: u16,
    #[serde(rename = "type")]
    pub proxy_type: String,
    pub country: Option<String>,
    pub anonymity: Option<String>,
    pub source: String,
    pub last_checked: Option<String>,
    pub response_time_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProviderResult {
    pub name: String,
    pub ok: bool,
    pub count: usize,
    #[serde(rename = "durationMs")]
    pub duration_ms: u128,
    pub error: Option<String>,
    pub unique: usize,
    /// Distinct proxies this provider itself returned, ignoring other
    /// providers. `unique` is first-wins contribution, so a provider late
    /// in config order (github-raw) looks tiny there even when it carries
    /// most of the list on its own; `distinct` shows its standalone size.
    pub distinct: usize,
}

pub fn proxy_key(proxy: &Proxy) -> String {
    format!("{}://{}:{}", proxy.proxy_type, proxy.ip, proxy.port)
}

/// Remove duplicates, merging country/anonymity from later duplicates into
/// the first occurrence. Order is preserved.
pub fn deduplicate(proxies: Vec<Proxy>) -> Vec<Proxy> {
    let mut seen: indexmap::IndexMap<String, Proxy> = indexmap::IndexMap::new();
    for proxy in proxies {
        let key = proxy_key(&proxy);
        match seen.get_mut(&key) {
            None => {
                seen.insert(key, proxy);
            }
            Some(existing) => {
                if existing.country.is_none() {
                    existing.country = proxy.country;
                }
                if existing.anonymity.is_none() {
                    existing.anonymity = proxy.anonymity;
                }
            }
        }
    }
    seen.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(proxy_type: &str) -> Proxy {
        Proxy {
            ip: "1.2.3.4".into(),
            port: 80,
            proxy_type: proxy_type.into(),
            country: None,
            anonymity: None,
            source: "a".into(),
            last_checked: None,
            response_time_ms: None,
        }
    }

    #[test]
    fn removes_exact_duplicates() {
        assert_eq!(
            deduplicate(vec![mk("http"), mk("http"), mk("http")]).len(),
            1
        );
    }

    #[test]
    fn keeps_distinct_types() {
        assert_eq!(deduplicate(vec![mk("http"), mk("socks5")]).len(), 2);
    }

    #[test]
    fn merges_metadata() {
        let mut dup = mk("http");
        dup.country = Some("US".into());
        dup.anonymity = Some("elite".into());
        let out = deduplicate(vec![mk("http"), dup]);
        assert_eq!(out[0].country.as_deref(), Some("US"));
        assert_eq!(out[0].anonymity.as_deref(), Some("elite"));
    }

    #[test]
    fn proxy_key_format() {
        assert_eq!(proxy_key(&mk("http")), "http://1.2.3.4:80");
    }
}
