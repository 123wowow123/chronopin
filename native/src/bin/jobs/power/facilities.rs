use super::*;
const SAVE_DC: &str = r#"INSERT INTO "PinDatacenter"
 ("pinId","waterGallonsPerDay","waterBasis",chips,"chipModel","h100Equivalents",acres,sqft,buildings,generators,cooling,"powerSource","sourceUrl",note)
 SELECT $1,r."waterGallonsPerDay",r."waterBasis",r.chips,r."chipModel",r."h100Equivalents",r.acres,r.sqft,r.buildings,r.generators,r.cooling,r."powerSource",r."sourceUrl",r.note
 FROM jsonb_populate_record(NULL::"PinDatacenter",$2) r
 ON CONFLICT ("pinId") DO UPDATE SET
 "waterGallonsPerDay"=coalesce("PinDatacenter"."waterGallonsPerDay",excluded."waterGallonsPerDay"),
 "waterBasis"=CASE WHEN "PinDatacenter"."waterGallonsPerDay" IS NULL THEN excluded."waterBasis" ELSE "PinDatacenter"."waterBasis" END,
 chips=coalesce("PinDatacenter".chips,excluded.chips),"chipModel"=coalesce("PinDatacenter"."chipModel",excluded."chipModel"),
 "h100Equivalents"=coalesce("PinDatacenter"."h100Equivalents",excluded."h100Equivalents"),
 acres=coalesce("PinDatacenter".acres,excluded.acres),sqft=coalesce("PinDatacenter".sqft,excluded.sqft),
 buildings=coalesce("PinDatacenter".buildings,excluded.buildings),generators=coalesce("PinDatacenter".generators,excluded.generators),
 cooling=coalesce("PinDatacenter".cooling,excluded.cooling),"powerSource"=coalesce("PinDatacenter"."powerSource",excluded."powerSource"),
 "sourceUrl"=coalesce("PinDatacenter"."sourceUrl",excluded."sourceUrl"),note=coalesce("PinDatacenter".note,excluded.note),"checkedAt"=now()"#;
const SAVE_MW: &str = r#"INSERT INTO "PinPower" ("pinId",megawatts,kind,source,"sourceUrl",note) VALUES($1,$2::float8,'usage','hand',$3,'IT capacity from cited facility data') ON CONFLICT DO NOTHING"#;
const SAVE_ENERGY: &str = r#"INSERT INTO "PinEnergy" ("pinId",gwh,basis,"sourceUrl",note,"checkedAt") VALUES($1,$2::float8,'calculated',$3,'Calculated from MW capacity at 60% load factor',now()) ON CONFLICT DO NOTHING"#;
pub(super) fn estimated(mw: f64) -> i64 {
    (mw * 1000. * 24. * 0.7 * 0.6 * 0.45 * 0.264172).round() as i64
}
pub(super) fn enrich(dc: &mut V, mw: Option<f64>) {
    if dc["waterGallonsPerDay"].is_null()
        && let Some(mw) = mw
        && estimated(mw) > 0
    {
        dc["waterGallonsPerDay"] = estimated(mw).into();
        dc["waterBasis"] = "estimated".into()
    }
}
pub(super) async fn save(tx: &Transaction<'_>, id: i32, v: &V) -> Result<()> {
    let url = v["sourceUrl"].as_str();
    if let Some(mw) = positive(&v["megawatts"]) {
        tx.execute(SAVE_MW, &[&id, &mw, &url]).await?;
        let gwh = (mw * 8.76 * 0.6 * 10.).round() / 10.;
        if gwh > 0. {
            tx.execute(SAVE_ENERGY, &[&id, &gwh, &url]).await?;
        }
    }
    tx.execute(SAVE_DC, &[&id, v]).await?;
    Ok(())
}
fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
pub(super) async fn create(
    tx: &Transaction<'_>,
    record: &V,
    author: Option<i32>,
    apply: bool,
) -> Result<Option<i32>> {
    let url = txt(record, "sourceUrl");
    if !url::Url::parse(url).is_ok_and(|u| {
        u.scheme() == "https" && u.has_host() && u.username().is_empty() && u.password().is_none()
    }) {
        return Err(format!("Invalid citation {url}").into());
    }
    if apply {
        tx.query_one(
            "SELECT pg_advisory_xact_lock(hashtextextended($1,0))",
            &[&url],
        )
        .await?;
    }
    if tx
        .query_opt(
            r#"SELECT 1 FROM "Pin" WHERE "sourceUrl"=$1 LIMIT 1"#,
            &[&url],
        )
        .await?
        .is_some()
    {
        return Ok(None);
    }
    if !apply {
        return Ok(Some(0));
    }
    let author:i32=tx.query_opt(r#"SELECT id FROM "User" WHERE "utcDeletedDateTime" IS NULL AND (id=$1::int OR ($1 IS NULL AND "userName"='@TechDesk')) ORDER BY id LIMIT 1"#,&[&author]).await?.ok_or("Provide --author ID for a local active author")?.get(0);
    let owner = txt(record, "owner");
    let company: Option<i32> = if owner.is_empty() {
        None
    } else {
        Some(tx.query_one(r#"INSERT INTO "Company"(name) VALUES($1) ON CONFLICT(name) DO UPDATE SET name="Company".name RETURNING id"#,&[&owner]).await?.get(0))
    };
    let date = txt(record, "date").parse::<NaiveDate>()?;
    let title = txt(record, "title");
    let description = format!("<p>{}</p>", escape(txt(record, "description")));
    let summary = format!(
        "<p>{}<cite data-ref=\"{}\"></cite></p>",
        escape(txt(record, "description")),
        escape(url)
    );
    let pos = shapes::point(record);
    let id:i32=tx.query_one(r#"INSERT INTO "Pin"(title,description,"longFormSummary","sourceUrl",address,location,"companyId",price,"priceCurrency","dateConfidence","dateConfidenceReasoning","utcStartDateTime","allDay","userId")
 VALUES($1,$2,$3,$4,$5,CASE WHEN $6::float8 IS NOT NULL THEN ST_SetSRID(ST_MakePoint($6,$7::float8),4326)::geography END,$8,$9::float8,CASE WHEN $9 IS NOT NULL THEN 'USD' END,'estimated','Dated to the cited campus dataset milestone',$10::date::timestamp AT TIME ZONE 'UTC',true,$11) RETURNING id"#,&[&title,&description,&summary,&url,&record["address"].as_str(),&pos.map(|p|p[0]),&pos.map(|p|p[1]),&company,&positive(&record["price"]),&date,&author]).await?.get(0);
    tx.execute(r#"INSERT INTO "PinTag"("pinId",name,kind,source) SELECT $1,name,CASE WHEN name IN ('Infrastructure','Energy') THEN 'category' ELSE 'topic' END,'user' FROM unnest(ARRAY['Data Centers','Infrastructure','Energy']) tags(name) ON CONFLICT DO NOTHING"#,&[&id]).await?;
    tx.execute(r#"INSERT INTO "PinReference"("pinId",url,title,confidence,reasoning) VALUES($1,$2,$3,90,'Published facility dataset')"#,&[&id,&url,&title]).await?;
    save(tx, id, &record["data"]).await?;
    Ok(Some(id))
}
static MGD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(\d+(?:\.\d+)?)\s*(?:MGD|million\s+gallons?\s+(?:of\s+water\s+)?(?:per|a)\s+day)",
    )
    .unwrap()
});
static GPD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(\d{1,3}(?:,\d{3})+|\d{4,9})\s*(?:gallons?\s+(?:of\s+water\s+)?(?:per|a)\s+day|gal/d|gpd)").unwrap()
});
static ACRES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(\d{1,3}(?:,\d{3})*(?:\.\d+)?)\s*(?:-|\s)?acres?\b").unwrap()
});
static MSQFT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(\d+(?:\.\d+)?)\s*million\s*(?:sq\.?\s*ft\.?|square\s*feet|square-foot)")
        .unwrap()
});
static SQFT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(\d{1,3}(?:,\d{3})+)\s*(?:sq\.?\s*ft\.?|square\s*feet|square-foot)").unwrap()
});
static BLDG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(\d{1,3})\s+(?:data\s+center\s+|hyperscale\s+|compute\s+)?buildings?\b")
        .unwrap()
});
static GEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(\d{1,4})\s+(?:backup\s+|emergency\s+|diesel\s+|tier\s+4\s+|natural\s+gas\s+){0,3}generators?\b").unwrap()
});
static CHIP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(\d{1,3}(?:,\d{3})+|\d+\s*k)\s*(NVIDIA\s+(?:GB200|GB300|B200|H100|H200|Blackwell|Rubin)|AMD\s+MI3\d\dX?|AWS\s+Trainium\d?|Trainium\d?|Google\s+TPU\s*v\d\w*|TPU\s*v\d\w*|H100|H200|GB200|B200)\s*(?:GPUs?|chips?|accelerators?|superchips?)?").unwrap()
});
fn extract(text: &str) -> V {
    let mut out = json!({});
    let val = |rx: &Regex| positive(&json!(&rx.captures(text)?[1]));
    if let Some(w) = val(&MGD)
        .filter(|n| *n < 500.)
        .map(|n| n * 1e6)
        .or_else(|| val(&GPD).filter(|n| (500.0..=500e6).contains(n)))
    {
        out["waterGallonsPerDay"] = (w.round() as i64).into();
        out["waterBasis"] = if text.to_ascii_lowercase().contains("permit") {
            "permitted"
        } else {
            "published"
        }
        .into()
    }
    if let Some(n) = val(&ACRES).filter(|n| (1.0..=1e5).contains(n)) {
        out["acres"] = n.into()
    }
    if let Some(n) = val(&MSQFT)
        .filter(|n| *n < 100.)
        .map(|n| n * 1e6)
        .or_else(|| val(&SQFT))
    {
        out["sqft"] = (n.round() as i64).into()
    }
    for (k, r, limit) in [("buildings", &*BLDG, 500.), ("generators", &*GEN, 5000.)] {
        if let Some(n) = val(r).filter(|n| *n <= limit) {
            out[k] = (n as i64).into()
        }
    }
    if let Some(m) = CHIP.captures(text) {
        let count = m[1].to_ascii_lowercase();
        let n = count
            .strip_suffix('k')
            .and_then(|v| positive(&json!(v)))
            .map(|n| n * 1000.)
            .or_else(|| positive(&json!(count)));
        if let Some(n) = n.filter(|n| (500.0..=1e7).contains(n)) {
            out["chips"] = (n as i64).into();
            out["chipModel"] = m[2].into()
        }
    }
    let lower = text.to_ascii_lowercase();
    for (from, to) in [
        ("closed-loop liquid", "Closed-loop liquid cooling"),
        (
            "direct-to-chip liquid cooling",
            "Direct-to-chip liquid cooling",
        ),
        ("adiabatic cooling", "Adiabatic air-assisted cooling"),
        ("evaporative cooling", "Evaporative cooling towers"),
        ("air-cooled chillers", "Air-cooled chillers"),
    ] {
        if lower.contains(from) {
            out["cooling"] = to.into();
            break;
        }
    }
    out
}
fn fill(target: &mut V, v: &V) {
    if let Some(obj) = v.as_object() {
        for (k, x) in obj {
            if target[k].is_null() && !x.is_null() {
                target[k] = x.clone()
            }
        }
    }
}
fn tracked(r: &V, epoch: bool) -> V {
    let mut data = json!({});
    for (key, k) in [
        ("megawatts", "capacity_mw"),
        ("megawatts", "capacityMw"),
        ("chips", "chip_count"),
        ("acres", "sizeAcres"),
        ("acres", "acreage"),
        ("h100Equivalents", "h100_equivalents"),
        ("sqft", "sqft"),
        ("sqft", "facilitySizeSqft"),
        ("buildings", "building_count"),
        ("buildings", "numberOfBuildings"),
        ("generators", "generator_count"),
        ("generators", "numberOfGenerators"),
    ] {
        if let Some(n) = positive(&r[k]) {
            data[key] = if matches!(key, "megawatts" | "acres" | "h100Equivalents") {
                n.into()
            } else {
                (n.round() as i64).into()
            };
        }
    }
    let cooling = [
        txt(r, "coolingType"),
        txt(r, "coolingSource"),
        txt(r, "cooling_system"),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" · ");
    let names = |k: &str| {
        if r[k].is_array() {
            items(&r[k])
                .iter()
                .filter_map(V::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        } else {
            txt(r, k).into()
        }
    };
    let power = ["power_source", "powerSource", "btmPowerName"]
        .into_iter()
        .map(names)
        .find(|s| !s.is_empty())
        .unwrap_or_default();
    data["cooling"] = titles::normalize(&cooling, true).into();
    data["powerSource"] = titles::normalize(&power, false).into();
    if epoch {
        data["note"] = format!("Epoch AI cluster: {}", txt(r, "id")).into();
        if !txt(r, "chip_model").is_empty() {
            data["chipModel"] = r["chip_model"].clone()
        }
    } else if !r["id"].is_null() {
        data["note"] = format!(
            "Data Center Tracker #{}",
            r["id"].to_string().trim_matches('"')
        )
        .into()
    }
    data
}
fn checked_record(row: &V) -> Option<V> {
    if row["verification"]["publicReadback"] == false
        || row["verification"]["sourceWikisReady"] == false
    {
        return None;
    }
    let mut dc = row["datacenter"].clone();
    let title = txt(row, "title");
    let url = txt(row, "sourceUrl");
    let date = txt(row, "timelineDate").parse::<NaiveDate>().ok()?;
    if title.is_empty() || url.is_empty() || !dc.is_object() {
        return None;
    }
    dc["sourceUrl"] = url.into();
    Some(
        json!({"title":title,"sourceUrl":url,"data":dc,"date":date,"lat":row["latitude"],"lon":row["longitude"],"address":row["address"],"description":row["pinWiki"]["summary"].as_str().unwrap_or(title)}),
    )
}
fn from_tracker(row: &V, epoch: bool, as_of: NaiveDate) -> Option<V> {
    let name = if epoch {
        row["title"].as_str().unwrap_or(txt(row, "id"))
    } else {
        txt(row, "name")
    };
    let loc = shapes::point(if epoch { &row["lngLat"] } else { row })?;
    let handle = if epoch {
        slug(txt(row, "id"))
    } else {
        slug(name)
    };
    if handle.is_empty() || name.trim().is_empty() {
        return None;
    }
    let url = if epoch {
        format!("{EPOCH}#{handle}")
    } else {
        format!("{}#{handle}", tracker_url(row))
    };
    let mut data = tracked(row, epoch);
    let mw = positive(&data["megawatts"]);
    enrich(&mut data, mw);
    data["sourceUrl"] = url.clone().into();
    let date = ["dateAnnounced", "date"]
        .iter()
        .find_map(|k| txt(row, k).get(..10)?.parse::<NaiveDate>().ok())
        .unwrap_or(as_of);
    let spec = mw.map(|n| format!("{n} MW ")).unwrap_or_default();
    let title = format!("{name}: {spec}Data Center Campus");
    Some(
        json!({"title":title,"description":title,"sourceUrl":url,"data":data,"date":date,"lon":loc[0],"lat":loc[1],"owner":row["owner"],"address":row["address"].as_str().or_else(||row["state"].as_str()),"price":positive(&row["projectCost"])}),
    )
}
pub(super) fn snapshot(root: &Path, f: &Flags) -> Result<Vec<V>> {
    let path = f
        .get("file")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("docs/datacenter-stats-research-2026-10-21.json"));
    let data = read(&path)?;
    Ok(data["facilities"]
        .as_array()
        .or_else(|| data.as_array())
        .ok_or("Expected facilities array")?
        .clone())
}
fn nearby(a: &V, b: &V) -> bool {
    matches!((shapes::point(a),shapes::point(b)),(Some(p),Some(q)) if shapes::km(p,q)<1.2)
}
pub(super) async fn run(
    tx: &Transaction<'_>,
    root: &Path,
    dir: &Path,
    cmd: &str,
    f: &Flags,
    selected: &[i32],
    apply: bool,
) -> Result<Vec<V>> {
    let as_of = as_of(f)?;
    let author = author(f)?;
    let existing = pins(tx, &[], false).await?;
    let mut by_url = HashMap::<String, V>::new();
    let mut seeds = vec![];
    let mut mapped = HashMap::<usize, V>::new();
    if f.contains_key("file") || !f.contains_key("dir") {
        for row in snapshot(root, f)? {
            if let Some(record) = checked_record(&row) {
                by_url.insert(txt(&record, "sourceUrl").into(), record["data"].clone());
                seeds.push(record)
            }
        }
    }
    if f.contains_key("dir") {
        let (epoch, tracker) = load_sites(dir)?;
        for (set, is_epoch) in [(&epoch, true), (&tracker, false)] {
            for (i, j) in shapes::assign(&existing, set, is_epoch) {
                fill(
                    mapped.entry(i).or_insert_with(|| json!({})),
                    &tracked(&set[j], is_epoch),
                )
            }
            for row in set {
                if cmd == "power:campuses"
                    && items(&row["shapes"]["features"]).is_empty()
                    && row["geojson"].is_null()
                    && !items(&row["sites"]).iter().any(|s| !s["geojson"].is_null())
                {
                    continue;
                }
                if let Some(r) = from_tracker(row, is_epoch, as_of) {
                    seeds.push(r)
                }
            }
        }
        let path = dir.join("dct_fights.json");
        if path.is_file() {
            for fight in items(&read(&path)?) {
                let Some(pt) = shapes::point(&json!([fight["lng"], fight["lat"]])) else {
                    continue;
                };
                let data = extract(txt(fight, "summary"));
                if let Some((i, _)) = existing
                    .iter()
                    .enumerate()
                    .filter_map(|(i, p)| Some((i, shapes::km(pt, shapes::point(p)?))))
                    .filter(|(_, d)| *d <= 3.)
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                {
                    fill(mapped.entry(i).or_insert_with(|| json!({})), &data)
                }
            }
        }
    }
    let mut result = vec![];
    if cmd != "power:seed" {
        for (i, p) in existing.iter().enumerate() {
            let id = ident(&p["id"])?;
            if !selected.is_empty() && !selected.contains(&id) {
                continue;
            }
            let html = format!(
                "{} {} {}",
                txt(p, "title"),
                txt(p, "description"),
                txt(p, "summary")
            );
            let text = scraper::Html::parse_fragment(&html)
                .root_element()
                .text()
                .collect::<Vec<_>>()
                .join(" ");
            let mut data = json!({});
            if let Some(v) = by_url.get(txt(p, "sourceUrl")) {
                fill(&mut data, v)
            }
            if let Some(v) = mapped.get(&i) {
                fill(&mut data, v)
            }
            fill(&mut data, &extract(&text));
            let mw = positive(&p["power"]["megawatts"])
                .or_else(|| positive(&data["megawatts"]))
                .or_else(|| titles::capacity(txt(p, "title")))
                .filter(|n| *n > 0. && *n < 1e7);
            if mw.is_none() && !data.as_object().unwrap().values().any(|v| !v.is_null()) {
                continue;
            }
            data["megawatts"] = mw.into();
            enrich(&mut data, mw);
            data["sourceUrl"] = p["sourceUrl"].clone();
            let missing = data.as_object().unwrap().iter().any(|(k, v)| {
                !v.is_null()
                    && if k == "megawatts" {
                        p["power"]["megawatts"].is_null() || p["gwh"].is_null()
                    } else {
                        p["datacenter"][k].is_null()
                    }
            });
            if !missing {
                continue;
            }
            if apply {
                save(tx, id, &data).await?
            }
            result.push(json!({"id":id,"action":"fill","data":data}));
        }
    }
    if cmd != "power:backfill" && selected.is_empty() {
        let mut registered = existing;
        let mut names = HashSet::new();
        for r in seeds {
            let url = txt(&r, "sourceUrl");
            if !names.insert(url.to_owned())
                || registered.iter().any(|p| {
                    txt(p, "sourceUrl") == url
                        || nearby(p, &r)
                        || txt(p, "title") == txt(&r, "title")
                })
            {
                continue;
            }
            if let Some(id) = create(tx, &r, author, apply).await? {
                result.push(json!({"id":(id>0).then_some(id),"action":"seed","record":r}));
                registered.push(r)
            }
        }
    }
    if cmd == "power:campuses" && f.contains_key("dir") {
        result.extend(shapes::run(tx, dir, "power:site-shapes", f, selected, apply).await?)
    }
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn metrics() {
        let data = extract(
            "Permit covers 1.25 MGD and 2 million sq ft with 100k NVIDIA H100 chips. 50 backup generators, 200 acres, direct-to-chip liquid cooling.",
        );
        assert_eq!(data["waterGallonsPerDay"], 1250000);
        assert_eq!(data["waterBasis"], "permitted");
        assert_eq!(data["chips"], 100000);
        assert_eq!(data["generators"], 50);
        assert_eq!(data["sqft"], 2000000);
        assert_eq!(data["acres"], 200.);
        assert_eq!(estimated(150.), 179743);
    }
    #[test]
    fn snapshot_is_usable() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        if !root
            .join("docs/datacenter-stats-research-2026-10-21.json")
            .exists()
        {
            return;
        }
        let rows = snapshot(root, &Flags::new()).unwrap();
        assert_eq!(rows.len(), 843);
        assert_eq!(rows.iter().filter_map(checked_record).count(), 843);
    }
}
