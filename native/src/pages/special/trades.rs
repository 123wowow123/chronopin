use super::*;
use std::collections::BTreeSet;
use std::fmt::Write;

// Keep whole filings together. Aggregate distinct ticker counts per filing,
// while retaining the dates, source and amount range of each disclosed line.
const TRADES: &str = r#"
SELECT row_to_json(f) FROM (
    SELECT p.id,p.name::text AS person,p.slug,p."photoUrl" AS photo,
           max(t."filedDate") AS filed,t."filingId" AS filing,
           json_agg(json_build_object(
             'kind',t."txType",'day',t."txDate",'ticker',t.ticker,
             'asset',t.asset,'low',t."amountLow",'high',t."amountHigh",'source',t."sourceUrl",
             'committee',CASE WHEN $4::date IS NULL THEN (SELECT string_agg(DISTINCT pc.name,', ') FROM "PersonCommittee" pc
                 WHERE pc."personId"=p.id AND coalesce(ts.sector,t.sector)=ANY(pc.sectors)) END)
             ORDER BY t."txDate" DESC,t.id DESC) AS lines
    FROM "PersonTrade" t JOIN "Person" p ON p.id=t."personId"
    LEFT JOIN "TickerSector" ts ON ts.ticker=t.ticker
    WHERE t."filedDate" BETWEEN coalesce($4::date,current_date)-($1::int-1) AND coalesce($4::date,current_date)
      AND ($2::text='' OR strpos(lower(concat_ws(' ',p.name,t.ticker,t.asset)),lower($2))>0)
      AND ($3::int=0
        OR EXISTS(SELECT FROM "PersonTradeWatch" w WHERE w."userId"=$3 AND w."personId"=p.id AND w."utcDeletedDateTime" IS NULL)
        OR EXISTS(SELECT FROM "PersonTradeWatchAll" w WHERE w."userId"=$3 AND w."utcDeletedDateTime" IS NULL))
    GROUP BY p.id,t."filingId"
    ORDER BY filed DESC,p.id,t."filingId"
) f"#;

// Use the original forecast known before Friday, never a subsequent
// revision. The last known close accounts for the New York session and DST.
const OUTLOOK: &str = r#"
SELECT row_to_json(pick) FROM (
    SELECT h."weekOf" AS week,h.side,h.symbol,h.name,h.rationale,
           ny.picked::date AS picked,
           greatest(h."weekOf"-1,ny.picked::date-CASE WHEN ny.picked::time<time '16:00' THEN 1 ELSE 0 END) AS known,
           h."weekOf"+6 AS sunday,
           now() < ((h."weekOf"+4)+time '21:00') AT TIME ZONE 'UTC' AS open,
           CASE WHEN f."utcCreatedDateTime" < ((h."weekOf"+4)+time '20:00') AT TIME ZONE 'UTC'
                THEN f."predictedPct" END AS forecast,
           f."latestPredictedPct" AS revised,
           (SELECT json_agg(json_build_object('id',p.id,'title',p.title) ORDER BY e.ord)
            FROM jsonb_array_elements(h.evidence) WITH ORDINALITY e(item,ord)
            JOIN "Pin" p ON p.id=CASE WHEN e.item->>'pinId' ~ '^[1-9][0-9]{0,9}$' THEN (e.item->>'pinId')::bigint END
            WHERE p."utcDeletedDateTime" IS NULL AND ($3::int=0 OR (
              NOT EXISTS(SELECT FROM "UserBlock" WHERE ("blockerId","blockedId") IN (($3,p."userId"),(p."userId",$3)))
              AND NOT EXISTS(SELECT FROM "CompanyBlock" WHERE "userId"=$3 AND "companyId"=p."companyId")))) AS evidence
    FROM "StockOutlookHistory" h
    CROSS JOIN LATERAL (SELECT h."utcPickedDateTime" AT TIME ZONE 'America/New_York' AS picked) ny
    LEFT JOIN "StockWeekForecast" f ON f.symbol=h.symbol AND f."weekOf"=h."weekOf"
    WHERE h."weekOf">=current_date-($1::int-1)
      AND ($2::text='' OR strpos(lower(concat_ws(' ',h.name,h.symbol)),lower($2))>0)
    ORDER BY week DESC,h.side DESC,h."utcPickedDateTime" DESC,h.symbol
) pick"#;

fn ticker(symbol: &str) -> String {
    format!(
        r#"<a data-trade-ticker="{}" href="/search?q=ticker%3A{}">{}</a>"#,
        esc(symbol),
        component(symbol),
        esc(symbol)
    )
}
fn money(value: f64) -> String {
    let (factor, suffix) = if value >= 1e9 {
        (1e9, "B")
    } else if value >= 1e6 {
        (1e6, "M")
    } else if value >= 1e3 {
        (1e3, "K")
    } else {
        (1., "")
    };
    let v = format!("{:.1}", value / factor);
    format!("\u{24}{}{suffix}", v.trim_end_matches(".0"))
}
fn day_label(day: &str) -> String {
    NaiveDate::parse_from_str(day, "%Y-%m-%d")
        .map(|date| date.format("%b %-d, %Y").to_string())
        .unwrap_or_default()
}
fn filter_bar(out: &mut String, q: &str, days: i32) {
    let _ = write!(
        out,
        r#"<form class="trade-filter"><label>Search <input type="search" name="q" value="{}"></label><label>Past days <input type="number" name="days" min="1" max="3650" value="{days}"></label><button>Apply</button></form>"#,
        esc(q)
    );
}

pub(super) async fn page(
    State(app): State<App>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    Query(mut params): Query<Params>,
) -> Result<Response> {
    let watched = uri.path() == "/notifications/trades";
    let outlook = uri.path().ends_with("/outlook");
    let title = if outlook {
        "How past outlooks fared"
    } else {
        "Notable trades"
    };
    let path = if watched {
        "/notifications/trades"
    } else if outlook {
        "/trades/outlook"
    } else {
        "/trades"
    };
    // A notification can point past the first 50 filings. Keep the selected day
    // together on the landing page, but leave normal paging and filters alone.
    let focus = params
        .remove("day")
        .filter(|_| !outlook && !params.contains_key("offset") && !params.contains_key("days"))
        .and_then(|s| s.parse::<NaiveDate>().ok())
        .filter(|day| {
            (0..28).contains(
                &(Utc::now().with_timezone(&zone(&headers)).date_naive() - *day).num_days(),
            )
        })
        .map(|day| day.to_string());
    let q = params.get("q").map(|s| s.trim()).unwrap_or("");
    let defaults = if outlook { 365 } else { 28 };
    let days = params
        .get("days")
        .and_then(|s| s.parse::<i32>().ok())
        .unwrap_or(defaults)
        .clamp(1, 3650);
    let offset = params
        .get("offset")
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0)
        .clamp(0, 1000000);
    let viewer = crate::auth::viewer(&app, &headers).await?;
    if watched && viewer <= 0 {
        return Ok(Redirect::temporary(&signin::link("/login", &uri.to_string())).into_response());
    }
    // Never fall back to the public query for a signed-out watch-list request.
    let scope = if watched { viewer } else { 0i32 };
    let db = app.db().await?;
    let records = if outlook {
        db.query(OUTLOOK, &[&days, &q, &viewer]).await
    } else {
        db.query(TRADES, &[&days, &q, &scope, &None::<NaiveDate>])
            .await
    }
    .map_err(db_error)?
    .into_iter()
    .map(|r| r.get::<_, Value>(0))
    .collect::<Vec<_>>();
    let page_size = landing_size(&records, focus.as_deref());
    let mode = if outlook { "history" } else { "disclosures" };
    let mut out = format!(
        r#"<section class="trade-page {mode}" data-trade-days="{days}"><div class="trade-heading"><div class="trade-title"><a href="{}" aria-label="Back"><svg width="20" height="20" viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2"><path d="M20 12H4m7-7-7 7 7 7"/></svg></a><h1>{title}</h1></div>"#,
        if outlook {
            "/trades"
        } else if watched {
            "/notifications"
        } else {
            "/"
        }
    );
    if !outlook {
        out.push_str(r#"<form class="own-symbols" hidden><label class="sr" for="own-stock">Your tickers</label><input autocomplete="off" id="own-stock" maxlength="255" placeholder="Add my ticker" required><button>Add</button><span role="status"></span></form>"#);
    }
    let opened =
        if !q.is_empty() || days != defaults && (outlook || ![7, 14, 28, 56, 84].contains(&days)) {
            " open"
        } else {
            ""
        };
    let _ = write!(
        out,
        r#"<details class="trade-tools"{opened}><summary>Filters</summary><div><nav><a href="/trades">Recent trades</a><a href="/trades/outlook">Outlook history</a><a href="/notifications/trades">Watched trades</a></nav>"#
    );
    filter_bar(&mut out, q, days);
    if !outlook && viewer > 0 {
        let on=db.query_opt(r#"SELECT 1 FROM "PersonTradeWatchAll" WHERE "userId"=$1 AND "utcDeletedDateTime" IS NULL"#,&[&viewer]).await.map_err(db_error)?.is_some();
        let (method, label) = if on {
            ("DELETE", "Stop watching all trades")
        } else {
            ("POST", "Watch all trades")
        };
        let _ = write!(
            out,
            r#"<form action="/api/people/trade-watch" method="post" data-request="trade-watch" data-method="{method}"><button disabled>{label}</button><p role="status"></p></form><script defer src="/assets/forms.js"></script>"#
        );
    }
    out.push_str("</div></details></div>");
    if outlook {
        history(&mut out, &records, offset as usize);
    } else {
        if viewer > 0 {
            out.push_str(r#"<div data-own-symbols>"#);
            for r in db.query(r#"SELECT symbol::text FROM "OwnTicker" WHERE "userId"=$1 ORDER BY "utcCreatedDateTime",symbol"#,&[&viewer]).await.map_err(db_error)?{
                let s=r.get::<_,String>(0);
                let _=write!(out,r#"<span>{}<button type="button" data-remove-ticker="{}" aria-label="Remove {}">×</button></span>"#,ticker(&s),esc(&s),esc(&s));
            }
            out.push_str("</div>");
        }
        if !watched {
            match db.query(weekly::PICKS, &[]).await {
                Ok(rows) => weekly::panel(&mut out, rows.iter().map(|r| r.get::<_, Value>(0))),
                Err(err) => {
                    db_error(err);
                }
            }
        } else {
            out.push_str(r#"<p class="trade-scope">Showing disclosures from people you watch. <a href="/trades">See all trades</a></p>"#);
        }
        spans(&mut out, &params, days, path);
        feed(&mut out, &records, offset as usize, focus.as_deref());
    }
    out.push_str(&dashboard::pager(
        &params,
        path,
        offset,
        page_size as i64,
        records.len() as i64,
    ));
    out.push_str("</section>");
    Ok(doc(title, q, &out).into_response())
}

fn spans(out: &mut String, params: &Params, days: i32, path: &str) {
    out.push_str(r#"<nav class="trade-spans" aria-label="Notable trades">"#);
    let mut query_params = params.clone();
    query_params.remove("offset");
    for weeks in [1, 2, 4, 8, 12] {
        query_params.insert("days".into(), (weeks * 7).to_string());
        let current = if days == weeks * 7 {
            r#" aria-current="page""#
        } else {
            ""
        };
        let _ = write!(
            out,
            r#"<a href="{path}?{}"{current}>{weeks}w</a>"#,
            esc(&query(&query_params))
        );
    }
    out.push_str("</nav>");
}

#[derive(Default)]
struct Side<'a> {
    tickers: BTreeMap<&'a str, f64>,
    assets: BTreeSet<&'a str>,
    count: usize,
    total: f64,
}
#[derive(Default)]
struct Rank {
    people: BTreeSet<i64>,
    value: f64,
}
type Ranking<'a> = BTreeMap<&'a str, Rank>;
struct Filing<'a> {
    row: &'a Value,
    sides: [Side<'a>; 2],
    conflicts: BTreeMap<&'a str, &'a str>,
}

fn filing(row: &Value) -> Filing<'_> {
    let mut sides = [Side::default(), Side::default()];
    let mut conflicts = BTreeMap::new();
    for line in items(row, "lines") {
        let side = match field(line, "kind") {
            "purchase" => &mut sides[0],
            "sale" | "partial" => &mut sides[1],
            _ => continue,
        };
        let low = line["low"].as_f64().unwrap_or_default();
        let amount = (low + line["high"].as_f64().unwrap_or(low)) / 2.;
        side.total += amount;
        let symbol = field(line, "ticker");
        if symbol.is_empty() {
            side.assets.insert(field(line, "asset"));
            side.count += 1;
        } else {
            if !side.tickers.contains_key(symbol) {
                side.count += 1;
            }
            *side.tickers.entry(symbol).or_default() += amount;
            let committee = field(line, "committee");
            if !committee.is_empty() {
                conflicts.insert(symbol, committee);
            }
        }
    }
    Filing {
        row,
        sides,
        conflicts,
    }
}

fn ranking(out: &mut String, rankings: &[Ranking<'_>; 2], conflicts: &BTreeMap<&str, &str>) {
    out.push_str(r#"<div class="trade-rank">"#);
    for (i, (title, tone)) in [("Buys", "buy"), ("Sells", "sell")].into_iter().enumerate() {
        let _ = write!(out, r#"<section class="{tone}"><h2>{title}</h2><ol>"#);
        let mut list = rankings[i].iter().collect::<Vec<_>>();
        list.sort_by(|(_, a), (_, b)| {
            b.people
                .len()
                .cmp(&a.people.len())
                .then(b.value.total_cmp(&a.value))
        });
        if list.is_empty() {
            out.push_str("<li>—</li>");
        }
        for (index, (symbol, rank)) in list.iter().enumerate() {
            if index == 18 {
                out.push_str("</ol><details><summary>Show more</summary><ol>");
            }
            let both = if rankings[1 - i].contains_key(*symbol) {
                r#" class="trade-both""#
            } else {
                ""
            };
            let _ = write!(
                out,
                r#"<li{both}><small>{}</small>{}"#,
                rank.people.len(),
                ticker(symbol)
            );
            if let Some(name) = conflicts.get(*symbol) {
                let _ = write!(
                    out,
                    r#"<span class="trade-warning" title="Possible conflict of interest · {}">⚠</span>"#,
                    esc(name)
                );
            }
            if rank.value > 0. {
                let _ = write!(out, "<small>{}</small>", money(rank.value));
            }
            out.push_str("</li>");
        }
        out.push_str("</ol>");
        if list.len() > 18 {
            out.push_str("</details>");
        }
        out.push_str("</section>");
    }
    out.push_str("</div>");
}

// The bell's totals must cover the entire day, including filings outside
// the latest 30 notifications. Use the same watch rules and counting as the feed.
pub(in crate::pages) async fn day_filings(
    app: &App,
    viewer: i32,
    day: NaiveDate,
) -> Result<Vec<Value>> {
    let db = app.db().await?;
    Ok(db
        .query(TRADES, &[&1i32, &"", &viewer, &day])
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|r| r.get(0))
        .collect())
}

#[derive(Default)]
pub(in crate::pages) struct DaySide<'a> {
    pub count: usize,
    pub tickers: BTreeSet<&'a str>,
    pub assets: BTreeSet<&'a str>,
}

pub(in crate::pages) fn totals(records: &[Value]) -> [DaySide<'_>; 2] {
    let mut totals = [DaySide::default(), DaySide::default()];
    for row in records {
        for (total, side) in totals.iter_mut().zip(filing(row).sides) {
            total.count += side.count;
            total.tickers.extend(side.tickers.into_keys());
            total
                .assets
                .extend(side.assets.into_iter().filter(|name| !name.is_empty()));
        }
    }
    totals
}

fn landing_size(records: &[Value], focus: Option<&str>) -> usize {
    let Some(day) = focus else {
        return 50;
    };
    let end = records.partition_point(|row| field(row, "filed") >= day);
    end.max(1).div_ceil(50) * 50
}

fn feed(out: &mut String, records: &[Value], offset: usize, focus: Option<&str>) {
    let filings = records.iter().map(filing).collect::<Vec<_>>();
    let mut counts = [0usize; 2];
    let mut people = BTreeSet::new();
    let mut rankings = [Ranking::new(), Ranking::new()];
    let mut warnings = BTreeMap::new();
    for f in &filings {
        people.insert(id(f.row));
        warnings.extend(f.conflicts.iter().map(|(k, v)| (*k, *v)));
        for (i, side) in f.sides.iter().enumerate() {
            counts[i] += side.count;
            for (&symbol, amount) in &side.tickers {
                let rank = rankings[i].entry(symbol).or_default();
                rank.people.insert(id(f.row));
                rank.value += amount;
            }
        }
    }
    let _ = write!(
        out,
        r#"<div class="trade-overview"><div class="trade-summary">
       <div class="buy"><strong>{}</strong>Buys</div><div class="sell"><strong>{}</strong>Sells</div><div><strong>{}</strong>People</div></div>"#,
        counts[0],
        counts[1],
        people.len()
    );
    ranking(out, &rankings, &warnings);
    out.push_str(r#"<div class="volume-panels" hidden>"#);
    for (tone, title) in [
        ("buy", "Bullish · High-volume up days"),
        ("sell", "Bearish · High-volume down days"),
    ] {
        let _ = write!(
            out,
            r#"<section class="{tone}" aria-labelledby="volume-{tone}">
<details class="volume-info"><summary title="About this list"><h2 id="volume-{tone}">{title}
<svg viewBox="0 0 24 24" role="img" aria-label="About this list"><circle cx="12" cy="12" r="9"/><path d="M12 11v5M12 8h.01"/></svg></h2></summary>
<div><p>These stocks closed {} on at least twice their average volume over the previous 50 sessions. Each row shows the newest qualifying day. The count beside a ticker includes all qualifying days in this period.</p>
<p>Gray tickers appear in both lists. Purple marks your tickers. A warning marks a possible committee conflict.</p>
<p>Change compares that day’s close with the previous close. Since % measures the move from that day to the latest close. Up and down count the intervening sessions.</p>
<p>Above 200W compares the latest price with the average of 200 weekly closes. This week shows the original forecast and the actual move since last week’s close. Hover or focus the forecast for updates.</p>
<p>Streak counts consecutive higher or lower closes. Searches shows hourly Google search interest over three days, relative to its peak. A dash means data is unavailable.</p></div></details>
<div data-volume-list id="volume-{tone}-list"></div></section>"#,
            if tone == "buy" { "higher" } else { "lower" }
        );
    }
    out.push_str("</div></div>");
    if let Some(day) = focus
        && !records.iter().any(|r| field(r, "filed") == day)
    {
        let _ = write!(
            out,
            r#"<p class="trade-empty" id="trades-{}"><time datetime="{}">{}</time> · No filings for this day.</p>"#,
            esc(day),
            esc(day),
            day_label(day)
        );
        if filings.is_empty() {
            return;
        }
    }
    if offset >= filings.len() {
        out.push_str(r#"<p class="trade-empty">No matching filings for this period.</p>"#);
        return;
    }
    let shown = &filings[offset..(offset + landing_size(records, focus)).min(filings.len())];
    for group in shown.chunk_by(|a, b| a.row["filed"] == b.row["filed"]) {
        let day = field(group[0].row, "filed");
        let weekday = day
            .parse::<NaiveDate>()
            .map(|d| d.format("%A").to_string())
            .unwrap_or_default();
        let _ = write!(
            out,
            r#"<section class="trade-day" id="trades-{0}"><div><h2 data-weekday="{0}">{weekday}</h2>"#,
            esc(day)
        );
        for (i, (label, tone)) in [("Buys", "buy"), ("Sells", "sell")].into_iter().enumerate() {
            let n = group.iter().map(|f| f.sides[i].count).sum::<usize>();
            let total = group.iter().map(|f| f.sides[i].total).sum::<f64>();
            let _ = write!(
                out,
                r#"<span class="{tone}">{label} {n} · {}</span>"#,
                money(total)
            );
        }
        let _ = write!(
            out,
            r#"<time datetime="{}">{}</time></div><ul>"#,
            esc(day),
            day_label(day)
        );
        for f in group {
            disclosure(out, f);
        }
        out.push_str("</ul></section>");
    }
}

fn disclosure(out: &mut String, f: &Filing<'_>) {
    let r = f.row;
    out.push_str("<li>");
    let photo = field(r, "photo");
    if safe_url(photo) {
        let _ = write!(
            out,
            r#"<img src="{}" alt="" loading="lazy" referrerpolicy="no-referrer">"#,
            esc(photo)
        );
    } else {
        out.push_str(r#"<span class="no-photo" aria-hidden="true"><svg viewBox="0 0 24 24"><circle cx="12" cy="8" r="4"/><path d="M4 21a8 8 0 0 1 16 0"/></svg></span>"#);
    }
    let name = field(r, "person");
    let _ = write!(
        out,
        r#"<div><div class="trade-person"><a href="/person/{}#trades">{}</a>"#,
        component(field(r, "slug")),
        esc(name)
    );
    for (side, tone) in f.sides.iter().zip(["buy", "sell"]) {
        if side.total > 0. {
            let _ = write!(out, r#"<span class="{tone}">{}</span>"#, money(side.total));
        }
    }
    out.push_str("</div>");
    for (side, (label, tone)) in f.sides.iter().zip([("Buys", "buy"), ("Sells", "sell")]) {
        if side.count == 0 {
            continue;
        }
        let _ = write!(
            out,
            r#"<div class="trade-chips {tone}"><span class="sr">{label}</span>"#
        );
        let mut symbols = side.tickers.keys().copied().collect::<Vec<_>>();
        symbols.sort_by_key(|s| !f.conflicts.contains_key(s));
        for symbol in symbols {
            if let Some(committee) = f.conflicts.get(symbol) {
                let _ = write!(
                    out,
                    r#"<span title="Possible conflict of interest · {}">⚠ {}</span>"#,
                    esc(committee),
                    ticker(symbol)
                );
            } else {
                out.push_str(&ticker(symbol));
            }
        }
        for asset in &side.assets {
            let _ = write!(out, "<span>{}</span>", esc(asset));
        }
        out.push_str("</div>");
    }
    if !f.conflicts.is_empty() {
        let _ = write!(
            out,
            r#"<small class="trade-warning">Possible conflict of interest · {}</small>"#,
            esc(&f
                .conflicts
                .values()
                .copied()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>()
                .join(", "))
        );
    }
    let lines = items(r, "lines");
    let _ = write!(
        out,
        r#"<details class="trade-lines"><summary>Filing details · {}</summary>"#,
        lines.len()
    );
    for line in lines {
        let _ = write!(
            out,
            "<p>{} · {} · {} · ",
            day_label(field(line, "day")),
            esc(field(line, "kind")),
            esc(field(line, "asset"))
        );
        for key in ["low", "high"] {
            if let Some(value) = line[key].as_f64() {
                if key == "high" {
                    out.push('–');
                }
                let _ = write!(out, "\u{24}{value:.0}");
            }
        }
        let source = field(line, "source");
        if safe_url(source) {
            let _ = write!(
                out,
                r#" <a href="{}" target="_blank" rel="noopener noreferrer">Source ↗</a>"#,
                esc(source)
            );
        }
        out.push_str("</p>");
    }
    out.push_str("</details></div></li>");
}

fn history(out: &mut String, records: &[Value], offset: usize) {
    out.push_str(r#"<p>Each week’s top bullish and bearish picks compared with the change from the last known close when the pick was made to that week’s final close. Projections use public data and are for information only.</p>"#);
    if offset >= records.len() {
        out.push_str(r#"<p class="trade-empty">No past outlooks for this period.</p>"#);
        return;
    }
    out.push_str(r#"<dl class="trade-scores">"#);
    for (side, tone) in [("bullish", "buy"), ("bearish", "sell")] {
        let _ = write!(
            out,
            r#"<div data-score="{side}"><dt><strong class="{tone}">Top {side}</strong><span>Awaiting prices</span></dt><dd>–</dd></div>"#
        );
    }
    out.push_str("</dl>");
    for week in
        records[offset..(offset + 50).min(records.len())].chunk_by(|a, b| a["week"] == b["week"])
    {
        let stamp = field(&week[0], "week");
        let open = week[0]["open"] == true;
        let _ = write!(
            out,
            r#"<section class="trade-week" data-week="{}" data-open="{open}"><h2>Week of {} {}</h2><ul>"#,
            esc(stamp),
            day_label(stamp),
            if open {
                "<small>In progress</small>"
            } else {
                ""
            }
        );
        for pick in week {
            let side = esc(field(pick, "side"));
            let symbol = field(pick, "symbol");
            let tone = if side == "bullish" { "buy" } else { "sell" };
            let _ = write!(
                out,
                r#"<li data-side="{side}" data-known="{}" data-sunday="{}"><div><b class="{tone}">Top {side}</b>{}<small>{}</small><small>Predicted {}</small><span>"#,
                esc(field(pick, "known")),
                esc(field(pick, "sunday")),
                ticker(symbol),
                esc(field(pick, "name")),
                day_label(field(pick, "picked"))
            );
            for (key, label) in [("forecast", "Forecast"), ("revised", "Revised")] {
                if let Some(v) = pick[key].as_f64() {
                    let _ = write!(out, "{label} {v:+.1}% · ");
                }
            }
            let _ = write!(
                out,
                r#"Actual <span data-actual>—</span></span></div><p>{}</p>"#,
                esc(field(pick, "rationale"))
            );
            for pin in items(pick, "evidence") {
                let _ = write!(
                    out,
                    r#"<a href="{}">{}</a> "#,
                    href(pin),
                    esc(field(pin, "title"))
                );
            }
            out.push_str("</li>");
        }
        out.push_str("</ul></section>");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filing_counts_one_ticker_per_side_but_sums_every_line() {
        let row = json!({"id":1,"person":"A","slug":"a","filed":"2026-04-18","lines":[
            {"kind":"purchase","ticker":"AAA","low":10,"high":20},
            {"kind":"purchase","ticker":"AAA","low":25},
            {"kind":"sale","ticker":"AAA","low":30,"source":"javascript:x"},
            {"kind":"partial","asset":"<Bond>","low":15}
        ]});
        let f = filing(&row);
        assert_eq!((f.sides[0].count, f.sides[0].total), (1, 40.));
        assert_eq!((f.sides[1].count, f.sides[1].total), (2, 45.));
        let mut out = String::new();
        feed(&mut out, &[row.clone(), row], 0, None);
        assert_eq!(out.matches("class=\"trade-day\"").count(), 1);
        assert_eq!(out.matches("class=\"volume-info\"").count(), 2);
        for side in ["buy", "sell"] {
            assert!(out.contains(&format!(r#"id="volume-{side}-list""#)));
            assert!(out.contains(&format!(r#"aria-labelledby="volume-{side}""#)));
        }
        assert!(out.contains("/person/a#trades") && out.contains("ticker%3AAAA"));
        assert!(!out.contains("javascript:") && !out.contains("<Bond>"));
    }

    #[test]
    fn notification_link_reaches_entire_day_across_page_boundary() {
        let mut records = vec![json!({"filed":"2026-04-19"}); 51];
        records.extend(vec![json!({"filed":"2026-04-18"}); 51]);
        let day = Some("2026-04-18");
        assert_eq!(landing_size(&records, day), 150);
        assert_eq!(landing_size(&records, None), 50);
        let mut out = String::new();
        feed(&mut out, &records, 0, day);
        assert_eq!(out.matches(r#"id="trades-2026-04-18""#).count(), 1);
        out.clear();
        feed(&mut out, &[], 0, day);
        assert!(out.contains(r#"id="trades-2026-04-18""#));
    }

    #[test]
    fn week_links_reset_offset_and_history_keeps_missing_prices_unscored() {
        let mut out = String::new();
        spans(
            &mut out,
            &Params::from([("offset".into(), "50".into()), ("q".into(), "Tech".into())]),
            28,
            "/notifications/trades",
        );
        assert_eq!(out.matches("/notifications/trades?").count(), 5);
        assert!(out.contains("q=Tech") && !out.contains("offset"));
        let p = json!({"symbol":"ABC","week":"2026-03-16","known":"2026-03-17","side":"bullish","forecast":2.5,"evidence":[{"id":1,"title":"Sample"}]});
        history(&mut out, &[p.clone(), p], 0);
        assert_eq!(out.matches("class=\"trade-week\"").count(), 1);
        assert!(
            out.contains("Forecast +2.5%")
                && out.contains("/pin/1/sample")
                && out.contains("data-actual>—")
        );
    }
}
