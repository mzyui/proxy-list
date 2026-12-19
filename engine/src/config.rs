//! Config loading + validation + environment overrides (port of config/index.js).
//! Config files live in engine/config/{settings,providers}.json with the same
//! schema as the JS version.

use indexmap::IndexMap;
use serde::Deserialize;
use std::collections::BTreeMap;

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Settings {
    #[serde(default = "default_output_dir")]
    pub output_dir: String,
    #[serde(default = "default_true")]
    pub publish_to_root: bool,
    #[serde(default)]
    pub fetch: FetchSettings,
    #[serde(default)]
    pub validation: ValidationSettings,
    #[serde(default)]
    pub output: OutputSettings,
}

fn default_output_dir() -> String {
    "output".into()
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FetchSettings {
    #[serde(default = "default_max_concurrent")]
    pub max_concurrent_providers: i64,
    #[serde(default = "default_timeout")]
    pub default_timeout: i64,
    #[serde(default = "default_retries")]
    pub default_retries: i64,
    #[serde(default = "default_rate_limit")]
    pub default_rate_limit_ms: i64,
}

impl Default for FetchSettings {
    fn default() -> Self {
        Self {
            max_concurrent_providers: default_max_concurrent(),
            default_timeout: default_timeout(),
            default_retries: default_retries(),
            default_rate_limit_ms: default_rate_limit(),
        }
    }
}

fn default_max_concurrent() -> i64 {
    5
}
fn default_timeout() -> i64 {
    10000
}
fn default_retries() -> i64 {
    3
}
fn default_rate_limit() -> i64 {
    1000
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ValidationSettings {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_concurrency")]
    pub concurrency: i64,
    #[serde(default = "default_validation_timeout")]
    pub timeout_ms: i64,
    #[serde(default = "default_test_url")]
    pub test_url: String,
    #[serde(default)]
    pub max_proxies: i64,
    #[serde(default = "default_health_threshold")]
    pub health_threshold: i64,
}

impl Default for ValidationSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            concurrency: default_concurrency(),
            timeout_ms: default_validation_timeout(),
            test_url: default_test_url(),
            max_proxies: 0,
            health_threshold: default_health_threshold(),
        }
    }
}

fn default_concurrency() -> i64 {
    50
}
fn default_validation_timeout() -> i64 {
    8000
}
fn default_test_url() -> String {
    "http://httpbin.org/ip".into()
}
fn default_health_threshold() -> i64 {
    100
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OutputSettings {
    #[serde(default = "default_formats")]
    pub formats: Vec<String>,
    #[serde(default = "default_root_formats")]
    pub root_formats: Vec<String>,
    #[serde(default)]
    pub pretty_json: bool,
    #[serde(default = "default_true")]
    pub by_country: bool,
    #[serde(default = "default_true")]
    pub by_anonymity: bool,
    #[serde(default = "default_max_country_files")]
    pub max_country_files: i64,
    /// Split json/csv output sets larger than this into numbered part files
    /// (all-1.json, all-2.json, ...) with the base file as an index.
    /// 0 disables splitting.
    #[serde(default = "default_max_entries_per_file")]
    pub max_entries_per_file: i64,
}

impl Default for OutputSettings {
    fn default() -> Self {
        Self {
            formats: default_formats(),
            root_formats: default_root_formats(),
            pretty_json: false,
            by_country: true,
            by_anonymity: true,
            max_country_files: default_max_country_files(),
            max_entries_per_file: default_max_entries_per_file(),
        }
    }
}

fn default_formats() -> Vec<String> {
    vec!["json".into(), "csv".into()]
}
fn default_root_formats() -> Vec<String> {
    vec!["txt".into()]
}
fn default_max_country_files() -> i64 {
    30
}
fn default_max_entries_per_file() -> i64 {
    100_000
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RateLimit {
    #[serde(default = "default_rate_limit")]
    pub min_interval_ms: i64,
}

impl Default for RateLimit {
    fn default() -> Self {
        Self {
            min_interval_ms: default_rate_limit(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Site {
    pub url: String,
    pub default_type: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProviderConfig {
    pub name: String,
    #[serde(rename = "_comment", default)]
    #[allow(dead_code)]
    pub comment: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(rename = "type")]
    pub provider_type: String,
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default = "default_timeout")]
    pub timeout: i64,
    #[serde(default = "default_retries")]
    pub retries: i64,
    #[serde(default = "default_max_pages")]
    pub max_pages: i64,
    #[serde(default)]
    pub rate_limit: RateLimit,
    #[serde(default)]
    pub endpoints: Option<IndexMap<String, String>>,
    #[serde(default)]
    pub sites: Option<Vec<Site>>,
    #[serde(default)]
    pub selectors: Option<BTreeMap<String, serde_json::Value>>,
}

fn default_max_pages() -> i64 {
    10
}

#[derive(Debug, Deserialize)]
struct ProvidersFile {
    #[serde(default)]
    providers: Vec<ProviderConfig>,
}

fn env_bool(value: Option<String>, fallback: bool) -> bool {
    match value {
        None => fallback,
        Some(v) if v.is_empty() => fallback,
        Some(v) => !matches!(
            v.trim().to_lowercase().as_str(),
            "0" | "false" | "no" | "off"
        ),
    }
}

/// JS Number.parseInt semantics: leading whitespace/sign/digits, rest ignored.
fn env_int(value: Option<String>, fallback: i64) -> i64 {
    let Some(v) = value else { return fallback };
    let s = v.trim_start();
    let (sign, digits_part) = if let Some(rest) = s.strip_prefix('-') {
        (-1i64, rest)
    } else if let Some(rest) = s.strip_prefix('+') {
        (1i64, rest)
    } else {
        (1i64, s)
    };
    let digits: String = digits_part
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    if digits.is_empty() {
        return fallback;
    }
    match digits.parse::<i64>() {
        Ok(n) => sign * n,
        Err(_) => fallback,
    }
}

fn is_uri(s: &str) -> bool {
    // Approximation of joi .uri(): scheme://... with a host.
    match s.split_once("://") {
        Some((scheme, rest)) => {
            !scheme.is_empty()
                && scheme
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
                && !rest.is_empty()
                && !rest.starts_with('/')
        }
        None => false,
    }
}

fn validate_settings(s: &Settings) -> Result<(), String> {
    let mut errors = Vec::new();
    if !(1..=50).contains(&s.fetch.max_concurrent_providers) {
        errors.push("fetch.maxConcurrentProviders must be between 1 and 50".into());
    }
    if s.fetch.default_timeout < 1000 {
        errors.push("fetch.defaultTimeout must be at least 1000".into());
    }
    if s.fetch.default_retries < 1 {
        errors.push("fetch.defaultRetries must be at least 1".into());
    }
    if s.fetch.default_rate_limit_ms < 0 {
        errors.push("fetch.defaultRateLimitMs must be at least 0".into());
    }
    if !(1..=1000).contains(&s.validation.concurrency) {
        errors.push("validation.concurrency must be between 1 and 1000".into());
    }
    if !(1000..=60000).contains(&s.validation.timeout_ms) {
        errors.push("validation.timeoutMs must be between 1000 and 60000".into());
    }
    if !is_uri(&s.validation.test_url) {
        errors.push("validation.testUrl must be a valid uri".into());
    }
    if s.validation.max_proxies < 0 {
        errors.push("validation.maxProxies must be at least 0".into());
    }
    if s.validation.health_threshold < 0 {
        errors.push("validation.healthThreshold must be at least 0".into());
    }
    for f in s.output.formats.iter().chain(s.output.root_formats.iter()) {
        if !matches!(f.as_str(), "txt" | "json" | "csv") {
            errors.push(format!(
                "output format \"{f}\" must be one of txt, json, csv"
            ));
        }
    }
    if s.output.max_country_files < 0 {
        errors.push("output.maxCountryFiles must be at least 0".into());
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join(". "))
    }
}

fn validate_provider(p: &ProviderConfig) -> Result<(), String> {
    let mut errors = Vec::new();
    if !matches!(p.provider_type.as_str(), "api" | "plaintext" | "web_scrape") {
        errors.push("type must be one of api, plaintext, web_scrape".into());
    }
    if let Some(base) = &p.base_url {
        if !is_uri(base) {
            errors.push("baseUrl must be a valid uri".into());
        }
    }
    if !(1000..=120000).contains(&p.timeout) {
        errors.push("timeout must be between 1000 and 120000".into());
    }
    if !(1..=10).contains(&p.retries) {
        errors.push("retries must be between 1 and 10".into());
    }
    if !(1..=500).contains(&p.max_pages) {
        errors.push("maxPages must be between 1 and 500".into());
    }
    if p.rate_limit.min_interval_ms < 0 {
        errors.push("rateLimit.minIntervalMs must be at least 0".into());
    }
    if let Some(endpoints) = &p.endpoints {
        for (k, v) in endpoints {
            if !is_uri(v) {
                errors.push(format!("endpoints.{k} must be a valid uri"));
            }
        }
    }
    if let Some(sites) = &p.sites {
        for site in sites {
            if !is_uri(&site.url) {
                errors.push("sites[].url must be a valid uri".into());
            }
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join(". "))
    }
}

pub fn load_settings() -> Result<Settings, String> {
    let path = crate::paths::from_engine_root(&["config", "settings.json"]);
    let raw = std::fs::read_to_string(&path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let mut value: Settings =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid settings.json: {e}"))?;
    validate_settings(&value).map_err(|e| format!("Invalid settings.json: {e}"))?;

    if let Ok(dir) = std::env::var("OUTPUT_DIR") {
        if !dir.is_empty() {
            value.output_dir = dir;
        }
    }
    value.validation.enabled = env_bool(std::env::var("VALIDATE").ok(), value.validation.enabled);
    value.validation.concurrency = env_int(
        std::env::var("VALIDATION_CONCURRENCY").ok(),
        value.validation.concurrency,
    );
    value.validation.timeout_ms = env_int(
        std::env::var("VALIDATION_TIMEOUT_MS").ok(),
        value.validation.timeout_ms,
    );
    value.validation.max_proxies = env_int(
        std::env::var("MAX_PROXIES").ok(),
        value.validation.max_proxies,
    );
    value.validation.health_threshold = env_int(
        std::env::var("HEALTH_THRESHOLD").ok(),
        value.validation.health_threshold,
    );
    value.fetch.max_concurrent_providers = env_int(
        std::env::var("PROVIDER_CONCURRENCY").ok(),
        value.fetch.max_concurrent_providers,
    );
    Ok(value)
}

pub fn load_providers() -> Result<Vec<ProviderConfig>, String> {
    let path = crate::paths::from_engine_root(&["config", "providers.json"]);
    let raw = std::fs::read_to_string(&path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let parsed: ProvidersFile =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid providers.json: {e}"))?;
    for p in &parsed.providers {
        validate_provider(p).map_err(|e| format!("Invalid provider config \"{}\": {e}", p.name))?;
    }
    let only: Vec<String> = std::env::var("PROVIDERS")
        .unwrap_or_default()
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    Ok(parsed
        .providers
        .into_iter()
        .filter(|p| p.enabled && (only.is_empty() || only.contains(&p.name)))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_load_and_validate() {
        let s = load_settings().unwrap();
        assert!(s.fetch.max_concurrent_providers > 0);
        assert!(s.validation.test_url.starts_with("http"));
        assert!(s.output.formats.contains(&"json".to_string()));
        assert!(s.output.formats.contains(&"csv".to_string()));
        assert!(s.output.root_formats.contains(&"txt".to_string()));
    }

    #[test]
    fn env_parsing() {
        assert!(!env_bool(Some("false".into()), true));
        assert!(!env_bool(Some("0".into()), true));
        assert!(env_bool(Some("yes".into()), false));
        assert!(env_bool(None, true));
        assert!(env_bool(Some("".into()), true));
        assert_eq!(env_int(Some("7".into()), 50), 7);
        assert_eq!(env_int(Some("25abc".into()), 0), 25);
        assert_eq!(env_int(Some("junk".into()), 42), 42);
        assert_eq!(env_int(None, 42), 42);
    }

    #[test]
    fn providers_load() {
        // Note: PROVIDERS env may be set by the test runner environment in
        // e2e checks; only assert shape, not count, when filtered.
        let list = load_providers().unwrap();
        for p in &list {
            assert!(p.timeout > 0);
            assert!(crate::providers::is_known_provider(&p.name), "{}", p.name);
        }
        if std::env::var("PROVIDERS").is_err() {
            assert!(list.len() > 3);
        }
    }
}
