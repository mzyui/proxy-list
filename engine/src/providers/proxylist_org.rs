use crate::config::ProviderConfig;
use crate::fields::{build_proxy, sanitize, ProxyInput};
use crate::http_client::{HttpClient, RequestOptions};
use crate::logger::Logger;
use crate::model::Proxy;
use crate::safe_parse::decode_base64_proxy;
use scraper::{Html, Selector};
use std::sync::Arc;

pub fn parse_proxylist_org(html: &str) -> (Vec<Proxy>, bool) {
    let document = Html::parse_document(html);
    let ul_sel = Selector::parse(".table ul").unwrap();
    let li_sel = Selector::parse("li").unwrap();
    let items: Vec<_> = document.select(&ul_sel).collect();
    if items.is_empty() {
        return (Vec::new(), false);
    }
    let mut out = Vec::new();
    for ul in &items {
        let lis: Vec<_> = ul.select(&li_sel).collect();
        let cells: Vec<String> = lis
            .iter()
            .map(|li| sanitize(Some(&li.text().collect::<String>())))
            .collect();
        let raw: String = lis
            .first()
            .map(|li| li.text().collect::<String>())
            .unwrap_or_default();
        let b64 = extract_quoted(&raw);
        let Some(pair) = b64.as_deref().and_then(decode_base64_proxy) else {
            continue;
        };
        let proxy_type = cells.get(1).map(|s| s.as_str()).unwrap_or("http");
        let mut input = ProxyInput::new(&pair.0, &pair.1, proxy_type, "proxylist-org");
        input.country = cells.get(4).map(|s| s.as_str());
        input.anonymity = cells.get(2).map(|s| s.as_str());
        if let Some(proxy) = build_proxy(input) {
            out.push(proxy);
        }
    }
    (out, true)
}

fn extract_quoted(raw: &str) -> Option<String> {
    // /['"]([A-Za-z0-9+/=]+)['"]/
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\'' || chars[i] == '"' {
            let start = i + 1;
            let mut j = start;
            while j < chars.len()
                && (chars[j].is_ascii_alphanumeric() || matches!(chars[j], '+' | '/' | '='))
            {
                j += 1;
            }
            if j > start && j < chars.len() && (chars[j] == '\'' || chars[j] == '"') {
                return Some(chars[start..j].iter().collect());
            }
        }
        i += 1;
    }
    None
}

pub(crate) async fn proxylist_org(
    config: &ProviderConfig,
    http: &HttpClient,
    logger: &Arc<Logger>,
) -> Vec<Proxy> {
    let mut out = Vec::new();
    let opts = RequestOptions::from_config(config);
    for page in 1..=config.max_pages {
        let url = format!("https://proxy-list.org/english/index.php?p={page}");
        let html = match http.get_text(&url, &opts).await {
            Ok(h) => h,
            Err(message) => {
                logger.warn(
                    "proxylist-org page failed",
                    serde_json::json!({ "page": page, "message": message }),
                );
                break;
            }
        };
        let (proxies, had_items) = parse_proxylist_org(&html);
        if !had_items || proxies.is_empty() {
            break;
        }
        out.extend(proxies);
    }
    out
}
