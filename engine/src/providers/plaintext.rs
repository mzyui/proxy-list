use super::parse_plaintext;
use crate::config::ProviderConfig;
use crate::http_client::{HttpClient, RequestOptions};
use crate::logger::Logger;
use crate::model::Proxy;
use std::sync::Arc;

/// proxyscrape / openproxylist: plain-text lists per protocol from endpoints.
pub(crate) async fn plaintext_endpoints(
    config: &ProviderConfig,
    http: &HttpClient,
    logger: &Arc<Logger>,
    source: &str,
) -> Vec<Proxy> {
    let mut out = Vec::new();
    let opts = RequestOptions::from_config(config);
    if let Some(endpoints) = &config.endpoints {
        for (proxy_type, url) in endpoints {
            match http.get_text(url, &opts).await {
                Ok(body) => parse_plaintext(&body, proxy_type, source, &mut out),
                Err(message) => {
                    logger.warn(
                        &format!("{source} endpoint failed"),
                        serde_json::json!({ "type": proxy_type, "message": message }),
                    );
                }
            }
        }
    }
    out
}

pub(crate) async fn proxyscan(
    config: &ProviderConfig,
    http: &HttpClient,
    logger: &Arc<Logger>,
) -> Vec<Proxy> {
    let mut out = Vec::new();
    let base = config
        .base_url
        .as_deref()
        .unwrap_or("https://www.proxyscan.io");
    let opts = RequestOptions::from_config(config);
    for proxy_type in ["http", "https", "socks4", "socks5"] {
        let url = format!("{base}/download?type={proxy_type}");
        match http.get_text(&url, &opts).await {
            Ok(body) => parse_plaintext(&body, proxy_type, "proxyscan", &mut out),
            Err(message) => {
                logger.warn(
                    "proxyscan download failed",
                    serde_json::json!({ "type": proxy_type, "message": message }),
                );
            }
        }
    }
    out
}
