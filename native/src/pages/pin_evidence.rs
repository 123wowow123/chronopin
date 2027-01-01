use super::*;

pub(super) fn timestamp(r: &Value) -> Option<DateTime<Utc>> {
    let published = field(r, "publishedDate");
    if let Some(day) = published
        .get(..10)
        .and_then(|d| d.parse::<NaiveDate>().ok())
    {
        return Some(day.and_hms_opt(0, 0, 0)?.and_utc());
    }
    field(r, "utcCreatedDateTime").parse().ok()
}

pub(super) fn source_score(p: &Value) -> Option<f64> {
    Some(match field(p, "dateConfidence") {
        "confirmed" => 90.,
        "scheduled" => 75.,
        "estimated" => 50.,
        "delayed" | "cancelled" => 40.,
        "unknown" => 25.,
        _ => return None,
    })
}

pub(super) fn render(p: &Value, tz: Tz) -> String {
    let urls = editor::sources(p);
    let source = field(p, "sourceUrl");
    let references: HashMap<_, _> = items(p, "references")
        .iter()
        .map(|r| (field(r, "url"), r))
        .collect();
    let rows: Vec<_> = urls
        .iter()
        .map(|&url| {
            let item = references.get(url).copied();
            let stamp = item
                .and_then(timestamp)
                .or_else(|| (url == source).then(|| timestamp(p)).flatten());
            let score = if item.is_none() && url == source {
                source_score(p)
            } else {
                item.and_then(|r| r["confidence"].as_f64())
            };
            (url, item, stamp, score)
        })
        .collect();
    // Match the reference half-life used by pinConfidence. The overall
    // score itself comes from the server and includes its date caps.
    let newest = rows
        .iter()
        .filter(|r| r.3.is_some())
        .filter_map(|r| r.2)
        .max();
    let weight = |stamp: Option<DateTime<Utc>>| {
        let age = newest
            .zip(stamp)
            .map_or(0, |(end, start)| (end - start).num_seconds());
        0.5f64.powf(age as f64 / (180. * 86400.))
    };
    let total: f64 = rows
        .iter()
        .filter(|r| r.3.is_some())
        .map(|r| weight(r.2))
        .sum();
    let mut out = format!(
        r#"<section class="story-sources" aria-labelledby="references-heading"><h2 id="references-heading">References <span>{}</span>"#,
        rows.len()
    );
    if let Some(score) = p["confidenceScore"].as_u64() {
        let band = match score {
            0..=49 => "low",
            50..=74 => "medium",
            _ => "high",
        };
        let _ = write!(
            out,
            r#"<a href="/search?q=confidence%3A{band}" class="reference-score {band}">{score}% confidence</a>"#
        );
    }
    out.push_str("</h2>");
    if rows.is_empty() {
        out.push_str("<p>No references yet.</p></section>");
        return out;
    }
    out.push_str(r#"<p>Each reference is weighted by how recently it was published or added. Its weight halves for every 180 days before the newest reference.</p><ol>"#);
    for (index, (url, item, stamp, score)) in rows.iter().copied().enumerate() {
        let n = index + 1;
        let data = item.unwrap_or(&Value::Null);
        let title = field(data, "title");
        let page = Url::parse(url).ok();
        let host = page
            .as_ref()
            .and_then(Url::host_str)
            .unwrap_or_default()
            .trim_start_matches("www.");
        let text = if title.is_empty() {
            url.split_once("://")
                .map_or(url, |x| x.1)
                .trim_start_matches("www.")
                .trim_end_matches('/')
        } else {
            title
        };
        let number = score.map_or_else(|| "—".to_owned(), |s| format!("{s:.0}%"));
        let band = match score {
            Some(s) if s >= 75. => "high",
            Some(s) if s >= 50. => "medium",
            Some(_) => "low",
            None => "unscored",
        };
        let _ = write!(
            out,
            r#"<li id="ref-{n}"><span>[{n}]</span><span class="reference-score {band}">{number}</span><div><a href="{}" target="_blank" rel="noopener nofollow noreferrer" title="{}"><span>{}</span> ↗</a><small>{}"#,
            esc(url),
            esc(text),
            esc(text),
            esc(host)
        );
        if let Some(date) = stamp {
            let published = !field(data, "publishedDate").is_empty();
            let label = if published {
                "Published"
            } else if url == source {
                "Posted"
            } else {
                "Added"
            };
            let zone = if published { chrono_tz::UTC } else { tz };
            let _ = write!(
                out,
                " · {label} {}",
                date.with_timezone(&zone).format("%b %-d, %Y")
            );
        }
        if score.is_some() && total > 0. {
            let _ = write!(out, " · {:.0}% of score", 100. * weight(stamp) / total);
        }
        out.push_str("</small>");
        let reason = if url == source && !field(p, "dateConfidenceReasoning").is_empty() {
            field(p, "dateConfidenceReasoning")
        } else {
            field(data, "reasoning")
        };
        if !reason.is_empty() {
            let _ = write!(
                out,
                r#"<div class="ref-note" dir="auto">{}</div>"#,
                editor::display(reason, &urls)
            );
        }
        out.push_str("</div></li>");
    }
    out.push_str("</ol>");
    if rows.len() > 5 {
        let _ = write!(
            out,
            r#"<button type="button" hidden data-reference-more aria-expanded="false">Show {} more references</button>"#,
            rows.len() - 5
        );
    }
    out.push_str("</section>");
    out
}

pub(super) fn correction(pin: i32, viewer: i32) -> String {
    let mut out = String::from(
        r#"<section class="pin-correction" id="suggest" aria-labelledby="suggest-heading"><h2 id="suggest-heading"><span aria-hidden="true">✦</span> Suggest a correction</h2><p>Is a date, detail or photo wrong? Describe the change and include a supporting link if you have one. We’ll check your suggestion against the sources.</p>"#,
    );
    if viewer > 0 {
        let _ = write!(
            out,
            r#"<details hidden><summary>Suggest a correction</summary><form method="post" data-correction="{pin}"><label for="correction-text">Your suggestion</label><textarea id="correction-text" name="feedback" rows="4" maxlength="2000" required></textarea><div><button type="submit">Send suggestion</button><button type="reset">Cancel</button></div></form></details><div role="status"></div><div data-feedback></div>"#
        );
    } else {
        let _ = write!(
            out,
            r#"<p><a href="/login?redirect=%2Fpin%2F{pin}%23suggest">Log in</a> to suggest a correction</p>"#
        );
    }
    out.push_str("</section>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sources_keep_citation_targets_and_public_fields_safe() {
        let p = json!({"sourceUrl":"https://example.org/root","dateConfidence":"confirmed","confidenceScore":84,
            "references":[{"url":"https://example.org/new","title":"<img onerror=alert(1)>","confidence":80,"publishedDate":"2026-12-13"},
            {"url":"https://example.org/root","title":"Source title","confidence":71,"reasoning":"<script>unsafe</script>"},
            {"url":"javascript:bad"}]});
        let html = render(&p, chrono_tz::UTC);
        assert_eq!(html.matches("<li id=").count(), 2);
        assert!(html.find("Source title").unwrap() < html.find("&lt;img").unwrap());
        assert!(
            html.contains("71%")
                && html.contains("84% confidence")
                && html.contains("Published Dec 13, 2026")
        );
        assert!(!html.contains("<script>") && !html.contains("javascript:"));
        assert!(!correction(14, 0).contains("textarea"));
        assert!(correction(14, 4).contains(r#"data-correction="14""#));
    }
}
