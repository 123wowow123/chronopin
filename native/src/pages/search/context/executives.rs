use super::*;

// Format money on the server for readers without JS. The client uses
// Intl.NumberFormat for the reader's locale when available.
fn pay(amount: Option<i64>, currency: &str) -> String {
    let Some(n) = amount else { return "–".into() };
    let symbol = if currency == "USD" {
        "$".to_string()
    } else {
        format!("{currency} ")
    };
    let (factor, suffix) = match n.unsigned_abs() {
        1_000_000_000..=u64::MAX => (1e9, "B"),
        1_000_000..=999_999_999 => (1e6, "M"),
        1_000..=999_999 => (1e3, "K"),
        _ => (1.0, ""),
    };
    let raw = format!("{:.2}", n as f64 / factor);
    let value = raw.trim_end_matches('0').trim_end_matches('.');
    format!(
        r#"<span data-pay="{n}" data-currency="{currency}" title="{currency} {n}">{symbol}{value}{suffix}</span>"#
    )
}

fn row(html: &mut String, e: &Value) {
    let name = esc(field(e, "name"));
    let role = esc(field(e, "title"));
    let code = field(e, "currency").to_ascii_uppercase();
    let currency = if code.len() == 3 && code.bytes().all(|c| c.is_ascii_uppercase()) {
        &code
    } else {
        "USD"
    };
    let salary = e["salary"].as_i64();
    let total = e["totalCompensation"].as_i64();
    let year = e["fiscalYear"].as_i64();
    let _ = write!(html, r#"<li><strong>{name}</strong><span>{role}</span>"#);
    if salary.is_some() || total.is_some() {
        let _ = write!(
            html,
            r#"<dl><div><dt>Base salary</dt><dd>{}</dd></div><div><dt>Total pay</dt><dd>{}</dd>"#,
            pay(salary, currency),
            pay(total, currency)
        );
        if e["estimated"] == true && total.is_some() {
            let note = field(e, "estimateNote");
            if note.is_empty() {
                html.push_str("<small>Estimate</small>");
            } else {
                let _ = write!(
                    html,
                    "<details><summary>Estimate ⓘ</summary>{}</details>",
                    esc(note)
                );
            }
        }
        html.push_str("</div>");
        if e["estimated"] != true
            && let (Some(end), Some(total)) = (year, total)
        {
            let past: BTreeMap<_, _> = items(e, "payHistory")
                .iter()
                .filter_map(|entry| {
                    let year = entry["year"].as_i64()?;
                    (year < end).then_some((
                        year,
                        (entry["total"].as_i64()?, entry["stockAwards"].as_i64()),
                    ))
                })
                .collect();
            if let Some((start, _)) = past.first_key_value()
                && let Some(sum) = past
                    .values()
                    .try_fold(total, |acc, (n, _)| acc.checked_add(*n))
            {
                let _ = write!(
                    html,
                    r#"<div class="pay-history"><dt>{start}–{end} total</dt><dd>{}</dd></div>"#,
                    pay(Some(sum), currency)
                );
            }
            if e["stockAwards"] == 0
                && let Some((year, (_, amount))) = past
                    .iter()
                    .rev()
                    .find(|(_, (_, v))| v.is_some_and(|v| v > 0))
            {
                let _ = write!(
                    html,
                    r#"<div class="pay-history"><dt>Last stock grant · {year}</dt><dd>{}</dd></div>"#,
                    pay(*amount, currency)
                );
            }
        }
        html.push_str("</dl>");
    } else {
        html.push_str("<small>Not disclosed</small>");
    }
    let mut parts = String::new();
    for (key, label) in [
        ("bonus", "Bonus"),
        ("stockAwards", "Stock awards"),
        ("optionAwards", "Option awards"),
        ("incentivePay", "Incentive pay"),
        ("pensionChange", "Pension change"),
        ("otherCompensation", "Other pay"),
    ] {
        if let Some(amount) = e[key].as_i64().filter(|n| *n > 0) {
            let _ = write!(
                parts,
                "<dt>{label}</dt><dd>{}</dd>",
                pay(Some(amount), currency)
            );
        }
    }
    if !parts.is_empty() {
        html.push_str("<details><summary>Pay breakdown</summary><dl>");
        if salary.is_some_and(|n| n > 0) {
            let _ = write!(
                html,
                "<dt>Base salary</dt><dd>{}</dd>",
                pay(salary, currency)
            );
        }
        let _ = write!(html, "{parts}</dl></details>");
    }
    html.push_str("<small>");
    if let Some(y) = year {
        let _ = write!(html, "FY {y}");
    }
    let url = field(e, "sourceUrl");
    if safe_url(url) {
        if year.is_some() {
            html.push_str(" · ");
        }
        let _ = write!(
            html,
            r#"<a href="{}" target="_blank" rel="noreferrer">Source</a>"#,
            esc(url)
        );
    }
    html.push_str("</small></li>");
}

pub(super) fn panel(html: &mut String, executives: &[Value]) {
    if executives.is_empty() {
        return;
    }
    html.push_str(r#"<section class="company-panel company-pay"><details class="company-about"><summary>Executives</summary>Reported pay includes salary, bonuses and awards for each fiscal year. Estimated totals are marked.</details><ul>"#);
    for executive in executives {
        row(html, executive);
    }
    html.push_str("</ul></section>");
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distinguishes_zero_pay_from_missing_and_estimated() {
        let mut html = String::new();
        panel(
            &mut html,
            &[
                json!({"name":"<Ada>","salary":0,"totalCompensation":100,"bonus":100,"sourceUrl":"javascript:bad","fiscalYear":2026,"stockAwards":0,"payHistory":[{"year":2025,"total":300,"stockAwards":140}]}),
                json!({"name":"B","salary":null}),
                json!({"name":"C","estimated":true,"estimateNote":"<estimate>","totalCompensation":150,"fiscalYear":2024,"payHistory":[{"year":2023,"total":30}]}),
            ],
        );
        assert!(html.contains("$0") && html.contains("Not disclosed"));
        assert!(
            html.contains("2025–2026 total")
                && html.contains("$400")
                && html.contains("Last stock grant · 2025")
        );
        assert!(
            html.contains("Pay breakdown")
                && html.contains("Estimate")
                && !html.contains("2023–2024")
        );
        assert!(
            !html.contains("<Ada>")
                && !html.contains("javascript:")
                && !html.contains("<estimate>")
        );
    }
}
