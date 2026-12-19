//! Live proxy validation: a real request through each proxy, keeping only
//! those answering HTTP 200 inside the timeout (port of core/validator.js).
//!
//! HTTP/HTTPS proxies are tunnelled with CONNECT (like HttpsProxyAgent);
//! SOCKS4/SOCKS5 use the SOCKS handshake (like SocksProxyAgent). An https
//! test URL is then wrapped in TLS with verification always enabled.

use crate::config::ValidationSettings;
use crate::logger::Logger;
use crate::model::Proxy;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::Semaphore;

trait Stream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Stream for T {}

struct Target {
    scheme: String,
    host: String,
    port: u16,
    path: String,
}

fn parse_target(url: &str) -> Option<Target> {
    let parsed = reqwest::Url::parse(url).ok()?;
    let scheme = parsed.scheme().to_string();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let host = parsed.host_str()?.to_string();
    let port = parsed
        .port()
        .unwrap_or(if scheme == "https" { 443 } else { 80 });
    let mut path = parsed.path().to_string();
    if path.is_empty() {
        path = "/".into();
    }
    if let Some(q) = parsed.query() {
        path.push('?');
        path.push_str(q);
    }
    Some(Target {
        scheme,
        host,
        port,
        path,
    })
}

async fn read_until_headers(stream: &mut dyn Stream) -> Result<String, String> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        let n = stream.read(&mut chunk).await.map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.windows(4).any(|w| w == b"\r\n\r\n") || buf.len() > 65536 {
            break;
        }
    }
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

fn status_code(headers: &str) -> Option<u16> {
    // "HTTP/1.1 200 OK"
    headers
        .lines()
        .next()?
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()
}

async fn connect_via_proxy(proxy: &Proxy, target: &Target) -> Result<Box<dyn Stream>, String> {
    let proxy_addr = format!("{}:{}", proxy.ip, proxy.port);
    match proxy.proxy_type.as_str() {
        "socks5" => {
            let stream = tokio_socks::tcp::Socks5Stream::connect(
                proxy_addr.as_str(),
                (target.host.as_str(), target.port),
            )
            .await
            .map_err(|e| e.to_string())?;
            Ok(Box::new(stream))
        }
        "socks4" => {
            // SOCKS4 carries an IPv4 target only; resolve first.
            let target_ip = resolve_ipv4(&target.host, target.port).await?;
            let stream = tokio_socks::tcp::Socks4Stream::connect(proxy_addr.as_str(), target_ip)
                .await
                .map_err(|e| e.to_string())?;
            Ok(Box::new(stream))
        }
        _ => {
            // http / https proxy: CONNECT tunnel.
            let mut stream = TcpStream::connect(&proxy_addr)
                .await
                .map_err(|e| e.to_string())?;
            let authority = format!("{}:{}", target.host, target.port);
            let request = format!(
                "CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\nProxy-Connection: close\r\n\r\n"
            );
            stream
                .write_all(request.as_bytes())
                .await
                .map_err(|e| e.to_string())?;
            let headers = read_until_headers(&mut stream).await?;
            if status_code(&headers) != Some(200) {
                return Err(format!(
                    "CONNECT failed: {}",
                    headers.lines().next().unwrap_or("")
                ));
            }
            Ok(Box::new(stream))
        }
    }
}

async fn resolve_ipv4(host: &str, port: u16) -> Result<std::net::SocketAddr, String> {
    if let Ok(ip) = host.parse::<std::net::Ipv4Addr>() {
        return Ok(std::net::SocketAddr::from((ip, port)));
    }
    let mut addrs = tokio::net::lookup_host((host, port))
        .await
        .map_err(|e| e.to_string())?;
    addrs
        .find(|a| a.is_ipv4())
        .ok_or_else(|| format!("no IPv4 address for {host}"))
}

async fn maybe_tls(stream: Box<dyn Stream>, target: &Target) -> Result<Box<dyn Stream>, String> {
    if target.scheme != "https" {
        return Ok(stream);
    }
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    #[allow(deprecated)]
    let config = rustls::ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
    let server_name =
        rustls::pki_types::ServerName::try_from(target.host.clone()).map_err(|e| e.to_string())?;
    let tls = connector
        .connect(server_name, stream)
        .await
        .map_err(|e| e.to_string())?;
    Ok(Box::new(tls))
}

/// Test a single proxy; returns the enriched record when alive.
pub async fn check_proxy(proxy: &Proxy, test_url: &str, timeout_ms: i64) -> Option<Proxy> {
    let target = parse_target(test_url)?;
    let started = Instant::now();
    let timeout = Duration::from_millis(timeout_ms.max(1) as u64);
    let work = async {
        let stream = connect_via_proxy(proxy, &target).await?;
        let mut stream = maybe_tls(stream, &target).await?;
        let host_header = if (target.scheme == "http" && target.port == 80)
            || (target.scheme == "https" && target.port == 443)
        {
            target.host.clone()
        } else {
            format!("{}:{}", target.host, target.port)
        };
        let request = format!(
            "GET {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: proxy-list-checker/2.0\r\nAccept: */*\r\nConnection: close\r\n\r\n",
            target.path, host_header
        );
        stream
            .write_all(request.as_bytes())
            .await
            .map_err(|e| e.to_string())?;
        // Read the full response (Connection: close), like axios resolving
        // after the body. Cap the read so a hostile proxy cannot stream
        // forever inside the timeout.
        let mut buf = Vec::new();
        let mut chunk = [0u8; 8192];
        loop {
            let n = stream.read(&mut chunk).await.map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&chunk[..n]);
            if buf.len() > 1024 * 1024 {
                break;
            }
        }
        let text = String::from_utf8_lossy(&buf);
        if status_code(&text) == Some(200) {
            Ok::<(), String>(())
        } else {
            Err(format!("status {:?}", status_code(&text)))
        }
    };
    match tokio::time::timeout(timeout, work).await {
        Ok(Ok(())) => {
            let mut enriched = proxy.clone();
            enriched.last_checked = Some(crate::now_iso());
            enriched.response_time_ms = Some(started.elapsed().as_millis() as i64);
            Some(enriched)
        }
        _ => None,
    }
}

/// Validate concurrently; returns only working proxies, candidate order kept.
pub async fn validate_all(
    proxies: Vec<Proxy>,
    config: &ValidationSettings,
    logger: &Arc<Logger>,
) -> Vec<Proxy> {
    let candidates: Vec<Proxy> = if config.max_proxies > 0 {
        proxies
            .into_iter()
            .take(config.max_proxies as usize)
            .collect()
    } else {
        proxies
    };
    let total = candidates.len();
    let semaphore = Arc::new(Semaphore::new(config.concurrency.max(1) as usize));
    let done = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let alive = Arc::new(std::sync::atomic::AtomicUsize::new(0));

    let mut join_set = tokio::task::JoinSet::new();
    for (idx, proxy) in candidates.into_iter().enumerate() {
        let semaphore = semaphore.clone();
        let done = done.clone();
        let alive = alive.clone();
        let logger = logger.clone();
        let test_url = config.test_url.clone();
        let timeout_ms = config.timeout_ms;
        join_set.spawn(async move {
            let _permit = semaphore.acquire().await.ok();
            let result = check_proxy(&proxy, &test_url, timeout_ms).await;
            let checked = done.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
            if result.is_some() {
                alive.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
            if checked.is_multiple_of(1000) {
                logger.info(
                    "validation progress",
                    serde_json::json!({
                        "checked": checked,
                        "total": total,
                        "alive": alive.load(std::sync::atomic::Ordering::SeqCst),
                    }),
                );
            }
            (idx, result)
        });
    }

    let mut results: Vec<(usize, Option<Proxy>)> = Vec::new();
    while let Some(joined) = join_set.join_next().await {
        if let Ok(pair) = joined {
            results.push(pair);
        }
    }
    results.sort_by_key(|(idx, _)| *idx);
    results.into_iter().filter_map(|(_, p)| p).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_targets() {
        let t = parse_target("http://httpbin.org/ip").unwrap();
        assert_eq!(t.host, "httpbin.org");
        assert_eq!(t.port, 80);
        assert_eq!(t.path, "/ip");
        let t = parse_target("https://example.com:8443/a?b=1").unwrap();
        assert_eq!(t.port, 8443);
        assert_eq!(t.path, "/a?b=1");
        assert!(parse_target("ftp://example.com").is_none());
    }

    #[test]
    fn status_codes() {
        assert_eq!(status_code("HTTP/1.1 200 OK\r\n\r\n"), Some(200));
        assert_eq!(status_code("garbage"), None);
    }

    fn test_proxy(proxy_type: &str, port: u16) -> Proxy {
        Proxy {
            ip: "127.0.0.1".into(),
            port,
            proxy_type: proxy_type.into(),
            country: None,
            anonymity: None,
            source: "test".into(),
            last_checked: None,
            response_time_ms: None,
        }
    }

    #[tokio::test]
    async fn check_proxy_via_http_connect() {
        // Mock CONNECT proxy: 200 to CONNECT, then 200 to the GET.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 4096];
            let _ = sock.read(&mut buf).await.unwrap();
            sock.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                .await
                .unwrap();
            let n = sock.read(&mut buf).await.unwrap();
            assert!(String::from_utf8_lossy(&buf[..n]).starts_with("GET /ip "));
            sock.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}")
                .await
                .unwrap();
        });
        let result = check_proxy(&test_proxy("http", port), "http://httpbin.org/ip", 5000).await;
        let enriched = result.expect("proxy should be alive");
        assert!(enriched.last_checked.is_some());
        assert!(enriched.response_time_ms.is_some());
    }

    #[tokio::test]
    async fn check_proxy_via_socks5() {
        // Mock SOCKS5 proxy: greeting, connect request, then HTTP 200.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 512];
            let n = sock.read(&mut buf).await.unwrap();
            assert_eq!(buf[0], 5);
            let _ = n;
            sock.write_all(&[5, 0]).await.unwrap();
            let n = sock.read(&mut buf).await.unwrap();
            assert_eq!(&buf[..3], &[5, 1, 0]);
            let _ = n;
            // success, bound addr 0.0.0.0:0
            sock.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0])
                .await
                .unwrap();
            let n = sock.read(&mut buf).await.unwrap();
            assert!(String::from_utf8_lossy(&buf[..n]).starts_with("GET /ip "));
            sock.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}")
                .await
                .unwrap();
        });
        let result = check_proxy(&test_proxy("socks5", port), "http://httpbin.org/ip", 5000).await;
        assert!(result.is_some());
    }

    #[tokio::test]
    async fn check_proxy_dead() {
        // Nothing listening on this port (bind then drop).
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let result = check_proxy(&test_proxy("http", port), "http://httpbin.org/ip", 2000).await;
        assert!(result.is_none());
    }
}
