//! Output formatting: txt (backward compatible), json, csv, plus filtered
//! per-country / per-anonymity files and a stats summary
//! (port of core/formatter.js).

use crate::config::Settings;
use crate::model::Proxy;
use indexmap::IndexMap;
use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};

pub const CSV_HEADER: &str = "ip,port,type,country,anonymity,source,last_checked,response_time_ms";

pub fn group_by_type(proxies: &[Proxy]) -> IndexMap<String, Vec<&Proxy>> {
    let mut groups: IndexMap<String, Vec<&Proxy>> = IndexMap::new();
    groups.insert("http".into(), Vec::new());
    groups.insert("socks4".into(), Vec::new());
    groups.insert("socks5".into(), Vec::new());
    for p in proxies {
        // https proxies fold into http.txt for backward compatibility.
        let bucket = if p.proxy_type == "https" {
            "http"
        } else {
            p.proxy_type.as_str()
        };
        groups.entry(bucket.to_string()).or_default().push(p);
    }
    groups
}

pub fn csv_cell(value: Option<&str>) -> String {
    let Some(s) = value else { return String::new() };
    if s.contains([',', '"', '\n']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

fn write_file(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut f = std::fs::File::create(path).map_err(|e| e.to_string())?;
    f.write_all(content.as_bytes()).map_err(|e| e.to_string())
}

fn txt_content(proxies: &[&Proxy]) -> String {
    let mut out = String::with_capacity(proxies.len() * 20);
    for p in proxies {
        out.push_str(&format!("{}:{}\n", p.ip, p.port));
    }
    out
}

fn csv_content(proxies: &[&Proxy]) -> String {
    let mut out = String::with_capacity(proxies.len() * 60);
    out.push_str(CSV_HEADER);
    out.push('\n');
    for p in proxies {
        let port = p.port.to_string();
        let response = p.response_time_ms.map(|v| v.to_string());
        let cells = [
            csv_cell(Some(&p.ip)),
            csv_cell(Some(&port)),
            csv_cell(Some(&p.proxy_type)),
            csv_cell(p.country.as_deref()),
            csv_cell(p.anonymity.as_deref()),
            csv_cell(Some(&p.source)),
            csv_cell(p.last_checked.as_deref()),
            csv_cell(response.as_deref()),
        ];
        out.push_str(&cells.join(","));
        out.push('\n');
    }
    out
}

fn write_set(
    dir: &Path,
    name: &str,
    list: &[&Proxy],
    format: &str,
    settings: &Settings,
    now: &str,
) -> Result<PathBuf, String> {
    let file = dir.join(format!("{name}.{format}"));
    match format {
        "txt" => write_file(&file, &txt_content(list))?,
        "csv" => write_file(&file, &csv_content(list))?,
        _ => {
            let payload = serde_json::json!({
                "proxies": list,
                "metadata": {
                    "type": name,
                    "total": list.len(),
                    "last_updated": now,
                    "validated": settings.validation.enabled,
                }
            });
            let text = if settings.output.pretty_json {
                serde_json::to_string_pretty(&payload)
            } else {
                serde_json::to_string(&payload)
            }
            .map_err(|e| e.to_string())?;
            write_file(&file, &text)?;
        }
    }
    Ok(file)
}

/// Write all output artifacts. Root surface (legacy txt) and outputDir
/// surface (json/csv + filtered views + stats.json) never overlap.
pub fn write_outputs(
    proxies: &[Proxy],
    settings: &Settings,
    stats: &serde_json::Value,
    root_dir: Option<&Path>,
) -> Result<Vec<PathBuf>, String> {
    let repo_root = root_dir
        .map(|p| p.to_path_buf())
        .unwrap_or_else(crate::paths::repo_root);
    let output_dir = Path::new(&settings.output_dir);
    let out_dir = if output_dir.is_absolute() {
        output_dir.to_path_buf()
    } else {
        repo_root.join(output_dir)
    };
    let compat_dir = if output_dir.is_absolute() {
        out_dir
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| out_dir.clone())
    } else {
        repo_root.clone()
    };

    let root_formats: BTreeSet<&str> = if settings.publish_to_root {
        settings
            .output
            .root_formats
            .iter()
            .map(|s| s.as_str())
            .collect()
    } else {
        BTreeSet::new()
    };
    let dir_formats: BTreeSet<&str> = settings
        .output
        .formats
        .iter()
        .map(|s| s.as_str())
        .filter(|f| !(root_formats.contains(f) && compat_dir != out_dir))
        .collect();

    let mut written = Vec::new();
    let now = crate::now_iso();

    let groups = group_by_type(proxies);
    let mut sets: IndexMap<String, Vec<&Proxy>> = IndexMap::new();
    sets.insert("all".into(), proxies.iter().collect());
    for (name, list) in &groups {
        sets.insert(name.clone(), list.clone());
    }

    for (name, list) in &sets {
        for format in ["txt", "json", "csv"] {
            if dir_formats.contains(format) {
                written.push(write_set(&out_dir, name, list, format, settings, &now)?);
            }
        }
    }

    if settings.output.by_country {
        let mut by_country: IndexMap<String, Vec<&Proxy>> = IndexMap::new();
        for p in proxies {
            let Some(country) = &p.country else { continue };
            let key = format!(
                "{}-{}",
                country.to_lowercase(),
                if p.proxy_type == "https" {
                    "http"
                } else {
                    p.proxy_type.as_str()
                }
            );
            by_country.entry(key).or_default().push(p);
        }
        let mut entries: Vec<(String, Vec<&Proxy>)> = by_country.into_iter().collect();
        // Stable sort by length desc, like JS Array.prototype.sort.
        entries.sort_by_key(|a| std::cmp::Reverse(a.1.len()));
        entries.truncate(settings.output.max_country_files.max(0) as usize);
        for (key, list) in &entries {
            let file = out_dir.join("by-country").join(format!("{key}.txt"));
            write_file(&file, &txt_content(list))?;
            written.push(file);
        }
    }

    if settings.output.by_anonymity {
        for level in ["elite", "anonymous", "transparent"] {
            let list: Vec<&Proxy> = proxies
                .iter()
                .filter(|p| p.anonymity.as_deref() == Some(level))
                .collect();
            if list.is_empty() {
                continue;
            }
            let file = out_dir.join("by-anonymity").join(format!("{level}.txt"));
            write_file(&file, &txt_content(&list))?;
            written.push(file);
        }
    }

    let stats_file = out_dir.join("stats.json");
    write_file(
        &stats_file,
        &serde_json::to_string_pretty(stats).map_err(|e| e.to_string())?,
    )?;
    written.push(stats_file);

    for (name, list) in &sets {
        for format in ["txt", "json", "csv"] {
            if root_formats.contains(format) {
                written.push(write_set(&compat_dir, name, list, format, settings, &now)?);
            }
        }
    }

    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{OutputSettings, ValidationSettings};

    fn mk(proxy_type: &str) -> Proxy {
        Proxy {
            ip: "1.2.3.4".into(),
            port: 8080,
            proxy_type: proxy_type.into(),
            country: Some("US".into()),
            anonymity: Some("elite".into()),
            source: "test".into(),
            last_checked: Some("2026-07-31T00:00:00.000Z".into()),
            response_time_ms: Some(120),
        }
    }

    fn settings(formats: Vec<&str>, root_formats: Vec<&str>, by_country: bool) -> Settings {
        Settings {
            output_dir: "output".into(),
            publish_to_root: true,
            fetch: Default::default(),
            validation: ValidationSettings {
                enabled: true,
                ..Default::default()
            },
            output: OutputSettings {
                formats: formats.iter().map(|s| s.to_string()).collect(),
                root_formats: root_formats.iter().map(|s| s.to_string()).collect(),
                pretty_json: false,
                by_country,
                by_anonymity: by_country,
                max_country_files: 5,
            },
        }
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "proxy-out-{tag}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn group_folds_https() {
        let proxies = vec![mk("https"), {
            let mut p = mk("socks5");
            p.port = 1080;
            p
        }];
        let groups = group_by_type(&proxies);
        assert_eq!(groups["http"].len(), 1);
        assert_eq!(groups["socks5"].len(), 1);
        assert_eq!(groups["socks4"].len(), 0);
    }

    #[test]
    fn csv_cells() {
        assert_eq!(csv_cell(Some("a,b")), "\"a,b\"");
        assert_eq!(csv_cell(Some("say \"hi\"")), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_cell(None), "");
        assert_eq!(csv_cell(Some("5")), "5");
    }

    #[test]
    fn line_generators() {
        let p = mk("http");
        assert_eq!(txt_content(&[&p]), "1.2.3.4:8080\n");
        let csv = csv_content(&[&p]);
        let mut lines = csv.lines();
        assert!(lines.next().unwrap().starts_with("ip,port,type"));
        assert!(lines
            .next()
            .unwrap()
            .contains("1.2.3.4,8080,http,US,elite,test"));
    }

    #[test]
    fn write_outputs_layout() {
        let dir = temp_dir("layout");
        let s = settings(vec!["json", "csv"], vec!["txt"], true);
        let proxies = vec![mk("http"), {
            let mut p = mk("socks5");
            p.ip = "5.6.7.8".into();
            p.port = 1080;
            p.country = Some("DE".into());
            p
        }];
        write_outputs(
            &proxies,
            &s,
            &serde_json::json!({ "working_total": 2 }),
            Some(&dir),
        )
        .unwrap();

        assert!(!dir.join("output/all.txt").exists());
        assert!(std::fs::read_to_string(dir.join("output/all.json"))
            .unwrap()
            .contains("1.2.3.4"));
        assert!(dir.join("output/socks5.csv").exists());
        assert!(dir.join("output/by-country/us-http.txt").exists());
        assert!(dir.join("output/by-anonymity/elite.txt").exists());
        assert_eq!(
            std::fs::read_to_string(dir.join("all.txt")).unwrap(),
            "1.2.3.4:8080\n5.6.7.8:1080\n"
        );
        assert!(dir.join("http.txt").exists());
        assert!(!dir.join("output/http.txt").exists());

        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("output/all.json")).unwrap())
                .unwrap();
        assert_eq!(json["metadata"]["total"], 2);
        assert_eq!(json["proxies"][0]["ip"], "1.2.3.4");
        let stats: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("output/stats.json")).unwrap())
                .unwrap();
        assert_eq!(stats["working_total"], 2);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn write_outputs_no_duplicate_format() {
        let dir = temp_dir("dup");
        let s = settings(vec!["txt", "json"], vec!["txt"], false);
        write_outputs(&[mk("http")], &s, &serde_json::json!({}), Some(&dir)).unwrap();
        assert!(dir.join("all.txt").exists());
        assert!(!dir.join("output/all.txt").exists());
        assert_eq!(
            std::fs::read_to_string(dir.join("all.txt")).unwrap(),
            "1.2.3.4:8080\n"
        );
        assert!(!dir.join("all.json").exists());
        assert!(dir.join("output/all.json").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn write_outputs_root_compat() {
        let dir = temp_dir("compat");
        let s = settings(vec!["json"], vec!["txt"], false);
        write_outputs(&[mk("http")], &s, &serde_json::json!({}), Some(&dir)).unwrap();
        for name in ["all", "http", "socks4", "socks5"] {
            assert!(dir.join(format!("{name}.txt")).exists(), "{name}");
            assert!(!dir.join(format!("output/{name}.txt")).exists(), "{name}");
        }
        assert_eq!(
            std::fs::read_to_string(dir.join("http.txt")).unwrap(),
            "1.2.3.4:8080\n"
        );
        assert_eq!(std::fs::read_to_string(dir.join("socks4.txt")).unwrap(), "");
        std::fs::remove_dir_all(&dir).ok();
    }
}
