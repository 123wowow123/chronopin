use super::*;
use chrono::{Datelike, Utc};
const SQL: &str = r#"
  SELECT DISTINCT co.name, co."wikiUrl"
  FROM "PinTag" t JOIN "Pin" p ON p.id = t."pinId" JOIN "Company" co ON co.id = p."companyId"
  WHERE t.name = 'Earnings' AND co."wikiUrl" IS NOT NULL
    AND NOT EXISTS (SELECT 1 FROM "PinTicker" k WHERE k."pinId" = p.id AND k."utcRemovedDateTime" IS NULL AND k."assetClass" = 'stocks' AND k.relation = 'company'
                    AND k.symbol NOT IN ('TSM','SNY','BUD','DEO','NIO','XPEV','BCS','UBS','PHI','SKHY','BRK.B'))
    AND (NOT EXISTS (SELECT 1 FROM "PinTicker" k WHERE k."pinId" = p.id AND k."utcRemovedDateTime" IS NULL AND k."assetClass" = 'stocks' AND k.relation = 'company')
         OR EXISTS (SELECT 1 FROM "PinTicker" k WHERE k."pinId" = p.id AND k."utcRemovedDateTime" IS NULL AND k.relation = 'company'
                    AND k.symbol IN ('TSM','SNY','BUD','DEO','NIO','XPEV','BCS','UBS','PHI','SKHY','BRK.B')))
  ORDER BY co.name"#;
fn series(rows: &Value) -> BTreeMap<i32, (f64, &str, bool)> {
    let mut result = BTreeMap::new();
    for c in rows.as_array().into_iter().flatten() {
        if c["rank"] == "deprecated" {
            continue;
        }
        let val = &c["mainsnak"]["datavalue"]["value"];
        let Some(amount) = val["amount"]
            .as_str()
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|v| v.is_finite())
        else {
            continue;
        };
        let Some(unit) = val["unit"].as_str() else {
            continue;
        };
        let Some(year) = c["qualifiers"]["P585"][0]["datavalue"]["value"]["time"]
            .as_str()
            .and_then(|s| s.strip_prefix('+'))
            .filter(|s| s.as_bytes().get(4) == Some(&b'-') && s.as_bytes().get(7) == Some(&b'-'))
            .and_then(|s| s.get(..4)?.parse::<i32>().ok())
        else {
            continue;
        };
        let preferred = c["rank"] == "preferred";
        if !result.contains_key(&year)
            || preferred && !matches!(result.get(&year), Some((_, _, true)))
        {
            result.insert(year, (amount, unit, preferred));
        }
    }
    result
}
fn periods(claims: &Value, year: i32) -> Option<(&str, Vec<Value>)> {
    let revenue = series(&claims["P2139"]);
    let profit = series(&claims["P2295"]);
    let (last, (_, unit, _)) = revenue.last_key_value()?;
    if *last < year - 3 {
        return None;
    }
    let mut periods = vec![];
    for (y, (amount, u, _)) in revenue.iter().rev().take(4) {
        if u != unit {
            continue;
        }
        if *amount < 1e6 {
            return None;
        }
        let net = profit.get(y).filter(|(_, u, _)| u == unit).map(|p| p.0);
        periods.push(json!({"year":y,"revenue":amount,"earnings":net}));
    }
    periods.reverse();
    (periods.len() >= 3).then_some((unit.rsplit('/').next()?, periods))
}
async fn get(client: &reqwest::Client, url: url::Url) -> Result<Value> {
    for n in 1..=3 {
        let res = client.get(url.clone()).send().await?;
        if res.status().as_u16() != 429 {
            return Ok(res.error_for_status()?.json().await?);
        }
        tokio::time::sleep(std::time::Duration::from_secs(n * 3)).await;
    }
    Err("Wikidata rate limit".into())
}
async fn entity(client: &reqwest::Client, id: &str) -> Result<Value> {
    if !id.starts_with('Q') || id.len() < 2 || !id[1..].bytes().all(|b| b.is_ascii_digit()) {
        return Err("Invalid entity ID".into());
    }
    let url = format!("https://www.wikidata.org/wiki/Special:EntityData/{id}.json").parse()?;
    Ok(get(client, url).await?["entities"][id]["claims"].take())
}
async fn fetch(
    client: &reqwest::Client,
    wiki: &str,
    currencies: &mut BTreeMap<String, String>,
) -> Result<Option<Value>> {
    let title = percent_encoding::percent_decode_str(
        wiki.split_once("/wiki/").ok_or("Invalid wiki URL")?.1,
    )
    .decode_utf8()?;
    let mut url = url::Url::parse(
        "https://en.wikipedia.org/w/api.php?action=query&prop=pageprops&ppprop=wikibase_item&redirects=1&format=json",
    )?;
    url.query_pairs_mut().append_pair("titles", &title);
    let data = get(client, url).await?;
    let Some(id) = data["query"]["pages"]
        .as_object()
        .and_then(|p| p.values().next())
        .and_then(|p| p["pageprops"]["wikibase_item"].as_str())
    else {
        return Ok(None);
    };
    let claims = entity(client, id).await?;
    let Some((unit, rows)) = periods(&claims, Utc::now().year()) else {
        return Ok(None);
    };
    if !currencies.contains_key(unit) {
        let unit_data = entity(client, unit).await?;
        let Some(code) = unit_data["P498"][0]["mainsnak"]["datavalue"]["value"].as_str() else {
            return Ok(None);
        };
        currencies.insert(unit.into(), code.into());
    }
    Ok(Some(
        json!({"source":"wikidata","qid":id,"currency":currencies[unit],"periods":rows}),
    ))
}
pub(super) async fn run(db: &Client, root: &Path, args: &[String]) -> Result<()> {
    if env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
        return Err("Requires Wikidata access".into());
    }
    let f = parse(args, &[], &["out"])?;
    let output = f.get("out").ok_or("Specify --out FILE")?;
    let mut result: BTreeMap<String, Value> =
        serde_json::from_slice(&fs::read(root.join("src/server/data/earningsAnnual.json"))?)?;
    result.retain(|_, v| v["source"] == "manual");
    let client = reqwest::Client::builder()
        .user_agent("Chronopin/1.0 (earnings widget build; https://www.chronopin.com)")
        .timeout(std::time::Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let mut currencies = BTreeMap::new();
    for row in db.query(SQL, &[]).await? {
        let name: String = row.try_get(0)?;
        if result.contains_key(&name) {
            continue;
        }
        match fetch(&client, row.try_get(1)?, &mut currencies).await? {
            Some(data) => {
                result.insert(name, data);
            }
            None => eprintln!("No usable series for {name}"),
        }
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    }
    serde_json::to_writer_pretty(fs::File::create_new(output)?, &result)?;
    println!("{} annual series", result.len());
    Ok(())
}
#[test]
fn same_currency_recent_annual_periods() {
    let claim = |y, amount: &str, u: &str, rank: &str| json!({"rank":rank,"mainsnak":{"datavalue":{"value":{"amount":amount,"unit":u}}},"qualifiers":{"P585":[{"datavalue":{"value":{"time":format!("+{y}-12-31")}}}]}});
    let v = json!({"P2139":[claim(2022,"+1000000","Q1","normal"),claim(2023,"+5000000","Q2","normal"),claim(2024,"+1","Q2","normal"),claim(2024,"+2000000","Q2","preferred"),claim(2025,"+4000000","Q2","normal")],"P2295":[claim(2025,"-25","Q1","normal"),claim(2024,"-1","Q2","normal")]});
    let (unit, p) = periods(&v, 2026).unwrap();
    assert_eq!(unit, "Q2");
    assert_eq!(p.len(), 3);
    assert_eq!(p[1]["earnings"], -1.0);
    assert_eq!(p[1]["revenue"], 2000000.0);
    assert!(p[2]["earnings"].is_null());
    assert!(periods(&v, 2029).is_none());
}
