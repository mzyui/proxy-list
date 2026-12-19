# Adding a proxy provider

A provider is a fetch function in `engine/src/providers.rs` plus an entry in
the dispatch match and `KNOWN_PROVIDERS`. It receives the provider config, the
shared HTTP client and the logger, and returns validated proxy records.

## 1. Write the fetch function

```rust
async fn my_source(
    config: &ProviderConfig,
    http: &HttpClient,
    logger: &Arc<Logger>,
) -> Vec<Proxy> {
    let mut out = Vec::new();
    let opts = RequestOptions::from_config(config);
    if let Some(endpoints) = &config.endpoints {
        for (proxy_type, url) in endpoints {
            match http.get_text(url, &opts).await {
                Ok(body) => parse_plaintext(&body, proxy_type, "my-source", &mut out),
                Err(message) => {
                    logger.warn(
                        "my-source endpoint failed",
                        serde_json::json!({ "type": proxy_type, "message": message }),
                    );
                }
            }
        }
    }
    out
}
```

Rules:

- **Never fail the whole provider for a single bad URL.** Catch, log, continue.
- **Always go through `build_proxy()`.** Never push a raw scraped record.
- **Always use `HttpClient`.** It provides the timeout, retry/backoff,
  per-host throttling and the correct User-Agent.
- **Never evaluate scraped content as code.** Add a decoder to
  `src/safe_parse.rs` with unit tests instead.
- **Bound your loops** with `config.max_pages`.

Keep parsing in a pure function (body in, proxies out) so it can be unit
tested without the network, like `parse_proxynova` or `parse_geonode`.

## 2. Register it

In `engine/src/providers.rs`: add the name to `KNOWN_PROVIDERS` and a match
arm in `fetch_provider`.

## 3. Configure it

`engine/config/providers.json`:

```json
{
  "name": "my-source",
  "enabled": true,
  "type": "plaintext",
  "timeout": 15000,
  "retries": 3,
  "rateLimit": { "minIntervalMs": 1000 },
  "endpoints": {
    "http": "https://example.com/http.txt",
    "socks5": "https://example.com/socks5.txt"
  }
}
```

`name` must match the registered provider. `type` is one of `api`, `plaintext`,
`web_scrape`. Optional keys: `baseUrl`, `maxPages`, `sites`, `selectors`,
`_comment`. Unknown keys are rejected — extend `ProviderConfig` in
`src/config.rs` if you need a new field.

## 4. Scraping HTML tables

Use the helpers instead of hand-rolling selectors:

```rust
let table = extract_table(html, "table.table");
let i_port = header_index(&table.header, &["port"]);
```

`header_index` matches on lowercase substrings and returns `-1` when absent,
so always guard before indexing (`cell()` does that for you).

## 5. Test it

Add a unit test for the pure parser in `src/providers.rs` — CI must never
depend on a live third-party site. Cover at least: the happy path and a
malformed row that must be dropped.

## 6. Verify locally

All commands run from `engine/`:

```bash
cd engine
cargo fmt --check
cargo clippy --all-targets
cargo test
PROVIDERS=my-source OUTPUT_DIR=/tmp/out/output cargo run --release
head /tmp/out/all.txt
```

Passing an absolute `OUTPUT_DIR` keeps the run away from the real repo-root
lists, so you can experiment without dirtying `all.txt`.

## Etiquette

Before adding a source, check its terms of service and `robots.txt`. Keep
`minIntervalMs` at 1000 ms or higher for HTML sites. If a source dies, set
`"enabled": false` and add a `_comment` explaining why rather than deleting it.
