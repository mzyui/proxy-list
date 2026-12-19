//! Structured logger: console lines plus a daily JSON log file
//! (port of utils/logger.js / winston).

use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Level {
    Error = 0,
    Warn = 1,
    Info = 2,
    Debug = 3,
}

impl Level {
    pub fn name(&self) -> &'static str {
        match self {
            Level::Error => "error",
            Level::Warn => "warn",
            Level::Info => "info",
            Level::Debug => "debug",
        }
    }
    fn parse(s: &str) -> Level {
        match s.to_lowercase().as_str() {
            "error" => Level::Error,
            "warn" => Level::Warn,
            "debug" => Level::Debug,
            _ => Level::Info,
        }
    }
}

pub struct Logger {
    level: Level,
    file: Option<Mutex<std::fs::File>>,
}

impl Logger {
    pub fn new() -> Logger {
        let level = Level::parse(&std::env::var("LOG_LEVEL").unwrap_or_else(|_| "info".into()));
        let log_dir: PathBuf = match std::env::var("LOG_DIR") {
            Ok(d) if !d.is_empty() => {
                let p = PathBuf::from(&d);
                if p.is_absolute() {
                    p
                } else {
                    std::env::current_dir().unwrap_or_default().join(p)
                }
            }
            _ => crate::paths::from_repo_root(&["output", "logs"]),
        };
        let file = (|| {
            std::fs::create_dir_all(&log_dir).ok()?;
            let day = chrono::Utc::now().format("%Y-%m-%d");
            OpenOptions::new()
                .create(true)
                .append(true)
                .open(log_dir.join(format!("{day}.log")))
                .ok()
        })()
        .map(Mutex::new);
        Logger { level, file }
    }

    pub fn log(&self, level: Level, message: &str, meta: serde_json::Value) {
        if level > self.level {
            return;
        }
        let timestamp = crate::now_iso();
        let has_meta = meta.as_object().map(|o| !o.is_empty()).unwrap_or(false);
        if has_meta {
            eprintln!("{timestamp} {} {message} {meta}", level.name());
        } else {
            eprintln!("{timestamp} {} {message}", level.name());
        }
        if let Some(file) = &self.file {
            let mut record = serde_json::Map::new();
            record.insert("level".into(), level.name().into());
            record.insert("message".into(), message.into());
            record.insert("timestamp".into(), timestamp.into());
            if let serde_json::Value::Object(map) = meta {
                for (k, v) in map {
                    record.insert(k, v);
                }
            }
            if let Ok(mut f) = file.lock() {
                let _ = writeln!(f, "{}", serde_json::Value::Object(record));
            }
        }
    }

    pub fn info(&self, message: &str, meta: serde_json::Value) {
        self.log(Level::Info, message, meta);
    }
    pub fn warn(&self, message: &str, meta: serde_json::Value) {
        self.log(Level::Warn, message, meta);
    }
    pub fn error(&self, message: &str, meta: serde_json::Value) {
        self.log(Level::Error, message, meta);
    }
    pub fn debug(&self, message: &str, meta: serde_json::Value) {
        self.log(Level::Debug, message, meta);
    }
}

impl Default for Logger {
    fn default() -> Self {
        Self::new()
    }
}
