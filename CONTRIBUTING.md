# Contributing

Thanks for helping improve proxy-list.

## Getting started

```bash
git clone https://github.com/mzyui/proxy-list.git
cd proxy-list/engine     # all code lives in engine/
cargo test
```

A stable Rust toolchain is required.

**Layout:** the repository root holds only published data (`all.txt`, `output/`,
docs). The scraper is a self-contained Rust crate in `engine/`. Run every cargo
command from `engine/`; the scraper still writes its output to the repo root so
the historical raw URLs keep working.

## Before opening a pull request

```bash
cargo fmt --check       # rustfmt
cargo clippy --all-targets -- -D warnings
cargo test              # unit tests (pure logic + mock-proxy validator tests)
cargo run -- smoke      # config + provider registry load
```

Quick manual run (live validation is off by default):

```bash
PROVIDERS=proxyscrape OUTPUT_DIR=/tmp/out/output cargo run --release
```

To exercise the validator on a small sample:

```bash
VALIDATE=true MAX_PROXIES=200 PROVIDERS=proxyscrape OUTPUT_DIR=/tmp/out/output cargo run --release
```

## Ground rules

1. **Never evaluate scraped content as code.** Use the decoders in
   `src/safe_parse.rs` instead of inventing an interpreter.
2. **Never disable TLS verification.**
3. **Validate everything.** All scraped values must pass through
   `build_proxy()` in `src/fields.rs` before being emitted.
4. **Be polite to sources.** Every provider honours `rateLimit.minIntervalMs`
   and a bounded `maxPages`. Do not remove those limits.
5. **Keep `*.txt` output backward compatible** — one `ip:port` per line, nothing
   else, and published at the **repository root**. The raw GitHub URLs
   (`.../main/all.txt`) are a public contract; never relocate those four files.
   Resolve paths with `src/paths.rs`, never with the current working directory.
6. Add doc comments to public items and a unit test for every pure helper.

## Adding a proxy source

See [docs/ADDING_PROVIDERS.md](docs/ADDING_PROVIDERS.md).

## Commit style

Conventional commits are preferred: `feat:`, `fix:`, `docs:`, `chore:`, `refactor:`, `test:`.

## Reporting a security issue

Please open a private security advisory rather than a public issue if you find a
vulnerability (e.g. a code-execution path in a parser).
