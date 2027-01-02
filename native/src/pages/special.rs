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
        r#"<section class="ad-example"><h2>See how your ad performs</h2>
        <p>Sample report for the first two weeks of a 5,000-view campaign.</p>
        <article><dl class="ad-totals"><div><dt>Views</dt><dd>{views}</dd></div><div><dt>People reached</dt><dd>{}</dd></div>
        <div><dt>Clicks</dt><dd>{clicks}</dd></div><div><dt>Click rate</dt><dd>{ctr:.2}%</dd></div></dl>
        <div class="ad-stats"><div><h3>Daily views</h3>
        <div class="ad-days" role="group" aria-label="Example daily views">{bars}</div>
        <p role="status">Choose a day for details.</p></div><div><h3>Clicks by city</h3><dl class="ad-cities">"#,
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
        let _ = write!(
            out,
            r#"<dt>{city}</dt><dd><meter aria-hidden="true" min="0" max="{clicks}" value="{count}"></meter>{count}</dd>"#
        );
    }
    out.push_str(
        r#"</dl></div></div></article></section><script defer src="/assets/plans.js"></script>"#,
    );
    out
}

async fn advertise() -> Html<String> {
    doc(
        "Advertise on Chronopin",
        "",
        &format!(
            r##"<section class="plan-page advertise">
        <div class="plan-intro">
        <div><strong>Advertise on Chronopin</strong>
        <h1>Reach people planning what’s next</h1>
        <p>Put your business alongside the places, events and products people follow. Start with 1,000 views for $5.</p>
        <div class="entry-actions"><a class="plan-login" href="/profile/ads">Create an ad <span aria-hidden="true">→</span></a><a class="plan-login" href="#pricing">See pricing</a></div></div>
        <figure><figcaption>Ad preview</figcaption><article><img src="/ads/example-bagels.png" alt="" width="80" height="80">
        <div><small>Sponsored · example.com</small><h3>Sample Bagel Shop</h3>Fresh bagels baked every morning, a block from the park.</div></article></figure></div>
        <h2>Where your ad can appear</h2>
        <div class="plan-perks ad-places">
        <article><svg aria-hidden="true" viewBox="0 0 24 24"><path d="M5 3v18M10 6h10M10 12h7M10 18h10M3 6h4M3 12h4M3 18h4"/></svg>
        <h3>Timeline</h3><p>Between updates as readers catch up on news and upcoming events.</p></article>
        <article><svg aria-hidden="true" viewBox="0 0 24 24"><path d="M20 10q0 5-8 12Q4 15 4 10a8 8 0 1 1 16 0Z"/><circle cx="12" cy="10" r="3"/></svg>
        <h3>Pins and maps</h3><p>Alongside a place, product launch or event someone is exploring.</p></article>
        <article><svg aria-hidden="true" viewBox="0 0 24 24"><path d="M12 6Q7 3 2 5v14q5-2 10 1 5-3 10-1V5q-5-2-10 1v14"/></svg>
        <h3>Guides and lists</h3><p>In restaurant, product and car guides, the side panel and the menu.</p></article></div>
        <h2 id="pricing">Choose your reach</h2><p>Pick a package and review your ad before you pay. Only the monthly plan renews automatically.</p>
        <div class="plan-perks ad-packages">
        <a href="/profile/ads?plan=1000"><h3>1,000 views</h3><b>$5</b> once<small>Choose 1,000 views →</small></a>
        <a href="/profile/ads?plan=5000"><h3>5,000 views</h3><b>$10</b> once<small>Choose 5,000 views →</small></a>
        <a href="/profile/ads?plan=monthly"><h3>15,000 views</h3><b>$20</b> per month<small>Choose monthly →</small></a></div>
        <form class="ad-quote" action="/profile/ads" method="get">
        <input type="hidden" name="plan" value="custom">
        <div><h3>Custom campaign</h3><p>$1.75 per 1,000 views</p><small id="view-limits">10,000 to 1,000,000 views in steps of 1,000</small></div>
        <label>Views<input name="views" type="number" min="10000" max="1000000" step="1000" value="10000" required aria-describedby="view-limits"></label>
        <output aria-live="polite">$17.50 once</output><button class="plan-login">Start draft</button></form>
        {}
        <h2>How it works</h2><ol class="ad-steps">
        <li>Write a headline and a short description, then add your link and an optional picture.</li>
        <li>Select a package or set your own view count.</li>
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
