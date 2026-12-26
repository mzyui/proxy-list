//! proxy-list engine: scrape → deduplicate → validate → write outputs.
//!
//! Usage:
//!   proxy-list            run one full update cycle
//!   proxy-list readme     regenerate README.md from output/stats.json
//!   proxy-list smoke      offline config + provider registry check

mod config;
mod fields;
mod format_util;
mod formatter;
mod http_client;
mod logger;
mod model;
mod paths;
mod providers;
mod readme;
mod safe_parse;
mod scraper;
mod table;
mod validator;

use format_util::{format_count, format_duration, table};
use indexmap::IndexMap;
use logger::Logger;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

/// ISO-8601 UTC timestamp with milliseconds, like JS Date.toISOString().
pub fn now_iso() -> String {
    chrono::Utc::now()
        .format("%Y-%m-%dT%H:%M:%S%.3fZ")
        .to_string()
}

async fn run(logger: &Arc<Logger>) -> Result<serde_json::Value, String> {
    let started = Instant::now();
    let settings = config::load_settings()?;
    let providers = config::load_providers()?;

    logger.info(
        "run start",
        serde_json::json!({
            "providers": providers.len(),
            "validate": settings.validation.enabled,
            "outputDir": settings.output_dir,
        }),
    );

    let http = http_client::HttpClient::new(logger.clone())?;
    let (scraped, mut results) = scraper::scrape_all(providers, &settings, &http, logger).await;
    logger.info(
        "scrape complete",
        serde_json::json!({
            "scraped": scraped.len(),
            "providers": results.len(),
            "ok": results.iter().filter(|r| r.ok).count(),
        }),
    );

    // Per-source raw counts before dedupe consumes the list.
    let mut src_raw: HashMap<String, usize> = HashMap::new();
    // Distinct proxies per source on its own, ignoring other providers.
    // `unique` below is first-wins contribution in config order, which
    // makes late providers (github-raw) look tiny; distinct shows what
    // each source would carry alone.
    let mut src_keys: HashMap<String, std::collections::HashSet<String>> = HashMap::new();
    for p in &scraped {
        *src_raw.entry(p.source.clone()).or_default() += 1;
        src_keys
            .entry(p.source.clone())
            .or_default()
            .insert(model::proxy_key(p));
    }
    let scraped_total = scraped.len();
    let unique = model::deduplicate(scraped);
    logger.info(
        "deduplicated",
        serde_json::json!({
            "unique": unique.len(),
            "removed": scraped_total - unique.len(),
        }),
    );

    let mut src_unique: HashMap<String, usize> = HashMap::new();
    for p in &unique {
        *src_unique.entry(p.source.clone()).or_default() += 1;
    }
    let mut src_names: Vec<&String> = src_raw.keys().collect();
    src_names.sort_by(|a, b| {
        src_unique
            .get(*b)
            .unwrap_or(&0)
            .cmp(src_unique.get(*a).unwrap_or(&0))
    });
    let src_rows: Vec<Vec<String>> = src_names
        .iter()
        .map(|s| {
            vec![
                (*s).clone(),
                format_count(src_raw[*s]),
                format_count(*src_unique.get(*s).unwrap_or(&0)),
            ]
        })
        .collect();
    logger.info(
        &format!(
            "source breakdown (raw → unique):\n{}",
            table(&["source", "raw", "unique"], &src_rows)
        ),
        serde_json::json!({}),
    );

    for r in results.iter_mut() {
        r.unique = *src_unique.get(&r.name).unwrap_or(&0);
        r.distinct = src_keys.get(&r.name).map_or(0, |keys| keys.len());
    }

    let unique_total = unique.len();
    let mut final_proxies = if settings.validation.enabled {
        let candidates = if settings.validation.max_proxies > 0 {
            unique_total.min(settings.validation.max_proxies as usize)
        } else {
            unique_total
        };
        logger.info(
            "validation start",
            serde_json::json!({
                "candidates": candidates,
                "concurrency": settings.validation.concurrency,
            }),
        );
        let validated = validator::validate_all(unique, &settings.validation, logger).await;
        logger.info(
            "validation complete",
            serde_json::json!({ "working": validated.len(), "checked": candidates }),
        );
        validated
    } else {
        let now = now_iso();
        unique
            .into_iter()
            .map(|mut p| {
                p.last_checked = Some(now.clone());
                p
            })
            .collect()
    };

    // Stable sort by response time, nulls last (JS: ?? 1e9).
    final_proxies.sort_by_key(|p| p.response_time_ms.unwrap_or(1_000_000_000));

    let mut by_type: IndexMap<String, usize> = IndexMap::new();
    for p in &final_proxies {
        let key = if p.proxy_type == "https" {
            "http"
        } else {
            p.proxy_type.as_str()
        };
        *by_type.entry(key.to_string()).or_default() += 1;
    }

    let stats = serde_json::json!({
        "last_updated": now_iso(),
        "duration_ms": started.elapsed().as_millis(),
        "sources_checked": results.len(),
        "sources_ok": results.iter().filter(|r| r.ok).count(),
        "scraped_total": scraped_total,
        "unique_total": unique_total,
        "working_total": if settings.validation.enabled {
            serde_json::json!(final_proxies.len())
        } else {
            serde_json::Value::Null
        },
        "validated": settings.validation.enabled,
        "by_type": by_type,
        "providers": results,
    });

    let written = formatter::write_outputs(&final_proxies, &settings, &stats, None)?;
    logger.info(
        "outputs written",
        serde_json::json!({
            "files": written.len(),
            "formats": ["txt", "json", "csv", "by-country", "by-anonymity"],
        }),
    );

    let threshold = settings.validation.health_threshold;
    if settings.validation.enabled && threshold > 0 && (final_proxies.len() as i64) < threshold {
        logger.warn(
            "health check below threshold",
            serde_json::json!({ "working": final_proxies.len(), "threshold": threshold }),
        );
        if std::env::var("FAIL_ON_LOW_YIELD").as_deref() == Ok("1") {
            return Err(format!(
                "only {} working proxies (threshold {threshold})",
                final_proxies.len()
            ));
        }
    }

    let duration_ms = stats["duration_ms"].as_u64().unwrap_or(0);
    logger.info(
        "run complete",
        serde_json::json!({
            "total": final_proxies.len(),
            "durationMs": duration_ms,
            "duration": format_duration(duration_ms as f64),
        }),
    );

    let mut type_rows: Vec<(&String, &usize)> = by_type.iter().collect();
    type_rows.sort_by(|a, b| b.1.cmp(a.1));
    let type_rows: Vec<Vec<String>> = type_rows
        .iter()
        .map(|(t, n)| vec![(*t).clone(), format_count(**n)])
        .collect();
    logger.info(
        &format!(
            "final proxy counts by type:\n{}",
            table(&["type", "count"], &type_rows)
        ),
        serde_json::json!({}),
    );
    logger.info(
        &format!(
            "{} unique proxies · {}/{} sources healthy · wrote {} files in {}",
            format_count(unique_total),
            stats["sources_ok"],
            stats["sources_checked"],
            written.len(),
            format_duration(duration_ms as f64)
        ),
        serde_json::json!({}),
    );
    Ok(stats)
}

fn smoke() -> Result<String, String> {
    let settings = config::load_settings()?;
    let providers = config::load_providers()?;
    if providers.is_empty() {
        return Err("no enabled providers".into());
    }
    for config in &providers {
        if !providers::is_known_provider(&config.name) {
            return Err(format!(
                "missing implementation for provider: {}",
                config.name
            ));
        }
    }
    Ok(format!(
        "ok: {} providers, output={}, validate={}",
        providers.len(),
        settings.output_dir,
        settings.validation.enabled
    ))
}

#[tokio::main]
async fn main() {
    let logger = Arc::new(Logger::new());
    let arg = std::env::args().nth(1);
    let result: Result<Option<String>, String> = match arg.as_deref() {
        None | Some("scrape") => run(&logger).await.map(|_| None),
        Some("readme") => readme::generate_readme().map(Some),
        Some("smoke") => smoke().map(Some),
        Some(other) => Err(format!(
            "unknown command \"{other}\" (expected: scrape, readme, smoke)"
        )),
    };
    match result {
        Ok(Some(message)) => println!("{message}"),
        Ok(None) => {}
        Err(message) => {
            logger.error("run failed", serde_json::json!({ "message": message }));
            std::process::exit(1);
        }
    }
}
