use super::*;
use crate::db_error;
use std::sync::LazyLock;

pub(super) mod elections;
pub(super) mod plans;
pub(super) mod trades;
mod weekly;

static ELECTIONS: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("data/elections.json")).expect("election catalog")
});

pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/election/{year}", get(elections::page))
        .route("/trades", get(trades::page))
        .route("/notifications/trades", get(trades::page))
        .route("/trades/outlook", get(trades::page))
        .route("/assets/weekly-outlook.js", get(weekly::script))
        .route("/advertise", get(advertise))
        .route("/assets/plans.js", get(plans::script))
        .route("/premium", get(plans::page))
        .route("/heavy-use", get(plans::page))
}

// Same illustrative 5,000-view package as the campaign editor. The sample
// never calls the ad inventory or records impressions and clicks.
fn sample_report() -> String {
    let mut bars = String::new();
    let mut views = 0;
    let mut clicks = 0;
    let mut people = 0;
    for (i, (share, wobble)) in [
        (3, 0),
        (5, 1),
        (6, 0),
        (8, 2),
        (9, 1),
        (6, 0),
        (5, 1),
        (8, 2),
        (10, 3),
        (11, 2),
        (9, 1),
        (7, 0),
        (7, 1),
        (6, 1),
    ]
    .into_iter()
    .enumerate()
    {
        let v = share * 18;
        let c = (v * 35 + 500) / 1000 + wobble - 1;
        let u = (v * 78 + 50) / 100;
        views += v;
        clicks += c;
        people += u;
        let label = format!("Day {} · {v} views · {u} people · {c} clicks", i + 1);
        let _ = write!(
            bars,
            r#"<button type="button" aria-label="{label}"><svg aria-hidden="true" viewBox="0 0 20 200" preserveAspectRatio="none"><rect width="20" height="{v}" y="{}" rx="3"/></svg></button>"#,
            200 - v
        );
    }
    let ctr = clicks as f64 * 100.0 / views as f64;
    let mut out = format!(
        r#"<div class="ad-example">
        <section><h2>A sample ad</h2><p>Here’s how a reader sees the headline, description and picture.</p>
        <article><img src="/ads/example-bagels.png" alt="" width="72" height="72" loading="lazy"><small>Sponsored · example.com</small><h3>Sample Bagel Shop</h3>Fresh bagels baked every morning, a block from the park.</article></section>
        <section><h2>A sample live report</h2><p>Example figures for a $10 package of 5,000 views after two weeks.</p>
        <article><b>{views} views · {} people · {clicks} clicks · {ctr:.2}% CTR</b>
        <div class="ad-days" role="group" aria-label="Example daily views">{bars}</div>
        <p role="status">Choose a day to see views, people and clicks.</p><h3>Clicks by city</h3><dl>"#,
        (people * 8 + 5) / 10
    );
    let mut left = clicks;
    for (city, share) in [
        ("Los Angeles", 34),
        ("New York", 27),
        ("Chicago", 20),
        ("London", 0),
    ] {
        let count = if share == 0 {
            left
        } else {
            (clicks * share + 50) / 100
        };
        left -= count;
        let _ = write!(out, "<dt>{city}</dt><dd>{count}</dd>");
    }
    out.push_str(
        r#"</dl></article></section></div><script defer src="/assets/plans.js"></script>"#,
    );
    out
}

async fn advertise() -> Html<String> {
    doc(
        "Advertise on Chronopin",
        "",
        &format!(
            r##"<section class="plan-page advertise">
        <div class="plan-intro"><strong>Advertise on Chronopin</strong>
        <h1>Reach people following what’s next</h1>
        <p>Start with 1,000 views for $5. Place your ad alongside relevant pins and track views and clicks in your dashboard.</p>
        <div class="entry-actions"><a class="plan-login" href="/profile/ads">Create an ad</a><a class="plan-login" href="#pricing">See pricing</a></div></div>
        <h2>Where your ad can appear</h2>
        <div class="plan-perks">
        <article><h3>The timeline</h3><p>Between daily updates as readers browse upcoming events and recent news.</p></article>
        <article><h3>Pin pages</h3><p>Beside the event, release or launch a reader is already looking at.</p></article>
        <article><h3>Guides and lists</h3><p>In restaurant, product and car guides, and the side panel and menu.</p></article></div>
        <h2 id="pricing">Pricing</h2><p>Choose a package to start a draft. You can review your ad before paying.</p>
        <div class="plan-perks ad-packages">
        <a href="/profile/ads?plan=1000"><h3>1,000 views</h3><b>$5</b> once<small>Choose 1,000 views →</small></a>
        <a href="/profile/ads?plan=5000"><h3>5,000 views</h3><b>$10</b> once<small>Choose 5,000 views →</small></a>
        <a href="/profile/ads?plan=monthly"><h3>15,000 views</h3><b>$20</b> per month<small>Choose monthly →</small></a></div>
        <form class="ad-quote" action="/profile/ads" method="get">
        <input type="hidden" name="plan" value="custom">
        <div><h3>Custom campaign</h3><p>$1.75 per 1,000 views</p><small id="view-limits">10,000 to 1,000,000 views in steps of 1,000</small></div>
        <label>Views<input name="views" type="number" min="10000" max="1000000" step="1000" value="10000" required aria-describedby="view-limits"></label>
        <output aria-live="polite"></output><button class="plan-login">Start draft</button></form>
        {}
        <h2>How it works</h2><ol>
        <li>Write a headline and a short description, then add your link and an optional picture.</li>
        <li>Choose how many views to buy. Only the monthly card plan renews automatically.</li>
        <li>Pay and submit the ad for review.</li>
        <li>Track daily views, unique visitors and clicks in <a href="/profile/ads">My ads</a>.</li></ol>
        <div class="entry-actions"><a class="plan-login" href="/profile/ads">Create an ad</a><a href="/contact">Contact Chronopin</a></div></section>"##,
            sample_report()
        ),
    )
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
