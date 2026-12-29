use super::*;
static UNIT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)([0-9][0-9,]*(?:\.[0-9]+)?)\s?(MW|GW|megawatts?|gigawatts?)(ac|dc|p|e|t)?")
        .unwrap()
});
static NOT_A_FACILITY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(deliver|deal|agree|sign|buy|buys|acquir|stock|shares|order|purchase|PPA|contract)",
    )
    .unwrap()
});
static DATA_CENTRE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(data ?cent(er|re)s?|AI campus|hyperscale|compute|crypto|bitcoin|mining campus)\b",
    )
    .unwrap()
});
static USAGE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(smelter|fab|megafab|gigafactory|factory|electrolys|electroliz|charging|steel plant|ammonia|refiner|truck stop)\b").unwrap()
});
static GENERATION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(solar|wind|nuclear|reactor|SMR|hydro(electric|power)?|geothermal|power ?plant|power station|gas[- ]fired|coal|combined[- ]cycle|turbine|fuel cell|biomass|photovoltaic|generating)\b").unwrap()
});
static WEAK_GENERATION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(energy center|energy complex|clean energy)\b").unwrap());
static STORAGE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(battery|batteries|BESS|energy storage|storage (center|centre|facility|project|system)|pumped storage|megapack)\b").unwrap()
});
pub(super) fn capacity(title: &str) -> Option<f64> {
    let mut dc = None;
    for cap in UNIT.captures_iter(title) {
        if title
            .as_bytes()
            .get(cap.get(0)?.end())
            .is_some_and(u8::is_ascii_alphabetic)
        {
            continue;
        }
        let n = cap[1].replace(',', "").parse::<f64>().ok()?
            * if cap[2].to_ascii_lowercase().starts_with('g') {
                1000.
            } else {
                1.
            };
        if cap
            .get(3)
            .is_some_and(|m| matches!(m.as_str().to_ascii_lowercase().as_str(), "dc" | "p"))
        {
            dc.get_or_insert(n);
        } else {
            return Some(n);
        }
    }
    dc
}
fn power(title: &str) -> Option<V> {
    let mw = capacity(title).filter(|n| *n > 0. && *n < 10_000_000.)?;
    if NOT_A_FACILITY.is_match(title) {
        return None;
    }
    let kind = if DATA_CENTRE.is_match(title) || USAGE.is_match(title) {
        "usage"
    } else if GENERATION.is_match(title) {
        "generation"
    } else if STORAGE.is_match(title) {
        "storage"
    } else if WEAK_GENERATION.is_match(title) {
        "generation"
    } else {
        return None;
    };
    Some(json!({"megawatts":mw,"kind":kind}))
}
fn project(title: &str) -> Option<V> {
    static RX: LazyLock<Vec<(&str, i32, Regex)>> = LazyLock::new(|| {
        [
 ("units",1,r"(?:(?:affordable|new|market-rate|senior|student|rental|luxury)[- ])*(?:units?|apartments?|homes|condos?|condominiums?|townhomes?|townhouses|residences)\b"),
 ("rooms",1,r"(?:rooms?|keys?|suites?)\b"),("seats",500,r"seat"),("beds",10,r"beds?\b"),("stories",2,r"(?:stor(?:y|ies)|floors?)\b")
 ].into_iter().map(|(k,n,tail)|(k,n,Regex::new(&[r"(?i)\b([0-9]{1,3}(?:,[0-9]{3})+|[0-9]+)[- ]",tail].concat()).unwrap())).collect()
    });
    let mut data = json!({});
    for (k, min, rx) in RX.iter() {
        if let Some(c) = rx.captures(title)
            && let Ok(v) = c[1].replace(',', "").parse::<i32>()
            && v >= *min
            && v < 1_000_000
        {
            data[*k] = v.into()
        }
    }
    if data == json!({}) {
        return None;
    }
    data["basis"] = "reported".into();
    data["note"] = "Read from the pin title.".into();
    Some(data)
}
fn reviewed(r: &V) -> Result<V> {
    let mut data = json!({});
    for k in [
        "units",
        "affordableUnits",
        "rooms",
        "seats",
        "beds",
        "stories",
        "sqft",
        "acres",
        "parking",
        "parkAcres",
    ] {
        if r[k].is_null() {
            continue;
        }
        let n = positive(&r[k]).ok_or_else(|| format!("Invalid {k}"))?;
        if matches!(k, "acres" | "parkAcres") {
            data[k] = n.into()
        } else if n.fract() == 0. && n <= if k == "sqft" { 9e15 } else { i32::MAX as f64 } {
            data[k] = (n as i64).into()
        } else {
            return Err(format!("Invalid count {k}").into());
        }
    }
    if data == json!({})
        || matches!((data["units"].as_i64(),data["affordableUnits"].as_i64()),(Some(a),Some(b)) if b>a)
    {
        return Err("Missing or inconsistent quantities".into());
    }
    if !matches!(txt(r, "basis"), "planned" | "published" | "reported") {
        return Err("Unknown project basis".into());
    }
    let source = txt(r, "sourceUrl");
    if source.len() > 4000
        || !url::Url::parse(source).is_ok_and(|u| {
            u.scheme() == "https"
                && u.has_host()
                && u.username().is_empty()
                && u.password().is_none()
        })
        || source.chars().any(char::is_whitespace)
    {
        return Err("Expected an HTTPS citation".into());
    }
    if txt(r, "note").chars().count() > 500 {
        return Err("Project note too long".into());
    }
    data["basis"] = txt(r, "basis").into();
    data["sourceUrl"] = source.into();
    data["note"] = r["note"].clone();
    Ok(data)
}
pub(super) fn normalize(raw: &str, cooling: bool) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if !cooling
        && raw
            .get(..4)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("btm:"))
    {
        let name = raw[4..].trim();
        return Some(if name.is_empty() {
            "Behind-the-meter (generation not named)".into()
        } else {
            format!("Behind-the-meter: {name}")
        });
    }
    let mut phrases = vec![];
    for word in raw.split(if cooling { '·' } else { ',' }) {
        phrases.push(match (cooling, word.trim().to_lowercase().as_str()) {
            (true, "closed") => "Closed-loop",
            (true, "water") => "water",
            (true, "hybrid") => "hybrid",
            (true, "air") => "air-cooled",
            (true, "liquid") => "liquid",
            (true, "evaporative") => "evaporative",
            (true, "adiabatic") => "adiabatic",
            (false, "grid") => "Utility grid",
            (false, "gas") => "Natural gas",
            (false, "wind") => "Wind",
            (false, "solar") => "Solar",
            (false, "nuclear") => "Nuclear",
            (false, "diesel") => "Diesel generators",
            _ => return Some(raw.into()),
        })
    }
    if !cooling {
        return Some(phrases.join(", "));
    }
    let mut value = phrases.join(" ");
    value[..1].make_ascii_uppercase();
    Some(format!("{value} cooling"))
}
const PUT_PROJECT: &str = r#"INSERT INTO "PinProject" ("pinId",units,"affordableUnits",rooms,seats,beds,stories,sqft,acres,parking,"parkAcres",source,basis,"sourceUrl",note,"checkedAt")
 SELECT $1,r.units,r."affordableUnits",r.rooms,r.seats,r.beds,r.stories,r.sqft,r.acres,r.parking,r."parkAcres",$3,r.basis,r."sourceUrl",r.note,now()
 FROM jsonb_populate_record(NULL::"PinProject",$2) r ON CONFLICT("pinId") DO NOTHING"#;
const PUT_POWER: &str = r#"INSERT INTO "PinPower" ("pinId",megawatts,kind,source,"sourceUrl") VALUES ($1,$2::float8,$3,'title',$4) ON CONFLICT DO NOTHING"#;
const BUILD: &str = r#"SELECT p.id,p.title,p."sourceUrl" FROM "Pin" p
 WHERE p."utcDeletedDateTime" IS NULL AND (cardinality($1::int[])=0 OR p.id=ANY($1)) AND p.title ~ '[0-9]'
 AND NOT EXISTS(SELECT FROM "PinProject" b WHERE b."pinId"=p.id)
 AND EXISTS(SELECT FROM "PinTag" t WHERE t."pinId"=p.id AND t.name::text IN ('Proposed','In Progress','Completed','Housing','Apartments','Property','Real Estate','Hotels','Hotel','Stadium','Arena','Architecture','Construction','Redevelopment')) ORDER BY p.id"#;
const POWER: &str = r#"SELECT p.id,p.title,p."sourceUrl" FROM "Pin" p WHERE p."utcDeletedDateTime" IS NULL AND (cardinality($1::int[])=0 OR p.id=ANY($1))
 AND NOT EXISTS(SELECT FROM "PinPower" b WHERE b."pinId"=p.id) AND p.title ~* '[0-9]\s?(mw|gw|megawatt|gigawatt)' ORDER BY p.id"#;
pub(super) async fn plan(
    tx: &Transaction<'_>,
    cmd: &str,
    f: &Flags,
    selected: &[i32],
    apply: bool,
) -> Result<Vec<V>> {
    let mut out = vec![];
    let allowed = |id| selected.is_empty() || selected.contains(&id);
    if matches!(cmd, "power:titles" | "construction:titles") {
        let build = cmd == "construction:titles";
        for r in tx
            .query(if build { BUILD } else { POWER }, &[&selected])
            .await?
        {
            let id: i32 = r.get(0);
            let title: &str = r.get(1);
            let Some(mut v) = (if build { project(title) } else { power(title) }) else {
                continue;
            };
            if !build {
                v["sourceUrl"] = r.get::<_, Option<&str>>(2).into();
            }
            if apply {
                if build {
                    tx.execute(PUT_PROJECT, &[&id, &v, &"title"]).await?;
                } else {
                    tx.execute(
                        PUT_POWER,
                        &[
                            &id,
                            &v["megawatts"].as_f64(),
                            &txt(&v, "kind"),
                            &v["sourceUrl"].as_str(),
                        ],
                    )
                    .await?;
                }
            }
            out.push(json!({"id":id,"title":title,"value":v}))
        }
        return Ok(out);
    }
    let mut updates = BTreeMap::<i32, V>::new();
    if let Some(path) = f.get("file") {
        let held = ids(f.get("hold"))?;
        let records = read(Path::new(path))?;
        let mut seen = HashSet::new();
        for r in records
            .as_array()
            .or_else(|| records["results"].as_array())
            .ok_or("Expected JSON array or results")?
        {
            let id = ident(r.get("id").unwrap_or(&r["pinId"]))?;
            if held.contains(&id) || !allowed(id) {
                continue;
            }
            if cmd == "construction:apply" {
                if !seen.insert(id) {
                    return Err(format!("Duplicate pin {id}").into());
                }
                let value = reviewed(r).map_err(|e| format!("Pin {id}: {e}"))?;
                if tx.query_opt(r#"SELECT id FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL AND NOT EXISTS(SELECT FROM "PinProject" WHERE "pinId"=$1)"#,&[&id]).await?.is_none(){continue}
                if apply {
                    tx.execute(PUT_PROJECT, &[&id, &value, &"hand"]).await?;
                }
                out.push(json!({"id":id,"value":value}));
            } else {
                let key = txt(r, "field");
                if r.get("status").is_some() && !matches!(txt(r, "status"), "ok" | "applied")
                    || (!r["hold"].is_null() && r["hold"] != false)
                {
                    continue;
                }
                if !matches!(key, "cooling" | "powerSource")
                    || txt(r, "value").is_empty()
                    || txt(r, "value").chars().count() > if key == "cooling" { 120 } else { 200 }
                {
                    return Err(format!("Pin {id}: invalid cooling/power value").into());
                }
                let data = updates.entry(id).or_insert_with(|| json!({}));
                if !data[key].is_null() {
                    return Err(format!("Duplicate {key} for {id}").into());
                }
                data[key] = txt(r, "value").into();
            }
        }
        if cmd == "construction:apply" || updates.is_empty() {
            return Ok(out);
        }
    }
    let targets = if updates.is_empty() {
        selected.to_vec()
    } else {
        updates.keys().copied().collect()
    };
    for r in tx.query(r#"SELECT "pinId",cooling,"powerSource" FROM "PinDatacenter" WHERE cardinality($1::int[])=0 OR "pinId"=ANY($1) ORDER BY "pinId""#,&[&targets]).await?{
 let id:i32=r.get(0);let c=r.get::<_,Option<&str>>(1);let p=r.get::<_,Option<&str>>(2);
 let next=|s:Option<&str>,key:&str|if let Some(v)=updates.get(&id){v[key].as_str().or(s).map(str::to_owned)}else{normalize(s.unwrap_or(""),key=="cooling")};
 let (a,b)=(next(c,"cooling"),next(p,"powerSource"));
 if (a.as_deref(),b.as_deref())==(c,p){continue}
 if apply&&tx.execute(r#"UPDATE "PinDatacenter" SET cooling=$2,"powerSource"=$3 WHERE "pinId"=$1 AND cooling IS NOT DISTINCT FROM $4 AND "powerSource" IS NOT DISTINCT FROM $5"#,&[&id,&a,&b,&c,&p]).await?!=1{return Err("Concurrent datacenter edit".into())}
 out.push(json!({"id":id,"cooling":a,"powerSource":b}))
 }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn usage_and_capacity() {
        assert_eq!(
            power("Solar & storage 135 MWdc (100 MWac)").unwrap(),
            json!({"megawatts":100.,"kind":"generation"})
        );
        assert_eq!(power("2.5 GWdc AI campus").unwrap()["megawatts"], 2500.);
        assert_eq!(
            power("1,124 MW Clean Energy Storage Center").unwrap()["kind"],
            "storage"
        );
        for s in [
            "200 MWh battery",
            "500 MW solar PPA",
            "700 MW mystery",
            "50 GW deal for wind",
        ] {
            assert!(power(s).is_none(), "{s}")
        }
    }
    #[test]
    fn quantity_filters() {
        assert_eq!(
            project("20,000-Seat Arena with 74 affordable Homes and 14 stories").unwrap(),
            json!({"seats":20000,"units":74,"stories":14,"basis":"reported","note":"Read from the pin title."})
        );
        assert!(project("5-seat SUV with 1 bed").is_none());
        assert!(reviewed(&json!({"units":2,"affordableUnits":3,"basis":"planned","sourceUrl":"https://example.invalid"})).is_err());
    }
    #[test]
    fn words() {
        for (raw, c, expected) in [
            ("closed · water", true, "Closed-loop water cooling"),
            ("gas, grid", false, "Natural gas, Utility grid"),
            ("BTM: ", false, "Behind-the-meter (generation not named)"),
            ("Already reviewed", true, "Already reviewed"),
        ] {
            assert_eq!(normalize(raw, c).as_deref(), Some(expected));
            assert_eq!(normalize(expected, c).as_deref(), Some(expected));
        }
        assert_eq!(normalize(" ", true), None)
    }
}
