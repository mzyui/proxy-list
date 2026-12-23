use super::parse_scheme_lines;
use crate::config::ProviderConfig;
use crate::fields::{build_proxy, ProxyInput};
use crate::http_client::{HttpClient, RequestOptions};
use crate::logger::Logger;
use crate::model::Proxy;
use crate::table::{cell, extract_table, header_index};
use std::sync::Arc;

pub fn parse_free_proxy_list(html: &str, selector: &str, default_type: &str) -> Vec<Proxy> {
    let table = extract_table(html, selector);
    let i_ip = header_index(&table.header, &["ip address", "ip"]).max(0);
    let i_port = header_index(&table.header, &["port"]);
    let i_country = header_index(&table.header, &["code", "country"]);
    let i_anon = header_index(&table.header, &["anonymity"]);
    let i_https = header_index(&table.header, &["https"]);
    let i_version = header_index(&table.header, &["version"]);

    let mut out = Vec::new();
    for cells in &table.rows {
        let mut proxy_type = default_type.to_string();
        if let Some(v) = cell(cells, i_version) {
            if !v.is_empty() {
                proxy_type = v.to_string();
            } else if cell(cells, i_https)
                .map(|c| c.to_lowercase().contains("yes"))
                .unwrap_or(false)
            {
                proxy_type = "https".into();
            }
        } else if cell(cells, i_https)
            .map(|c| c.to_lowercase().contains("yes"))
            .unwrap_or(false)
        {
            proxy_type = "https".into();
        }
        let port = cell(cells, if i_port >= 0 { i_port } else { 1 }).unwrap_or("");
        let mut input = ProxyInput::new(
            cell(cells, i_ip).unwrap_or(""),
            port,
            &proxy_type,
            "free-proxy-list",
        );
        input.country = cell(cells, i_country);
        input.anonymity = cell(cells, i_anon);
        if let Some(proxy) = build_proxy(input) {
            out.push(proxy);
        }
    }
    out
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn free_proxy_list_table() {
        let html = r#"
          <table class="table">
            <thead><tr><th>IP Address</th><th>Port</th><th>Code</th><th>Anonymity</th><th>Https</th></tr></thead>
            <tbody>
              <tr><td>1.2.3.4</td><td>3128</td><td>US</td><td>elite proxy</td><td>yes</td></tr>
              <tr><td>bad</td><td>3128</td><td>US</td><td>elite proxy</td><td>no</td></tr>
            </tbody>
          </table>"#;
        let proxies = parse_free_proxy_list(html, "table.table", "http");
        assert_eq!(proxies.len(), 1);
        assert_eq!(proxies[0].ip, "1.2.3.4");
        assert_eq!(proxies[0].port, 3128);
        assert_eq!(proxies[0].proxy_type, "https");
        assert_eq!(proxies[0].country.as_deref(), Some("US"));
        assert_eq!(proxies[0].anonymity.as_deref(), Some("elite"));
    }
}
