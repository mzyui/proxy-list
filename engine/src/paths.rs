//! Path resolution: the engine lives in `engine/`, published artifacts at the
//! repository root. Resolved from the crate location, never from cwd.

use std::path::{Path, PathBuf};

pub fn engine_root() -> PathBuf {
    // CARGO_MANIFEST_DIR is the engine/ directory at build time; in CI and
    // local checkouts that is exactly where the binary is built and run.
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

pub fn repo_root() -> PathBuf {
    engine_root()
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(engine_root)
}

pub fn from_repo_root(segments: &[&str]) -> PathBuf {
    if let Some(first) = segments.first() {
        if Path::new(first).is_absolute() {
            let mut p = PathBuf::from(first);
            for s in &segments[1..] {
                p.push(s);
            }
            return p;
        }
    }
    let mut p = repo_root();
    for s in segments {
        p.push(s);
    }
    p
}

pub fn from_engine_root(segments: &[&str]) -> PathBuf {
    let mut p = engine_root();
    for s in segments {
        p.push(s);
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_root_holds_cargo_toml() {
        assert!(engine_root().join("Cargo.toml").exists());
        assert_eq!(engine_root().file_name().unwrap(), "engine");
    }

    #[test]
    fn repo_root_is_parent() {
        assert_eq!(repo_root().join("engine"), engine_root());
    }

    #[test]
    fn from_repo_root_resolves() {
        assert_eq!(from_repo_root(&["all.txt"]), repo_root().join("all.txt"));
        assert_eq!(
            from_repo_root(&["output", "stats.json"]),
            repo_root().join("output").join("stats.json")
        );
        assert_eq!(
            from_repo_root(&["/tmp/custom-out"]),
            PathBuf::from("/tmp/custom-out")
        );
    }

    #[test]
    fn from_engine_root_resolves() {
        assert_eq!(
            from_engine_root(&["src", "main.rs"]),
            engine_root().join("src").join("main.rs")
        );
    }
}
