use super::*;
use chrono::NaiveDate;
const TRADERS: [(&str, &str, &str, &str); 3] = [
    (
        "michael-burry",
        "Michael Burry",
        "https://michaeljburry.substack.com/archive",
        "Trading Post / Short Thoughts posts",
    ),
    (
        "hfi-research",
        "HFI Research",
        "https://www.hfir.com/s/trades",
        "trade and position posts",
    ),
    (
        "le-shrub",
        "Le Shrub",
        "https://www.shrubstack.com/archive",
        "trade and position posts",
    ),
];
fn clean(v: &Value) -> Result<Value> {
    let txt = |k: &str| v[k].as_str().unwrap_or_default().trim();
    let &(slug, name, _, _) = TRADERS
        .iter()
        .find(|t| t.0 == txt("traderSlug"))
        .ok_or("Unknown trader")?;
    let ticker = txt("ticker").to_ascii_uppercase();
    if ticker.is_empty()
        || ticker.len() > 24
        || !ticker
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
    {
        return Err("Invalid ticker".into());
    }
    let source = reqwest::Url::parse(txt("sourceUrl"))?;
    if source.scheme() != "https"
        || !source.username().is_empty()
        || source.password().is_some()
        || txt("summary").is_empty()
        || txt("sourceTitle").is_empty()
    {
        return Err("Missing source or summary".into());
    }
    if !matches!(txt("instrument"), "stock" | "put" | "call" | "short")
        || !matches!(txt("action"), "buy" | "sell" | "hold" | "swap")
    {
        return Err("Invalid instrument or action".into());
    }
    let date = NaiveDate::parse_from_str(txt("tradeDate"), "%Y-%m-%d")?;
    let exp = if txt("expirationDate").is_empty() {
        None
    } else {
        Some(NaiveDate::parse_from_str(
            txt("expirationDate"),
            "%Y-%m-%d",
        )?)
    };
    let price = |k: &str| v[k].as_f64().filter(|n| *n > 0.);
    Ok(
        json!({"traderSlug":slug,"traderName":name,"ticker":ticker,"instrument":txt("instrument"),"action":txt("action"),"tradeDate":date,"summary":txt("summary").chars().take(280).collect::<String>(),"sourceUrl":txt("sourceUrl"),"sourceTitle":txt("sourceTitle"),"entryPrice":price("entryPrice"),"strikePrice":price("strikePrice"),"expirationDate":exp}),
    )
}
pub(super) async fn status(db: &Client) -> Result<Value> {
    let mut out = vec![];
    for (slug, name, archive, kind) in TRADERS {
        let rows=db.query(r#"SELECT to_jsonb(t)-'n',n FROM (SELECT ticker,instrument,action,"tradeDate","sourceUrl",count(*) OVER() AS n FROM "TraderPosition" WHERE "traderSlug"=$1 ORDER BY "tradeDate" DESC,id DESC LIMIT 25) t"#,&[&slug]).await?;
        let recent = rows
            .iter()
            .map(|r| r.get::<_, Value>(0))
            .collect::<Vec<_>>();
        out.push(json!({"slug":slug,"name":name,"archive":archive,"postKind":kind,"stored":rows.first().map(|r|r.get::<_,i64>(1)).unwrap_or(0),"newestTradeDate":recent.first().map(|v|&v["tradeDate"]),"recent":recent}));
    }
    Ok(Value::Array(out))
}
fn price(data: &Value, date: NaiveDate) -> Option<f64> {
    data["data"]["tradesTable"]["rows"]
        .as_array()?
        .iter()
        .filter_map(|r| {
            let d = NaiveDate::parse_from_str(r["date"].as_str()?, "%m/%d/%Y").ok()?;
            let p = r["close"]
                .as_str()?
                .trim()
                .replace(['$', ','], "")
                .parse::<f64>()
                .ok()?;
            (d <= date && p.is_finite() && p > 0.).then_some((d, p))
        })
        .max_by_key(|r| r.0)
        .map(|r| r.1)
}
async fn quote(http: &reqwest::Client, v: &Value) -> Result<Option<f64>> {
    let symbol = v["ticker"].as_str().ok_or("Missing ticker")?;
    let end =
        NaiveDate::parse_from_str(v["tradeDate"].as_str().ok_or("Missing date")?, "%Y-%m-%d")?;
    let start = end
        .checked_sub_days(chrono::Days::new(30))
        .ok_or("Invalid date")?;
    for class in ["stocks", "etf"] {
        let url = format!(
            "https://api.nasdaq.com/api/quote/{symbol}/historical?assetclass={class}&fromdate={start}&todate={end}&limit=40"
        );
        let body: Value = http
            .get(url)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        if let Some(p) = price(&body, end) {
            return Ok(Some(p));
        }
    }
    Ok(None)
}
pub(super) async fn save(
    db: &mut Client,
    rows: &[Value],
    run: Option<i32>,
    prices: bool,
    dry: bool,
) -> Result<Value> {
    let mut batch = rows.iter().map(clean).collect::<Result<Vec<_>>>()?;
    if prices && !dry {
        if env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
            return Err("Offline mode precludes --prices".into());
        }
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(25))
            .user_agent("ChronoPin/1.0")
            .build()?;
        for v in &mut batch {
            if v["entryPrice"].is_null() && v["action"] != "hold" {
                match quote(&http, v).await {
                    Ok(p) => v["entryPrice"] = json!(p),
                    Err(e) => eprintln!("No price for {}: {e}", v["ticker"]),
                }
                tokio::time::sleep(std::time::Duration::from_millis(400)).await;
            }
        }
    }
    if dry {
        return Ok(json!({"validated":batch.len()}));
    }
    let tx = db.transaction().await?;
    let added=tx.execute(r#"INSERT INTO "TraderPosition" ("traderSlug","traderName",ticker,instrument,action,"tradeDate",summary,"sourceUrl","sourceTitle","entryPrice","strikePrice","expirationDate")
 SELECT "traderSlug","traderName",ticker,instrument,action,"tradeDate",summary,"sourceUrl","sourceTitle","entryPrice","strikePrice","expirationDate"
 FROM jsonb_populate_recordset(NULL::"TraderPosition",$1) ON CONFLICT DO NOTHING"#,&[&json!(batch)]).await?;
    if let Some(id) = run {
        let action = json!([{"tool":"save_trader_positions","at":chrono::Utc::now(),"detail":format!("{added} of {} new",batch.len())}]);
        if tx.execute(r#"UPDATE "JobRun" SET actions=actions||$2::jsonb WHERE id=$1 AND status='running'"#,&[&id,&action]).await?!=1{return Err("Job already closed".into())}
    }
    tx.commit().await?;
    Ok(json!({"added":added,"skipped":batch.len()-added as usize,"production":false}))
}
pub(super) async fn run(db: &mut Client, args: &[String]) -> Result<()> {
    let f = parse(args, &["dry-run", "prices"], &["file"])?;
    let items: Vec<Value> = if let Some(path) = f.get("file") {
        serde_json::from_reader(fs::File::open(path)?)?
    } else {
        serde_json::from_str(include_str!("trader_seed.json"))?
    };
    println!(
        "{}",
        save(
            db,
            &items,
            None,
            f.contains_key("prices"),
            f.contains_key("dry-run")
        )
        .await?
    );
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn positions() {
        let rows: Vec<Value> = serde_json::from_str(include_str!("trader_seed.json")).unwrap();
        assert_eq!(rows.len(), 29);
        for r in &rows {
            clean(r).unwrap();
        }
        let mut bad = rows[0].clone();
        bad["instrument"] = json!("fake");
        assert!(clean(&bad).is_err());
    }
    #[test]
    fn latest_prior_close() {
        let quotes = json!({"data":{"tradesTable":{"rows":[{"date":"01/01/2026","close":"$120.00"},{"date":"01/04/2026","close":"$3"},{"date":"01/02/2026","close":"$1,000.00"}]}}});
        assert_eq!(
            price(&quotes, NaiveDate::from_ymd_opt(2026, 1, 3).unwrap()),
            Some(1000.)
        );
    }
}
