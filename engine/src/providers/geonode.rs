use super::proxynova::value_to_string;
use crate::config::ProviderConfig;
use crate::fields::{build_proxy, ProxyInput};
use crate::http_client::{HttpClient, RequestOptions};
use crate::logger::Logger;
use crate::model::Proxy;
use std::sync::Arc;

pub fn parse_geonode(payload: &serde_json::Value) -> Vec<Proxy> {
    let mut out = Vec::new();
    let rows = payload
        .get("data")
        .and_then(|d| d.as_array())
        .cloned()
        .unwrap_or_default();
    for row in &rows {
        let protocols: Vec<String> = row
            .get("protocols")
            .and_then(|p| p.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();
        let ip = row.get("ip").and_then(|v| v.as_str()).unwrap_or("");
        let port = value_to_string(row.get("port")).unwrap_or_default();
        let country = row.get("country").and_then(|v| v.as_str());
        let anonymity = row.get("anonymityLevel").and_then(|v| v.as_str());
        let latency = row.get("latency").and_then(|v| v.as_f64());
        for protocol in &protocols {
            let mut input = ProxyInput::new(ip, &port, protocol, "geonode");
            input.country = country;
            input.anonymity = anonymity;
            input.response_time_ms = latency.map(|l| l.round());
            if let Some(proxy) = build_proxy(input) {
                out.push(proxy);
            }
        }
    }
    out
}

pub(crate) async fn geonode(
    config: &ProviderConfig,
    http: &HttpClient,
    logger: &Arc<Logger>,
) -> Vec<Proxy> {
    const BASE: &str = "https://proxylist.geonode.com/api/proxy-list";
    const PAGES: u32 = 3;
    const LIMIT: u32 = 500;
    let mut out = Vec::new();
    let opts = RequestOptions::from_config(config);
    for page in 1..=PAGES {
        let url = format!("{BASE}?limit={LIMIT}&page={page}&sort_by=lastChecked&sort_type=desc");
        let body = match http.get_text(&url, &opts).await {
            Ok(b) => b,
            Err(message) => {
                logger.warn(
                    "geonode page failed",
                    serde_json::json!({ "page": page, "message": message }),
                );
                continue;
            }
        };
        let payload: serde_json::Value = match serde_json::from_str(&body) {
            Ok(p) => p,
            Err(e) => {
                logger.warn(
                    "geonode returned invalid JSON",
                    serde_json::json!({ "page": page, "message": e.to_string() }),
                );
                continue;
            }
        };
        let rows_len = payload
            .get("data")
            .and_then(|d| d.as_array())
            .map(|a| a.len())
            .unwrap_or(0);
        if rows_len == 0 {
            break;
        }
        out.extend(parse_geonode(&payload));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geonode_multi_protocol() {
        let payload = serde_json::json!({
            "data": [{
                "ip": "1.2.3.4", "port": "8080",
                "protocols": ["http", "socks5"],
                "country": "US", "anonymityLevel": "elite", "latency": 1234.7
            }]
        });
        let proxies = parse_geonode(&payload);
        assert_eq!(proxies.len(), 2);
        assert_eq!(proxies[0].proxy_type, "http");
        assert_eq!(proxies[0].response_time_ms, Some(1235));
        assert_eq!(proxies[0].source, "geonode");
        assert_eq!(proxies[1].proxy_type, "socks5");

        let empty =
            serde_json::json!({ "data": [{ "ip": "1.2.3.4", "port": 80, "protocols": [] }] });
        assert!(parse_geonode(&empty).is_empty());
    }
}
