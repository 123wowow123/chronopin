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
    ("event-info", "PinEventInfo", ""),
    ("performance", "PinPerf", ""),
    ("factory", "PinFactory", ""),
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
        "performance" => performance(v),
        "event-info" => event(v, old),
        "factory" => factory(v, old),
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
fn performance(v: &V) -> Result<V> {
    let charts = list(&v["charts"], 6)?;
    let tables = list(&v["tables"], 6)?;
    if charts.is_empty() && tables.is_empty() {
        return Err(BAD);
    }
    for c in charts.iter().chain(tables) {
        required(&c["title"], 200)?;
        field(&c["note"], 1000)?;
        url(&c["sourceUrl"])?;
    }
    for c in charts {
        required(&c["unit"], 80)?;
        let bars = list(&c["bars"], 12)?;
        if bars.len() < 2 {
            return Err(BAD);
        }
        for b in bars {
            required(&b["label"], 200)?;
            b["value"].as_f64().filter(|x| *x >= 0.).ok_or(BAD)?;
        }
    }
    for t in tables {
        let columns = list(&t["columns"], 8)?;
        let rows = list(&t["rows"], 40)?;
        if columns.len() < 2 || rows.is_empty() {
            return Err(BAD);
        }
        for c in columns {
            required(c, 120)?;
        }
        for row in rows {
            let cells = list(row, columns.len())?;
            if cells.len() != columns.len() {
                return Err(BAD);
            }
            for cell in cells {
                required(cell, 500)?;
            }
        }
    }
    Ok(json!({"charts":charts,"tables":tables}))
}
fn event(v: &V, old: &V) -> Result<V> {
    let source = if v["source"].is_null() {
        json!("hand")
    } else {
        pick(&v["source"], "markup claude session hand")?
    };
    if old["source"] == "hand" && source != "hand" {
        return Err(S::CONFLICT);
    }
    let mut performers = vec![];
    for p in list(&v["performers"], 150)? {
        performers.push(json!({"name":required(&p["name"],200)?,"type":pick(&p["type"],"Person PerformingGroup")?,"url":url(&p["url"])?}))
    }
    let tiers = list(&v["tiers"], 30)?;
    let mut prices = vec![];
    for t in tiers {
        required(&t["label"], 120)?;
        prices.push(t["price"].as_f64().filter(|n| *n >= 0.).ok_or(BAD)?);
    }
    let price = |k: &str| {
        if v[k].is_null() {
            Ok(None)
        } else {
            v[k].as_f64().filter(|n| *n >= 0.).map(Some).ok_or(BAD)
        }
    };
    let low = price("lowPrice")?.or_else(|| prices.iter().copied().reduce(f64::min));
    let high = price("highPrice")?
        .or_else(|| prices.iter().copied().reduce(f64::max))
        .or(low);
    if high < low {
        return Err(BAD);
    }
    let currency = field(&v["priceCurrency"], 3)?;
    let currency = currency
        .as_str()
        .filter(|s| s.len() == 3 && s.bytes().all(|b| b.is_ascii_alphabetic()))
        .map(str::to_ascii_uppercase);
    if low.is_some() && currency.is_none() {
        return Err(BAD);
    }
    let itinerary = list(&v["itinerary"], 20)?;
    for d in itinerary {
        required(&d["label"], 120)?;
        let items = list(&d["items"], 30)?;
        if items.is_empty() {
            return Err(BAD);
        }
        for item in items {
            required(item, 200)?;
        }
    }
    Ok(
        json!({"performers":performers,"ticketUrl":url(&v["ticketUrl"])?,"lowPrice":low,"highPrice":high,"priceCurrency":currency,"tiers":tiers,"itinerary":itinerary,"availability":field(&v["availability"],16)?,"onSaleDate":field(&v["onSaleDate"],64)?,"source":source,"sourceUrl":url(&v["sourceUrl"])?}),
    )
}
fn evidence(e: &V, day: &V) -> Result<()> {
    required(&e["title"], 1024)?;
    required(&e["quote"], 300)?;
    if !url(&e["url"])?
        .as_str()
        .is_some_and(|s| s.starts_with("https://"))
        || date(&e["publishedDate"])?.as_str() > day.as_str()
    {
        return Err(BAD);
    }
    Ok(())
}
fn factory(v: &V, old: &V) -> Result<V> {
    let source = pick(&v["source"], "session hand")?;
    if old["profile"]["source"] == "hand" && source != "hand" {
        return Err(S::CONFLICT);
    }
    let day = date(&v["assessmentDate"])?;
    if day.is_null() || v["rubricYear"] != 2026 {
        return Err(BAD);
    }
    required(&v["sector"], 160)?;
    pick(
        &v["status"],
        "announced construction commissioning production offline",
    )?;
    if v["axes"].as_object().is_none_or(|a| a.len() != 6) {
        return Err(BAD);
    }
    for key in [
        "scale",
        "automation",
        "technical",
        "efficiency",
        "supplyChain",
        "workforce",
    ] {
        let a = &v["axes"][key];
        required(&a["reasoning"], 2000)?;
        let refs = list(&a["sources"], 6)?;
        if !a["sources"].is_array() {
            return Err(BAD);
        }
        for e in refs {
            evidence(e, &day)?;
        }
        if a.get("score") == Some(&V::Null) {
            pick(&a["basis"], "unknown")?;
        } else {
            a["score"]
                .as_f64()
                .filter(|n| (0.0..=5.).contains(n) && (n * 2.).fract() == 0.)
                .ok_or(BAD)?;
            pick(&a["basis"], "planned demonstrated")?;
            if refs.is_empty() || v["status"] == "announced" && a["basis"] == "demonstrated" {
                return Err(BAD);
            }
            let b = &a["benchmark"];
            if matches!(key, "scale" | "efficiency") || !b.is_null() {
                number(&b["cohortSize"], 5, i64::MAX)?;
                required(&b["description"], 2000)?;
                let sources = list(&b["sources"], 6)?;
                if sources.is_empty() {
                    return Err(BAD);
                }
                for e in sources {
                    evidence(e, &day)?;
                }
            }
        }
    }
    if !v["metrics"].is_array() {
        return Err(BAD);
    }
    let mut keys = std::collections::HashSet::new();
    for k in ["metrics", "milestones", "capacityPoints"] {
        if v.get(k).is_some_and(|v| !v.is_array()) {
            return Err(BAD);
        }
        let items = list(&v[k], 12)?;
        if k == "capacityPoints" && !v[k].is_null() && items.len() < 2 {
            return Err(BAD);
        }
        for m in items {
            required(&m["label"], 100)?;
            pick(&m["basis"], "planned demonstrated")?;
            evidence(&m["source"], &day)?;
            if k == "metrics" {
                required(&m["value"], 500)?;
                if v["status"] == "announced" && m["basis"] == "demonstrated" {
                    return Err(BAD);
                }
                if let Some(key) = m.get("key") {
                    pick(
                        key,
                        "investment employment floorArea siteArea capacity timeline stage products",
                    )?;
                    if !keys.insert(key.as_str().ok_or(BAD)?) {
                        return Err(BAD);
                    }
                }
                if let Some(lines) = m.get("breakdown") {
                    let lines = list(lines, 16)?;
                    if lines.len() < 2 {
                        return Err(BAD);
                    }
                    for line in lines {
                        pick(&line["kind"], "sourced assumption result")?;
                        required(&line["label"], 100)?;
                        required(&line["value"], 200)?;
                        if line["kind"] != "sourced" || line.get("note").is_some() {
                            required(&line["note"], 500)?;
                        }
                        if line["kind"] == "sourced" || line.get("source").is_some() {
                            evidence(&line["source"], &day)?;
                        }
                    }
                }
            } else {
                let label = required(&m["date"], 100)?;
                let raw = label.as_str().ok_or(BAD)?;
                if raw.len() == 10
                    && raw.bytes().enumerate().all(|(i, c)| {
                        if i == 4 || i == 7 {
                            c == b'-'
                        } else {
                            c.is_ascii_digit()
                        }
                    })
                {
                    let event = date(&label)?;
                    if m["basis"] == "demonstrated" && event.as_str() > day.as_str() {
                        return Err(BAD);
                    }
                }
            }
            if k == "capacityPoints" {
                pick(&m["kind"], "it utility generation")?;
                if m["kind"] != items[0]["kind"] {
                    return Err(BAD);
                }
                m["mw"]
                    .as_f64()
                    .filter(|n| *n > 0. && *n <= 100000.)
                    .ok_or(BAD)?;
            }
        }
    }
    Ok(json!({"profile":v}))
}
#[test]
fn detail_validation() {
    assert!(
        event(
            &json!({"lowPrice":200,"highPrice":10,"priceCurrency":"USD"}),
            &V::Null
        )
        .is_err()
    );
    assert_eq!(
        event(
            &json!({"tiers":[{"label":"Front","price":50}],"priceCurrency":"usd"}),
            &V::Null
        )
        .unwrap()["lowPrice"],
        50.
    );
    assert!(
        performance(&json!({"tables":[{"title":"Results","columns":["a","b"],"rows":[["x"]]}]}))
            .is_err()
    );
    assert!(
        factory(
            &json!({"source":"session"}),
            &json!({"profile":{"source":"hand"}})
        )
        .is_err()
    );
}
