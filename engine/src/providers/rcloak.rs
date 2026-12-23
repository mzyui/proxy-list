use crate::config::ProviderConfig;
use crate::fields::{build_proxy, ProxyInput};
use crate::http_client::{HttpClient, RequestOptions};
use crate::logger::Logger;
use crate::model::Proxy;
use std::sync::Arc;

/// rcloak.com publishes one unchecked list, `protocol://ip:port` per line
/// (about 1.8M lines / 47 MB, with many duplicate entries). Parse the
/// scheme as the proxy type and deduplicate within the provider so the
/// rest of the pipeline only sees unique records.
pub fn parse_rcloak_line(
    line: &str,
    seen: &mut std::collections::HashSet<String>,
    out: &mut Vec<Proxy>,
) {
    let Some((scheme, rest)) = line.trim().split_once("://") else {
        return;
    };
    let proxy_type = match scheme {
        "http" | "https" | "socks4" | "socks5" => scheme,
        _ => return,
    };
    let Some((ip, port)) = rest.rsplit_once(':') else {
        return;
    };
    if !seen.insert(format!("{proxy_type}://{ip}:{port}")) {
        return;
    }
    if let Some(proxy) = build_proxy(ProxyInput::new(ip, port, proxy_type, "rcloak")) {
        out.push(proxy);
    }
}

#[cfg(test)]
pub fn parse_rcloak(body: &str) -> Vec<Proxy> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for line in body.lines() {
        parse_rcloak_line(line, &mut seen, &mut out);
    }
    out
}

pub(crate) async fn rcloak(
    config: &ProviderConfig,
    http: &HttpClient,
    logger: &Arc<Logger>,
) -> Vec<Proxy> {
    let url = config
        .endpoints
        .as_ref()
        .and_then(|e| e.get("all"))
        .map(|s| s.as_str())
        .unwrap_or("https://rcloak.com/api/proxies/raw?protocol=all");
    let opts = RequestOptions::from_config(config);
    // Streamed line by line: the list is tens of MB and growing, so it
    // must not be buffered whole (it outgrew the 64 MB response cap).
    let mut seen = std::collections::HashSet::new();
    let mut proxies = Vec::new();
    let result = http
        .get_lines(url, &opts, &mut |line| {
            parse_rcloak_line(line, &mut seen, &mut proxies);
        })
        .await;
    match result {
        Ok(bytes) => logger.info(
            "rcloak fetched",
            serde_json::json!({ "bytes": bytes, "unique": proxies.len() }),
        ),
        Err(message) => logger.warn(
            "rcloak request failed",
            serde_json::json!({ "message": message, "unique_so_far": proxies.len() }),
        ),
    }
    proxies
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rcloak_scheme_lines_deduped() {
        let proxies = parse_rcloak(
            "http://1.2.3.4:8080\nsocks5://5.6.7.8:1080\nhttp://1.2.3.4:8080\nsocks4://9.9.9.9:4145\nftp://1.1.1.1:21\ngarbage\n",
        );
        assert_eq!(proxies.len(), 3);
        assert_eq!(proxies[0].proxy_type, "http");
        assert_eq!(proxies[1].proxy_type, "socks5");
        assert_eq!(proxies[1].source, "rcloak");
        assert_eq!(proxies[2].proxy_type, "socks4");
    }
}
