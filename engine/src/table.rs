//! HTML table extraction helpers (port of utils/table.js / cheerio).

use crate::fields::sanitize;
use scraper::{Html, Selector};

pub struct Table {
    pub header: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

/// Extract a table's header labels and row cells.
pub fn extract_table(html: &str, selector: &str) -> Table {
    let document = Html::parse_document(html);
    let Ok(table_sel) = Selector::parse(selector) else {
        return Table {
            header: Vec::new(),
            rows: Vec::new(),
        };
    };
    let Some(table) = document.select(&table_sel).next() else {
        return Table {
            header: Vec::new(),
            rows: Vec::new(),
        };
    };

    let header_sel = Selector::parse("thead th, thead td").unwrap();
    let header: Vec<String> = table
        .select(&header_sel)
        .map(|e| sanitize(Some(&e.text().collect::<String>())))
        .collect();

    let tbody_sel = Selector::parse("tbody tr").unwrap();
    let tr_sel = Selector::parse("tr").unwrap();
    let cell_sel = Selector::parse("td, th").unwrap();
    let tbody_rows: Vec<_> = table.select(&tbody_sel).collect();
    let row_elements: Vec<_> = if tbody_rows.is_empty() {
        table.select(&tr_sel).collect()
    } else {
        tbody_rows
    };
    let rows: Vec<Vec<String>> = row_elements
        .iter()
        .map(|tr| {
            tr.select(&cell_sel)
                .map(|td| sanitize(Some(&td.text().collect::<String>())))
                .collect::<Vec<_>>()
        })
        .filter(|cells| cells.len() > 1)
        .collect();

    Table { header, rows }
}

/// Index of the first header matching any candidate substring, or -1.
pub fn header_index(header: &[String], candidates: &[&str]) -> i64 {
    for (i, h) in header.iter().enumerate() {
        let label = h.to_lowercase();
        if candidates.iter().any(|c| label.contains(c)) {
            return i as i64;
        }
    }
    -1
}

pub fn cell(cells: &[String], idx: i64) -> Option<&str> {
    if idx < 0 {
        None
    } else {
        cells.get(idx as usize).map(|s| s.as_str())
    }
}
