//! The change history is part of the initial page so direct #updates links
//! work even without JavaScript. Do not render rich text supplied in a change.
use super::*;
use chrono::Datelike;

pub(super) const SQL: &str = r#"(SELECT json_agg(entry ORDER BY entry."utcCreatedDateTime" DESC, entry.id DESC)
    FROM (
        SELECT u.id,u.kind,u.changes,u."references",u.note,u."utcCreatedDateTime",
               author."userName", related.id AS "relatedId", related.title AS "relatedTitle"
        FROM "PinUpdate" u
        LEFT JOIN "User" author ON author.id=u."userId" AND author."utcDeletedDateTime" IS NULL
          AND NOT EXISTS (SELECT FROM "UserBlock" b WHERE (b."blockerId",b."blockedId")
              IN (($2,author.id),(author.id,$2)))
        LEFT JOIN "Pin" related ON related.id=u."relatedPinId" AND related."utcDeletedDateTime" IS NULL
          AND NOT EXISTS (SELECT FROM "CompanyBlock" b WHERE b."userId"=$2 AND b."companyId"=related."companyId")
          AND NOT EXISTS (SELECT FROM "UserBlock" b WHERE (b."blockerId",b."blockedId")
              IN (($2,related."userId"),(related."userId",$2)))
        WHERE u."pinId"=$1 ORDER BY u."utcCreatedDateTime" DESC, u.id DESC LIMIT 50
    ) entry)"#;

static COPY: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../data/pin_updates.json")).expect("pin update labels")
});

pub(super) fn count(copy: &Value, key: &str, n: usize, lang: &str) -> String {
    let form = match lang {
        "ar" if n == 2 => "two",
        "ar" if (3..=10).contains(&n) => "few",
        "ar" if n >= 11 => "many",
        "ru" if n % 10 == 1 && n % 100 != 11 => "one",
        "ru" if (2..=4).contains(&(n % 10)) && !(12..=14).contains(&(n % 100)) => "few",
        "ru" => "many",
        _ if n == 1 => "one",
        _ => "other",
    };
    let text = &copy[key];
    esc(text
        .as_str()
        .or_else(|| text[form].as_str())
        .unwrap_or_default())
    .replace("{count}", &n.to_string())
}

fn instant(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|t| t.to_utc())
        .or_else(|| Some(s.parse::<NaiveDate>().ok()?.and_hms_opt(0, 0, 0)?.and_utc()))
}

fn stamp(t: DateTime<Utc>, tz: Tz) -> String {
    format!(
        r#"<time datetime="{}">{}</time>"#,
        t.to_rfc3339(),
        esc(&t
            .with_timezone(&tz)
            .format("%b %-d, %Y · %-I:%M %p %Z")
            .to_string())
    )
}

fn date(v: &Value, side: &str, tz: Tz) -> Option<String> {
    let instant = instant(field(v, side))?;
    if v["allDay"] == true {
        let mut day = instant.date_naive();
        if v["field"] == "end" {
            day = day.pred_opt()?;
        }
        Some(day.format("%b %-d, %Y").to_string())
    } else {
        Some(stamp(instant, tz))
    }
}

fn moved(v: &Value, copy: &Value) -> Option<String> {
    let from = instant(field(v, "before"))?.date_naive();
    let to = instant(field(v, "after"))?.date_naive();
    let days = (to - from).num_days().unsigned_abs();
    if days == 0 {
        return None;
    }
    let months = (to.year() * 12 + to.month() as i32 - from.year() * 12 - from.month() as i32)
        .unsigned_abs();
    let (quantity, unit) = if days < 14 {
        (days as f64, "day")
    } else if months < 2 {
        ((days as f64 / 7.).round(), "week")
    } else if months < 18 {
        (f64::from(months), "month")
    } else {
        ((f64::from(months) / 6.).round() / 2., "year")
    };
    let span = format!("{quantity} {unit}{}", if quantity == 1. { "" } else { "s" });
    let direction = if to > from { "later" } else { "earlier" };
    let label = esc(field(copy, direction)).replace("{span}", &span);
    Some(format!(
        r#" <small class="update-{direction}" data-unit="{unit}" data-quantity="{quantity}">{label}</small>"#
    ))
}

fn plain(input: &str) -> String {
    static TAG: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new("<[^>]*>").unwrap());
    html_escape::decode_html_entities(&TAG.replace_all(input, " "))
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

// Bound the comparison for unusually large revisions. Trim the unchanged
// prefix and suffix before aligning changed words, then show nearby context.
fn diff(before: &str, after: &str, short: bool) -> (String, usize, usize) {
    let old = before.split_whitespace().collect::<Vec<_>>();
    let new = after.split_whitespace().collect::<Vec<_>>();
    let prefix = old.iter().zip(&new).take_while(|(x, y)| x == y).count();
    let suffix = old[prefix..]
        .iter()
        .rev()
        .zip(new[prefix..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let a = &old[prefix..old.len() - suffix];
    let b = &new[prefix..new.len() - suffix];
    let left = if short { 0 } else { prefix.saturating_sub(10) };
    let right = if short { suffix } else { suffix.min(10) };
    let mut words = Vec::new();
    if left != 0 {
        words.push("…".into());
    }
    if prefix > left {
        words.push(esc(&old[left..prefix].join(" ")));
    }
    let (mut removed, mut added) = (0, 0);
    let cells = (a.len() + 1).saturating_mul(b.len() + 1);
    let width = b.len() + 1;
    let mut lengths = vec![0u16; if cells <= 250_000 { cells } else { 0 }];
    if !lengths.is_empty() {
        for i in (0..a.len()).rev() {
            for j in (0..b.len()).rev() {
                let k = i * width + j;
                lengths[k] = if a[i] == b[j] {
                    1 + lengths[k + width + 1]
                } else {
                    lengths[k + 1].max(lengths[k + width])
                };
            }
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        let k = i * width + j;
        if i < a.len() && j < b.len() && a[i] == b[j] {
            words.push(esc(a[i]));
            i += 1;
            j += 1;
        } else if i < a.len()
            && (j == b.len() || lengths.is_empty() || lengths[k + width] >= lengths[k + 1])
        {
            words.push(format!("<del>{}</del>", esc(a[i])));
            removed += 1;
            i += 1;
        } else {
            words.push(format!("<ins>{}</ins>", esc(b[j])));
            added += 1;
            j += 1;
        }
    }
    if right > 0 {
        words.push(esc(
            &old[old.len() - suffix..old.len() - suffix + right].join(" ")
        ));
    }
    if right < suffix {
        words.push("…".into());
    }
    (words.join(" "), added, removed)
}
fn change(v: &Value, copy: &Value, tz: Tz) -> String {
    let key = field(v, "field");
    let none = esc(field(copy, "none"));
    let label = esc(field(copy, key));
    if label.is_empty() {
        return String::new();
    }
    let value = |side: &str| {
        if matches!(key, "start" | "end") {
            return date(v, side, tz).unwrap_or_else(|| none.clone());
        }
        let text = if let Some(n) = v[side].as_f64() {
            n.to_string()
        } else {
            field(v, side).to_string()
        };
        if text.is_empty() {
            return none.clone();
        }
        if key == "price"
            && let Ok(n) = text.parse::<f64>()
            && n.is_finite()
        {
            return if n.fract() == 0. {
                format!("${n:.0}")
            } else {
                format!("${n:.2}")
            };
        }
        esc(&text)
    };
    let mut content = String::new();
    if matches!(key, "title" | "description" | "longFormSummary") {
        let before = plain(field(v, "before"));
        let after = plain(field(v, "after"));
        let rewritten = esc(field(copy, "rewritten"));
        if !before.is_empty() && !after.is_empty() {
            let (words, added, removed) = diff(&before, &after, key == "title");
            if key == "title" {
                content = format!(r#"<span lang="en">{words}</span>"#);
            } else {
                let totals = esc(field(copy, "words"))
                    .replace("{added}", &added.to_string())
                    .replace("{removed}", &removed.to_string());
                content = format!(
                    r#"<details><summary>{rewritten} <small>{totals}</small></summary><p lang="en">{words}</p></details>"#
                );
            }
        } else if key != "title" {
            content = if before.is_empty() {
                rewritten
            } else {
                format!(
                    r#"<details><summary>{rewritten}</summary><small>{}</small><p lang="en">{}</p></details>"#,
                    esc(field(copy, "before")),
                    esc(&before)
                )
            };
        }
    }
    if content.is_empty() {
        let _ = write!(
            content,
            r#"<s>{}</s> <span aria-hidden="true">→</span> <b>{}</b>"#,
            value("before"),
            value("after")
        );
        if key == "start"
            && let Some(span) = moved(v, copy)
        {
            content.push_str(&span);
        }
    }
    format!("<dt>{label}</dt><dd>{content}</dd>")
}

fn reference(out: &mut String, r: &Value, related: bool, copy: &Value) {
    let href = field(r, "url");
    let Ok(url) = Url::parse(href) else { return };
    if !safe_url(href) {
        return;
    }
    let host = esc(url.host_str().unwrap_or("").trim_start_matches("www."));
    let title = match field(r, "title") {
        "" => host.clone(),
        _ if related => host.clone(),
        title => esc(title),
    };
    let _ = write!(
        out,
        r#"<li><a href="{}" target="_blank" rel="noopener noreferrer">{title}</a>"#,
        esc(href)
    );
    if title != host {
        let _ = write!(out, " <small>{host}</small>");
    }
    if let Some(score) = r["confidence"].as_i64().filter(|n| (0..=100).contains(n)) {
        let _ = write!(out, r#" <small class="update-confidence">{score}%</small>"#);
    }
    if let Some(start) = instant(field(r, "startDate")) {
        let mut range = start.format("%b %-d, %Y").to_string();
        if let Some(end) = instant(field(r, "endDate"))
            && end.date_naive() != start.date_naive()
        {
            let _ = write!(range, " – {}", end.format("%b %-d, %Y"));
        }
        let _ = write!(
            out,
            " <small>{}</small>",
            esc(field(copy, "says")).replace("{date}", &range)
        );
    }
    out.push_str("</li>");
}

fn row(out: &mut String, u: &Value, copy: &Value, tz: Tz) {
    let kind = esc(field(copy, field(u, "kind")));
    let _ = write!(out, r#"<li><div class="update-line"><b>{kind}</b>"#);
    if let Some(t) = instant(field(u, "utcCreatedDateTime")) {
        out.push_str(&stamp(t, tz));
    }
    let user = field(u, "userName");
    if !user.is_empty() {
        let link = format!(
            r#"<a href="/search?q=user%3A{}">{}</a>"#,
            component(user.trim_start_matches('@')),
            esc(user)
        );
        let _ = write!(
            out,
            "<span>{}</span>",
            esc(field(copy, "by")).replace("{user}", &link)
        );
    }
    out.push_str("</div>");
    if let Some(note) = u["note"].as_str().filter(|s| !s.is_empty()) {
        let _ = write!(out, r#"<p class="update-note">{}</p>"#, esc(note));
    }
    let related = u["relatedId"]
        .as_i64()
        .and_then(|id| i32::try_from(id).ok());
    if let Some(id) = related {
        let title = field(u, "relatedTitle");
        let link = format!(
            r#"<a href="{}">{}</a>"#,
            esc(&pin_path(id, title)),
            esc(title)
        );
        let _ = write!(
            out,
            "<p>{}</p>",
            esc(field(copy, "fromPin")).replace("{pin}", &link)
        );
    }
    if !items(u, "changes").is_empty() {
        out.push_str("<dl>");
        for v in items(u, "changes") {
            out.push_str(&change(v, copy, tz));
        }
        out.push_str("</dl>");
    }
    if !items(u, "references").is_empty() {
        out.push_str("<ul>");
        for r in items(u, "references") {
            reference(out, r, related.is_some(), copy);
        }
        out.push_str("</ul>");
    }
    out.push_str("</li>");
}

pub(super) fn render(out: &mut String, rows: &Value, tz: Tz, lang: &str) {
    let Some((latest, previous)) = rows.as_array().and_then(|rows| rows.split_first()) else {
        return;
    };
    let copy = COPY.get(lang).unwrap_or(&COPY["en"]);
    let _ = write!(
        out,
        r#"<section id="updates" aria-labelledby="updates-heading"><div class="updates-top"><h2 id="updates-heading">{}</h2><small>{}</small></div><p>{}</p><ol>"#,
        esc(field(copy, "heading")),
        count(copy, "count", previous.len() + 1, lang),
        esc(field(copy, "intro"))
    );
    row(out, latest, copy, tz);
    out.push_str("</ol>");
    if !previous.is_empty() {
        let _ = write!(
            out,
            r#"<details><summary>{}</summary><ol>"#,
            count(copy, "showEarlier", previous.len(), lang)
        );
        for u in previous {
            row(out, u, copy, tz);
        }
        out.push_str("</ol></details>");
    }
    out.push_str("</section>");
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_is_linkable_localized_and_collapses_after_latest() {
        let mut html = String::new();
        render(&mut html, &Value::Null, chrono_tz::UTC, "en");
        render(&mut html, &json!([]), chrono_tz::UTC, "en");
        assert!(html.is_empty());
        let rows = json!([
            {"kind":"duplicate","userName":"@Ada","relatedId":9,"relatedTitle":"New pin","note":"Latest <img>","utcCreatedDateTime":"2026-02-01T00:30:00Z",
            "references":[{"url":"javascript:bad()"},{"url":"https://www.example.org/news","confidence":84,"startDate":"2026-02-01"}]},
            {"kind":"edit","note":"Earlier"}
        ]);
        render(&mut html, &rows, chrono_tz::America::Los_Angeles, "en");
        for txt in [
            r#"id="updates""#,
            "2 since posted",
            "Latest &lt;img&gt;",
            "Jan 31, 2026",
            "/search?q=user%3AAda",
            "/pin/9/new-pin",
            "example.org",
            "84%",
            "Show 1 earlier update",
        ] {
            assert!(html.contains(txt), "{txt}: {html}");
        }
        assert!(!html.contains("javascript:") && !html.contains("<img>"));
        let (latest, previous) = html.split_once("<details>").unwrap();
        assert!(
            latest.contains("Latest")
                && !latest.contains("Earlier")
                && previous.contains("Earlier")
        );
        for &(lang, _) in locale::LANGUAGES {
            let mut html = String::new();
            render(&mut html, &rows, chrono_tz::UTC, lang);
            assert!(!field(&COPY[lang], "heading").is_empty());
            assert!(
                !html.contains("{count}") && !html.contains("{user}") && !html.contains("{pin}")
            );
        }
    }
    #[test]
    fn changes_handle_exclusive_dates_and_escaped_word_diffs() {
        let day = json!({"field":"end","allDay":true,"before":"2026-04-03T00:00:00Z","after":"2026-04-04T00:00:00Z"});
        let copy = &COPY["en"];
        let html = change(&day, copy, chrono_tz::America::Los_Angeles);
        assert!(html.contains("Apr 2, 2026") && html.contains("Apr 3, 2026"));
        let start =
            json!({"field":"start","before":"2026-05-03T00:00:00Z","after":"2026-05-08T00:00:00Z"});
        assert!(change(&start, copy, chrono_tz::UTC).contains("5 days later"));
        let rewrite =
            json!({"field":"description","before":"Old plan","after":"New plan &lt;img&gt;"});
        let html = change(&rewrite, copy, chrono_tz::UTC);
        assert!(
            html.contains("<del>Old</del>")
                && html.contains("<ins>New</ins>")
                && html.contains("2 added, 1 removed")
        );
        assert!(!html.contains("<img>"));
    }
}
