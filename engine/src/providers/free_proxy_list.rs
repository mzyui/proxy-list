use super::parse_scheme_lines;
use crate::config::ProviderConfig;
use crate::http_client::{HttpClient, RequestOptions};
use crate::logger::Logger;
use crate::model::Proxy;
use std::sync::Arc;

pub(crate) async fn free_proxy_list(
    config: &ProviderConfig,
    http: &HttpClient,
    logger: &Arc<Logger>,
) -> Vec<Proxy> {
    // The site redesigned in Dec 2026: the HTML table is JS-rendered (no
    // proxy rows in the raw HTML) and the satellite domains redirect here.
    // It now publishes a free official TXT API with protocol://ip:port
    // lines, rebuilt every minute.
    let url = config
        .endpoints
        .as_ref()
        .and_then(|e| e.get("all"))
        .map(|s| s.as_str())
        .unwrap_or("https://free-proxy-list.net/api/free-proxy-list-protocol.txt");
    let opts = RequestOptions::from_config(config);
    match http.get_text(url, &opts).await {
        Ok(body) => parse_scheme_lines(&body, "free-proxy-list"),
        Err(message) => {
            logger.warn(
                "free-proxy-list api failed",
                serde_json::json!({ "url": url, "message": message }),
            );
            Vec::new()
        }
    }
}
