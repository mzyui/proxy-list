//! Generate README.md from the latest run statistics
//! (port of scripts/generate-readme.js; run as `proxy-list readme`).

use std::path::{Path, PathBuf};

fn count_lines(file: &Path) -> usize {
    std::fs::read_to_string(file)
        .map(|text| text.split('\n').filter(|l| !l.is_empty()).count())
        .unwrap_or(0)
}

fn pad(s: &str, w: usize) -> String {
    format!("{s:<w$}")
}
fn pad_n(n: i64, w: usize) -> String {
    format!("{n:>w$}")
}

pub fn generate_readme() -> Result<String, String> {
    let repo = std::env::var("REPO_SLUG").unwrap_or_else(|_| "mzyui/proxy-list".into());
    let raw = format!("https://raw.githubusercontent.com/{repo}/main");
    let output_dir: PathBuf = match std::env::var("OUTPUT_DIR") {
        Ok(d) if !d.is_empty() => {
            let p = PathBuf::from(&d);
            if p.is_absolute() {
                p
            } else {
                std::env::current_dir().unwrap_or_default().join(p)
            }
        }
        _ => crate::paths::from_repo_root(&["output"]),
    };

    let stats: serde_json::Value = std::fs::read_to_string(output_dir.join("stats.json"))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_else(|| serde_json::json!({}));

    let counts_all = count_lines(&crate::paths::from_repo_root(&["all.txt"]));
    let counts_http = count_lines(&crate::paths::from_repo_root(&["http.txt"]));
    let counts_socks4 = count_lines(&crate::paths::from_repo_root(&["socks4.txt"]));
    let counts_socks5 = count_lines(&crate::paths::from_repo_root(&["socks5.txt"]));

    let updated = stats
        .get("last_updated")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(crate::now_iso);
    let validated_flag = stats
        .get("validated")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let validated = if validated_flag {
        "yes — every listed proxy answered a live HTTP request"
    } else {
        "no — the lists are aggregated and deduplicated, but not connection-tested"
    };
    let total_label = if validated_flag {
        "Working proxies"
    } else {
        "Total proxies"
    };

    let providers: Vec<serde_json::Value> = stats
        .get("providers")
        .and_then(|p| p.as_array())
        .cloned()
        .unwrap_or_default();
    let source_table = if providers.is_empty() {
        String::new()
    } else {
        let name_w = 16;
        let num_w = 8;
        let mut sorted = providers.clone();
        sorted.sort_by(|a, b| {
            let bu = b.get("unique").and_then(|v| v.as_i64()).unwrap_or(0);
            let au = a.get("unique").and_then(|v| v.as_i64()).unwrap_or(0);
            bu.cmp(&au)
        });
        let mut lines = vec![
            "```".to_string(),
            format!(
                "{}{}{}",
                pad("source", name_w),
                pad("raw", num_w),
                pad("unique", num_w)
            ),
            format!(
                "{}{}{}",
                pad(&"-".repeat(name_w - 1), name_w),
                pad(&"-".repeat(num_w - 1), num_w),
                pad(&"-".repeat(num_w - 1), num_w)
            ),
        ];
        for p in &sorted {
            lines.push(format!(
                "{}{}{}",
                pad(p.get("name").and_then(|v| v.as_str()).unwrap_or(""), name_w),
                pad_n(p.get("count").and_then(|v| v.as_i64()).unwrap_or(0), num_w),
                pad_n(p.get("unique").and_then(|v| v.as_i64()).unwrap_or(0), num_w)
            ));
        }
        lines.push("```".into());
        lines.join("\n")
    };

    let sources_checked = stats
        .get("sources_checked")
        .map(|v| v.to_string())
        .unwrap_or_else(|| "n/a".into());
    let sources_ok = stats
        .get("sources_ok")
        .map(|v| v.to_string())
        .unwrap_or_else(|| "n/a".into());
    let sources_label = stats
        .get("sources_checked")
        .map(|v| v.to_string())
        .unwrap_or_else(|| "multiple".into());
    let owner = repo.split('/').next().unwrap_or("");

    let readme = format!(
        r#"<div align="center">

# proxy-list

[![proxy-list](https://img.shields.io/static/v1?label={owner}&message=proxy-list&color=blue&logo=github)](https://github.com/{repo} "Go to GitHub repo")
[![stars](https://img.shields.io/github/stars/{repo}?style=social)](https://github.com/{repo})
[![forks](https://img.shields.io/github/forks/{repo}?style=social)](https://github.com/{repo})

[![Proxy Updater](https://github.com/{repo}/actions/workflows/auto-update.yml/badge.svg)](https://github.com/{repo}/actions/workflows/auto-update.yml)
[![CI](https://github.com/{repo}/actions/workflows/ci.yml/badge.svg)](https://github.com/{repo}/actions/workflows/ci.yml)
![repo size](https://img.shields.io/github/repo-size/{repo})
[![commit activity](https://img.shields.io/github/commit-activity/m/{repo})](https://github.com/{repo}/commits/main)
[![license](https://img.shields.io/github/license/{repo})](LICENSE)

Free HTTP / SOCKS4 / SOCKS5 proxies, aggregated from {sources_label} public sources
and refreshed every 3 hours.

**[Download page](https://{owner}.github.io/proxy-list/)** — browse counts and
grab the lists as txt, JSON or CSV.

</div>

---

## Status

| Metric | Value |
| --- | --- |
| {total_label} | **{counts_all}** |
| HTTP / HTTPS | {counts_http} |
| SOCKS4 | {counts_socks4} |
| SOCKS5 | {counts_socks5} |
| Sources checked | {sources_checked} ({sources_ok} healthy) |
| Live-checked | {validated} |
| Last updated | {updated} |

### Per-source contribution

{source_table}

## Download

```bash
# plain IP:PORT lists (backward compatible)
curl -O {raw}/all.txt
curl -O {raw}/http.txt
curl -O {raw}/socks4.txt
curl -O {raw}/socks5.txt
```

```bash
# JSON with metadata (country, anonymity, latency, source)
curl -O {raw}/output/all.json
curl -O {raw}/output/stats.json

# CSV
curl -O {raw}/output/all.csv
```

Filtered lists live under `output/by-country/` (e.g. `us-http.txt`) and
`output/by-anonymity/` (`elite.txt`, `anonymous.txt`, `transparent.txt`).

Large JSON/CSV sets are split into numbered part files (`all-1.json`,
`all-2.json`, …) of at most 100,000 entries each; the base file
(`all.json` / `all.csv`) is then an index listing the parts
(`metadata.parts` for JSON). The root `.txt` lists are never split.

The legacy `.txt` lists live at the repository root; the `output/` directory
holds the richer `json`/`csv` formats plus the filtered views — the two surfaces
are intentionally non-overlapping so nothing is committed twice.

### Python

```python
import requests

proxies = requests.get("{raw}/http.txt").text.split()
r = requests.get("https://httpbin.org/ip",
                 proxies={{"http": f"http://{{proxies[0]}}"}}, timeout=10)
print(r.json())
```

### Rust

```rust
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {{
    let base = "{raw}/output/";
    let index: serde_json::Value = reqwest::get(format!("{{base}}all.json"))
        .await?
        .json()
        .await?;
    let mut proxies: Vec<serde_json::Value> = index["proxies"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    // Large sets are split: fetch every part listed in the index.
    if let Some(parts) = index["metadata"]["parts"].as_array() {{
        for part in parts {{
            let file = part["file"].as_str().unwrap_or_default();
            let data: serde_json::Value = reqwest::get(format!("{{base}}{{file}}"))
                .await?
                .json()
                .await?;
            if let Some(rows) = data["proxies"].as_array() {{
                proxies.extend(rows.iter().cloned());
            }}
        }}
    }}
    let fast_socks5 = proxies
        .iter()
        .filter(|p| {{
            p["type"] == "socks5"
                && p["response_time_ms"].as_u64().is_some_and(|ms| ms < 1000)
        }})
        .count();
    println!("{{fast_socks5}} fast SOCKS5 proxies");
    Ok(())
}}
```

## Proxy types

| Type | What it does | Notes |
| --- | --- | --- |
| **HTTP** | Forwards HTTP requests | May add `X-Forwarded-For`; use elite proxies for privacy |
| **HTTPS** | HTTP proxy supporting `CONNECT` tunnelling | Listed inside `http.txt` for compatibility |
| **SOCKS4** | TCP-level tunnel | No UDP, no authentication, no IPv6 |
| **SOCKS5** | TCP + UDP tunnel | Supports auth and IPv6; most flexible |

Anonymity levels: **transparent** (forwards your IP), **anonymous** (hides your IP
but advertises the proxy), **elite** (does neither).

## Sources

Aggregated from these public lists — thanks to their maintainers:

- [TheSpeedX/PROXY-List](https://github.com/TheSpeedX/PROXY-List)
- [monosans/proxy-list](https://github.com/monosans/proxy-list)
- [proxifly/free-proxy-list](https://github.com/proxifly/free-proxy-list)
- [hookzof/socks5_list](https://github.com/hookzof/socks5_list)
- [ShiftyTR/Proxy-List](https://github.com/ShiftyTR/Proxy-List)
- [ErcinDedeoglu/proxies](https://github.com/ErcinDedeoglu/proxies)
- [iplocate/free-proxy-list](https://github.com/iplocate/free-proxy-list)
- [zloi-user/hideip.me](https://github.com/zloi-user/hideip.me)
- [roosterkid/openproxylist](https://github.com/roosterkid/openproxylist)
- [sunny9577/proxy-scraper](https://github.com/sunny9577/proxy-scraper)
- [databay-labs/free-proxy-list](https://github.com/databay-labs/free-proxy-list)
- [VPSLabCloud/VPSLab-Free-Proxy-List](https://github.com/VPSLabCloud/VPSLab-Free-Proxy-List)
- [ProxyScraper/ProxyScraper](https://github.com/ProxyScraper/ProxyScraper)
- [hproxy-com/free-proxy-list](https://github.com/hproxy-com/free-proxy-list)
- [FusionProxies/free-proxy-list](https://github.com/FusionProxies/free-proxy-list)
- [maximilianfeix/free-proxy-list](https://github.com/maximilianfeix/free-proxy-list)
- [proxmint/free-proxy-list](https://github.com/proxmint/free-proxy-list) (CC BY 4.0)
- [MADEVAL/free-proxy-list](https://github.com/MADEVAL/free-proxy-list)
- [ProxyScrape](https://proxyscrape.com) · [OpenProxyList](https://openproxylist.xyz) · [rcloak](https://rcloak.com) · [GeoNode](https://geonode.com) · [ProxyNova](https://www.proxynova.com) · [ProxyScan](https://www.proxyscan.io) · [free-proxy-list.net](https://free-proxy-list.net) · [freeproxy.world](https://www.freeproxy.world) · [proxylist.org](https://proxylist.org) · [my-proxy.com](https://www.my-proxy.com) · [spys.one](https://spys.one)

## Fair use

- These are **public, free, third-party** proxies. Availability changes constantly.
- Please do not hammer the raw endpoints — the data only changes every 3 hours.
  Cache it locally instead of fetching per request.
- Never send credentials, personal data, or anything sensitive through a free proxy.
  The operator can read and modify unencrypted traffic.

## Development

All code lives in `engine/` (a Rust crate); the repository root holds only published data.

```bash
cd engine
cargo fmt --check
cargo clippy --all-targets
cargo test
cargo run --release                          # scrape; writes to the repo root
VALIDATE=true MAX_PROXIES=200 cargo run --release  # opt in to live proxy checking
cargo run --release -- readme                # regenerate README.md from stats
```

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md), [docs/ADDING_PROVIDERS.md](docs/ADDING_PROVIDERS.md)
and [docs/API.md](docs/API.md). Contributions welcome — read [CONTRIBUTING.md](CONTRIBUTING.md).

## Disclaimer

This repository only aggregates proxy addresses that are already published publicly.
It is provided for research, testing and educational purposes. You are responsible for
complying with all applicable laws and with the terms of service of any site you access.
The maintainers do not operate these proxies and accept no liability for their use.

## License

[MIT](LICENSE)
"#
    );

    std::fs::write(crate::paths::from_repo_root(&["README.md"]), &readme)
        .map_err(|e| e.to_string())?;
    Ok(format!("README.md generated ({counts_all} proxies)"))
}
