use super::rubrics::{Spec, field, url};
use super::*;
pub(super) const SPECS: &[Spec] = &[
    ("candidates", "PinCandidate", ""),
    ("competitors", "PinCompetitor", ""),
    ("sales", "PinSales", "figures"),
    ("players", "PinSteamApp", "apps"),
    ("pro-tips", "PinProTip", "tips"),
];
pub(super) const RECORDS: &[Spec] = &[
    ("forecast", "PinForecast", ""),
    ("market-impact", "PinMarketImpact", ""),
    ("game-info", "PinGameInfo", ""),
];
fn required(v: &V, max: usize) -> Result<V> {
    let text = field(v, max)?;
    if text.is_null() {
        return Err(BAD);
    }
    Ok(text)
}
fn number(v: &V, min: i64, max: i64) -> Result<V> {
    Ok(json!(
        v.as_i64().filter(|n| (min..=max).contains(n)).ok_or(BAD)?
    ))
}
fn optional(v: &V, min: i64, max: i64) -> Result<V> {
    if v.is_null() {
        Ok(V::Null)
    } else {
        number(v, min, max)
    }
}
fn pick(v: &V, allowed: &str) -> Result<V> {
    if allowed.split_whitespace().any(|k| v == k) {
        Ok(v.clone())
    } else {
        Err(BAD)
    }
}
fn date(v: &V) -> Result<V> {
    if v.is_null() {
        return Ok(V::Null);
    }
    let day = v
        .as_str()
        .filter(|s| s.len() == 10 && s.parse::<chrono::NaiveDate>().is_ok())
        .ok_or(BAD)?;
    Ok(json!(day))
}
fn list(v: &V, max: usize) -> Result<&[V]> {
    if v.is_null() {
        return Ok(&[]);
    }
    v.as_array()
        .map(Vec::as_slice)
        .filter(|a| a.len() <= max)
        .ok_or(BAD)
}
pub(super) fn record(kind: &str, v: &V, old: &V) -> Result<V> {
    match kind {
        "forecast" => {
            let mut evidence = vec![];
            for e in list(&v["evidence"], 6)? {
                evidence.push(json!({"pinId":number(&e["pinId"],1,2147483647)?,"note":required(&e["note"],200)?}))
            }
            let mut outcomes = vec![];
            for o in list(&v["outcomes"], 60)? {
                let mut entry = json!({"label":required(&o["label"],500)?,"probability":number(&o["probability"],0,100)?});
                if !o["market"].is_null() {
                    let market = url(&o["market"])?;
                    let u = url::Url::parse(market.as_str().ok_or(BAD)?).map_err(|_| BAD)?;
                    if !matches!(
                        u.host_str(),
                        Some(
                            "polymarket.com"
                                | "www.polymarket.com"
                                | "kalshi.com"
                                | "www.kalshi.com"
                        )
                    ) || u.path().len() <= 1
                    {
                        return Err(BAD);
                    }
                    entry["market"] = market;
                }
                outcomes.push(entry)
            }
            Ok(
                json!({"outcome":required(&v["outcome"],200)?,"reasoning":required(&v["reasoning"],1200)?,"probability":optional(&v["probability"],0,100)?,"marketProbability":optional(&v["marketProbability"],0,100)?,"evidence":evidence,"outcomes":outcomes}),
            )
        }
        "market-impact" => Ok(
            json!({"weight":number(&v["weight"],1,10)?,"reason":required(&v["reason"],500)?,"assets":field(&v["assets"],200)?}),
        ),
        "game-info" => {
            let board = if v["maturityBoard"].is_null() || v["maturityBoard"] == "" {
                V::Null
            } else {
                pick(&v["maturityBoard"], "ESRB PEGI")?
            };
            let rating = field(&v["maturityRating"], 32)?;
            if board.is_null() && !rating.is_null() {
                return Err(BAD);
            }
            let source = if v["source"].is_null() {
                json!("hand")
            } else {
                pick(&v["source"], "steam wikidata session hand")?
            };
            if old["source"] == "hand" && source != "hand" {
                return Err(S::CONFLICT);
            }
            let descriptors = list(&v["descriptors"], 20)?
                .iter()
                .map(|d| required(d, 80))
                .collect::<Result<Vec<V>>>()?;
            let mut platforms = vec![];
            for k in list(&v["platforms"], 100)? {
                let k = pick(
                    k,
                    "windows macos linux ps5 ps4 ps3 xbox-series xbox-one xbox-360 switch switch2 steam-deck",
                )?;
                if !platforms.contains(&k) {
                    platforms.push(k)
                }
            }
            Ok(
                json!({"source":source,"sourceUrl":url(&v["sourceUrl"])?,"descriptors":descriptors,"platforms":platforms,"maturityBoard":board,"maturityRating":rating}),
            )
        }
        _ => Err(BAD),
    }
}
fn entries((kind, _, field_name): Spec, b: &V) -> Result<Vec<V>> {
    let (min, max) = match kind {
        "candidates" => (0, 200),
        "competitors" => (0, 12),
        "sales" => (1, 50),
        "players" => (1, 5),
        "pro-tips" => (1, 6),
        _ => return Err(BAD),
    };
    let input = if field_name.is_empty() {
        b
    } else {
        &b[field_name]
    };
    let items = input
        .as_array()
        .filter(|a| (min..=max).contains(&a.len()))
        .ok_or(BAD)?;
    let mut out: Vec<V> = Vec::new();
    for (i, v) in items.iter().enumerate() {
        let mut row = match kind {
            "players" => {
                let id = number(&v["appId"], 1, 2147483647)?;
                out.retain(|r| r["appId"] != id);
                json!({"appId":id,"kind":pick(&v["kind"],"game demo")?})
            }
            "pro-tips" => json!({"position":i,"tip":required(&v["tip"],500)?}),
            "sales" => {
                let metric = pick(&v["metric"], "revenue units")?;
                let cur = field(&v["currency"], 3)?;
                let currency = cur
                    .as_str()
                    .filter(|s| s.len() == 3 && s.bytes().all(|b| b.is_ascii_alphabetic()))
                    .map(str::to_ascii_uppercase);
                if (metric == "revenue") != currency.is_some() || url(&v["sourceUrl"])?.is_null() {
                    return Err(BAD);
                }
                json!({"metric":metric,"currency":currency,"value":v["value"].as_f64().filter(|n|*n>=0.).ok_or(BAD)?,"asOf":date(&v["asOf"])?,"quote":field(&v["quote"],500)?,"scope":field(&v["scope"],60)?,"period":field(&v["period"],80)?})
            }
            "candidates" => {
                json!({"rank":number(&v["rank"],1,32767)?,"category":pick(&v["category"],"record album song artist entry setlist ranking")?,"name":required(&v["name"],200)?,"artist":field(&v["artist"],200)?,"workPinId":optional(&v["workPinId"],1,2147483647)?,"odds":optional(&v["odds"],0,100)?,"oddsLabel":field(&v["oddsLabel"],100)?,"previewUrl":url(&v["previewUrl"])?,"asOf":if v["asOf"].is_null(){json!(chrono::Utc::now().date_naive().to_string())}else{date(&v["asOf"])?}})
            }
            "competitors" => {
                json!({"rank":number(&v["rank"],1,32767)?,"name":required(&v["name"],200)?,"maker":field(&v["maker"],200)?,"summary":field(&v["summary"],400)?,"competitorPinId":optional(&v["competitorPinId"],1,2147483647)?})
            }
            _ => return Err(BAD),
        };
        if kind != "players" {
            row["sourceUrl"] = url(&v["sourceUrl"])?
        }
        out.push(row)
    }
    Ok(out)
}
pub(super) async fn replace(tx: &Transaction<'_>, id: i32, spec: Spec, b: &V) -> Result<Vec<V>> {
    let data = entries(spec, b)?;
    let table = spec.1;
    tx.execute(
        &format!(r#"DELETE FROM "{table}" WHERE "pinId"=$1"#),
        &[&id],
    )
    .await
    .map_err(db_error)?;
    if let Some(row) = data.first() {
        let names = row
            .as_object()
            .ok_or(BAD)?
            .keys()
            .map(|k| format!(r#""{k}""#))
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            r#"INSERT INTO "{table}" ("pinId",{names}) SELECT $1,{names} FROM jsonb_populate_recordset(NULL::"{table}",$2)"#
        );
        tx.execute(&sql, &[&id, &json!(data)])
            .await
            .map_err(write_error)?;
    }
    Ok(data)
}
#[test]
fn validates_entire_collection() {
    assert!(
        entries(
            SPECS[0],
            &json!([{"rank":1,"category":"song","name":"A"},{"rank":2,"category":"song","name":""}])
        )
        .is_err()
    );
    assert!(
        entries(
            SPECS[2],
            &json!({"figures":[{"metric":"revenue","value":12,"sourceUrl":"https://example.org"}]})
        )
        .is_err()
    );
    assert!(
        record(
            "forecast",
            &json!({"outcome":"A","reasoning":"B","probability":101}),
            &V::Null
        )
        .is_err()
    );
}
