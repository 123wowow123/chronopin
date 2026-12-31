use super::*;

const PAGE: usize = 5;

/// Keep a disclosure for readers without JavaScript. The enhanced list pages
/// through those same rows and links each scored review to its point.
pub(super) fn render(out: &mut String, kind: &str, v: &Value) {
    let all = items(v, "reviews");
    if all.is_empty() {
        return;
    }
    let lang = locale::current().unwrap_or("en");
    let text = |key: &str| esc(locale::label(lang, key));
    let title = text(match kind {
        "taste" => "Tasting reviews",
        "gas-car-performance" => "Road tests",
        "aircraft-performance" | "llm-performance" | "video-performance" => "Reviews",
        _ => "Independent reviews",
    });
    let _ = write!(out, r#"<div class="pin-review-list"><h3>{title}</h3><ul>"#);
    let mut total = 0.;
    let mut scored = 0;
    for (i, row) in all.iter().enumerate() {
        if i == PAGE {
            out.push_str(r#"</ul><details data-review-rest><summary>Show more</summary><ul>"#);
        }
        let url = field(row, "url");
        let url = if safe_url(url) { url } else { "" };
        let parsed = Url::parse(url).ok();
        let host = parsed
            .as_ref()
            .and_then(Url::host_str)
            .unwrap_or("Source")
            .trim_start_matches("www.");
        let name = row["title"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or(host);
        let day = field(row, "publishedDate").parse::<NaiveDate>().ok();
        let _ = write!(out, r#"<li data-review="{}""#, esc(url));
        if let Some(value) = row["sentiment"]
            .as_f64()
            .filter(|v| day.is_some() && (-1.0..=1.0).contains(v))
        {
            total += value;
            scored += 1;
            let _ = write!(out, r#" data-sentiment="{value}""#);
        }
        let _ = write!(
            out,
            r#"><span class="pr-title">{}</span> · <span class="pr-host">{}</span>"#,
            link(url, name),
            esc(host)
        );
        if let Some(day) = day {
            let _ = write!(out, r#" · <time datetime="{day}">{day}</time>"#);
        }
        if let Some(quote) = row["quote"].as_str().filter(|s| !s.is_empty()) {
            let _ = write!(out, "<q>{}</q>", esc(quote));
        }
        out.push_str("</li>");
    }
    out.push_str("</ul>");
    if all.len() > PAGE {
        out.push_str("</details>");
    }
    if scored > 0 {
        let mean = total / f64::from(scored);
        let mood = if mean >= 0.25 {
            "Positive"
        } else if mean <= -0.25 {
            "Negative"
        } else {
            "Mixed"
        };
        let _ = write!(
            out,
            r#"<div class="pr-sentiment"><h3>{} <span data-mood="{mood}">{}</span></h3>
<div class="pr-key">{}</div>
<div class="pr-plot" hidden><span>{}</span><span>{}</span><span class="pr-today" hidden>{}</span>
<div class="pr-dates"><span></span><span></span></div></div></div>"#,
            text("Sentiment over time"),
            text(mood),
            text("Sentiment"),
            text("Good"),
            text("Bad"),
            text("Today"),
        );
    }
    out.push_str("</div>");
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reviews_keep_all_rows_but_fold_after_five() {
        let mut rows = vec![json!({"url":"https://www.example.com/a","title":"<Title>"}); 5];
        let mut out = String::new();
        render(&mut out, "taste", &json!({"reviews": rows}));
        assert!(out.contains("Tasting reviews"));
        assert!(!out.contains("data-review-rest"));
        assert!(!out.contains("pr-sentiment"));
        rows.push(json!({"url":"javascript:bad","quote":"<img>"}));
        out.clear();
        render(&mut out, "taste", &json!({"reviews":rows}));
        let (front, rest) = out.split_once("<details data-review-rest>").unwrap();
        assert_eq!(front.matches("<li data-review=").count(), 5);
        assert!(front.contains("&lt;Title&gt;") && front.contains(">example.com<"));
        assert!(rest.contains("<q>&lt;img&gt;</q>"));
        assert!(!rest.contains("javascript:"));
    }

    #[test]
    fn sentiment_requires_dated_valid_scores_and_includes_thresholds() {
        for (score, mood) in [(-0.25, "Negative"), (0.24, "Mixed"), (0.25, "Positive")] {
            let mut out = String::new();
            render(
                &mut out,
                "critic-reviews",
                &json!({"reviews":[
                    {"publishedDate":"2024-02-29","sentiment":score},
                    {"publishedDate":"2022-02-29","sentiment":1},
                    {"publishedDate":"2026-09-27","sentiment":2},
                    {"sentiment":-1}
                ]}),
            );
            assert_eq!(out.matches("data-sentiment=").count(), 1);
            assert!(out.contains(&format!("data-mood=\"{mood}\"")));
        }
    }
}
