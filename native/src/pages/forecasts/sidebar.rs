use super::*;
use regex::Regex;
use std::{cmp::Reverse, sync::LazyLock};

// Keep the matching metadata in the existing discussion round trip. Fetch
// actual time series from the public API only when the reader sees the cards.
pub(in crate::pages) const PROJECTION: &str = r#"(
  WITH names AS (
    SELECT lower(btrim(name::text)) AS name FROM "PinTagView" WHERE "pinId"=$1
  )
  SELECT jsonb_agg(panel) FROM (
    SELECT slug,industry,title,tags,prefix,suffix,sources,note,"checkedAt",
           jsonb_array_length(earlier)>0 AS "hasEarlier",
           jsonb_array_length(live)*40 + (
             SELECT coalesce(sum(jsonb_array_length(line->'points')),0)
             FROM jsonb_array_elements(snapshot || earlier || jsonb_build_array(projection)) line
             WHERE jsonb_typeof(line->'points')='array'
           ) AS points
    FROM "IndustryForecast"
    WHERE lower(industry) IN (SELECT name FROM names UNION SELECT 'ai' FROM names WHERE name='ai models')
    ORDER BY id
  ) panel
)"#;

// Commodity charts require the subject itself. GPU rental stays eligible for
// general industry pins and moves up when the pin actually mentions compute.
static SUBJECTS: LazyLock<Vec<(&str, Regex)>> = LazyLock::new(|| {
    [
        (
            "fao-cereal-production",
            "cereals?|grains?|wheat|rice|maize|corn|barley|oats?|flour|crops?|farming",
        ),
        (
            "wb-cocoa-price",
            "cocoa|cacao|chocolat(e|es|ier|iers)?|confectioner(y|ies)",
        ),
        (
            "wb-arabica-coffee-price",
            "coffee|espresso|arabica|baristas?|cafe|café",
        ),
        (
            "wb-urea-fertilizer-price",
            "fertili[sz]ers?|urea|agricultur(e|al)|farming|crops?",
        ),
        ("wb-rice-price", "rice|grains?|paddy"),
        (
            "oecd-fao-world-wheat-production",
            "wheat|bread|flour|bakery|grains?|cereals?|pasta",
        ),
        (
            "oecd-fao-world-poultry-consumption",
            "poultry|chicken|turkey|nuggets?|wings?",
        ),
        (
            "ornn-gpu-rental-price",
            "gpus?|ornn|ocpi|h100|h200|b200|b300|gb200|a100|rtx|rental|compute prices?",
        ),
    ]
    .into_iter()
    .map(|(key, terms)| (key, Regex::new(&format!(r"(?i)\b({terms})\b")).unwrap()))
    .collect()
});

fn ranked<'a>(pin: &Value, candidates: &'a [Value]) -> Vec<&'a Value> {
    static AI: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bAI\b").unwrap());
    let mut names = items(pin, "categories")
        .iter()
        .filter_map(Value::as_str)
        .chain(items(pin, "tags").iter().map(|tag| field(tag, "name")))
        .map(|name| name.trim().to_lowercase())
        .collect::<BTreeSet<_>>();
    if names.contains("ai models") {
        names.insert("ai".to_owned());
    }
    let mut panels = Vec::new();
    for row in candidates {
        let industry = field(row, "industry").trim().to_lowercase();
        if industry.is_empty() || !names.contains(&industry) {
            continue;
        }
        if !names.contains("ai")
            && (AI.is_match(field(row, "title"))
                || items(row, "tags")
                    .iter()
                    .filter_map(Value::as_str)
                    .any(|tag| matches!(tag.trim().to_lowercase().as_str(), "ai" | "ai models")))
        {
            continue;
        }
        let slug = field(row, "slug");
        let subject = SUBJECTS.iter().find(|(key, _)| *key == slug);
        let own = subject.is_some_and(|(_, pattern)| {
            pattern.is_match(field(pin, "title"))
                || pattern.is_match(field(pin, "originalTitle"))
                || names.iter().any(|name| pattern.is_match(name))
        });
        if subject.is_some() && !own && slug != "ornn-gpu-rental-price" {
            continue;
        }
        let points = row["points"].as_u64().unwrap_or_default();
        let single = points <= 1 && row["hasEarlier"] != true;
        panels.push(((single, !own, Reverse(points)), row));
    }
    // Equal scores retain database ID order.
    panels.sort_by_key(|(score, _)| *score);
    panels.into_iter().map(|(_, row)| row).collect()
}

// Searches match any positive tag, including secondary tags. Pin pages
// intentionally use a narrower subject match and initially show three cards.
pub(in crate::pages) async fn search(app: &App, tags: &[String]) -> Result<String> {
    if tags.is_empty() {
        return Ok(String::new());
    }
    let db = app.db().await?;
    let rows = db.query(r#"
        SELECT row_to_json(panel) FROM (
            SELECT slug,industry,title,tags,prefix,suffix,sources,note,"checkedAt",
                   jsonb_array_length(earlier)>0 AS "hasEarlier",
                   jsonb_array_length(live)*40 + (
                       SELECT coalesce(sum(jsonb_array_length(line->'points')),0)
                       FROM jsonb_array_elements(snapshot || earlier || jsonb_build_array(projection)) line
                       WHERE jsonb_typeof(line->'points')='array'
                   ) AS points
            FROM "IndustryForecast"
            WHERE EXISTS (SELECT FROM unnest(tags) tag WHERE lower(tag)=ANY($1::text[]))
            ORDER BY id
        ) panel"#, &[&tags]).await.map_err(crate::db_error)?;
    let rows: Vec<Value> = rows.iter().map(|row| row.get(0)).collect();
    let mut panels = rows.iter().collect::<Vec<_>>();
    panels.sort_by_key(|row| {
        let points = row["points"].as_u64().unwrap_or_default();
        (points <= 1 && row["hasEarlier"] != true, Reverse(points))
    });
    let mut out = String::new();
    cards(&mut out, &panels, panels.len());
    Ok(out)
}

pub(in crate::pages) fn render(out: &mut String, pin: &Value, candidates: &[Value]) {
    if !candidates.is_empty() {
        cards(out, &ranked(pin, candidates), 3);
    }
}

fn cards(out: &mut String, panels: &[&Value], limit: usize) {
    if panels.is_empty() {
        return;
    }
    out.push_str(r#"<div class="forecast-desk" data-pin-forecasts><div class="desk-grid">"#);
    for row in panels.iter().take(limit) {
        card(out, row, false, false);
    }
    out.push_str("</div>");
    if panels.len() > limit {
        let _ = write!(
            out,
            r#"<details class="pin-more-forecasts"><summary><span>Show more ({})</span><span>Show less</span></summary><div class="desk-grid">"#,
            panels.len() - limit
        );
        for row in &panels[limit..] {
            card(out, row, false, false);
        }
        out.push_str("</div></details>");
    }
    out.push_str(r#"<nav aria-label="Industry forecasts">"#);
    let mut linked = BTreeSet::new();
    for panel in panels {
        let industry = field(panel, "industry");
        if linked.insert(industry) {
            let _ = write!(
                out,
                r#"<a href="/forecasts/{}">{} forecasts →</a>"#,
                component(&topic_slug(industry)),
                esc(industry)
            );
        }
    }
    out.push_str("</nav>");
    out.push_str(DIALOG);
    out.push_str("</div>");
}

#[test]
fn sidebar_prioritizes_subjects_and_limits_visible_cards() {
    let rows = json!([
        {"industry":"Food","slug":"food","title":"General","points":100},
        {"industry":"Food","slug":"wb-rice-price","points":60},
        {"industry":"Food","slug":"wb-arabica-coffee-price","points":3},
        {"industry":"Food","slug":"wb-cocoa-price","points":4},
        {"industry":"Food","slug":"food-2","points":100},
        {"industry":"Food","slug":"short","points":1},
        {"industry":"Food","slug":"multisector","title":"AI adoption","points":98},
        {"industry":"Food","slug":"food-ai","tags":["AI Models"],"points":90},
        {"industry":"Economy","slug":"related","tags":["Food"],"points":88}
    ]);
    let pin =
        json!({"categories":[" Food "],"title":"Café menu prices","tags":[{"name":"Chocolate"}]});
    let panels = rows.as_array().unwrap();
    let slugs = ranked(&pin, panels)
        .into_iter()
        .map(|p| field(p, "slug"))
        .collect::<Vec<_>>();
    assert_eq!(
        slugs,
        [
            "wb-cocoa-price",
            "wb-arabica-coffee-price",
            "food",
            "food-2",
            "short"
        ]
    );
    let mut html = String::new();
    render(&mut html, &pin, panels);
    assert_eq!(
        html.split("Show more (2)")
            .next()
            .unwrap()
            .matches("desk-card")
            .count(),
        3
    );
    assert_eq!(html.matches("Food forecasts →").count(), 1);
    assert!(html.contains(r#"href="/forecasts/food""#));
    assert!(html.contains("desk-dialog"));
}

#[test]
fn ai_models_can_match_ai_industry_and_promote_gpu_charts() {
    let rows = json!([
        {"industry":"AI","slug":"ai-adoption","points":100},
        {"industry":"AI","slug":"ornn-gpu-rental-price","points":4}
    ]);
    let panels = rows.as_array().unwrap();
    let mut pin = json!({"tags":[{"name":"AI Models"}]});
    assert_eq!(ranked(&pin, panels)[0]["slug"], "ai-adoption");
    pin["title"] = json!("H100 rental");
    assert_eq!(ranked(&pin, panels)[0]["slug"], "ornn-gpu-rental-price");
    let mut html = String::new();
    render(&mut html, &json!({"title":"H100"}), panels);
    assert!(html.is_empty());
}
