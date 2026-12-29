use super::*;
use chrono::{Datelike, NaiveDate};
use regex::Regex;
fn dollars(x: &str) -> Option<u64> {
    x.trim_start_matches('$').replace(',', "").parse().ok()
}
pub(crate) fn trades(s: &str) -> Result<Vec<Value>> {
    let row = Regex::new(
        r"^(.*?)\s+(P|S \(partial\)|S|E)\s+(\d\d/\d\d/\d{4})\s+(\d\d/\d\d/\d{4})\s+(?:Over\s+)?\$([\d,]+)(?:\s*(-)\s*(?:\$?([\d,]+))?)?",
    )?;
    let meta = Regex::new(
        r"^\s*(F\s+S\s*:|S\s+O\s*:|D\s+:|L\s*:|C\s*:|ID\s+Owner\s+Asset|Type\s+Date|\*|Filing ID #|Clerk of the House|T\s*$|Cap\.)",
    )?;
    let header = Regex::new(r"^\s*(ID\s+Owner\s+Asset|Type\s+Date|Gains\s*>|\$200\?|\f)")?;
    let last = Regex::new(r"(?:^|\s+)\$([\d,]+)\s*$")?;
    let own = Regex::new(r"^(SP|DC|JT)\s+(.*)$")?;
    let ticker = Regex::new(
        r"\(([A-Z][A-Z0-9.\-]{0,9})\)|(?:NYSEARCA|NASDAQ|NYSE|BATS|NYSEAMERICAN):\s*([A-Z][A-Z0-9.\-]{0,9})\s*$",
    )?;
    let kind = Regex::new(r"\[([A-Z]{2})\]")?;
    let mut pending = false;
    let mut done = false;
    let mut rows: Vec<Value> = vec![];
    for line in s.lines() {
        if let Some(m) = row.captures(line) {
            let mut asset = m.get(1).unwrap().as_str().trim();
            let mut owner = "self";
            if let Some(v) = own.captures(asset) {
                owner = match &v[1] {
                    "SP" => "spouse",
                    "JT" => "joint",
                    _ => "dependent",
                };
                asset = v.get(2).unwrap().as_str();
            }
            let code = match &m[2] {
                "P" => "purchase",
                "S" => "sale",
                "E" => "exchange",
                _ => "partial",
            };
            let date = NaiveDate::parse_from_str(&m[3], "%m/%d/%Y")?;
            let notified = NaiveDate::parse_from_str(&m[4], "%m/%d/%Y")?;
            let tx = if date > notified {
                date.with_year(date.year() - 1)
                    .filter(|d| *d <= notified)
                    .unwrap_or(date)
            } else {
                date
            };
            let upper = m.get(7).and_then(|x| dollars(x.as_str()));
            pending = m.get(6).is_some() && upper.is_none();
            done = false;
            rows.push(json!({"owner":owner,"asset":asset,"txType":code,"txDate":tx,"notifiedDate":notified,"amountLow":dollars(&m[5]),"amountHigh":upper}));
            continue;
        }
        let Some(current) = rows.last_mut() else {
            continue;
        };
        if done {
            continue;
        }
        let mut tail = line.trim();
        if pending {
            if tail.is_empty() || header.is_match(line) {
                continue;
            }
            pending = false;
            if let Some(high) = last.captures(line) {
                current["amountHigh"] = json!(dollars(&high[1]));
                tail = line[..high.get(0).unwrap().start()].trim();
                if tail.is_empty() {
                    continue;
                }
            }
        }
        if meta.is_match(line) || tail.is_empty() {
            done = true;
            continue;
        }
        if tail.starts_with('$') && dollars(tail).is_some() {
            continue;
        }
        current["asset"] = json!(format!("{} {tail}", get(current, "asset")));
    }
    for item in &mut rows {
        let raw = get(item, "asset").to_owned();
        let cap = ticker.captures(&raw);
        item["ticker"] = json!(
            cap.as_ref()
                .and_then(|v| v.get(1).or_else(|| v.get(2)))
                .map(|c| c.as_str())
        );
        item["assetType"] = json!(kind.captures(&raw).map(|v| v[1].to_string()));
        item["asset"] = json!(
            kind.replace_all(raw.split("ID Owner Asset").next().unwrap_or(""), " ")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        );
    }
    Ok(rows)
}
#[test]
fn split_amount_and_date() {
    let rows=trades(" SP Example (XYZ) [ST]  S (partial) 12/26/2026 01/21/2026 $1,001 -\nID Owner Asset\nType Date\n   $15,000\nF S: New\n JT Example  P 02/03/2026 02/03/2026 Over $50,000,000\nNYSE: A.B\n").unwrap();
    assert_eq!(rows[0]["txDate"], "2025-12-26");
    assert_eq!(rows[0]["amountHigh"], 15000);
    assert_eq!(rows[0]["assetType"], "ST");
    assert_eq!(rows[0]["owner"], "spouse");
    assert_eq!(rows[1]["ticker"], "A.B");
    assert_eq!(rows[1]["amountLow"], 50000000);
}
