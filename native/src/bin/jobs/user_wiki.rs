use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use unicode_normalization::UnicodeNormalization;
type Topics = BTreeMap<String, (String, f64)>;
fn add(t: &mut Topics, name: &str, weight: f64) {
    if !name.is_empty() {
        t.entry(name.to_lowercase())
            .or_insert_with(|| (name.to_owned(), 0.))
            .1 += weight;
    }
}
fn shares(t: Topics, total: f64) -> Vec<Value> {
    if total <= 0. {
        return vec![];
    }
    let mut items = t
        .into_values()
        .map(|(name, w)| (name, (w / total * 1000.).round() / 1000.))
        .filter(|(_, s)| *s >= 0.02)
        .collect::<Vec<_>>();
    items.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    items
        .into_iter()
        .take(12)
        .map(|(name, share)| json!({"name":name,"share":share}))
        .collect()
}
fn pin_url(id: i32, title: &str) -> String {
    let folded = title
        .nfkd()
        .filter(|c| !('\u{0300}'..='\u{036f}').contains(c))
        .collect::<String>()
        .to_lowercase();
    let slug = folded
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let head = slug[..slug.len().min(80)].trim_end_matches('-');
    let path = format!("https://www.chronopin.com/pin/{id}");
    if head.is_empty() {
        path
    } else {
        format!("{path}/{head}")
    }
}
pub(crate) async fn rebuild(
    tx: &tokio_postgres::Transaction<'_>,
    user: i32,
) -> Result<bool, String> {
    let error = |e: tokio_postgres::Error| e.to_string();
    let Some(owner)=tx.query_opt(r#"SELECT "userName"::text FROM "User" WHERE id=$1 AND "utcDeletedDateTime" IS NULL FOR SHARE"#,&[&user]).await.map_err(error)?else{return Ok(false)};
    let username: &str = owner.get(0);
    let now = Utc::now();
    let rows = tx
        .query(
            include_str!("user_signals.sql"),
            &[&user, &format!("u:{user}")],
        )
        .await
        .map_err(error)?;
    let (mut categories, mut companies) = (Topics::new(), Topics::new());
    let (mut opened, mut seen) = (BTreeSet::new(), BTreeSet::new());
    let (mut recent, mut clicked) = (vec![], vec![]);
    let mut total = 0.;
    for row in &rows {
        let id: i32 = row.get(0);
        let kind: &str = row.get(1);
        let at: DateTime<Utc> = row.get(2);
        let title: &str = row.get(3);
        let own: Vec<String> = row.get(4);
        let base = match kind {
            "watch" => 3.,
            "open" => 1.,
            _ => 2.,
        };
        let days = (now - at).num_milliseconds().max(0) as f64 / 86_400_000.;
        let weight = base * 0.5f64.powf(days / 60.);
        total += weight;
        for category in &own {
            add(&mut categories, category, weight / own.len() as f64)
        }
        if let Some(company) = row.get::<_, Option<&str>>(5) {
            add(&mut companies, company, weight)
        }
        if kind == "open" && clicked.len() < 500 && opened.insert(id) {
            clicked.push(id)
        }
        if recent.len() < 15 && seen.insert(id) {
            recent.push(format!(
                "- [{}]({}) · {kind}, {}",
                title.replace(['[', ']', '\n', '\r'], ""),
                pin_url(id, title),
                at.date_naive()
            ));
        }
    }
    let categories = shares(categories, total);
    let companies = shares(companies, total);
    let profile = json!({"clicked":clicked,"categories":categories,"companies":companies,"signals":rows.len()});
    let tags = categories
        .iter()
        .take(5)
        .map(|x| x["name"].as_str().unwrap().to_lowercase())
        .collect::<Vec<_>>();
    let mut page = format!(
        "---\ntype: Profile\ntitle: {}\ndescription: {}\ntags: {}\ngenerated: {}\nsignal_count: {}\n---\n\nBased on {} signals. Opening a pin counts once, liking or commenting counts twice and watching counts three times. Each signal loses half its weight every 60 days.\n",
        json!(format!("@{username} preferences")),
        json!("Private timeline preferences based on activity"),
        json!(tags),
        json!({"by":"chronopin-user-wiki/1","at":now}),
        rows.len(),
        rows.len()
    );
    for (name, group) in [("Categories", categories), ("Companies", companies)] {
        if group.is_empty() {
            continue;
        }
        page.push_str(&format!("\n# {name}\n\n"));
        for item in group {
            page.push_str(&format!(
                "- {} · {}%\n",
                item["name"].as_str().unwrap(),
                (100. * item["share"].as_f64().unwrap()).round()
            ))
        }
    }
    if !recent.is_empty() {
        page.push_str(&format!("\n# Recent pins\n\n{}\n", recent.join("\n")));
    }
    page.push_str(&format!("\n# On the timeline\n\nWith personalized ranking enabled, {} previously opened pins receive triple weight on crowded days. A category or company match adds twice its share to the weighting.\n",clicked.len()));
    tx.execute(r#"INSERT INTO "UserWiki" ("userId",profile,page,"utcBuiltDateTime") VALUES($1,$2,$3,$4) ON CONFLICT ("userId") DO UPDATE SET profile=excluded.profile,page=excluded.page,"utcBuiltDateTime"=excluded."utcBuiltDateTime""#,&[&user,&profile,&page,&now]).await.map_err(error)?;
    Ok(true)
}
#[cfg(test)]
#[test]
fn signal_shares() {
    let mut entries = Topics::new();
    add(&mut entries, "A", 1.);
    add(&mut entries, "a", 2.);
    add(&mut entries, "B", 0.01);
    assert_eq!(shares(entries, 4.), vec![json!({"name":"A","share":0.75})]);
    assert_eq!(
        pin_url(20, "L'été & Autumn"),
        "https://www.chronopin.com/pin/20/l-ete-autumn"
    );
}
