## What does this PR do?

Fixes #

## Type of change

- [ ] Bug fix
- [ ] New provider
- [ ] New feature
- [ ] Refactor
- [ ] Documentation
- [ ] CI / tooling

## Checklist

- [ ] `cargo fmt --check` passes
- [ ] `cargo clippy --all-targets` passes
- [ ] `cargo test` passes
- [ ] No dynamic code execution on scraped data
- [ ] TLS verification is not disabled anywhere
- [ ] All scraped values go through `build_proxy()` validation
- [ ] Rate limits and page caps are respected
- [ ] `*.txt` output remains `ip:port` per line
- [ ] Doc comments added for public items
- [ ] Tests added or updated

## Notes for the reviewer
