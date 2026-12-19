---
name: Bug report
about: Something in the scraper, output files, or workflow is broken
title: "[bug] "
labels: bug
---

**What happened?**

A clear description of the problem.

**Expected behaviour**

**Steps to reproduce**

```bash
# e.g.
VALIDATE=false PROVIDERS=proxyscrape cargo run --release  # from engine/
```

**Which part is affected?**

- [ ] A specific provider (name: ______)
- [ ] Output files (`*.txt` / `*.json` / `*.csv`)
- [ ] Proxy validation
- [ ] GitHub Actions workflow
- [ ] Documentation

**Logs / output**

```
paste relevant log lines here
```

**Environment**

- Rust version (`rustc --version`):
- OS:
- Commit / date of the lists:
