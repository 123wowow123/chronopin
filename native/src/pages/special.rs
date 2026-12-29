use super::*;
mod weekly;
use crate::db_error;
use std::sync::LazyLock;

static ELECTIONS: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("data/elections.json")).expect("election catalog")
});

pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/election/{year}", get(election))
        .route("/trades", get(trades))
        .route("/trades/outlook", get(trades))
        .route("/assets/weekly-outlook.js", get(weekly::script))
        .route("/advertise", get(advertise))
        .route("/premium", get(plans))
        .route("/heavy-use", get(plans))
}

async fn election(Path(year): Path<i32>) -> Result<Html<String>> {
    let data = items(&ELECTIONS, "years")
        .iter()
        .find(|v| v["year"] == year)
        .ok_or(MISSING)?;
    let title = format!("{year} US election");
    let mut body = format!(
        r#"<section class="workspace"><h1>{title}</h1><p>Chronopin archive · Checked {}</p><p>{}</p>"#,
        esc(field(&data["updated"], "checked")),
        esc(field(&data["source"], "label"))
    );
    if let Some(id) = data["pins"]["hub"].as_i64() {
        let _ = write!(body, r#"<a href="/pin/{id}">Election timeline</a>"#);
    }
    for (kind, name, url) in [
        ("senate", "Senate", "senateUrl"),
        ("house", "House", "houseUrl"),
    ] {
        let section = &data[kind];
        let _ = write!(
            body,
            "<h2>{name}</h2><p>Democrats {} · Republicans {} · Independents {} · Majority threshold {}</p>",
            section["democrats"].as_i64().unwrap_or_default(),
            section["republicans"].as_i64().unwrap_or_default(),
            section["independents"].as_i64().unwrap_or_default(),
            section["majority"].as_i64().unwrap_or_default()
        );
        let link = field(&data["source"], url);
        if safe_url(link) {
            let _ = write!(
                body,
                r#"<a href="{}">Source · {}</a>"#,
                esc(link),
                esc(field(&data["updated"], kind))
            );
        }
        if kind == "senate" {
            let rows=items(section,"races").iter().map(|r|{
                let candidates=items(r,"candidates").iter().map(|c|format!("{} ({}) {}%",field(c,"name"),field(c,"party"),c["pct"])).collect::<Vec<_>>().join(" · ");
                json!({"state":r["state"],"candidates":candidates,"winner":r["winner"],"counted_pct":r["pctIn"]})
            }).collect::<Vec<_>>();
            body.push_str(&dashboard::table(&rows));
        } else {
            body.push_str(&dashboard::table(items(section, "states")));
            body.push_str("<h2>Battleground districts</h2>");
            body.push_str(&dashboard::table(items(section, "battlegrounds")));
        }
    }
    body.push_str("</section>");
    Ok(doc(&title, "", &body))
}

const TRADES: &str = r#"SELECT row_to_json(r),count(*) OVER() FROM (
 SELECT t.id,p.name::text AS person,t."filedDate" AS filed,t."txDate" AS traded,t.ticker,t.asset,t."txType" AS transaction,
    t."amountLow" AS minimum,t."amountHigh" AS maximum,t."sourceUrl" AS source
 FROM "PersonTrade" t JOIN "Person" p ON p.id=t."personId" WHERE t."filedDate">=current_date-($1::integer-1)
    AND ($2::text='' OR strpos(lower(concat_ws(' ',p.name,t.ticker,t.asset)),lower($2))>0)
 ) r ORDER BY filed DESC,id DESC LIMIT 50 OFFSET $3"#;
const OUTLOOK: &str = r#"SELECT row_to_json(r),count(*) OVER() FROM (
 SELECT h."weekOf" AS week,h.side,h.symbol,h.name,h.rationale,h."utcPickedDateTime"::date AS picked,f."predictedPct" AS forecast_pct, f."latestPredictedPct" AS revised_pct
 FROM "StockOutlookHistory" h LEFT JOIN "StockWeekForecast" f ON f.symbol=h.symbol AND f."weekOf"=h."weekOf"
 WHERE h."weekOf">=current_date-($1::integer-1) AND ($2::text='' OR strpos(lower(concat_ws(' ',h.name,h.symbol)),lower($2))>0)
 ) r ORDER BY week DESC,symbol,side LIMIT 50 OFFSET $3"#;
async fn trades(
    State(app): State<App>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    Query(p): Query<Params>,
) -> Result<Html<String>> {
    let outlook = uri.path().ends_with("/outlook");
    let title = if outlook {
        "Stock outlook history"
    } else {
        "Disclosed trades"
    };
    let q = p.get("q").map(|s| s.trim()).unwrap_or("");
    let days = p
        .get("days")
        .and_then(|s| s.parse::<i32>().ok())
        .unwrap_or(if outlook { 365 } else { 28 })
        .clamp(1, 3650);
    let offset = p
        .get("offset")
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0)
        .clamp(0, 1000000);
    let viewer = crate::auth::viewer(&app, &headers).await?;
    let db = app.db().await?;
    let rows = db
        .query(
            if outlook { OUTLOOK } else { TRADES },
            &[&days, &q, &offset],
        )
        .await
        .map_err(db_error)?;
    let total = rows.first().map(|r| r.get::<_, i64>(1)).unwrap_or(0);
    let mut out = format!(
        r#"<section class="workspace"><nav><a href="/trades">Recent trades</a><a href="/trades/outlook">Outlook history</a><a href="/notifications/trades">Watched trades</a></nav><h1>{title}</h1>
        <form class="filters"><label>Search<input name="q" value="{}" type="search"></label><label>Past days<input type="number" name="days" min="1" max="3650" value="{days}"></label><button>Apply</button></form>"#,
        esc(q)
    );
    if !outlook {
        // An unavailable projection should not hide the trade disclosures.
        match db.query(weekly::PICKS, &[]).await {
            Ok(rows) => weekly::panel(&mut out, rows.iter().map(|r| r.get::<_, Value>(0))),
            Err(err) => {
                db_error(err);
            }
        }
    }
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
    if outlook {
        out.push_str("<p>Forecasts are historical estimates. Actual results may differ.</p>");
    }
    let _ = write!(out, "<p>{total} records</p>");
    out.push_str(&dashboard::table(
        &rows
            .into_iter()
            .map(|r| r.get::<_, Value>(0))
            .collect::<Vec<_>>(),
    ));
    out.push_str(&dashboard::pager(&p, uri.path(), offset, 50, total));
    out.push_str("</section>");
    Ok(doc(title, q, &out))
}

async fn advertise() -> Html<String> {
    doc(
        "Advertise on Chronopin",
        "",
        r#"<section class="prose"><h1>Advertise on Chronopin</h1><p>Reach readers on the timeline, on pin pages and in guides. Each ad has a headline, a short description, a link and an optional picture.</p>
        <h2>Campaigns</h2><ul><li>1,000 views for $5</li><li>5,000 views for $10</li><li>15,000 views for $20 a month</li></ul>
        <p>Custom campaigns start at 10,000 views and cost $1.75 per thousand views.</p>
        <nav><a href="/profile/ads">My ads</a><a href="/contact">Contact Chronopin</a></nav></section>"#,
    )
}

async fn plans(
    State(app): State<App>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
) -> Result<Html<String>> {
    let premium = uri.path() == "/premium";
    let (title, copy) = if premium {
        (
            "Premium",
            r#"<p>Follow disclosed trades, estimated portfolio changes and investor alerts for $20 a month.</p><nav><a href="/trades">Explore disclosed trades</a><a href="/predictions">Prediction history</a></nav>"#,
        )
    } else {
        (
            "Heavy user plan",
            r#"<p>Read the timeline and guides without ads. Choose one month for $5 or a recurring subscription for $4 a month.</p>
          <h2>Reading limits</h2><p>When requests arrive unusually quickly, Chronopin may briefly pause access. Wait a moment and try again. This plan is for individual readers and still has limits on automated access.</p><a href="/">Return to the timeline</a>"#,
        )
    };
    let mut out = format!(r#"<section class="prose"><h1>{title}</h1>{copy}"#);
    let viewer = crate::auth::viewer(&app, &headers).await?;
    if viewer > 0 {
        let db = app.db().await?;
        let sql = if premium {
            r#"SELECT status::text,"currentPeriodEnd"::date::text,"cancelAtPeriodEnd" FROM "PremiumSubscription" WHERE "userId"=$1"#
        } else {
            r#"SELECT status::text,"currentPeriodEnd"::date::text,"cancelAtPeriodEnd" FROM "HeavyUserPlan" WHERE "userId"=$1"#
        };
        if let Some(row) = db.query_opt(sql, &[&viewer]).await.map_err(db_error)? {
            let status = esc(row.get::<_, Option<&str>>(0).unwrap_or("unknown"));
            let _ = write!(out, "<h2>Your subscription</h2><p>Status · {status}</p>");
            if let Some(end) = row.get::<_, Option<&str>>(1) {
                let label = if row.get::<_, Option<bool>>(2) == Some(true) {
                    "Ends"
                } else {
                    "Current period ends"
                };
                let _ = write!(out, "<p>{label} {}</p>", esc(end));
            }
        } else {
            out.push_str("<p>No subscription found.</p>");
        }
        if premium {
            let rows=db.query(r#"SELECT "traderName",count(*) FROM "TraderPosition" GROUP BY 1 ORDER BY 2 DESC,1 LIMIT 100"#,&[]).await.map_err(db_error)?;
            if !rows.is_empty() {
                out.push_str("<h2>Investors tracked</h2><ul>");
                for row in rows {
                    let name = row.get::<_, &str>(0);
                    let _ = write!(
                        out,
                        r#"<li><a href="/search?q={}">{}</a> · {} positions</li>"#,
                        component(&format!("person:\"{name}\"")),
                        esc(name),
                        row.get::<_, i64>(1)
                    );
                }
                out.push_str("</ul>");
            }
        }
    } else {
        out.push_str(
            r#"<p><a href="/login?redirect=%2Fpremium">Sign in to check your subscription</a></p>"#,
        );
    }
    out.push_str(r#"<p><a href="/contact">Contact us about plans</a></p></section>"#);
    Ok(doc(title, "", &out))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn archive_is_data_driven() {
        let page = election(Path(2026)).await.unwrap().0;
        assert!(page.contains("Senate") && page.contains("House") && page.contains("Alabama"));
        assert_eq!(election(Path(-1)).await.unwrap_err(), MISSING);
    }
}
