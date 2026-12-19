//! Configured HTTP client: timeouts, retries with exponential backoff,
//! per-host rate limiting, TLS verification always enabled
//! (port of utils/http-client.js).

use crate::logger::Logger;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

pub const DEFAULT_UA: &str =
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0 Safari/537.36";

const MAX_CONTENT_LENGTH: usize = 64 * 1024 * 1024;

#[derive(Clone)]
pub struct HttpClient {
    client: reqwest::Client,
    host_schedule: Arc<Mutex<HashMap<String, Instant>>>,
    logger: Arc<Logger>,
}

pub struct RequestOptions {
    pub timeout_ms: i64,
    pub retries: i64,
    pub rate_limit_ms: i64,
    pub headers: Vec<(String, String)>,
}

impl RequestOptions {
    pub fn from_config(config: &crate::config::ProviderConfig) -> Self {
        Self {
            timeout_ms: config.timeout,
            retries: config.retries,
            rate_limit_ms: config.rate_limit.min_interval_ms,
            headers: Vec::new(),
        }
    }
}

impl HttpClient {
    pub fn new(logger: Arc<Logger>) -> Result<Self, String> {
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::limited(5))
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self {
            client,
            host_schedule: Arc::new(Mutex::new(HashMap::new())),
            logger,
        })
    }

    async fn throttle(&self, url: &str, min_interval_ms: i64) {
        if min_interval_ms <= 0 {
            return;
        }
        let Ok(parsed) = reqwest::Url::parse(url) else {
            return;
        };
        let Some(host) = parsed.host_str().map(|h| match parsed.port() {
            Some(p) => format!("{h}:{p}"),
            None => h.to_string(),
        }) else {
            return;
        };
        let wait = {
            let mut schedule = self.host_schedule.lock().await;
            let now = Instant::now();
            let next = schedule.get(&host).copied().unwrap_or(now);
            let start = next.max(now);
            schedule.insert(host, start + Duration::from_millis(min_interval_ms as u64));
            start.duration_since(now)
        };
        if !wait.is_zero() {
            tokio::time::sleep(wait).await;
        }
    }

    /// Perform a request with retries; returns (status, body bytes).
    pub async fn request(
        &self,
        method: reqwest::Method,
        url: &str,
        body: Option<String>,
        opts: &RequestOptions,
    ) -> Result<(u16, Vec<u8>), String> {
        let attempts = opts.retries.max(1);
        let mut last_error = format!("request failed: {url}");
        for attempt in 1..=attempts {
            self.throttle(url, opts.rate_limit_ms).await;
            let mut builder = self
                .client
                .request(method.clone(), url)
                .timeout(Duration::from_millis(opts.timeout_ms.max(1) as u64))
                .header("User-Agent", DEFAULT_UA)
                .header("Accept", "*/*")
                .header("Accept-Language", "en-US,en;q=0.9");
            for (k, v) in &opts.headers {
                builder = builder.header(k, v);
            }
            if let Some(body) = &body {
                builder = builder.body(body.clone());
            }
            let outcome: Result<(u16, Vec<u8>), (String, Option<u16>)> = async {
                let res = builder
                    .send()
                    .await
                    .map_err(|e| (error_message(&e), e.status().map(|s| s.as_u16())))?;
                let status = res.status().as_u16();
                if !(200..400).contains(&status) {
                    return Err((
                        format!("Request failed with status code {status}"),
                        Some(status),
                    ));
                }
                if let Some(len) = res.content_length() {
                    if len as usize > MAX_CONTENT_LENGTH {
                        return Err((format!("response exceeds {MAX_CONTENT_LENGTH} bytes"), None));
                    }
                }
                let bytes = res
                    .bytes()
                    .await
                    .map_err(|e| (error_message(&e), e.status().map(|s| s.as_u16())))?;
                if bytes.len() > MAX_CONTENT_LENGTH {
                    return Err((format!("response exceeds {MAX_CONTENT_LENGTH} bytes"), None));
                }
                Ok((status, bytes.to_vec()))
            }
            .await;

            match outcome {
                Ok(result) => return Ok(result),
                Err((message, status)) => {
                    last_error = message.clone();
                    let retriable =
                        status.is_none() || status.map(|s| s >= 500 || s == 429).unwrap_or(false);
                    self.logger.debug(
                        "http request failed",
                        serde_json::json!({
                            "url": url,
                            "attempt": attempt,
                            "status": status,
                            "message": message,
                        }),
                    );
                    if !retriable || attempt == attempts {
                        break;
                    }
                    let backoff = (500u64 << (attempt - 1).min(6)).min(30000);
                    let jitter = jitter_ms();
                    tokio::time::sleep(Duration::from_millis(backoff + jitter)).await;
                }
            }
        }
        Err(last_error)
    }

    /// GET a large line-oriented body, streaming it chunk by chunk and
    /// handing each complete line to `on_line`. The whole body is never
    /// held in memory and MAX_CONTENT_LENGTH does not apply, so lists
    /// that outgrow the cap keep working. Returns total bytes read.
    /// No retries once lines have started flowing; a mid-stream failure
    /// returns Err and the caller keeps whatever lines it already got.
    pub async fn get_lines<F: FnMut(&str)>(
        &self,
        url: &str,
        opts: &RequestOptions,
        on_line: &mut F,
    ) -> Result<u64, String> {
        self.throttle(url, opts.rate_limit_ms).await;
        let mut builder = self
            .client
            .get(url)
            .timeout(Duration::from_millis(opts.timeout_ms.max(1) as u64))
            .header("User-Agent", DEFAULT_UA)
            .header("Accept", "*/*")
            .header("Accept-Language", "en-US,en;q=0.9");
        for (k, v) in &opts.headers {
            builder = builder.header(k, v);
        }
        let mut res = builder.send().await.map_err(|e| error_message(&e))?;
        let status = res.status().as_u16();
        if !(200..400).contains(&status) {
            return Err(format!("Request failed with status code {status}"));
        }
        let mut total: u64 = 0;
        let mut pending: Vec<u8> = Vec::new();
        loop {
            let chunk = res.chunk().await.map_err(|e| error_message(&e))?;
            let Some(chunk) = chunk else { break };
            total += chunk.len() as u64;
            pending.extend_from_slice(&chunk);
            let mut start = 0;
            for i in 0..pending.len() {
                if pending[i] == b'\n' {
                    on_line(&String::from_utf8_lossy(&pending[start..i]));
                    start = i + 1;
                }
            }
            pending.drain(..start);
        }
        if !pending.is_empty() {
            on_line(&String::from_utf8_lossy(&pending));
        }
        Ok(total)
    }

    pub async fn get_text(&self, url: &str, opts: &RequestOptions) -> Result<String, String> {
        let (_, bytes) = self.request(reqwest::Method::GET, url, None, opts).await?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// GET expecting JSON; like axios, an unparseable body comes back as a
    /// JSON string value rather than an error.
    pub async fn get_json(
        &self,
        url: &str,
        opts: &RequestOptions,
    ) -> Result<serde_json::Value, String> {
        let text = self.get_text(url, opts).await?;
        Ok(serde_json::from_str(&text).unwrap_or(serde_json::Value::String(text)))
    }

    pub async fn post_text(
        &self,
        url: &str,
        body: String,
        opts: &RequestOptions,
    ) -> Result<String, String> {
        let (_, bytes) = self
            .request(reqwest::Method::POST, url, Some(body), opts)
            .await?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }
}

fn error_message(e: &reqwest::Error) -> String {
    if e.is_timeout() {
        return "request timed out".to_string();
    }
    // Include the source chain: reqwest's top-level message alone
    // ("error sending request for url ...") hides the actual cause.
    let mut message = e.to_string();
    let mut source = std::error::Error::source(e);
    while let Some(err) = source {
        message.push_str(": ");
        message.push_str(&err.to_string());
        source = err.source();
    }
    message
}

fn jitter_ms() -> u64 {
    // Small xorshift from the system clock; avoids a rand dependency for
    // what is only retry jitter (JS: Math.random() * 250).
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0);
    let mut x = nanos ^ 0x9e3779b97f4a7c15;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    x % 250
}
