//! Provider implementations: one module per source, each returning
//! validated proxy records and never throwing for a single bad URL.
//!
//! Adding a provider: create `providers/<name>.rs` with a
//! `pub(crate) async fn <name>(...)`, declare the module below, add the
//! name to `KNOWN_PROVIDERS`, and add one dispatch arm in
//! `fetch_provider`.

mod free_proxy_list;
mod freeproxy_world;
mod geonode;
mod github_raw;
mod my_proxy;
mod plaintext;
mod proxylist_org;
mod proxynova;
mod rcloak;
mod spysone;

use crate::config::ProviderConfig;
use crate::fields::{build_proxy, ProxyInput};
use crate::http_client::HttpClient;
use crate::logger::Logger;
use crate::model::Proxy;
use crate::safe_parse::parse_proxy_lines;
use std::sync::Arc;

// Re-exported so existing `crate::providers::<name>` paths keep working.
pub use free_proxy_list::parse_free_proxy_list;
pub use freeproxy_world::parse_freeproxy_world;
pub use geonode::parse_geonode;
pub use my_proxy::parse_my_proxy;
pub use proxylist_org::parse_proxylist_org;
pub use proxynova::parse_proxynova;
pub use rcloak::parse_rcloak_line;
pub use spysone::{parse_spys_page, spys_form_fields};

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
        "github-raw" => Ok(github_raw::github_raw(config, http, logger).await),
        "proxyscrape" => {
            Ok(plaintext::plaintext_endpoints(config, http, logger, "proxyscrape").await)
        }
        "openproxylist" => {
            Ok(plaintext::plaintext_endpoints(config, http, logger, "openproxylist").await)
        }
        "proxyscan" => Ok(plaintext::proxyscan(config, http, logger).await),
        "proxynova" => Ok(proxynova::proxynova(config, http, logger).await),
        "free-proxy-list" => Ok(free_proxy_list::free_proxy_list(config, http, logger).await),
        "freeproxy-world" => Ok(freeproxy_world::freeproxy_world(config, http, logger).await),
        "proxylist-org" => Ok(proxylist_org::proxylist_org(config, http, logger).await),
        "my-proxy" => Ok(my_proxy::my_proxy(config, http, logger).await),
        "spysone" => Ok(spysone::spysone(config, http, logger).await),
        "geonode" => Ok(geonode::geonode(config, http, logger).await),
        "rcloak" => Ok(rcloak::rcloak(config, http, logger).await),
        _ => Err("not implemented".to_string()),
    }
}

pub(crate) fn parse_plaintext(body: &str, proxy_type: &str, source: &str, out: &mut Vec<Proxy>) {
    for (ip, port) in parse_proxy_lines(body) {
        if let Some(proxy) = build_proxy(ProxyInput::new(&ip, &port, proxy_type, source)) {
            out.push(proxy);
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
}
