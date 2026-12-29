use super::*;
const MW: &str = "IT power (MW)";
const H100: &str = "H100 equivalents";
const COST: &str = "Total capital cost (2025 USD billions)";
const SAVE: &str = r#"INSERT INTO "PinPerf" ("pinId",charts,tables,"checkedAt") VALUES($1,$2,$3,now())
 ON CONFLICT("pinId") DO UPDATE SET charts=excluded.charts,tables=excluded.tables,"checkedAt"=now()
 WHERE ("PinPerf".charts,"PinPerf".tables) IS DISTINCT FROM (excluded.charts,excluded.tables)"#;
fn csv(file: &Path) -> Result<Vec<V>> {
    let mut rdr = csv::Reader::from_path(file)?;
    let mut out = vec![];
    for r in rdr.deserialize::<BTreeMap<String, String>>() {
        out.push(json!(r?))
    }
    Ok(out)
}
fn chart(points: &[V], key: &str, title: &str, unit: &str, scale: f64, day: &str) -> Option<V> {
    let mut pairs = vec![];
    for p in points {
        if let Some(n) = number(&p[key]).filter(|n| *n >= 0.)
            && pairs.last().is_none_or(|(_, v)| *v != n)
        {
            pairs.push((txt(p, "Date"), n))
        }
    }
    if pairs.len() < 2 {
        return None;
    }
    let n = pairs.len();
    let sel = if n > 12 {
        (0..12).map(|i| pairs[(i * (n - 1) + 5) / 11]).collect()
    } else {
        pairs
    };
    let current = sel.iter().rposition(|(d, _)| *d <= day);
    let mut bars = vec![];
    for (i, (d, n)) in sel.into_iter().enumerate() {
        let mut bar = json!({"label":if d>day{format!("{d} (proj.)")}else{d.into()},"value":(n*scale).round()/scale});
        if Some(i) == current {
            bar["highlight"] = true.into()
        }
        bars.push(bar)
    }
    Some(
        json!({"title":title,"unit":unit,"higherIsBetter":true,"sourceUrl":EPOCH,"note":"Epoch AI estimates based on imagery, permits and company statements. Later dates are projections.","bars":bars}),
    )
}
fn perf(points: &[V], day: &str) -> Option<V> {
    let charts = [
        (MW, "IT power over time", "MW", 10.),
        (H100, "AI compute over time", "H100e", 1.),
        (COST, "Capital cost over time", "2025 USD bn", 100.),
    ]
    .into_iter()
    .filter_map(|(k, t, u, s)| chart(points, k, t, u, s, day))
    .collect::<Vec<_>>();
    let rows = points
        .iter()
        .filter(|p| !txt(p, "Construction status").is_empty())
        .take(40)
        .map(|p| {
            json!([
                p["Date"],
                txt(p, "Construction status")
                    .chars()
                    .take(200)
                    .collect::<String>()
            ])
        })
        .collect::<Vec<_>>();
    let mut tables = vec![];
    if !rows.is_empty() {
        tables.push(json!({"title":"Construction timeline (Epoch AI)","columns":["Date","Observed status"],"rows":rows,"note":"Epoch AI satellite-imagery notes, in date order.","sourceUrl":EPOCH}))
    }
    if tables.is_empty() && charts.is_empty() {
        return None;
    }
    Some(json!({"charts":charts,"tables":tables}))
}
pub(super) async fn run(
    tx: &Transaction<'_>,
    dir: &Path,
    f: &Flags,
    selected: &[i32],
    apply: bool,
) -> Result<Vec<V>> {
    let day = as_of(f)?.to_string();
    let author = author(f)?;
    let mut by_name = BTreeMap::<String, Vec<V>>::new();
    for r in csv(&dir.join("data_center_timelines.csv"))? {
        let name = slug(txt(&r, "Data center"));
        if name.is_empty() {
            return Err("Missing Data center column".into());
        }
        txt(&r, "Date").parse::<NaiveDate>()?;
        by_name.entry(name).or_default().push(r);
    }
    for points in by_name.values_mut() {
        points.sort_by(|a, b| txt(a, "Date").cmp(txt(b, "Date")))
    }
    let mut pins = BTreeMap::new();
    for row in tx.query(r#"SELECT id,"sourceUrl",title FROM "Pin" WHERE "utcDeletedDateTime" IS NULL AND ("sourceUrl" LIKE 'https://epoch.ai/data/data-centers#%' OR (id=7301 AND title ILIKE '%los lunas%')) ORDER BY id"#,&[]).await?{
 let id:i32=row.get(0);
 let name=if id==7301{"meta-los-lunas"}else{row.get::<_,&str>(1).split_once('#').ok_or("Missing Epoch handle")?.1};
 pins.insert(name.to_owned(),id);
 }
    let path = f
        .get("map")
        .map(PathBuf::from)
        .unwrap_or_else(|| dir.join("epoch_map_unwrapped.json"));
    let map = if path.is_file() {
        read(&path)?
    } else {
        V::Null
    };
    let mut results = vec![];
    if selected.is_empty() {
        for c in csv(&dir.join("data_centers.csv"))? {
            let name = txt(&c, "Name");
            let key = slug(name);
            if key.is_empty() {
                return Err("Invalid campus Name".into());
            }
            if pins.contains_key(&key) {
                continue;
            }
            let pos = items(&map["dataCenters"])
                .iter()
                .find(|s| slug(txt(s, "id")) == key)
                .and_then(|s| shapes::point(&s["lngLat"]));
            if pos.is_none() && txt(&c, "Address").is_empty() {
                continue;
            }
            let latest = by_name.get(&key).and_then(|l| {
                l.iter()
                    .rev()
                    .find(|r| txt(r, "Date") <= day.as_str() && positive(&r[MW]).is_some())
            });
            let mw = positive(&c["Current power (MW)"]).or_else(|| positive(&latest?[MW]));
            let h = positive(&c["Current H100 equivalents"]).map(|n| n.round() as i64);
            let url = format!("{EPOCH}#{key}");
            let mut data = json!({"megawatts":mw,"h100Equivalents":h,"sourceUrl":url,"note":format!("Epoch AI Frontier Data Center ({name})")});
            if h.is_some() {
                data["chipModel"] = "H100-equivalents (Epoch AI)".into()
            }
            facilities::enrich(&mut data, mw);
            let addr = c["Address"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(txt(&c, "Country"));
            let owner = txt(&c, "Owner")
                .split([',', '#'])
                .next()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(name)
                .trim();
            let title = format!(
                "{name}: {}Frontier AI Data Center Cluster in {addr}",
                mw.map(|n| format!("{n} MW ")).unwrap_or_default()
            );
            let date = latest
                .or_else(|| by_name.get(&key)?.last())
                .map(|p| txt(p, "Date"))
                .unwrap_or(&day);
            let record = json!({"data":data,"title":title,"description":format!("{name} ({addr}) is a frontier AI data center campus owned by {owner}."),"date":date,"address":addr,"owner":owner,"price":positive(&c["Current total capital cost (2025 USD billions)"]).map(|x|(x*1e9).round()),"lon":pos.map(|p|p[0]),"lat":pos.map(|p|p[1]),"sourceUrl":url});
            if let Some(id) = facilities::create(tx, &record, author, apply).await? {
                results.push(json!({"action":"seed","record":record,"id":(id>0).then_some(id)}));
                pins.insert(key, id);
            }
        }
    }
    for (key, points) in by_name {
        let Some(id) = pins.get(&key).or_else(|| {
            let mut matches = items(&map["dataCenters"])
                .iter()
                .map(|m| slug(txt(m, "id")))
                .filter(|s| !s.is_empty() && (s.ends_with(&key) || key.ends_with(s)))
                .filter_map(|s| pins.get(&s));
            let a = matches.next()?;
            matches.next().is_none().then_some(a)
        }) else {
            eprintln!("Unmatched timeline {key}");
            continue;
        };
        if !selected.is_empty() && !selected.contains(id) {
            continue;
        }
        let Some(v) = perf(&points, &day) else {
            continue;
        };
        if *id > 0 {
            let existing = tx
                .query_opt(
                    r#"SELECT charts,tables FROM "PinPerf" WHERE "pinId"=$1"#,
                    &[&id],
                )
                .await?;
            if let Some(prev) = existing {
                let old = [prev.get::<_, V>(0), prev.get::<_, V>(1)];
                if old.iter().flat_map(items).any(|r| r["sourceUrl"] != EPOCH) {
                    eprintln!("Preserved non-Epoch charts for {id}");
                    continue;
                }
                if old[0] == v["charts"] && old[1] == v["tables"] {
                    continue;
                }
            }
        }
        if apply {
            tx.execute(SAVE, &[&id, &v["charts"], &v["tables"]]).await?;
        }
        results
            .push(json!({"action":"timeline","id":(*id>0).then_some(*id),"campus":key,"value":v}));
    }
    Ok(results)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retains_endpoints_and_projection() {
        let rows=(1..=23).map(|i|json!({"Date":format!("2026-01-{i:02}"),MW:i,"Construction status":"Site work"})).collect::<Vec<_>>();
        let v = perf(&rows, "2026-01-13").unwrap();
        let bars = items(&v["charts"][0]["bars"]);
        assert_eq!(bars.len(), 12);
        assert_eq!(bars[6]["highlight"], true);
        assert_eq!(bars[11]["label"], "2026-01-23 (proj.)");
        assert_eq!(items(&v["tables"][0]["rows"]).len(), 23);
        assert_eq!(perf(&[json!({MW:1}), json!({MW:1})], "2026-01-01"), None)
    }
}
