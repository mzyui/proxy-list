//! Provider implementations: one fetch function per source, each returning
//! validated proxy records and never throwing for a single bad URL.

use crate::config::ProviderConfig;
use crate::fields::{build_proxy, sanitize, ProxyInput};
use crate::http_client::{HttpClient, RequestOptions};
use crate::logger::Logger;
use crate::model::Proxy;
use crate::safe_parse::{
    decode_base64_proxy, decode_spys_port, parse_obfuscated_ip, parse_proxy_lines, parse_spys_vars,
};
use crate::table::{cell, extract_table, header_index};
use scraper::{Html, Selector};
use std::sync::Arc;
use std::time::Instant;

pub const KNOWN_PROVIDERS: [&str; 12] = [
    "github-raw",
    "proxyscrape",
    "openproxylist",
    "proxyscan",
    "proxynova",
    "free-proxy-list",
    "freeproxy-world",
    "proxylist-org",
    "my-proxy",
    "spysone",
    "geonode",
    "rcloak",
];

pub fn is_known_provider(name: &str) -> bool {
    KNOWN_PROVIDERS.contains(&name)
}

pub async fn fetch_provider(
    config: &ProviderConfig,
    http: &HttpClient,
    logger: &Arc<Logger>,
) -> Result<Vec<Proxy>, String> {
    match config.name.as_str() {
        "github-raw" => Ok(github_raw(config, http, logger).await),
        "proxyscrape" => Ok(plaintext_endpoints(config, http, logger, "proxyscrape").await),
        "openproxylist" => Ok(plaintext_endpoints(config, http, logger, "openproxylist").await),
        "proxyscan" => Ok(proxyscan(config, http, logger).await),
        "proxynova" => Ok(proxynova(config, http, logger).await),
        "free-proxy-list" => Ok(free_proxy_list(config, http, logger).await),
        "freeproxy-world" => Ok(freeproxy_world(config, http, logger).await),
        "proxylist-org" => Ok(proxylist_org(config, http, logger).await),
        "my-proxy" => Ok(my_proxy(config, http, logger).await),
        "spysone" => Ok(spysone(config, http, logger).await),
        "geonode" => Ok(geonode(config, http, logger).await),
        "rcloak" => Ok(rcloak(config, http, logger).await),
        _ => Err("not implemented".to_string()),
    }
}

fn parse_plaintext(body: &str, proxy_type: &str, source: &str, out: &mut Vec<Proxy>) {
    for (ip, port) in parse_proxy_lines(body) {
        if let Some(proxy) = build_proxy(ProxyInput::new(&ip, &port, proxy_type, source)) {
            out.push(proxy);
        }
    }
}

// ---------------------------------------------------------------- github-raw

const GITHUB_RAW_SOURCES: &[(&str, &str)] = &[
    ("https://raw.githubusercontent.com/TheSpeedX/PROXY-List/master/http.txt", "http"),
    ("https://raw.githubusercontent.com/TheSpeedX/PROXY-List/master/socks4.txt", "socks4"),
    ("https://raw.githubusercontent.com/TheSpeedX/PROXY-List/master/socks5.txt", "socks5"),
    ("https://raw.githubusercontent.com/monosans/proxy-list/main/proxies/http.txt", "http"),
    ("https://raw.githubusercontent.com/monosans/proxy-list/main/proxies/socks4.txt", "socks4"),
    ("https://raw.githubusercontent.com/monosans/proxy-list/main/proxies/socks5.txt", "socks5"),
    ("https://raw.githubusercontent.com/proxifly/free-proxy-list/main/proxies/protocols/http/data.txt", "http"),
    ("https://raw.githubusercontent.com/proxifly/free-proxy-list/main/proxies/protocols/socks4/data.txt", "socks4"),
    ("https://raw.githubusercontent.com/proxifly/free-proxy-list/main/proxies/protocols/socks5/data.txt", "socks5"),
    ("https://raw.githubusercontent.com/hookzof/socks5_list/master/proxy.txt", "socks5"),
    ("https://raw.githubusercontent.com/ShiftyTR/Proxy-List/master/http.txt", "http"),
    // Verified 2026-07-31: each source below was curl-tested and measured for
    // how many proxies it contributes that the sources above do not already
    // provide. Sources contributing 0% unique entries were deliberately left
    // out (clarketm/proxy-list, last commit 2023; iplocate all-proxies.txt,
    // which just concatenates the per-protocol files already listed here).
    ("https://raw.githubusercontent.com/ErcinDedeoglu/proxies/main/proxies/http.txt", "http"),
    ("https://raw.githubusercontent.com/ErcinDedeoglu/proxies/main/proxies/socks4.txt", "socks4"),
    ("https://raw.githubusercontent.com/ErcinDedeoglu/proxies/main/proxies/socks5.txt", "socks5"),
    ("https://raw.githubusercontent.com/iplocate/free-proxy-list/main/protocols/http.txt", "http"),
    ("https://raw.githubusercontent.com/iplocate/free-proxy-list/main/protocols/https.txt", "https"),
    ("https://raw.githubusercontent.com/iplocate/free-proxy-list/main/protocols/socks4.txt", "socks4"),
    ("https://raw.githubusercontent.com/iplocate/free-proxy-list/main/protocols/socks5.txt", "socks5"),
    ("https://raw.githubusercontent.com/zloi-user/hideip.me/main/http.txt", "http"),
    ("https://raw.githubusercontent.com/zloi-user/hideip.me/main/socks4.txt", "socks4"),
    ("https://raw.githubusercontent.com/zloi-user/hideip.me/main/socks5.txt", "socks5"),
    ("https://raw.githubusercontent.com/roosterkid/openproxylist/main/HTTPS_RAW.txt", "https"),
    ("https://raw.githubusercontent.com/roosterkid/openproxylist/main/SOCKS4_RAW.txt", "socks4"),
    ("https://raw.githubusercontent.com/roosterkid/openproxylist/main/SOCKS5_RAW.txt", "socks5"),
    ("https://raw.githubusercontent.com/sunny9577/proxy-scraper/master/proxies.txt", "http"),
    ("https://raw.githubusercontent.com/databay-labs/free-proxy-list/master/http.txt", "http"),
    ("https://raw.githubusercontent.com/databay-labs/free-proxy-list/master/socks4.txt", "socks4"),
    ("https://raw.githubusercontent.com/databay-labs/free-proxy-list/master/socks5.txt", "socks5"),
    ("https://raw.githubusercontent.com/VPSLabCloud/VPSLab-Free-Proxy-List/main/http_all.txt", "http"),
    ("https://raw.githubusercontent.com/VPSLabCloud/VPSLab-Free-Proxy-List/main/socks4_all.txt", "socks4"),
    ("https://raw.githubusercontent.com/VPSLabCloud/VPSLab-Free-Proxy-List/main/socks5_all.txt", "socks5"),

    // Added 2026-12-20 after a source survey; each URL fetch-verified.
    // ProxyScraper/hproxy/maximilianfeix/proxmint publish tested lists;
    // FusionProxies and MADEVAL are untested aggregations (MADEVAL rebuilds
    // daily from 157 sources, so expect heavy overlap).
    ("https://raw.githubusercontent.com/ProxyScraper/ProxyScraper/main/http.txt", "http"),
    ("https://raw.githubusercontent.com/ProxyScraper/ProxyScraper/main/socks4.txt", "socks4"),
    ("https://raw.githubusercontent.com/ProxyScraper/ProxyScraper/main/socks5.txt", "socks5"),
    ("https://raw.githubusercontent.com/hproxy-com/free-proxy-list/main/http.txt", "http"),
    ("https://raw.githubusercontent.com/hproxy-com/free-proxy-list/main/https.txt", "https"),
    ("https://raw.githubusercontent.com/hproxy-com/free-proxy-list/main/socks4.txt", "socks4"),
    ("https://raw.githubusercontent.com/hproxy-com/free-proxy-list/main/socks5.txt", "socks5"),
    ("https://raw.githubusercontent.com/FusionProxies/free-proxy-list/main/proxies/http.txt", "http"),
    ("https://raw.githubusercontent.com/FusionProxies/free-proxy-list/main/proxies/socks4.txt", "socks4"),
    ("https://raw.githubusercontent.com/FusionProxies/free-proxy-list/main/proxies/socks5.txt", "socks5"),
    ("https://raw.githubusercontent.com/maximilianfeix/free-proxy-list/main/http.txt", "http"),
    ("https://raw.githubusercontent.com/maximilianfeix/free-proxy-list/main/socks4.txt", "socks4"),
    ("https://raw.githubusercontent.com/maximilianfeix/free-proxy-list/main/socks5.txt", "socks5"),
    ("https://raw.githubusercontent.com/proxmint/free-proxy-list/main/proxies/http.txt", "http"),
    ("https://raw.githubusercontent.com/proxmint/free-proxy-list/main/proxies/https.txt", "https"),
    ("https://raw.githubusercontent.com/proxmint/free-proxy-list/main/proxies/socks4.txt", "socks4"),
    ("https://raw.githubusercontent.com/proxmint/free-proxy-list/main/proxies/socks5.txt", "socks5"),
    ("https://raw.githubusercontent.com/MADEVAL/free-proxy-list/main/http.txt", "http"),
    ("https://raw.githubusercontent.com/MADEVAL/free-proxy-list/main/socks4.txt", "socks4"),
    ("https://raw.githubusercontent.com/MADEVAL/free-proxy-list/main/socks5.txt", "socks5"),

    // Added 2026-12-20 from the acidvegas/proxytools source list survey;
    // each URL fetch-verified the same day.
    ("https://proxyspace.pro/http.txt", "http"),
    ("https://proxyspace.pro/https.txt", "https"),
    ("https://proxyspace.pro/socks4.txt", "socks4"),
    ("https://proxyspace.pro/socks5.txt", "socks5"),
    ("https://raw.githubusercontent.com/ALIILAPRO/Proxy/main/http.txt", "http"),
    ("https://raw.githubusercontent.com/ALIILAPRO/Proxy/main/socks4.txt", "socks4"),
    ("https://raw.githubusercontent.com/ALIILAPRO/Proxy/main/socks5.txt", "socks5"),
    ("https://raw.githubusercontent.com/mmpx12/proxy-list/master/http.txt", "http"),
    ("https://raw.githubusercontent.com/mmpx12/proxy-list/master/socks4.txt", "socks4"),
    ("https://raw.githubusercontent.com/mmpx12/proxy-list/master/socks5.txt", "socks5"),
    ("https://raw.githubusercontent.com/proxy-free/free-proxy-list/main/http.txt", "http"),
    ("https://raw.githubusercontent.com/proxy-free/free-proxy-list/main/socks4.txt", "socks4"),
    ("https://raw.githubusercontent.com/proxy-free/free-proxy-list/main/socks5.txt", "socks5"),
];

async fn github_raw(
    config: &ProviderConfig,
    http: &HttpClient,
    logger: &Arc<Logger>,
) -> Vec<Proxy> {
    let mut out = Vec::new();
    let started = Instant::now();
    let opts = RequestOptions::from_config(config);
    for (url, proxy_type) in GITHUB_RAW_SOURCES {
        let src_started = Instant::now();
        match http.get_text(url, &opts).await {
            Ok(body) => {
                let parsed = parse_proxy_lines(&body);
                let lines = parsed.len();
                let mut added = 0usize;
                for (ip, port) in parsed {
                    if let Some(proxy) =
                        build_proxy(ProxyInput::new(&ip, &port, proxy_type, "github-raw"))
                    {
                        out.push(proxy);
                        added += 1;
                    }
                }
                logger.info(
                    "github-raw source fetched",
                    serde_json::json!({
                        "url": url,
                        "type": proxy_type,
                        "lines": lines,
                        "accepted": added,
                        "durationMs": src_started.elapsed().as_millis(),
                    }),
                );
            }
            Err(message) => {
                logger.warn(
                    "github-raw source failed",
                    serde_json::json!({
                        "url": url,
                        "message": message,
                        "durationMs": src_started.elapsed().as_millis(),
                    }),
                );
            }
        }
    }
    logger.info(
        "github-raw complete",
        serde_json::json!({
            "urls": GITHUB_RAW_SOURCES.len(),
            "total": out.len(),
            "durationMs": started.elapsed().as_millis(),
        }),
    );
    out
}

// ------------------------------------------------- plaintext endpoint providers

/// proxyscrape / openproxylist: plain-text lists per protocol from endpoints.
async fn plaintext_endpoints(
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

async fn proxyscan(config: &ProviderConfig, http: &HttpClient, logger: &Arc<Logger>) -> Vec<Proxy> {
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

// ------------------------------------------------------------------ proxynova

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

fn value_to_string(v: Option<&serde_json::Value>) -> Option<String> {
    match v {
        Some(serde_json::Value::String(s)) => Some(s.clone()),
        Some(serde_json::Value::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

async fn proxynova(config: &ProviderConfig, http: &HttpClient, logger: &Arc<Logger>) -> Vec<Proxy> {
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

// -------------------------------------------------------------------- geonode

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

async fn geonode(config: &ProviderConfig, http: &HttpClient, logger: &Arc<Logger>) -> Vec<Proxy> {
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

// -------------------------------------------------------------- free-proxy-list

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

async fn free_proxy_list(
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

/// Parse `protocol://ip:port` lines, deduplicated, tagged with `source`.
pub fn parse_scheme_lines(body: &str, source: &str) -> Vec<Proxy> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for line in body.lines() {
        let Some((scheme, rest)) = line.trim().split_once("://") else {
            continue;
        };
        let proxy_type = match scheme {
            "http" | "https" | "socks4" | "socks5" => scheme,
            _ => continue,
        };
        let Some((ip, port)) = rest.rsplit_once(':') else {
            continue;
        };
        if !seen.insert(format!("{proxy_type}://{ip}:{port}")) {
            continue;
        }
        if let Some(proxy) = build_proxy(ProxyInput::new(ip, port, proxy_type, source)) {
            out.push(proxy);
        }
    }
    out
}

// ------------------------------------------------------------- freeproxy-world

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

async fn freeproxy_world(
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

// --------------------------------------------------------------- proxylist-org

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

async fn proxylist_org(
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

// -------------------------------------------------------------------- my-proxy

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

async fn my_proxy(config: &ProviderConfig, http: &HttpClient, logger: &Arc<Logger>) -> Vec<Proxy> {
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

// --------------------------------------------------------------------- spysone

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

async fn spysone(config: &ProviderConfig, http: &HttpClient, logger: &Arc<Logger>) -> Vec<Proxy> {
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

// ------------------------------------------------------------------- rcloak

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

async fn rcloak(config: &ProviderConfig, http: &HttpClient, logger: &Arc<Logger>) -> Vec<Proxy> {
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
    fn plaintext_parsing() {
        let mut out = Vec::new();
        parse_plaintext(
            "1.2.3.4:8080\n5.6.7.8:1080\nbroken\n",
            "http",
            "proxyscrape",
            &mut out,
        );
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].ip, "1.2.3.4");
        assert_eq!(out[0].port, 8080);
        assert_eq!(out[0].proxy_type, "http");
        assert_eq!(out[0].source, "proxyscrape");
    }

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

    #[test]
    fn my_proxy_pairs() {
        let proxies = parse_my_proxy("x 1.2.3.4:8080#US y 5.6.7.8:3128");
        assert_eq!(proxies.len(), 2);
        assert_eq!(proxies[0].country.as_deref(), Some("US"));
    }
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
