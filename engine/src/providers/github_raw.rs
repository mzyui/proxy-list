use crate::config::ProviderConfig;
use crate::fields::{build_proxy, ProxyInput};
use crate::http_client::{HttpClient, RequestOptions};
use crate::logger::Logger;
use crate::model::Proxy;
use crate::safe_parse::parse_proxy_lines;
use std::sync::Arc;
use std::time::Instant;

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

pub(crate) async fn github_raw(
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
