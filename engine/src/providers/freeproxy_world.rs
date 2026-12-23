use crate::config::ProviderConfig;
use crate::fields::{build_proxy, ProxyInput};
use crate::http_client::{HttpClient, RequestOptions};
use crate::logger::Logger;
use crate::model::Proxy;
use crate::table::{cell, extract_table, header_index};
use std::sync::Arc;

pub fn parse_freeproxy_world(html: &str) -> (Vec<Proxy>, bool) {
    let table = extract_table(html, "table");
    if table.rows.is_empty() {
        return (Vec::new(), false);
    }
    let i_ip = header_index(&table.header, &["ip"]).max(0);
    let i_port = header_index(&table.header, &["port"]);
    let i_country = header_index(&table.header, &["country"]);
    let i_type = header_index(&table.header, &["type", "protocol"]);
    let i_anon = header_index(&table.header, &["anonymity"]);

    let mut out = Vec::new();
    for cells in &table.rows {
        let port = cell(cells, if i_port >= 0 { i_port } else { 1 }).unwrap_or("");
        let proxy_type = cell(cells, i_type).unwrap_or("http");
        let mut input = ProxyInput::new(
            cell(cells, i_ip).unwrap_or(""),
            port,
            proxy_type,
            "freeproxy-world",
        );
        input.country = cell(cells, i_country);
        input.anonymity = cell(cells, i_anon);
        if let Some(proxy) = build_proxy(input) {
            out.push(proxy);
        }
    }
    (out, true)
}

pub(crate) async fn freeproxy_world(
    config: &ProviderConfig,
    http: &HttpClient,
    logger: &Arc<Logger>,
) -> Vec<Proxy> {
    let mut out = Vec::new();
    let opts = RequestOptions::from_config(config);
    for page in 1..=config.max_pages {
        let url =
            format!("https://freeproxy.world/?type=&anonymity=&country=&speed=&port=&page={page}");
        let html = match http.get_text(&url, &opts).await {
            Ok(h) => h,
            Err(message) => {
                logger.warn(
                    "freeproxy-world page failed",
                    serde_json::json!({ "page": page, "message": message }),
                );
                break;
            }
        };
        let (proxies, had_rows) = parse_freeproxy_world(&html);
        if !had_rows || proxies.is_empty() {
            break;
        }
        out.extend(proxies);
    }
    out
}
