# Security Policy

## Supported versions

Only the `main` branch is supported.

## Reporting a vulnerability

Please **do not open a public issue** for security problems. Use GitHub's
private vulnerability reporting ("Report a vulnerability" under the Security
tab) instead.

We are particularly interested in:

- Any path where scraped, untrusted content can reach a command/process-execution or unsafe-deserialization sink.
- ReDoS, panics or excessive allocation in the parsers in `engine/src/safe_parse.rs` and `engine/src/providers.rs` when handling upstream payloads.
- Anything that would let a malicious upstream source write outside the
  repository's `output/` directory and the four root `*.txt` lists.
- Supply-chain problems in the dependency tree.

## Hardening already in place

- No dynamic code evaluation anywhere in `engine/src/`; obfuscated provider payloads are decoded
  by the bounded, arithmetic-only parser in `engine/src/safe_parse.rs`, never executed.
- TLS certificate verification is never disabled.
- All scraped values are whitelist-validated by `build_proxy()` in `engine/src/fields.rs` before use.
- Requests have timeouts, retry ceilings and per-host rate limits.
- The update workflow uses the scoped `GITHUB_TOKEN` with `contents: write`
  and does not force-push.

## Note on the data itself

The published lists are third-party open proxies. Routing traffic through an
untrusted proxy exposes unencrypted data to its operator. Treat the data as
untrusted infrastructure and never send credentials through it.
