<div align="center">

# proxy-list

[![proxy-list](https://img.shields.io/static/v1?label=mzyui&message=proxy-list&color=blue&logo=github)](https://github.com/mzyui/proxy-list "Go to GitHub repo")
[![stars](https://img.shields.io/github/stars/mzyui/proxy-list?style=social)](https://github.com/mzyui/proxy-list)
[![forks](https://img.shields.io/github/forks/mzyui/proxy-list?style=social)](https://github.com/mzyui/proxy-list)

[![Proxy Updater](https://github.com/mzyui/proxy-list/actions/workflows/auto-update.yml/badge.svg)](https://github.com/mzyui/proxy-list/actions/workflows/auto-update.yml)
[![CI](https://github.com/mzyui/proxy-list/actions/workflows/ci.yml/badge.svg)](https://github.com/mzyui/proxy-list/actions/workflows/ci.yml)
![repo size](https://img.shields.io/github/repo-size/mzyui/proxy-list)
[![commit activity](https://img.shields.io/github/commit-activity/m/mzyui/proxy-list)](https://github.com/mzyui/proxy-list/commits/main)
[![license](https://img.shields.io/github/license/mzyui/proxy-list)](LICENSE)

Free HTTP / SOCKS4 / SOCKS5 proxies, aggregated from 11 public sources
and refreshed every 3 hours.

**[Download page](https://mzyui.github.io/proxy-list/)** — browse counts and
grab the lists as txt, JSON or CSV.

</div>

---

## Status

| Metric | Value |
| --- | --- |
| Total proxies | **629072** |
| HTTP / HTTPS | 280375 |
| SOCKS4 | 159408 |
| SOCKS5 | 189289 |
| Sources checked | 11 (10 healthy) |
| Live-checked | no — the lists are aggregated and deduplicated, but not connection-tested |
| Last updated | 2026-12-25T00:19:17.327Z |

### Per-source contribution

```
source          raw     unique  
--------------- ------- ------- 
rcloak            622964  598906
openproxylist      21684   20882
github-raw       1324802    5333
proxyscrape         1540    1540
spysone             1405    1329
geonode             1500     788
free-proxy-list      300     156
proxylist-org        139      89
my-proxy              70      44
proxynova              7       5
freeproxy-world        0       0
```

## Download

```bash
# plain IP:PORT lists (backward compatible)
curl -O https://raw.githubusercontent.com/mzyui/proxy-list/main/all.txt
curl -O https://raw.githubusercontent.com/mzyui/proxy-list/main/http.txt
curl -O https://raw.githubusercontent.com/mzyui/proxy-list/main/socks4.txt
curl -O https://raw.githubusercontent.com/mzyui/proxy-list/main/socks5.txt
```

```bash
# JSON with metadata (country, anonymity, latency, source)
curl -O https://raw.githubusercontent.com/mzyui/proxy-list/main/output/all.json
curl -O https://raw.githubusercontent.com/mzyui/proxy-list/main/output/stats.json

# CSV
curl -O https://raw.githubusercontent.com/mzyui/proxy-list/main/output/all.csv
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

proxies = requests.get("https://raw.githubusercontent.com/mzyui/proxy-list/main/http.txt").text.split()
r = requests.get("https://httpbin.org/ip",
                 proxies={"http": f"http://{proxies[0]}"}, timeout=10)
print(r.json())
```

### Rust

```rust
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let base = "https://raw.githubusercontent.com/mzyui/proxy-list/main/output/";
    let index: serde_json::Value = reqwest::get(format!("{base}all.json"))
        .await?
        .json()
        .await?;
    let mut proxies: Vec<serde_json::Value> = index["proxies"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    // Large sets are split: fetch every part listed in the index.
    if let Some(parts) = index["metadata"]["parts"].as_array() {
        for part in parts {
            let file = part["file"].as_str().unwrap_or_default();
            let data: serde_json::Value = reqwest::get(format!("{base}{file}"))
                .await?
                .json()
                .await?;
            if let Some(rows) = data["proxies"].as_array() {
                proxies.extend(rows.iter().cloned());
            }
        }
    }
    let fast_socks5 = proxies
        .iter()
        .filter(|p| {
            p["type"] == "socks5"
                && p["response_time_ms"].as_u64().is_some_and(|ms| ms < 1000)
        })
        .count();
    println!("{fast_socks5} fast SOCKS5 proxies");
    Ok(())
}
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

Aggregated from public lists — full credits in [SOURCES.md](SOURCES.md).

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
