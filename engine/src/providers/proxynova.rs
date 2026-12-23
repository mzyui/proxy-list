use crate::config::ProviderConfig;
use crate::fields::{build_proxy, ProxyInput};
use crate::http_client::{HttpClient, RequestOptions};
use crate::logger::Logger;
use crate::model::Proxy;
use crate::safe_parse::parse_obfuscated_ip;
use std::sync::Arc;

pub fn parse_proxynova(payload: &serde_json::Value) -> Vec<Proxy> {
    let mut out = Vec::new();
    let rows = payload
        .get("data")
        .and_then(|d| d.as_array())
        .cloned()
        .unwrap_or_default();
    for row in &rows {
        let Some(ip) = parse_obfuscated_ip(row.get("ip").and_then(|v| v.as_str())) else {
            continue;
        };
        let port = value_to_string(row.get("port"));
        let country = row.get("countryCode").and_then(|v| v.as_str());
        let anonymity = row.get("anonymity").and_then(|v| v.as_str());
        let mut input = ProxyInput::new(&ip, port.as_deref().unwrap_or(""), "http", "proxynova");
        input.country = country;
        input.anonymity = anonymity;
        if let Some(proxy) = build_proxy(input) {
            out.push(proxy);
        }
    }
    out
}

pub(crate) fn value_to_string(v: Option<&serde_json::Value>) -> Option<String> {
    match v {
        Some(serde_json::Value::String(s)) => Some(s.clone()),
        Some(serde_json::Value::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

pub(crate) async fn proxynova(
    config: &ProviderConfig,
    http: &HttpClient,
    logger: &Arc<Logger>,
) -> Vec<Proxy> {
    let url = config
        .endpoints
        .as_ref()
        .and_then(|e| e.get("list"))
        .map(|s| s.as_str())
        .unwrap_or("https://api.proxynova.com/proxylist");
    let opts = RequestOptions::from_config(config);
    match http.get_json(url, &opts).await {
        Ok(payload) => parse_proxynova(&payload),
        Err(message) => {
            logger.warn(
                "proxynova request failed",
                serde_json::json!({ "message": message }),
            );
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proxynova_decodes_obfuscated() {
        let payload = serde_json::json!({
            "data": [
                { "ip": "'93.115.' + '25.14'", "port": "8080", "countryCode": "ro", "anonymity": "elite" },
                { "ip": "garbage", "port": "80" }
            ]
        });
        let proxies = parse_proxynova(&payload);
        assert_eq!(proxies.len(), 1);
        assert_eq!(proxies[0].ip, "93.115.25.14");
        assert_eq!(proxies[0].port, 8080);
        assert_eq!(proxies[0].country.as_deref(), Some("RO"));
        assert_eq!(proxies[0].anonymity.as_deref(), Some("elite"));
    }
}
