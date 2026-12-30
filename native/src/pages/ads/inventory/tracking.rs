//! Editable store overrides. The US id is fixed. Use the same country routing,
//! fallback ids and active inventory filter as the ad server.
use super::*;
use std::collections::HashMap;

#[derive(Default)]
struct Totals {
    ads: i64,
    missed: i64,
}

fn count_missed(
    counts: &mut HashMap<&'static str, Totals>,
    country: &str,
    served: &str,
    count: i64,
) {
    let target = market(Some(country), "");
    if target != "US" && !global(target) && target != served {
        counts.entry(target).or_default().missed += count;
    }
}

pub(in crate::pages) async fn tracking(tx: &Transaction<'_>) -> Result<String> {
    let saved = crate::admin_reads::tags(tags(tx).await?);
    let mut counts = HashMap::new();
    for row in tx
        .query(
            r#"SELECT store::text,count(*) FROM "Ad" WHERE active AND weight>0 GROUP BY store"#,
            &[],
        )
        .await
        .map_err(db_error)?
    {
        let code: &str = row.get(0);
        if let Some(&(store, _)) = STORES.iter().find(|(s, _)| *s == code) {
            counts.insert(
                store,
                Totals {
                    ads: row.get(1),
                    missed: 0,
                },
            );
        }
    }
    for row in tx
        .query(
            r#"SELECT country::text,store::text,count(*) FROM "AdClick"
        WHERE country IS NOT NULL AND store IS NOT NULL GROUP BY country,store"#,
            &[],
        )
        .await
        .map_err(db_error)?
    {
        count_missed(&mut counts, row.get(0), row.get(1), row.get(2));
    }
    Ok(render(&saved, counts))
}

fn render(saved: &Value, mut counts: HashMap<&str, Totals>) -> String {
    let mut rows = STORES
        .into_iter()
        .filter(|(s, _)| *s != "US")
        .map(|(s, h)| (s, h, counts.remove(s).unwrap_or_default()))
        .collect::<Vec<_>>();
    rows.sort_by_key(|(code, _, t)| (-t.ads, -t.missed, *code));
    let missed: i64 = rows.iter().map(|(_, _, t)| t.missed).sum();
    let mut html = String::from(r#"<details class="store-settings"><summary>Amazon tracking IDs"#);
    if missed > 0 {
        let suffix = if missed == 1 { "" } else { "s" };
        let _ = write!(html, r#" <small>{missed} missed click{suffix}</small>"#);
    }
    let _ = write!(
        html,
        r#"</summary>
<p>Global Earning stores use the US tracking ID unless you enter a separate ID. Other stores need their own ID and at least one active ad.</p>
<p>Missed clicks count shoppers sent to another store when their local store requires a separate ID. The counts cover all available dates.</p>
<form data-store-settings data-saved="{}" autocomplete="off" method="post">
<fieldset disabled><legend class="sr">Amazon Associates tracking IDs</legend>
<div class="store-table" tabindex="0" role="region" aria-label="Tracking IDs by store">
<table><thead><tr><th scope="col">Store</th><th scope="col">Tracking ID</th><th scope="col">Missed clicks</th><th scope="col">Status</th></tr></thead><tbody>"#,
        esc(&saved.to_string())
    );
    for (store, host, t) in rows {
        let label = if global(store) {
            " · Global Earning"
        } else {
            ""
        };
        let placeholder = if global(store) { US_TAG } else { "yourname-22" };
        let id = esc(field(saved, store));
        let _ = write!(
            html,
            r#"<tr data-ads="{}" data-global="{}"><th scope="row"><label for="tag-{store}"><span>{store}</span> <small>{host}{label}</small></label></th>
<td><input id="tag-{store}" name="{store}" value="{id}" placeholder="{placeholder}" maxlength="40" pattern="[a-zA-Z0-9_\-]{{3,40}}" title="Use 3 to 40 letters, digits, underscores or hyphens" spellcheck="false" autocapitalize="none"></td>
<td>{}</td><td data-store-status></td></tr>"#,
            t.ads,
            global(store),
            t.missed
        );
    }
    html.push_str(r#"</tbody></table></div><button type="submit" class="btn" disabled>Save IDs</button> <span role="status"></span></fieldset>
<noscript>Enable JavaScript to update tracking IDs.</noscript></form></details>"#);
    html
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tracking_dashboard_shares_store_rules() {
        let mut counts = HashMap::new();
        for (country, store) in [
            ("NZ", "US"),
            ("AU", "AU"),
            ("DE", "US"),
            ("XX", "US"),
            ("JP", "US"),
        ] {
            count_missed(&mut counts, country, store, 1);
        }
        assert_eq!(counts.len(), 2);
        assert_eq!(counts["AU"].missed, 1);
        let saved = json!({"US":"ignored-20","JP":"jp-test-22"});
        let html = render(&saved, counts);
        assert!(html.contains("2 missed clicks"));
        assert!(html.contains(r#"name="JP" value="jp-test-22""#));
        assert!(!html.contains(r#"name="US""#));
        assert_eq!(html.matches("<input ").count(), STORES.len() - 1);
        for (code, _) in STORES {
            assert!(crate::admin_reads::STORES.contains(&code));
        }
    }
}
