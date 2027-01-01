// Date evidence on a pin is independent of the overall confidence badge.
// Rank the two endpoints separately and use the same links as References.
use super::*;
use chrono::Datelike;
use std::sync::LazyLock;

struct Claim<'a> {
    day: NaiveDate,
    score: Option<f64>,
    url: &'a str,
    source: bool,
    later: bool,
    stamp: i64,
}

fn host(url: &str) -> String {
    Url::parse(url)
        .ok()
        .and_then(|v| {
            v.host_str()
                .map(|name| name.trim_start_matches("www.").to_owned())
        })
        .unwrap_or_default()
}

fn display(day: NaiveDate) -> String {
    let (ce, year) = day.year_ce();
    let era = if ce { "" } else { " BC" };
    format!("{}, {year}{era}", day.format("%b %-d"))
}

fn span(first: NaiveDate, last: NaiveDate) -> String {
    if first.year() != last.year() || first.year() <= 0 {
        format!("{} – {}", display(first), display(last))
    } else {
        let right = if first.month() == last.month() {
            "%-d, %Y"
        } else {
            "%b %-d, %Y"
        };
        format!("{} – {}", first.format("%b %-d"), last.format(right))
    }
}

// A credible reference more than an hour after publication is an update.
// Otherwise compare confidence first, with ties going to the original source.
fn best(claims: &[Claim<'_>]) -> usize {
    let mut chosen = 0;
    for (i, claim) in claims.iter().enumerate().skip(1) {
        let current = &claims[chosen];
        let Some(score) = claim.score else {
            continue;
        };
        let update = claim.later && score >= 50.;
        let newer = current.later && current.score.is_some_and(|s| s >= 50.);
        let wins = if update != newer {
            update
        } else if update {
            (claim.stamp, claim.score) > (current.stamp, current.score)
        } else {
            (claim.score, claim.source, claim.stamp)
                > (current.score, current.source, current.stamp)
        };
        if wins {
            chosen = i;
        }
    }
    chosen
}

fn range(out: &mut String, title: &str, claims: &[Claim<'_>], urls: &[&str]) {
    if claims.is_empty() {
        return;
    }
    let index = best(claims);
    let choice = &claims[index];
    let mut min = choice.day;
    let mut max = choice.day;
    let mut tooltip = String::new();
    let mut days = String::new();
    for (i, claim) in claims.iter().enumerate() {
        min = min.min(claim.day);
        max = max.max(claim.day);
        if i > 0 {
            tooltip.push('\n');
            days.push(' ');
        }
        let _ = write!(days, "{}", claim.day);
        let name = if claim.source {
            label("the source")
        } else {
            esc(&host(claim.url))
        };
        let _ = write!(tooltip, "{} ({name}", display(claim.day));
        if let Some(score) = claim.score {
            let _ = write!(tooltip, ", {score}%");
        }
        tooltip.push(')');
        if i == index && (claim.source || claim.score.is_some()) {
            let _ = write!(tooltip, " - {}", label("used"));
        }
    }
    let _ = write!(
        out,
        r#"<div><dt>{}</dt><dd title="{tooltip}" data-claim-days="{days}"><time datetime="{}">{}</time>"#,
        label(title),
        choice.day,
        display(choice.day)
    );
    if let Some(score) = choice.score {
        let (tone, band) = if score >= 75. {
            ("success", "high")
        } else if score >= 50. {
            ("info", "medium")
        } else if score >= 25. {
            ("warning", "low")
        } else {
            ("danger", "low")
        };
        let hint = if claims.len() == 1 {
            "The only source giving this date"
        } else if choice.later {
            "The newest of the {count} sources giving this date, which came after the pin was posted"
        } else {
            "The most confident of the {count} sources giving this date"
        };
        let _ = write!(
            out,
            r#"<a class="card-badge" data-tone="{tone}" href="/search?q=confidence%3A{band}" title="{}">{}</a>"#,
            label(hint).replace("{count}", &claims.len().to_string()),
            label("{percent}% CONFIDENCE").replace("{percent}", &score.to_string())
        );
    }
    let from = if choice.source {
        label("source")
    } else {
        esc(&host(choice.url))
    };
    out.push_str("<span>");
    if let Some(i) = urls.iter().position(|&u| u == choice.url) {
        let _ = write!(out, r##"<a href="#ref-{}">{from}</a>"##, i + 1);
    } else {
        out.push_str(&from);
    }
    if min != max {
        let _ = write!(
            out,
            r#" · <span data-day-range="{min} {max}" data-day-label="{}">{}</span>"#,
            label("possible {range}"),
            label("possible {range}").replace("{range}", &span(min, max))
        );
    }
    out.push_str("</span></dd></div>");
}

pub(super) fn render(out: &mut String, p: &Value, tz: Tz, signals: &Value) {
    if timestamp(p, "utcStartDateTime").is_none() {
        return;
    }
    let posted = timestamp(p, "utcCreatedDateTime");
    let all_day = p["allDay"] == true;
    let overridden = !field(p, "sourceStartDateTime").is_empty();
    let source_day = |key: &str, end: bool| {
        let date = timestamp(p, key)?;
        if !all_day {
            return Some(date.with_timezone(&tz).date_naive());
        }
        if end {
            date.date_naive().pred_opt()
        } else {
            Some(date.date_naive())
        }
    };
    let start = source_day(
        if overridden {
            "sourceStartDateTime"
        } else {
            "utcStartDateTime"
        },
        false,
    );
    let end = source_day(
        if overridden {
            "sourceEndDateTime"
        } else {
            "utcEndDateTime"
        },
        true,
    )
    .filter(|d| !all_day || start.is_none_or(|s| *d > s));
    let (start_label, end_label) =
        if tagged(p, "Completed") && field(p, "utcEndDateTime").is_empty() {
            ("Completion", "Completion")
        } else if ["Proposed", "In Progress", "Completed", "Withdrawn"]
            .iter()
            .any(|status| tagged(p, status))
        {
            ("Groundbreaking", "Completion")
        } else if items(p, "categories")
            .iter()
            .any(|c| c == "Computing" || c == "Semiconductors")
            && !items(&signals["analytics"], "performance").is_empty()
        {
            ("Announced", "Commercialization")
        } else {
            ("Start", "End")
        };
    let urls = editor::sources(p);
    let mut rows = String::new();
    for (key, title, day) in [
        ("startDate", start_label, start),
        ("endDate", end_label, end),
    ] {
        let mut claims = Vec::new();
        if let Some(day) = day {
            claims.push(Claim {
                day,
                source: true,
                score: pin_evidence::source_score(p),
                url: field(p, "sourceUrl"),
                stamp: 0,
                later: false,
            });
        }
        for reference in items(p, "references") {
            let raw = field(reference, key);
            let Ok(day) = raw.parse::<NaiveDate>() else {
                continue;
            };
            if raw.len() != 10 {
                continue;
            }
            let time = pin_evidence::timestamp(reference);
            let later = time
                .zip(posted)
                .is_some_and(|(at, posted)| at - posted > chrono::Duration::hours(1));
            let score = reference["confidence"]
                .as_f64()
                .or_else(|| field(reference, "confidence").parse().ok())
                .filter(|score| score.is_finite());
            claims.push(Claim {
                day,
                score,
                source: false,
                url: field(reference, "url"),
                later,
                stamp: time.map_or(0, |t| t.timestamp_millis()),
            });
        }
        range(&mut rows, title, &claims, &urls);
    }
    if !rows.is_empty() {
        let _ = write!(out, r#"<dl class="date-ranges">{rows}</dl>"#);
    }
}

// Match named references before falling back to the pin's source. Use byte
// offsets from the original text so accents and multilingual text survive.
pub(super) fn reasoning(p: &Value, text: &str) -> String {
    let urls = editor::sources(p);
    if text.contains("data-ref") {
        return editor::display(text, &urls);
    }
    if urls.is_empty() {
        return esc(text);
    }
    static WORD: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new("[A-Za-z0-9]+").unwrap());
    let lower = text.to_ascii_lowercase();
    let words = WORD.find_iter(&lower).collect::<Vec<_>>();
    let mut links = BTreeMap::<usize, Vec<usize>>::new();
    for (i, url) in urls.iter().enumerate() {
        let domain = host(url);
        if domain.is_empty() {
            continue;
        }
        if let Some(pos) = lower.match_indices(&domain).find_map(|(pos, _)| {
            let end = pos + domain.len();
            let part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-');
            (!lower[..pos].ends_with(|c| part(c) || c == '.') && !lower[end..].starts_with(part))
                .then_some(end)
        }) {
            links.entry(pos).or_default().push(i + 1);
            continue;
        }
        let mut parts = domain.rsplit('.');
        let suffix = parts.next().unwrap_or_default();
        let mut name = parts.next().unwrap_or(suffix);
        if suffix.len() == 2 && matches!(name, "co" | "com" | "org" | "net" | "ac" | "gov" | "edu")
        {
            name = parts.next().unwrap_or(name);
        }
        let name = name.replace('-', "");
        if name.len() < 3 {
            continue;
        }
        'search: for n in 0..words.len() {
            let mut rest = name.as_str();
            let mut previous = None;
            for word in words.iter().skip(n).take(4) {
                if let Some(end) = previous
                    && !matches!(&lower[end..word.start()], " " | "'" | "’" | "-")
                {
                    break;
                }
                let Some(next) = rest.strip_prefix(word.as_str()) else {
                    break;
                };
                if next.is_empty() {
                    let mut end = word.end();
                    for suffix in ["'s", "’s"] {
                        if lower[end..].starts_with(suffix) {
                            end += suffix.len();
                            break;
                        }
                    }
                    links.entry(end).or_default().push(i + 1);
                    break 'search;
                }
                previous = Some(word.end());
                rest = next;
            }
        }
    }
    if urls.first() == Some(&field(p, "sourceUrl")) && !links.values().any(|ns| ns.contains(&1)) {
        if let Some(at) = lower.find("the source") {
            links.entry(at + 10).or_default().insert(0, 1);
        } else if links.is_empty() && !lower.contains("pin description") {
            links.insert(text.len(), vec![1]);
        }
    }
    let mut html = String::new();
    let mut start = 0;
    for (end, numbers) in links {
        html.push_str(&esc(&text[start..end]));
        html.push_str("<sup>");
        for n in numbers {
            let _ = write!(
                html,
                r##"<a href="#ref-{n}" aria-label="Reference {n}">[{n}]</a>"##
            );
        }
        html.push_str("</sup>");
        start = end;
    }
    html.push_str(&esc(&text[start..]));
    html
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confirmed_date_has_a_source_citation_and_a_separate_confidence_badge() {
        let p = json!({"id":6601,"title":"Example","dateConfidence":"confirmed","confidenceScore":81,
            "sourceUrl":"https://example.org/release","utcStartDateTime":"2026-11-07T00:00:00Z",
            "utcEndDateTime":"2026-11-08T00:00:00Z","allDay":true,
            "dateConfidenceReasoning":"The store page gives 7 November 2026."});
        let html = story(&p, chrono_tz::America::Los_Angeles);
        for expected in [
            r#"class="date-ranges""#,
            "<dt>Start</dt>",
            "Nov 7, 2026",
            "90% CONFIDENCE",
            "81%<span>",
            r##"href="#ref-1">source</a>"##,
            "November 2026.<sup>",
        ] {
            assert!(html.contains(expected), "{expected}");
        }
        assert!(!html.contains("<dt>End</dt>"));
        assert!(!super::super::render(&p, chrono_tz::UTC).contains("date-ranges"));
    }

    #[test]
    fn updates_outrank_stronger_initial_claims_and_dates_use_the_evidence_order() {
        let p = json!({"id":3,"title":"Workshop","tags":[{"name":"In Progress"}],
            "sourceUrl":"https://example.org/event","utcCreatedDateTime":"2026-07-01T00:00:00Z",
            "dateConfidence":"confirmed","sourceStartDateTime":"2026-09-10T03:00:00Z",
            "utcStartDateTime":"2026-09-11T03:00:00Z","utcEndDateTime":"2026-09-21T03:00:00Z",
            "references":[
                {"url":"https://www.gear-patrol.co.uk/update","confidence":"60","startDate":"2026-09-10","publishedDate":"2026-07-03"},
                {"url":"https://news.test/post","confidence":40,"startDate":"2026-09-14","endDate":"2026-09-21","publishedDate":"2026-07-04"},
                {"url":"https://old.test/post","confidence":95,"startDate":"2026-09-11","publishedDate":"2026-07-02"}]});
        let mut html = String::new();
        render(&mut html, &p, chrono_tz::America::Los_Angeles, &Value::Null);
        for expected in [
            "<dt>Groundbreaking</dt>",
            "<dt>Completion</dt>",
            "possible Sep 9 – 14, 2026",
            r#"data-day-range="2026-09-09 2026-09-14""#,
            r#"data-claim-days=""#,
            "60% CONFIDENCE",
            "40% CONFIDENCE",
            r##"href="#ref-3">gear-patrol.co.uk</a>"##,
            r##"href="#ref-2">news.test</a>"##,
        ] {
            assert!(html.contains(expected), "{expected}: {html}");
        }
        let cited = reasoning(&p, "Gear Patrol’s review <b>today</b>.");
        assert!(cited.contains(r##"Gear Patrol’s<sup><a href="#ref-3""##));
        assert!(cited.contains("&lt;b&gt;"));
        assert!(!cited.contains("#ref-1"));
    }
}
