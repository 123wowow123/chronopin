// Read-only diagnostics. Public responses are supplied as local files.
use super::*;
use chrono::{DateTime, Utc};
use serde::de::{MapAccess, Visitor};
use std::collections::HashSet;
use tokio_postgres::Transaction;
type Rules = Vec<(String, Vec<String>)>;
// Do not decode through Value. Its sorted keys would change first-match priority.
fn rules(raw: &str) -> Result<Rules> {
    struct Ordered;
    impl<'de> Visitor<'de> for Ordered {
        type Value = Rules;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("product names mapped to keyword lists")
        }
        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> std::result::Result<Rules, A::Error> {
            let mut rules = vec![];
            while let Some((name, words)) = map.next_entry::<String, Vec<String>>()? {
                if name.trim().is_empty()
                    || words.iter().any(|s| s.trim().is_empty())
                    || rules
                        .iter()
                        .any(|(n, _): &(String, Vec<String>)| n == &name)
                {
                    return Err(serde::de::Error::custom(
                        "Empty or duplicate product or empty keyword",
                    ));
                }
                rules.push((name, words.iter().map(|s| s.to_lowercase()).collect()));
            }
            Ok(rules)
        }
    }
    let mut de = serde_json::Deserializer::from_str(raw);
    let rules = serde::Deserializer::deserialize_map(&mut de, Ordered)?;
    de.end()?;
    Ok(rules)
}
fn draft(company: &str, rules: &Rules, pins: Vec<(i32, String)>) -> Value {
    let mut groups: Vec<(&str, Vec<i32>)> = vec![];
    for (id, title) in pins {
        let hay = title.to_lowercase();
        let name = rules
            .iter()
            .find(|(_, words)| words.iter().any(|k| hay.contains(k)))
            .map(|r| r.0.as_str())
            .unwrap_or("Other");
        if let Some((_, ids)) = groups.iter_mut().find(|g| g.0 == name) {
            ids.push(id)
        } else {
            groups.push((name, vec![id]))
        }
    }
    json!({"company":company,"products":groups.into_iter().map(|(name,pin_ids)|json!({"name":name,"pinIds":pin_ids})).collect::<Vec<_>>()})
}
const HUB: &str = r#"SELECT p.id,concat(p.title,' ',p."productName")
 FROM "Pin" p JOIN "Company" c ON c.id=p."companyId"
 WHERE c.name=$1 AND p."utcDeletedDateTime" IS NULL AND NOT EXISTS (SELECT FROM "CompanyHub" h WHERE h."pinId"=p.id)
 ORDER BY p."utcStartDateTime",p.id"#;
async fn hub(tx: &Transaction<'_>, company: &str, file: Option<&String>) -> Result<Value> {
    let rules = if let Some(f) = file {
        rules(&fs::read_to_string(f)?)?
    } else {
        vec![]
    };
    let rows = tx.query(HUB, &[&company]).await?;
    let n = rows.len();
    let data = draft(
        company,
        &rules,
        rows.iter().map(|r| (r.get(0), r.get(1))).collect(),
    );
    let sizes = data["products"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["name"] != "Other")
        .map(|r| r["pinIds"].as_array().unwrap().len())
        .collect::<Vec<_>>();
    let placed = sizes.iter().sum::<usize>();
    eprintln!(
        "{n} dated pins, {placed} placed in {} products, {} in Other",
        sizes.len(),
        n - placed
    );
    eprintln!(
        "{}",
        if n >= 10 && sizes.iter().filter(|&&n| n >= 2).count() >= 3 {
            "Meets the hub bar (10+ pins, 3+ products)."
        } else {
            "Below the hub bar."
        }
    );
    Ok(data)
}
const RUN: &str = r#"SELECT "utcStartedDateTime",coalesce("utcFinishedDateTime",now()) FROM "JobRun" WHERE id=$1 AND tasks ? 'stockOutlook'"#;
const SAVED: &str = r#"SELECT jsonb_build_object('side',p.side,'symbol',p.symbol,'weekOf',p."weekOf",'rationale',p.rationale,'generatedAt',p."utcGeneratedDateTime",'week',jsonb_build_object('updatedAt',f."utcGeneratedDateTime",'predicted',f."predictedPct",'latestPredicted',f."latestPredictedPct"))
 FROM "StockOutlook" p LEFT JOIN "StockWeekForecast" f ON f.symbol=p.symbol AND f."weekOf"=p."weekOf""#;
fn verify(
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    saved: &[Value],
    picks: &[Value],
) -> Result<Value> {
    let fresh = |v: &Value| {
        v.as_str()
            .and_then(|s| s.parse::<DateTime<Utc>>().ok())
            .is_some_and(|time| {
                (start.timestamp_millis()..=end.timestamp_millis())
                    .contains(&time.timestamp_millis())
            })
    };
    let latest = |p: &Value| {
        p["week"]["latestPredicted"]
            .as_f64()
            .or_else(|| p["week"]["predicted"].as_f64())
    };
    if picks.len() != 2
        || picks[0]["symbol"] == picks[1]["symbol"]
        || picks[0]["weekOf"] != picks[1]["weekOf"]
    {
        return Err("Expected two distinct picks for one week".into());
    }
    let mut rows = vec![];
    for side in ["bullish", "bearish"] {
        let p = picks
            .iter()
            .find(|p| p["side"] == side)
            .ok_or_else(|| format!("Missing {side} pick"))?;
        let s = saved
            .iter()
            .find(|p| p["side"] == side)
            .ok_or_else(|| format!("Missing saved {side} pick"))?;
        if ["symbol", "weekOf", "rationale"]
            .iter()
            .any(|&k| !p[k].is_string() || p[k] != s[k])
            || !fresh(&p["generatedAt"])
            || !fresh(&s["generatedAt"])
        {
            return Err(format!("Stale or mismatched {side} outlook").into());
        }
        if !fresh(&p["week"]["updatedAt"])
            || !fresh(&s["week"]["updatedAt"])
            || latest(p).is_none()
            || latest(p) != latest(s)
        {
            return Err(format!("Stale or mismatched forecast for {}", p["symbol"]).into());
        }
        rows.push(json!({"side":side,"symbol":p["symbol"],"weekOf":p["weekOf"],"latestPredicted":latest(p),"generatedAt":p["generatedAt"],"updatedAt":p["week"]["updatedAt"]}));
    }
    Ok(json!(rows))
}
async fn check(tx: &Transaction<'_>, id: &str, file: &str) -> Result<Value> {
    let id = id.parse::<i32>()?;
    let run = tx
        .query_opt(RUN, &[&id])
        .await?
        .ok_or("Pass a news run ID containing stockOutlook")?;
    let public: Value = serde_json::from_slice(&fs::read(file)?)?;
    let saved = tx
        .query(SAVED, &[])
        .await?
        .iter()
        .map(|r| r.get(0))
        .collect::<Vec<Value>>();
    verify(
        run.try_get(0)?,
        run.try_get(1)?,
        &saved,
        public["picks"]
            .as_array()
            .ok_or("Expected local /api/trades/outlook response JSON")?,
    )
}
pub(super) async fn run(db: &mut Client, _root: &Path, cmd: &str, args: &[String]) -> Result<()> {
    let tx = db
        .build_transaction()
        .read_only(true)
        .isolation_level(tokio_postgres::IsolationLevel::RepeatableRead)
        .start()
        .await?;
    let data=match(cmd,args){
 ("company:hub-draft",[company,..]) if args.len()<=2&&!company.trim().is_empty()=>hub(&tx,company,args.get(1)).await?,
 ("jobs:check-outlook",[id,file])=>check(&tx,id,file).await?,
 ("jobs:check-outlook",[id,flag,file]) if flag=="--file"=>check(&tx,id,file).await?,
 ("ads:audit-relevance",[])=>audit(&tx).await?,
 _=>return Err("Expected company:hub-draft NAME [rules.json], jobs:check-outlook RUN_ID outlook.json or ads:audit-relevance".into())
 };
    tx.rollback().await?;
    println!("{}", serde_json::to_string_pretty(&data)?);
    Ok(())
}
#[allow(dead_code)]
#[path = "../../pages/ads/rank.rs"]
mod rank;
fn coverage(ads: &[rank::Ad], pins: &[rank::Pin]) -> Result<Value> {
    let mut categories = BTreeMap::new();
    let mut matched = 0;
    for pin in pins {
        let context = std::slice::from_ref(pin);
        let eligible = ads
            .iter()
            .filter(|a| a.allowed(context))
            .collect::<Vec<_>>();
        let matches = eligible.iter().any(|a| a.related(context));
        matched += usize::from(matches);
        for category in &pin.categories {
            let t = categories.entry(category).or_insert((0usize, 0usize));
            t.0 += 1;
            t.1 += usize::from(matches);
        }
        let products = eligible.iter().map(|a| &a.product).collect::<HashSet<_>>();
        let kinds = eligible.iter().map(|a| &a.category).collect::<HashSet<_>>();
        for n in [2, 7] {
            let picked = rank::pick(ads, context, n, || 0.5);
            if picked.len() != n.min(products.len()) {
                return Err(format!("Reduced ad count for pin {}", pin.id).into());
            }
            if matches && !picked.first().is_some_and(|p| p.related(context)) {
                return Err(format!("No relevant first ad for pin {}", pin.id).into());
            }
            if picked.len() > 1
                && kinds.len() > 1
                && picked.iter().all(|a| a.category == picked[0].category)
            {
                return Err(format!("No variety for pin {}", pin.id).into());
            }
        }
    }
    let categories = categories
        .into_iter()
        .map(|(k, (total, hits))| (k, json!({"total":total,"matched":hits})))
        .collect::<BTreeMap<_, _>>();
    Ok(
        json!({"pinsChecked":pins.len(),"withRelevantInventory":matched,"withoutRelevantInventory":pins.len()-matched,"categories":categories}),
    )
}
async fn audit(tx: &Transaction<'_>) -> Result<Value> {
    let mut ads = rank::inventory(tx, None, None, &[], "US", true).await?;
    // Sponsored slots are reserved separately by the server. Include them for the coverage report.
    for row in tx.query(r#"SELECT jsonb_build_object('key','u:'||a.id,'kind','sponsored','program','sponsored','weight',1,'title',title,'url',url)
 FROM "SponsoredAd" a WHERE status='active' AND NOT "needsRefund" AND "impressionsServed"<"impressionsBought"
 AND ("dailyLimit" IS NULL OR "dailyLimit">coalesce((SELECT sum(i.count) FROM "AdImpression" i WHERE i."adKey"='u:'||a.id AND i.day=(now() AT TIME ZONE 'UTC')::date),0)) ORDER BY id"#,&[]).await?{
 if let Some(ad)=rank::Ad::new(row.get(0)){ads.push(ad);}
 }
    coverage(&ads, &rank::contexts(tx, None).await?)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hub_uses_first_match() {
        let rules = rules(r#"{"Z":["Pro"],"A":["phone"]}"#).unwrap();
        let result = draft(
            "Example",
            &rules,
            vec![
                (7, "Phone Pro".into()),
                (3, "Phone".into()),
                (4, "Unmatched".into()),
                (9, "Pro 2".into()),
            ],
        );
        assert_eq!(
            result["products"],
            json!([{"name":"Z","pinIds":[7,9]},{"name":"A","pinIds":[3]},{"name":"Other","pinIds":[4]}])
        );
    }
    #[test]
    fn fresh_outlook_only() {
        let start = "2026-10-21T11:00:00Z".parse().unwrap();
        let end = "2026-10-21T12:00:00Z".parse().unwrap();
        let saved=[("bullish","A"),("bearish","B")].map(|(side,symbol)|json!({"side":side,"symbol":symbol,"weekOf":"2026-10-19","rationale":"sample","generatedAt":start,"week":{"predicted":1,"latestPredicted":2,"updatedAt":end}}));
        let mut public = saved.clone();
        public.reverse();
        assert_eq!(
            verify(start, end, &saved, &public).unwrap()[0]["symbol"],
            "A"
        );
        public[1]["week"]["latestPredicted"] = Value::Null;
        assert!(verify(start, end, &saved, &public).is_err());
        public = saved.clone();
        public[0]["generatedAt"] = json!("2026-10-21T10:59:59Z");
        assert!(verify(start, end, &saved, &public).is_err());
        public = saved.clone();
        public[1]["symbol"] = json!("A");
        assert!(verify(start, end, &saved, &public).is_err());
    }
    #[test]
    fn ads_match_aliases_deduplicate_and_exclude_own_listings() {
        let ads=[("m:1","book","0000000001"),("p:2","release","0000000002"),("s:3","shoe","0000000003"),("s:4","sneaker","0000000003"),("s:5","shoe","0000000005")].map(|(key,name,id)|rank::Ad::new(json!({"key":key,"url":format!("https://amazon.com/dp/{id}"),"kind":"product","topics":[name],"weight":1,"pinId":if key.starts_with("s:"){None}else{Some(1)}})).unwrap());
        let pins = [
            rank::Pin::new(1, "", vec!["Literature".into()], vec![]),
            rank::Pin::new(2, "", vec!["Fashion".into()], vec!["Footwear".into()]),
            rank::Pin::new(3, "", vec!["Music".into()], vec!["Release".into()]),
        ];
        let chosen = rank::pick(&ads, &pins[..1], 7, || 0.5);
        assert_eq!(chosen.len(), 3);
        assert_eq!(chosen[0].data["key"], "p:2");
        let report = coverage(&ads, &pins).unwrap();
        assert_eq!(report["withRelevantInventory"], 2);
        assert_eq!(report["categories"]["Music"]["matched"], 0);
    }
}
