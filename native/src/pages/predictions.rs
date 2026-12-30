use super::*;

const SOURCES: [&str; 3] = ["Kalshi", "Polymarket", "Polymarket US"];
const RECORDS: &str = r#"
SELECT row_to_json(v) FROM (
  SELECT p.id,p.title,p."dateConfidence",p."utcStartDateTime",p."originalStartDate",
    r."marketUrl",r.source,r.question,r.outcomes,r."finalOutcomes",r.volume,r.status,r.basis,
    r."utcSnapshotDateTime",r."utcResolvedDateTime",
    (SELECT m."thumbName" FROM "PinMedium" x JOIN "Medium" m ON m.id=x."mediumId"
       WHERE x."pinId"=p.id AND x."utcDeletedDateTime" IS NULL AND m."thumbName" IS NOT NULL
       ORDER BY x.weight DESC,m.id LIMIT 1) AS "thumbName"
  FROM "PredictionRecord" r JOIN "Pin" p ON p.id=r."pinId"
  WHERE p."utcDeletedDateTime" IS NULL AND ($1::text IS NULL OR r.source=$1)
    AND ($2::int=0 OR (
      NOT EXISTS(SELECT FROM "UserBlock" WHERE ("blockerId","blockedId") IN (($2,p."userId"),(p."userId",$2)))
      AND NOT EXISTS(SELECT FROM "CompanyBlock" WHERE "userId"=$2 AND "companyId"=p."companyId")))
  ORDER BY COALESCE(r."utcResolvedDateTime",r."utcSnapshotDateTime") DESC,r.id DESC
) v"#;

fn exchange(params: &Params) -> Option<&str> {
    params
        .get("exchange")
        .map(String::as_str)
        .filter(|s| SOURCES.contains(s))
}

pub(super) async fn page(
    State(app): State<App>,
    headers: HeaderMap,
    Query(params): Query<Params>,
) -> Result<Html<String>> {
    let viewer = crate::auth::viewer(&app, &headers).await?;
    if [
        "q",
        "f",
        "offset",
        "sort",
        "created_within",
        "created_since",
        "predicted",
    ]
    .iter()
    .any(|k| params.contains_key(*k))
    {
        return search::listing(&app,&params,zone(&headers),viewer,"Predictions","/predictions",r#"EXISTS(SELECT FROM "PinTag" x WHERE x."pinId"=p.id AND x.name IN ('Predicted','Prediction Market'))"#).await;
    }
    let source = exchange(&params);
    let db = app.db().await?;
    let mut rows = db
        .query(RECORDS, &[&source, &viewer])
        .await
        .map_err(crate::db_error)?
        .iter()
        .map(|r| r.get::<_, Value>(0))
        .collect::<Vec<_>>();
    if let Some(lang) = locale::current() {
        let mut titles = BTreeMap::new();
        for row in &rows {
            titles
                .entry(id(row) as i32)
                .or_insert_with(|| json!({"id":id(row),"title":row["title"]}));
        }
        let ids = titles.keys().copied().collect::<Vec<_>>();
        let mut pins = titles.into_values().collect::<Vec<_>>();
        timeline::translate(&db, &mut pins, &ids, Some(lang)).await?;
        for row in &mut rows {
            if let Ok(i) = ids.binary_search(&(id(row) as i32)) {
                row["originalTitle"] = row["title"].clone();
                row["title"] = pins[i]["title"].clone();
            }
        }
    }
    Ok(doc("Prediction track record", "", &report(&rows, source)))
}

#[derive(Default)]
struct Bucket {
    count: usize,
    probability: f64,
    winners: usize,
}
#[derive(Default)]
struct Summary {
    markets: usize,
    forecasts: usize,
    error: f64,
    favorites: usize,
    hits: usize,
    buckets: [Bucket; 5],
}
struct Market<'a> {
    row: &'a Value,
    favorite: Option<(&'a str, f64)>,
    won: Option<bool>,
}

fn odds(o: &Value) -> Option<(&str, f64)> {
    let p = o["probability"].as_f64()?;
    let label = o["label"].as_str()?;
    (!label.is_empty() && (0.0..=1.0).contains(&p)).then_some((label, p))
}

fn score<'a>(row: &'a Value, summary: &mut Summary) -> Market<'a> {
    let mut prices = items(row, "outcomes")
        .iter()
        .filter_map(odds)
        .collect::<Vec<_>>();
    prices.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut entry = Market {
        row,
        favorite: prices.first().copied(),
        won: None,
    };
    if row["status"] != "resolved" {
        return entry;
    }
    // A binary market contributes one forecast. Multi-outcome markets
    // contribute each decisively settled outcome.
    if prices.len() <= 2 {
        prices.truncate(1);
    }
    let prior = summary.forecasts;
    for (i, (name, p)) in prices.into_iter().enumerate() {
        let Some((_, result)) = items(row, "finalOutcomes")
            .iter()
            .filter_map(odds)
            .find(|(label, _)| *label == name)
        else {
            continue;
        };
        if result > 0.01 && result < 0.99 {
            continue;
        }
        let won = result >= 0.99;
        if i == 0 {
            entry.won = Some(won);
            summary.favorites += 1;
            summary.hits += usize::from(won);
        }
        summary.forecasts += 1;
        summary.error += (p - if won { 1. } else { 0. }).powi(2);
        let bucket = &mut summary.buckets[((p * 5.) as usize).min(4)];
        bucket.count += 1;
        bucket.probability += p;
        bucket.winners += usize::from(won);
    }
    summary.markets += usize::from(summary.forecasts > prior);
    entry
}

fn percent(f: f64) -> String {
    format!("{}%", (f * 100.).round() as u32)
}

fn board(out: &mut String, s: &Summary, open: Option<usize>) {
    let mut tiles = vec![
        ("settled markets", s.markets.to_string()),
        (
            "favorites that came true",
            if s.favorites > 0 {
                percent(s.hits as f64 / s.favorites as f64)
            } else {
                "–".into()
            },
        ),
        (
            "Brier score",
            if s.forecasts > 0 {
                format!("{:.3}", s.error / s.forecasts as f64)
            } else {
                "–".into()
            },
        ),
    ];
    if let Some(n) = open {
        out.push_str("<h2>Recorded live</h2>");
        tiles.push(("markets still open", n.to_string()));
    } else {
        out.push_str("<h2>Settled before we recorded them</h2><p>These markets had already closed when we recorded them. We use the exchange’s price seven days before closing.</p>");
    }
    out.push_str("<dl>");
    for (label, value) in tiles {
        let _ = write!(
            out,
            "<div><dt>{}</dt><dd>{value}</dd></div>",
            translated(label)
        );
    }
    out.push_str("</dl>");
    if open.is_some() {
        out.push_str(r#"<p class="score-note">A Brier score of 0 is perfect. Always predicting 50% would score 0.25.</p>"#);
    }
    if s.forecasts == 0 {
        return;
    }
    out.push_str(r#"<section class="calibration"><h3>Were the odds honest?</h3><p>When markets said 80%, did it happen about 80% of the time? Outcomes are grouped by the chance the market gave them.</p>
    <table><thead><tr><th>Market said</th><th>Happened</th><th>Outcomes</th></tr></thead><tbody>"#);
    for (i, b) in s.buckets.iter().enumerate().filter(|(_, b)| b.count > 0) {
        let hit = percent(b.winners as f64 / b.count as f64);
        let mean = percent(b.probability / b.count as f64);
        let _ = write!(
            out,
            r#"<tr><td>{}%–{}%</td><td><span class="forecast-bar" style="--rate:{hit};--mean:{mean}" role="img" aria-label="Average forecast {mean}"></span>{hit}</td><td>{}</td></tr>"#,
            i * 20,
            (i + 1) * 20,
            b.count
        );
    }
    out.push_str("</tbody></table><small>The bar shows how often the outcome occurred. The tick marks the average forecast.</small></section>");
}

fn date<'a>(row: &'a Value, key: &str) -> &'a str {
    field(row, key).get(..10).unwrap_or_default()
}

fn market(out: &mut String, m: &Market<'_>) {
    let row = m.row;
    let (tone, badge) = match (field(row, "status"), m.won) {
        ("void", _) => ("void", "Void"),
        ("resolved", Some(true)) => ("hit", "Favorite won"),
        ("resolved", Some(false)) => ("miss", "Upset"),
        ("resolved", None) => ("void", "Settled"),
        _ => ("open", ""),
    };
    let _ = write!(out, r#"<li class="{tone}"><div><strong>"#);
    let url = field(row, "marketUrl");
    let question = esc(field(row, "question"));
    if safe_url(url) && crate::extra::market_key(url).is_some() {
        let _ = write!(
            out,
            r#"<a href="{}" target="_blank" rel="noopener noreferrer">{question}</a>"#,
            esc(url)
        );
    } else {
        out.push_str(&question);
    }
    let _ = write!(out, r#"</strong><b>{badge}</b></div>"#);
    if let Some((name, p)) = m.favorite {
        let pct = percent(p);
        let _ = write!(
            out,
            r#"<span class="forecast-bar" aria-hidden="true" style="--rate:{pct}"></span>Favorite when recorded · {} at {pct}"#,
            esc(name)
        );
    }
    if row["status"] == "resolved" {
        let winners = items(row, "finalOutcomes")
            .iter()
            .filter_map(odds)
            .filter(|(_, p)| *p >= 0.99)
            .map(|(label, _)| esc(label))
            .collect::<Vec<_>>();
        if !winners.is_empty() {
            let _ = write!(out, " · <strong>Settled · {}</strong>", winners.join(", "));
        }
    }
    let source = field(row, "source");
    let tag = if source.contains(' ') {
        format!("tag:\"{source}\"")
    } else {
        format!("tag:{source}")
    };
    let stamp = if row["basis"] == "historical" {
        "Odds seven days before close"
    } else {
        "Odds recorded"
    };
    let _ = write!(
        out,
        r#"<small><a href="/search?q={}">{}</a> {stamp} {}"#,
        component(&tag),
        esc(source),
        esc(date(row, "utcSnapshotDateTime"))
    );
    let end = date(row, "utcResolvedDateTime");
    if !end.is_empty() {
        let _ = write!(out, " · settled {}", esc(end));
    }
    if let Some(v) = row["volume"].as_f64().filter(|v| *v > 0.) {
        let _ = write!(out, " · USD {v:.0} traded");
    }
    out.push_str("</small></li>");
}
fn cards(out: &mut String, entries: &[Market<'_>], limit: usize) {
    let mut indices = HashMap::new();
    let mut groups: Vec<Vec<&Market<'_>>> = Vec::new();
    for entry in entries {
        let idx = *indices.entry(id(entry.row)).or_insert_with(|| {
            groups.push(Vec::new());
            groups.len() - 1
        });
        groups[idx].push(entry);
    }
    out.push_str(r#"<div class="market-cards">"#);
    for group in groups.into_iter().take(limit) {
        let p = group[0].row;
        let title = esc(field(p, "title"));
        let old = date(p, "originalStartDate");
        let state = match field(p, "dateConfidence") {
            "cancelled" => "Pin cancelled".into(),
            _ if !old.is_empty() && old != date(p, "utcStartDateTime") => {
                format!("Pin date moved from {}", esc(old))
            }
            "confirmed" => "Pin date confirmed".into(),
            _ => "Pin date still a prediction".into(),
        };
        let src = image_url(p).unwrap_or_else(|| "/assets/logo.svg".into());
        let _ = write!(
            out,
            r#"<article><a href="{}"><img loading="lazy" alt="" src="{}"><div><h3>{title}</h3><small>{state}</small></div></a><ul>"#,
            href(p),
            esc(&src)
        );
        for m in group {
            market(out, m);
        }
        out.push_str("</ul></article>");
    }
    out.push_str("</div>");
}

fn translated(key: &str) -> String {
    esc(locale::label(locale::current().unwrap_or("en"), key))
}

fn report(rows: &[Value], source: Option<&str>) -> String {
    let mut out = format!(
        r#"<section class="prediction-report"><div class="forecast-intro"><strong>{}</strong>
    <h1>{}</h1><p>{}</p><nav aria-label="Prediction exchanges">"#,
        translated("RECEIPTS, NOT HUNCHES"),
        translated("How our predicted pins turned out"),
        translated(
            "Every Predicted pin cites a Kalshi or Polymarket market. We record its odds when the pin cites it, never rewrite them, and mark the market settled once the exchange closes it."
        )
    );
    for value in std::iter::once(None).chain(SOURCES.into_iter().map(Some)) {
        let url = value.map_or_else(
            || "/predictions".into(),
            |s| format!("/predictions?exchange={}", component(s)),
        );
        let current = if value == source {
            r#" aria-current="page""#
        } else {
            ""
        };
        let _ = write!(
            out,
            r#"<a href="{url}"{current}>{}</a>"#,
            value.unwrap_or("Prediction Market")
        );
    }
    out.push_str("</nav>");
    let (mut live, mut history) = (Summary::default(), Summary::default());
    let (mut settled, mut historical, mut open) = (Vec::new(), Vec::new(), Vec::new());
    for r in rows {
        if r["status"] == "open" {
            open.push(score(r, &mut live));
        } else if r["basis"] == "historical" {
            historical.push(score(r, &mut history));
        } else {
            settled.push(score(r, &mut live));
        }
    }
    board(&mut out, &live, Some(open.len()));
    if settled.is_empty() {
        out.push_str(r#"<p class="forecast-empty">No live market has settled yet. Results appear as markets close. <a href="/search?q=tag%3APredicted">Explore predicted pins</a></p>"#);
    } else {
        let _ = write!(out, "<h2>Settled · {}</h2>", settled.len());
        cards(&mut out, &settled, usize::MAX);
    }
    if !open.is_empty() {
        let volume = |m: &Market<'_>| m.row["volume"].as_f64().unwrap_or_default();
        open.sort_by(|a, b| volume(b).total_cmp(&volume(a)));
        let _ = write!(out, "<h2>Still open · {}</h2>", open.len());
        cards(&mut out, &open, 60);
    }
    if history.markets > 0 {
        board(&mut out, &history, None);
        cards(&mut out, &historical, 60);
    }
    out.push_str(r#"<h2>How this is scored</h2><p>A forecast of 70% should come true about seven times in ten. We count a yes or no market once, using its leading side. For markets with more outcomes we score each settled outcome. Void markets are excluded. We score historical prices separately from the odds recorded live.</p>
    <div class="forecast-plans"><h3>Premium shows its work too</h3><p>Follow notable traders’ purchases and sales, with estimated profit and loss.</p><a href="/premium">See Premium</a></div></section>"#);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn binary_counts_once_and_void_never_counts() {
        let mut s = Summary::default();
        let mut r = json!({"status":"resolved","outcomes":[{"label":"A","probability":0.2},{"label":"B","probability":0.8}],"finalOutcomes":[{"label":"A","probability":0.01},{"label":"B","probability":0.99}]});
        assert_eq!(score(&r, &mut s).won, Some(true));
        assert!((s.error - 0.04).abs() < 1e-9);
        assert_eq!(s.buckets[4].count, 1);
        for state in ["void", "open"] {
            r["status"] = json!(state);
            assert_eq!(score(&r, &mut s).won, None);
        }
        assert_eq!((s.forecasts, s.markets, s.favorites), (1, 1, 1));
    }
    #[test]
    fn report_scopes_sources_and_groups_records_by_pin() {
        let p = Params::from([("exchange".into(), "Polymarket US".into())]);
        assert_eq!(exchange(&p), Some("Polymarket US"));
        assert_eq!(
            exchange(&Params::from([("exchange".into(), "other".into())])),
            None
        );
        let row = json!({"id":12,"title":"My Pin","question":"<script>","source":"Polymarket US","status":"open","marketUrl":"javascript:alert(1)"});
        let html = report(&[row.clone(), row], exchange(&p));
        assert_eq!(html.matches("/pin/12/my-pin").count(), 1);
        assert!(html.contains("Still open · 2") && html.contains("/search?q=tag%3APredicted"));
        assert!(!html.contains("javascript:") && !html.contains("<script>"));
    }

    #[test]
    fn multiple_outcomes_skip_ambiguous_results_and_keep_history_separate() {
        let row = json!({"id":10,"title":"Vote","status":"resolved","basis":"historical",
        "outcomes":[{"label":"A","probability":0.6},{"label":"B","probability":0.3},{"label":"C","probability":0.1}],
        "finalOutcomes":[{"label":"A","probability":0.0},{"label":"B","probability":1.0},{"label":"C","probability":0.5}]});
        let mut s = Summary::default();
        assert_eq!(score(&row, &mut s).won, Some(false));
        assert_eq!((s.forecasts, s.markets, s.hits), (2, 1, 0));
        let html = report(&[row], None);
        let (live, history) = html.split_once("Settled before we recorded them").unwrap();
        assert!(!live.contains("0.425"));
        assert!(history.contains("0.425") && history.contains("--rate:100%;--mean:30%"));
    }
}
