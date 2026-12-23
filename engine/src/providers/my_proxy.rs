use crate::config::ProviderConfig;
use crate::fields::{build_proxy, ProxyInput};
use crate::http_client::{HttpClient, RequestOptions};
use crate::logger::Logger;
use crate::model::Proxy;
use std::sync::Arc;

pub fn parse_my_proxy(html: &str) -> Vec<Proxy> {
    let re =
        regex::Regex::new(r"\b((?:\d{1,3}\.){3}\d{1,3}):(\d{1,5})(?:#([A-Za-z]{2}))?").unwrap();
    let mut out = Vec::new();
    for caps in re.captures_iter(html) {
        let mut input = ProxyInput::new(&caps[1], &caps[2], "http", "my-proxy");
        input.country = caps.get(3).map(|m| m.as_str());
        if let Some(proxy) = build_proxy(input) {
            out.push(proxy);
        }
    }
    out
}

pub(crate) async fn my_proxy(
    config: &ProviderConfig,
    http: &HttpClient,
    logger: &Arc<Logger>,
) -> Vec<Proxy> {
    let opts = RequestOptions::from_config(config);
    match http
        .get_text("https://www.my-proxy.com/free-proxy-list.html", &opts)
        .await
    {
        Ok(html) => parse_my_proxy(&html),
        Err(message) => {
            logger.warn(
                "my-proxy request failed",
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
    fn my_proxy_pairs() {
        let proxies = parse_my_proxy("x 1.2.3.4:8080#US y 5.6.7.8:3128");
        assert_eq!(proxies.len(), 2);
        assert_eq!(proxies[0].country.as_deref(), Some("US"));
    }
}
