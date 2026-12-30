use super::*;
use crate::db_error;
use std::sync::LazyLock;

mod elections;
mod trades;
mod weekly;

static ELECTIONS: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("data/elections.json")).expect("election catalog")
});

pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/election/{year}", get(elections::page))
        .route("/trades", get(trades::page))
        .route("/trades/outlook", get(trades::page))
        .route("/assets/weekly-outlook.js", get(weekly::script))
        .route("/advertise", get(advertise))
        .route("/premium", get(plans))
        .route("/heavy-use", get(plans))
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
        let page = elections::page(Path(2026)).await.unwrap().0;
        assert!(page.contains("Senate") && page.contains("House") && page.contains("Alabama"));
        assert_eq!(elections::page(Path(-1)).await.unwrap_err(), MISSING);
    }
}
