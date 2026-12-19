# Architecture

## Repository layout

The repository root is the **published data surface**; all code lives in `engine/`.

```
/
├── all.txt http.txt socks4.txt socks5.txt   ← legacy raw URLs (do not move)
├── output/                ← json, csv, by-country/, by-anonymity/, stats.json (NO .txt)
├── README.md  LICENSE  docs/
└── engine/                ← the Rust crate
    ├── Cargo.toml  Cargo.lock
    ├── config/            ← providers.json, settings.json
    └── src/               ← modules (unit tests live beside the code)
```

`engine/src/paths.rs` resolves the repository root from the crate location
(`CARGO_MANIFEST_DIR`), never from the current working directory, so the
scraper writes to the right place whether it is started from the repo root,
from `engine/`, or by a scheduler with an unrelated cwd.

## Pipeline

```
config/providers.json ─┐
config/settings.json ──┴─► config.rs (validation + env overrides)
                          │
                          ▼
                   scraper.rs ── semaphore(5) ──► providers.rs ──► http_client.rs
                          │                                          (timeout, retry,
                          │                                           per-host throttle,
                          ▼                                           TLS always verified)
                 model::deduplicate   (type://ip:port key, metadata merge)
                          │
                          ▼
                  validator.rs  ── semaphore(50) ──► real request through each proxy
                          │                              (http/https → CONNECT tunnel,
                          │                               socks4/5 → SOCKS handshake)
                          ▼
                  formatter.rs  ──► output/{all,http,socks4,socks5}.{json,csv}
                          │              output/by-country/*.txt
                          │              output/by-anonymity/*.txt
                          │              output/stats.json
                          └────────────► ./{all,http,socks4,socks5}.txt  (backward compatible; the only .txt copies)
```

## Directory layout

| Path | Responsibility |
| --- | --- |
| `engine/src/main.rs` | Entry point; orchestrates the run, emits `stats.json`, `readme`/`smoke` subcommands. |
| `engine/config/` | `providers.json`, `settings.json` (same schema as before). |
| `engine/src/config.rs` | Config loading, validation, env overrides. |
| `engine/src/scraper.rs` | Runs providers concurrently; one failure never aborts the run. |
| `engine/src/model.rs` | Proxy record, provider result, deduplication. |
| `engine/src/validator.rs` | Live connectivity checks, records latency and timestamp. |
| `engine/src/formatter.rs` | All output serialization and filtered views. |
| `engine/src/providers.rs` | One fetch function per source. |
| `engine/src/http_client.rs` | reqwest wrapper: retries with exponential backoff, per-host rate limiting, system proxy + native TLS roots. |
| `engine/src/safe_parse.rs` | eval-free decoders for obfuscated provider payloads. |
| `engine/src/fields.rs` | IP/port/type validation, sanitization, `build_proxy()`. |
| `engine/src/table.rs` | HTML table extraction helpers (scraper crate). |
| `engine/src/logger.rs` | Structured logger (console + `output/logs/YYYY-MM-DD.log`). |
| `engine/src/readme.rs` | README generation from `stats.json` (`proxy-list readme`). |

## Security model

Everything a provider returns is untrusted input.

- **No dynamic evaluation.** Obfuscated payloads (proxynova IP fields, spys.one
  port decoders) are handled by `parse_obfuscated_ip`, `parse_spys_vars` /
  `decode_spys_port` and a bounded recursive-descent arithmetic parser
  (`safe_arithmetic`) that only accepts digits, `+ - * / %` and parentheses.
- **TLS is always verified**, against the operating system's root store.
- **Whitelist validation.** `build_proxy()` strips everything but digits and dots
  from the IP, enforces a strict IPv4 check, requires an integer port in
  `[1, 65535]` and a protocol from a fixed list. Strings are stripped of control
  characters and quote/angle-bracket characters and length-capped.
- **Bounded work.** Every provider has a `maxPages` cap, a request timeout and a
  retry ceiling, so a hostile or broken source cannot spin forever.
- **No secrets in code.** The workflow reads `secrets.FAILURE_WEBHOOK_URL` and
  uses the built-in `GITHUB_TOKEN` via `git-auto-commit-action`.

## Concurrency

Two independent semaphore pools (tokio):

- Providers: `settings.fetch.maxConcurrentProviders` (default 5).
- Validation: `settings.validation.concurrency` (default 50, CI uses 200).

`http_client.rs` additionally serialises requests per hostname with a
minimum interval (`rateLimit.minIntervalMs`), so raising provider concurrency
never turns into a burst against a single site.

## Error handling

- Provider and proxy-check tasks are joined with all-settled semantics.
- Each provider catches per-URL failures and continues with the next source.
- Failures are logged with the provider name and surfaced in `stats.json`
  (`providers[].ok` / `.error`), so a silently dying source is visible.
- A health check warns (and can fail the run via `FAIL_ON_LOW_YIELD=1`) when the
  working-proxy count falls under `validation.healthThreshold`.

## Environment variables

| Variable | Effect |
| --- | --- |
| `VALIDATE` | `true` enables live validation (default: **off** — it is slow and drops ~95% of entries). |
| `VALIDATION_CONCURRENCY` | Parallel proxy checks. |
| `VALIDATION_TIMEOUT_MS` | Per-proxy timeout. |
| `MAX_PROXIES` | Validate at most N proxies (useful locally). |
| `PROVIDERS` | Comma-separated allowlist of provider names. |
| `PROVIDER_CONCURRENCY` | Parallel providers. |
| `OUTPUT_DIR` | Output directory, relative to the repo root (default `output`). Absolute paths are honoured as-is. |
| `HEALTH_THRESHOLD` | Minimum acceptable working-proxy count. |
| `FAIL_ON_LOW_YIELD` | `1` turns the health warning into a non-zero exit. |
| `LOG_LEVEL` | Log level (`debug`, `info`, `warn`, `error`). |
| `LOG_DIR` | Directory for the daily JSON log file (default `output/logs`). |
| `REPO_SLUG` | Used by the `readme` subcommand. |
