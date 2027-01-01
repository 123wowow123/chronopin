use super::*;

// Load only user-authored taxonomy. Automatically inferred tags are kept
// separate so an edit never silently turns them into authored categories.
pub(super) const LOAD: &str = r#"SELECT row_to_json(item),item."userId"=$2 OR EXISTS(SELECT FROM "User" WHERE id=$2 AND role='admin' AND "utcDeletedDateTime" IS NULL)
    FROM (SELECT p.id,p."userId",p.title,p."utcStartDateTime",p."utcEndDateTime",p."allDay",p."allDayStated",p."sourceUrl",p.address,p.description,p."longFormSummary",
            ST_Y(p.location::geometry) AS latitude,ST_X(p.location::geometry) AS longitude,
            (SELECT json_build_object('label',f.label,'estimated',f.estimated,'sourceUrl',f."sourceUrl",'points',f.points) FROM "PinFlightPath" f WHERE f."pinId"=p.id) AS "flightPath",
            p.tip,p.price,p."priceCurrency",p."priceLowerBound",p."priceUpperBound",p."dateConfidence",p."dateConfidenceReasoning",p."originalStartDate",p."delayReasoning",
            p."episodeCount",p."episodeStatus",p."companyId",p."parentId",p.subthread,
        (SELECT string_agg(t.name::text,', ' ORDER BY t.id) FROM "PinTag" t WHERE t."pinId"=p.id AND t.kind='category' AND t.source='user') AS categories,
        (SELECT string_agg(t.name::text,', ' ORDER BY t.id) FROM "PinTag" t WHERE t."pinId"=p.id AND t.kind<>'category' AND t.source='user') AS tags,
        (SELECT json_agg(r ORDER BY r.id) FROM "PinReference" r WHERE r."pinId"=p.id) AS "references",
        (SELECT json_agg(r ORDER BY r.id) FROM "PinRating" r WHERE r."pinId"=p.id) AS ratings
        FROM "Pin" p WHERE p.id=$1 AND p."utcDeletedDateTime" IS NULL) item"#;

pub(super) fn stamp(p: &Value, key: &str, tz: Tz) -> String {
    DateTime::parse_from_rfc3339(field(p, key))
        .ok()
        .map(|d| {
            if p["allDay"] == true {
                d.with_timezone(&Utc).format("%Y-%m-%dT00:00").to_string()
            } else {
                d.with_timezone(&tz).format("%Y-%m-%dT%H:%M").to_string()
            }
        })
        .unwrap_or_default()
}
fn scalar(v: &Value) -> String {
    match v {
        Value::String(s) => esc(s),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}
fn fieldset(kind: &str, v: &Value) -> String {
    let rows: &[(&str, &str, &str)] = if kind == "references" {
        &[
            ("url", "Source URL", "type=url required"),
            ("title", "Title", "maxlength=1024"),
            (
                "confidence",
                "Confidence (%)",
                "type=number min=0 max=100 required",
            ),
            ("publishedDate", "Published", "type=date"),
            ("startDate", "Start", "type=date"),
            ("endDate", "End", "type=date"),
            ("reasoning", "Notes", "maxlength=2000"),
        ]
    } else {
        &[
            ("source", "Source", "required"),
            ("score", "Score", "type=number min=0 step=any required"),
            (
                "scoreMax",
                "Maximum",
                "type=number min=0.000001 step=any required",
            ),
            ("url", "Source URL", "type=url"),
        ]
    };
    let mut out = String::from("<fieldset>");
    for (name, label, attrs) in rows {
        let _ = write!(
            out,
            r#"<label>{label}<input data-key="{name}" {attrs} value="{}"></label>"#,
            scalar(&v[*name])
        );
    }
    out.push_str(r#"<button type="button" data-remove>Remove</button></fieldset>"#);
    out
}
pub(super) fn geo(p: &Value) -> String {
    let path = &p["flightPath"];
    let checked = if path["estimated"] == false {
        ""
    } else {
        " checked"
    };
    format!(
        r#"<details class="pin-location"><summary>Map location and track</summary>
 <div class="coordinate-pair"><label>Latitude<input type="number" step="any" name="latitude" min="-90" max="90" value="{}"></label>
 <label>Longitude<input type="number" step="any" name="longitude" min="-180" max="180" value="{}"></label></div>
 <div class="editor-actions"><button type="button" data-geolocate>Use my location</button><button type="button" data-clear-point>Clear location</button></div>
 <div class="edit-map" aria-label="Choose a location"></div>
 <p data-geo-help aria-live="polite">Select a point on the map or enter coordinates.</p>
 <details data-track data-points="{}"><summary>Flight or storm track</summary>
 <div class="editor-actions"><button type="button" data-draw aria-pressed="false">Draw track</button><button type="button" data-undo>Undo point</button><button type="button" data-clear-track>Clear track</button></div>
 <p data-length></p><label>Track label<input data-track-label maxlength="200" value="{}"></label>
 <label>Track source<input data-track-url type="url" maxlength="500" value="{}"></label>
 <label><input type="checkbox" data-estimated{checked}> Estimated track</label></details></details>"#,
        scalar(&p["latitude"]),
        scalar(&p["longitude"]),
        esc(&path["points"]
            .as_array()
            .map_or_else(|| "[]".into(), |a| json!(a).to_string())),
        scalar(&path["label"]),
        scalar(&path["sourceUrl"])
    )
}
pub(super) fn advanced(p: &Value, tz: Tz, reply: bool) -> String {
    let mut out = format!(
        r#"<label>End time (optional)<input name="utcEndDateTime" type="datetime-local" value="{}"></label>
    <label>Categories<input name="categories" value="{}" list="categories" placeholder="Comma-separated"></label>
    <datalist id="categories">"#,
        stamp(p, "utcEndDateTime", tz),
        scalar(&p["categories"])
    );
    for name in include_str!("../author/categories.txt").lines() {
        let _ = write!(out, r#"<option value="{}"></option>"#, esc(name));
    }
    let _ = write!(
        out,
        r#"</datalist><label>Tags<input name="tags" value="{}" placeholder="Comma-separated"></label>
        <details><summary>Details and timing</summary>"#,
        scalar(&p["tags"])
    );
    if reply || p["parentId"].is_number() {
        let _ = write!(
            out,
            r#"<label><input type="checkbox" name="subthread"{}> Start a subthread</label>"#,
            if p["subthread"] == true {
                " checked"
            } else {
                ""
            }
        );
    }
    for (name, label, attrs) in [
        ("companyId", "Company ID", "type=number min=1"),
        ("dateConfidence", "Date confidence", "list=confidence"),
        ("originalStartDate", "Original date", "type=date"),
        ("episodeCount", "Episode count", "type=number min=1"),
        ("episodeStatus", "Episode status", "list=episode"),
        ("price", "Price", "type=number min=0 step=any"),
        (
            "priceLowerBound",
            "Minimum price",
            "type=number min=0 step=any",
        ),
        (
            "priceUpperBound",
            "Maximum price",
            "type=number min=0 step=any",
        ),
        ("priceCurrency", "Currency", "maxlength=3 placeholder=USD"),
    ] {
        let _ = write!(
            out,
            r#"<label>{label}<input name="{name}" {attrs} value="{}"></label>"#,
            scalar(&p[name])
        );
    }
    out.push_str(r#"<datalist id="confidence"><option>confirmed</option><option>estimated</option></datalist>
        <datalist id="episode"><option>planned</option><option>ongoing</option><option>complete</option></datalist>"#);
    for (name, label) in [
        ("dateConfidenceReasoning", "Date evidence"),
        ("delayReasoning", "Reason for delay"),
        ("longFormSummary", "Full summary"),
        ("tip", "Tip"),
    ] {
        let _ = write!(
            out,
            r#"<label>{label}<textarea name="{name}" rows="4">{}</textarea></label>"#,
            scalar(&p[name])
        );
    }
    out.push_str("</details>");
    for (kind, name) in [("references", "References"), ("ratings", "Ratings")] {
        let _ = write!(
            out,
            r#"<details data-set="{kind}"><summary>{name} ({})</summary>"#,
            items(p, kind).len()
        );
        for item in items(p, kind) {
            out.push_str(&fieldset(kind, item));
        }
        let _ = write!(
            out,
            r#"<template>{}</template><button type="button" data-add>Add entry</button></details>"#,
            fieldset(kind, &Value::Null)
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn editing_references_does_not_expose_attribution() {
        let p = json!({"references":[{"confidence":0,"url":"https://example.invalid","title":"\"><script>","addedByUserId":9999999}]});
        let html = advanced(&p, chrono_tz::UTC, true);
        assert!(html.contains("References (1)") && html.contains("subthread"));
        assert!(html.contains(r#"value="0""#));
        assert!(!html.contains("<script>") && !html.contains("9999999"));
    }
}

// The anchor IDs are page-local, while stored citations identify the source by URL.
pub(super) fn sources(p: &Value) -> Vec<&str> {
    let mut seen = std::collections::HashSet::new();
    let mut refs: Vec<_> = items(p, "references").iter().collect();
    // Keep reference numbering identical in the article and its evidence list.
    refs.sort_by_cached_key(|r| pin_evidence::timestamp(r).map(std::cmp::Reverse));
    std::iter::once(field(p, "sourceUrl"))
        .chain(refs.into_iter().map(|r| field(r, "url")))
        .filter(|s| safe_url(s) && seen.insert(*s))
        .collect()
}
fn key(raw: &str) -> Option<String> {
    let url = Url::parse(raw.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    Some(format!(
        "{}{}{}",
        url.host_str()?.trim_start_matches("www."),
        url.path().trim_end_matches('/'),
        url.query().map(|s| format!("?{s}")).unwrap_or_default()
    ))
}
pub(super) fn display(raw: &str, urls: &[&str]) -> String {
    use regex::{Captures, Regex};
    use std::sync::LazyLock;
    static MARK: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"<cite data-ref="([^"]*)"></cite>"#).unwrap());
    static MEDIA: LazyLock<scraper::Selector> = LazyLock::new(|| {
        scraper::Selector::parse(
            "iframe[src],video[src],audio[src],video source[src],audio source[src]",
        )
        .unwrap()
    });
    let mut clean = if raw.contains("data-ref") {
        let html = ammonia::Builder::default()
            .add_tags(&["cite"])
            .add_tag_attributes("cite", &["data-ref"])
            .clean(raw)
            .to_string();
        let keys = urls.iter().map(|s| key(s)).collect::<Vec<_>>();
        MARK.replace_all(&html, |captures: &Captures| {
            let url = html_escape::decode_html_entities(&captures[1]);
            let Some(index) =
                key(&url).and_then(|target| keys.iter().position(|k| k.as_ref() == Some(&target)))
            else {
                return String::new();
            };
            let n = index + 1;
            format!(r##"<sup><a href="#ref-{n}" aria-label="Reference {n}">[{n}]</a></sup>"##)
        })
        .into_owned()
    } else {
        ammonia::clean(raw)
    };
    if raw.contains("<iframe") || raw.contains("<video") || raw.contains("<audio") {
        let fragment = scraper::Html::parse_fragment(raw);
        for medium in fragment.select(&MEDIA) {
            let Some(src) = medium.attr("src").filter(|s| safe_url(s)) else {
                continue;
            };
            let name = medium
                .attr("title")
                .filter(|s| !s.is_empty())
                .unwrap_or("Open media");
            let _ = write!(
                clean,
                r#"<p><a target="_blank" rel="nofollow noopener noreferrer" href="{}">{}</a></p>"#,
                esc(src),
                esc(name)
            );
        }
    }
    clean
}
#[test]
fn legacy_blocks() {
    let raw = r#"<cite data-ref="https://www.example.invalid/story/?a=1&amp;b=2#now"></cite><cite data-ref="https://unknown.invalid"></cite><iframe title="Clip" src="https://media.invalid/watch" onload="bad()"></iframe><video src="javascript:bad()"></video>"#;
    let result = display(raw, &["https://example.invalid/story?a=1&b=2"]);
    assert!(
        result.contains("#ref-1") && result.contains(">Clip</a>"),
        "{result}"
    );
    assert!(
        !result.contains("iframe")
            && !result.contains("bad()")
            && !result.contains("unknown.invalid")
    );
}
