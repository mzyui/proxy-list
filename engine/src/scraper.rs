//! Provider orchestration: parallel with a concurrency cap; one failing
//! provider never aborts the run (port of core/scraper.js).

use crate::config::{ProviderConfig, Settings};
use crate::format_util::{format_count, format_duration, table};
use crate::http_client::HttpClient;
use crate::logger::Logger;
use crate::model::{ProviderResult, Proxy};
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::Semaphore;

/// A provider that returns no proxies is not healthy, even when the fetch
/// itself did not error: providers log and swallow per-endpoint failures,
/// so an empty result is how a dead source (or a rejected oversized
/// response, as rcloak once was) shows up. Marking it failed keeps
/// `sources_ok` / "N/N sources healthy" honest instead of hiding the
/// outage behind a green count.
fn provider_result(name: String, count: usize, duration_ms: u128) -> ProviderResult {
    ProviderResult {
        name,
        ok: count > 0,
        count,
        duration_ms,
        error: (count == 0).then(|| "returned 0 proxies".to_string()),
        unique: 0,
        distinct: 0,
    }
}

pub async fn scrape_all(
    provider_configs: Vec<ProviderConfig>,
    settings: &Settings,
    http: &HttpClient,
    logger: &Arc<Logger>,
) -> (Vec<Proxy>, Vec<ProviderResult>) {
    let total = provider_configs.len();
    logger.info(
        "scrape providers starting",
        serde_json::json!({
            "total": total,
            "maxConcurrent": settings.fetch.max_concurrent_providers,
        }),
    );

    let semaphore = Arc::new(Semaphore::new(
        settings.fetch.max_concurrent_providers.max(1) as usize,
    ));
    let finished = Arc::new(std::sync::atomic::AtomicUsize::new(0));

    let mut join_set = tokio::task::JoinSet::new();
    for (idx, config) in provider_configs.into_iter().enumerate() {
        let semaphore = semaphore.clone();
        let finished = finished.clone();
        let logger = logger.clone();
        let http = http.clone();
        join_set.spawn(async move {
            let _permit = semaphore.acquire().await.ok();
            let started = Instant::now();
            if !crate::providers::is_known_provider(&config.name) {
                logger.warn(
                    "provider skipped: no implementation",
                    serde_json::json!({ "provider": config.name }),
                );
                let done = finished.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                logger.info(
                    "provider progress",
                    serde_json::json!({
                        "finished": done, "total": total,
                        "provider": config.name, "ok": false,
                    }),
                );
                return (
                    idx,
                    Vec::new(),
                    ProviderResult {
                        name: config.name.clone(),
                        ok: false,
                        count: 0,
                        duration_ms: 0,
                        error: Some("not implemented".into()),
                        unique: 0,
                        distinct: 0,
                    },
                );
            }
            logger.info(
                "provider start",
                serde_json::json!({ "provider": config.name }),
            );
            match crate::providers::fetch_provider(&config, &http, &logger).await {
                Ok(proxies) => {
                    let duration_ms = started.elapsed().as_millis();
                    let done = finished.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                    let result = provider_result(config.name.clone(), proxies.len(), duration_ms);
                    if result.ok {
                        logger.info(
                            "provider done",
                            serde_json::json!({
                                "provider": config.name,
                                "count": proxies.len(),
                                "durationMs": duration_ms,
                                "progress": format!("{done}/{total}"),
                            }),
                        );
                    } else {
                        logger.warn(
                            "provider returned no proxies",
                            serde_json::json!({
                                "provider": config.name,
                                "durationMs": duration_ms,
                                "progress": format!("{done}/{total}"),
                            }),
                        );
                    }
                    logger.info(
                        "provider progress",
                        serde_json::json!({
                            "finished": done, "total": total,
                            "provider": config.name, "ok": result.ok,
                        }),
                    );
                    (idx, proxies, result)
                }
                Err(message) => {
                    let duration_ms = started.elapsed().as_millis();
                    let done = finished.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                    logger.error(
                        "provider failed",
                        serde_json::json!({
                            "provider": config.name,
                            "message": message,
                            "durationMs": duration_ms,
                            "progress": format!("{done}/{total}"),
                        }),
                    );
                    logger.info(
                        "provider progress",
                        serde_json::json!({
                            "finished": done, "total": total,
                            "provider": config.name, "ok": false,
                        }),
                    );
                    (
                        idx,
                        Vec::new(),
                        ProviderResult {
                            name: config.name.clone(),
                            ok: false,
                            count: 0,
                            duration_ms,
                            error: Some(message),
                            unique: 0,
                            distinct: 0,
                        },
                    )
                }
            }
        });
    }

    let mut settled: Vec<(usize, Vec<Proxy>, ProviderResult)> = Vec::new();
    while let Some(joined) = join_set.join_next().await {
        match joined {
            Ok(item) => settled.push(item),
            Err(e) => {
                settled.push((
                    usize::MAX,
                    Vec::new(),
                    ProviderResult {
                        name: "unknown".into(),
                        ok: false,
                        count: 0,
                        duration_ms: 0,
                        error: Some(e.to_string()),
                        unique: 0,
                        distinct: 0,
                    },
                ));
            }
        }
    }
    // Promise.allSettled order = config order.
    settled.sort_by_key(|(idx, _, _)| *idx);

    let mut proxies: Vec<Proxy> = Vec::new();
    let mut results: Vec<ProviderResult> = Vec::new();
    for (_, got, report) in settled {
        // Vec::extend handles arbitrarily large provider results — the JS
        // version died here spreading ~170k entries into push().
        proxies.extend(got);
        results.push(report);
    }

    let ok_count = results.iter().filter(|r| r.ok).count();
    let failed: Vec<&ProviderResult> = results.iter().filter(|r| !r.ok).collect();
    let mut sorted = results.clone();
    sorted.sort_by_key(|a| std::cmp::Reverse(a.count));
    let rows: Vec<Vec<String>> = sorted
        .iter()
        .map(|r| {
            vec![
                r.name.clone(),
                if r.ok { "ok".into() } else { "FAIL".into() },
                format_count(r.count),
                format_duration(r.duration_ms as f64),
            ]
        })
        .collect();

    logger.info(
        "scrape providers complete",
        serde_json::json!({
            "providers": total,
            "ok": ok_count,
            "failed": failed.len(),
            "total": proxies.len(),
        }),
    );
    logger.info(
        &format!(
            "provider breakdown:\n{}",
            table(&["provider", "status", "proxies", "duration"], &rows)
        ),
        serde_json::json!({}),
    );
    if !failed.is_empty() {
        logger.warn(
            "failed providers",
            serde_json::json!({
                "names": failed.iter().map(|r| r.name.as_str()).collect::<Vec<_>>().join(", ")
            }),
        );
    }

    (proxies, results)
}

#[cfg(test)]
mod tests {
    use super::provider_result;

    #[test]
    fn provider_with_proxies_is_ok() {
        let result = provider_result("rcloak".into(), 567_585, 40_000);
        assert!(result.ok);
        assert_eq!(result.error, None);
    }

    #[test]
    fn provider_returning_zero_is_not_ok() {
        // Regression: rcloak silently counted as healthy while returning 0
        // after its list outgrew the buffered-response size limit.
        let result = provider_result("rcloak".into(), 0, 40_000);
        assert!(!result.ok);
        assert_eq!(result.error.as_deref(), Some("returned 0 proxies"));
    }
}
