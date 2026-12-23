use crate::config::ProviderConfig;
use crate::fields::{build_proxy, sanitize, ProxyInput};
use crate::http_client::{HttpClient, RequestOptions};
use crate::logger::Logger;
use crate::model::Proxy;
use crate::safe_parse::{decode_spys_port, parse_spys_vars};
use scraper::{Html, Selector};
use std::sync::Arc;

const SPYS_PATHS: [&str; 5] = [
    "free-proxy-list",
    "anonymous-proxy-list",
    "http-proxy-list",
    "https-ssl-proxy",
    "socks-proxy-list",
];

/// Extract hidden form fields from a spys.one page (name -> value).
pub fn spys_form_fields(html: &str) -> Vec<(String, String)> {
    let document = Html::parse_document(html);
    let input_sel = Selector::parse("input").unwrap();
    let mut form: Vec<(String, String)> = Vec::new();
    for el in document.select(&input_sel) {
        if let Some(name) = el.value().attr("name") {
            let value = el.value().attr("value").unwrap_or("");
            // JS object assignment: later duplicates overwrite, order of
            // first insertion kept. Mirror that.
            if let Some(existing) = form.iter_mut().find(|(n, _)| n == name) {
                existing.1 = value.to_string();
            } else {
                form.push((name.to_string(), value.to_string()));
            }
        }
    }
    if !form.iter().any(|(n, _)| n == "xx0") {
        form.push(("xx0".into(), String::new()));
    }
    if let Some(existing) = form.iter_mut().find(|(n, _)| n == "xpp") {
        existing.1 = "5".into();
    } else {
        form.push(("xpp".into(), "5".into()));
    }
    form
}

pub fn parse_spys_page(html: &str) -> Vec<Proxy> {
    let document = Html::parse_document(html);
    let script_sel = Selector::parse("script").unwrap();
    let mut vars = std::collections::HashMap::new();
    for el in document.select(&script_sel) {
        let text: String = el.text().collect();
        if text.contains('=') && text.contains('^') {
            for (k, v) in parse_spys_vars(&text) {
                vars.insert(k, v);
            }
        }
    }
    let ip_re = regex::Regex::new(r"(?:\d{1,3}\.){3}\d{1,3}").unwrap();
    let mut out = Vec::new();
    for selector in ["tr.spy1x", "tr.spy1xx"] {
        let row_sel = Selector::parse(selector).unwrap();
        let td_sel = Selector::parse("td").unwrap();
        for tr in document.select(&row_sel) {
            let tds: Vec<_> = tr.select(&td_sel).collect();
            if tds.len() < 3 {
                continue;
            }
            let cell_html = tds[0].inner_html();
            let cell_text = sanitize(Some(&tds[0].text().collect::<String>()));
            let Some(ip) = ip_re.find(&cell_text).map(|m| m.as_str().to_string()) else {
                continue;
            };
            // portExpr = cellHtml.split(/document\.write[^)]*\)/).pop()
            let port_expr = split_document_write(&cell_html);
            let Some(port) = decode_spys_port(&port_expr, &vars) else {
                continue;
            };
            let type_text = sanitize(Some(&tds[1].text().collect::<String>()));
            let proxy_type = if type_text.is_empty() {
                "http"
            } else {
                type_text.as_str()
            };
            let country = tds
                .get(3)
                .map(|td| sanitize(Some(&td.text().collect::<String>())));
            let anonymity = sanitize(Some(&tds[2].text().collect::<String>()));
            let mut input = ProxyInput::new(&ip, &port, proxy_type, "spysone");
            input.country = country.as_deref();
            input.anonymity = Some(&anonymity);
            if let Some(proxy) = build_proxy(input) {
                out.push(proxy);
            }
        }
    }
    out
}

fn split_document_write(cell_html: &str) -> String {
    // Equivalent of split(/document\.write[^)]*\)/).pop()
    let re = regex::Regex::new(r"document\.write[^)]*\)").unwrap();
    let mut last_end = 0;
    let mut found = false;
    for m in re.find_iter(cell_html) {
        last_end = m.end();
        found = true;
    }
    if found {
        cell_html[last_end..].to_string()
    } else {
        cell_html.to_string()
    }
}

async fn spys_scrape_page(
    url: &str,
    config: &ProviderConfig,
    http: &HttpClient,
) -> Result<Vec<Proxy>, String> {
    let opts = RequestOptions::from_config(config);
    let first = http.get_text(url, &opts).await?;
    let form = spys_form_fields(&first);
    let body = form_urlencoded(&form);
    let mut post_opts = RequestOptions::from_config(config);
    post_opts.headers.push((
        "Content-Type".into(),
        "application/x-www-form-urlencoded".into(),
    ));
    let html = http.post_text(url, body, &post_opts).await?;
    Ok(parse_spys_page(&html))
}

fn form_urlencoded(form: &[(String, String)]) -> String {
    form.iter()
        .map(|(k, v)| format!("{}={}", url_encode(k), url_encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

fn url_encode(s: &str) -> String {
    // URLSearchParams serialization (application/x-www-form-urlencoded).
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => {
                out.push(b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub(crate) async fn spysone(
    config: &ProviderConfig,
    http: &HttpClient,
    logger: &Arc<Logger>,
) -> Vec<Proxy> {
    let mut out = Vec::new();
    for path in SPYS_PATHS {
        let url = format!("https://spys.one/en/{path}/");
        match spys_scrape_page(&url, config, http).await {
            Ok(proxies) => out.extend(proxies),
            Err(message) => {
                logger.warn(
                    "spysone page failed",
                    serde_json::json!({ "url": url, "message": message }),
                );
            }
        }
    }
    out
}
