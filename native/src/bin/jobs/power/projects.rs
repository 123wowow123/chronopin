use super::*;
fn amount(v: &V, key: &str) -> Result<f64> {
    positive(&v[key]).ok_or_else(|| format!("Expected positive {key}").into())
}
fn source(v: &V) -> Result<()> {
    link(v, "url")?;
    nonempty(v, "quote")?;
    Ok(())
}
fn estimate(r: &mut V) -> Result<()> {
    let mut currency = "USD".to_string();
    let (low, high, step) = match nonempty(r, "decision")? {
        "null" => {
            nonempty(r, "nullReason")?;
            r["hold"] = "No reviewed cost".into();
            return Ok(());
        }
        "published" => {
            let p = &r["published"];
            source(&p["source"])?;
            r["price"] = amount(p, "amount")?.into();
            r["priceCurrency"] = r["published"]["currency"].clone();
            return money(r);
        }
        "area" => {
            let area = |k: &str| -> Result<f64> {
                Ok(amount(r, "units")? * amount(r, k)? + amount(r, "retail")?)
            };
            (
                area("sizeLo")? * amount(r, "rateLo")?,
                area("sizeHi")? * amount(r, "rateHi")?,
                1e5,
            )
        }
        "range" => {
            currency = nonempty(r, "currency")?.into();
            (amount(r, "lo")?, amount(r, "hi")?, 1e6)
        }
        "breakdown" => {
            r["requiresExistingFactorySources"] = true.into();
            let n = amount(r, "units")?;
            (n * amount(r, "lo")?, n * amount(r, "hi")?, 1e6)
        }
        "estimate" => {
            let housing = r["units"].is_object();
            let q = if housing { &r["units"] } else { &r["quantity"] };
            let b = &r["benchmark"];
            source(&q["source"])?;
            source(&r["stage"]["source"])?;
            let n = amount(q, if housing { "count" } else { "value" })?;
            if !housing {
                currency = nonempty(b, "currency")?.into();
                require(
                    nonempty(q, "unit")? == nonempty(b, "unit")?,
                    "Benchmark unit mismatch",
                )?;
            }
            let (low, high) = if let Some(comps) = b["comparators"].as_array() {
                require(
                    comps.len() >= 2,
                    "Expected at least two comparable projects",
                )?;
                let mut rates = vec![];
                for c in comps {
                    source(&c["source"])?;
                    rates.push(amount(c, "cost")? / amount(c, "quantity")?);
                }
                rates.sort_by(f64::total_cmp);
                (rates[0].round(), rates.last().unwrap().round())
            } else {
                source(&b["source"])?;
                (amount(b, "low")?, amount(b, "high")?)
            };
            let mid = n * (low + high) * 0.5;
            (
                n * low,
                n * high,
                if housing {
                    if mid < 1e8 { 1e5 } else { 1e6 }
                } else {
                    10f64.powf(mid.log10().floor() - 2.)
                },
            )
        }
        _ => return Err("Unknown cost decision".into()),
    };
    require(
        low > 0. && high >= low && high.is_finite(),
        "Invalid cost range",
    )?;
    let mid = (low + high) * 0.5;
    if r["decision"] == "breakdown" {
        let recorded = amount(r, "price")?;
        require(
            (low..=high).contains(&recorded),
            "Recorded amount is outside cost range",
        )?;
        r["calculation"] = json!({"low":low,"high":high,"midpoint":mid,"recorded":recorded});
        r["priceCurrency"] = currency.into();
        return money(r);
    }
    let price = (mid / step).round() * step;
    if !r["price"].is_null() {
        require(
            amount(r, "price")? == price,
            "Estimate differs from reviewed amount",
        )?;
    }
    r["price"] = price.into();
    r["priceCurrency"] = currency.into();
    r["calculation"] = json!({"low":low,"high":high,"midpoint":mid,"roundTo":step});
    money(r)
}
fn timeline(r: &mut V) -> Result<()> {
    let state = match nonempty(r, "status")? {
        "Proposed" | "Withdrawn" | "announced" => "announced",
        "In Progress" | "construction" => "construction",
        "Completed" | "production" => "production",
        _ => return Err("Unverified project status".into()),
    };
    let f = &r["factory"];
    let mut keys = HashSet::new();
    for m in items(&f["metrics"]) {
        source(&m["source"])?;
        keys.insert(nonempty(m, "key")?);
    }
    require(
        keys.len() >= 3
            || (r["id"] == 2219
                && keys.contains("investment")
                && !items(&r["retainMilestoneDates"]).is_empty()),
        "Three distinct verified metric keys required for a full timeline",
    )?;
    require(!items(&f["milestones"]).is_empty(), "No milestones")?;
    for m in items(&f["milestones"]) {
        source(&m["source"])?;
        nonempty(m, "date")?;
        nonempty(m, "label")?;
    }
    for c in items(&r["capacityPoints"]) {
        source(&c["source"])?;
    }
    for review in items(&r["reviews"]) {
        source(review)?;
        require(
            number(&review["sentiment"]).is_some_and(|n| (-1.0..=1.0).contains(&n)),
            "Bad review score",
        )?;
    }
    if !r["price"].is_null() {
        source(&r["price"]["source"])?;
    }
    r["factory"]["status"] = state.into();
    if r["id"] == 2219 {
        r["requiresExistingFactorySources"] = true.into();
    }
    Ok(())
}
fn dams(r: &mut V) -> Result<()> {
    let start = nonempty(r, "start")?.parse::<NaiveDate>()?;
    if !r["end"].is_null() {
        require(
            start <= nonempty(r, "end")?.parse::<NaiveDate>()?,
            "End before start",
        )?;
    }
    link(&r["dam"], "sourceUrl")?;
    nonempty(r, "title")?;
    for (k, max) in [("lat", 90.), ("lon", 180.)] {
        require(
            number(&r[k]).is_some_and(|x| x.abs() <= max),
            "Invalid position",
        )?;
    }
    for k in ["heightFt", "crestLengthFt", "storageAcreFt", "megawatts"] {
        if !r["dam"][k].is_null() {
            amount(&r["dam"], k)?;
        }
    }
    require(!items(&r["sources"]).is_empty(), "Uncited dam")?;
    if !r["price"].is_null() {
        amount(r, "price")?;
        r["priceCurrency"] = "USD".into();
    }
    if r["parent"] == "anderson" {
        r["parentId"] = 20919.into();
    }
    Ok(())
}
fn media(r: &mut V, dir: Option<&String>) -> Result<()> {
    let id = ident(&r["id"])?;
    let mut accepted = vec![];
    for (i, c) in items(&r["mediaCandidates"]).iter().enumerate() {
        if matches!((id, i), (19269, 1) | (19177, 0)) {
            continue;
        }
        let kept = match id {
            3238 | 7032 | 7047 | 7203 | 7222 => i == 0,
            7030 | 7069 => i <= 2,
            7040 => i <= 1,
            7059 => i == 2,
            _ => true,
        };
        if !kept {
            continue;
        }
        let mut item = c.clone();
        nonempty(c, "credit")?;
        link(c, "sourcePage")?;
        if !c["originalUrl"].is_null() {
            link(c, "originalUrl")?;
        }
        let file = if txt(c, "file").is_empty() {
            format!("{id}-{i}")
        } else {
            txt(c, "file").to_owned()
        };
        require(
            Path::new(&file).file_name().and_then(|s| s.to_str()) == Some(&file),
            "Unsafe image name",
        )?;
        item["file"] = file.clone().into();
        let path = dir.map(|d| Path::new(d).join(file));
        if let Some(path) = path.filter(|p| p.is_file()) {
            let info = fs::symlink_metadata(&path)?;
            require(
                info.is_file() && info.len() <= 24 * 1024 * 1024,
                "Invalid media file or file too large",
            )?;
            let bytes = fs::read(path)?;
            let (w, h) = image::ImageReader::new(std::io::Cursor::new(&bytes))
                .with_guessed_format()?
                .into_dimensions()?;
            require(
                w > 0 && h > 0 && (w as u64 * h as u64) <= 40_000_000,
                "Invalid media dimensions",
            )?;
            image::load_from_memory(&bytes)?;
            item["inputSha256"] = hex::encode(Sha256::digest(&bytes)).into();
            item["dimensions"] = json!([w, h]);
        } else {
            item["hold"] = "Missing local image".into();
        }
        accepted.push(item);
    }
    r["mediaCandidates"] = json!(accepted);
    Ok(())
}
pub(super) fn validate(cmd: &str, r: &mut V, f: &Flags) -> Result<()> {
    for s in items(&r["sources"]) {
        source(s)?;
    }
    match cmd {
        "construction:dams" => dams(r)?,
        "construction:timelines" => timeline(r)?,
        "construction:estimates" => estimate(r)?,
        "construction:media" => return media(r, f.get("dir")),
        _ => return Err("Unsupported plan".into()),
    }
    r["quotesChecked"] = false.into();
    Ok(())
}
fn norm(s: &str) -> String {
    html_escape::decode_html_entities(s)
        .replace(['’', '‘'], "'")
        .replace(['“', '”'], "\"")
        .replace(['–', '—', '‑'], "-")
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
fn check(v: &V, pages: &V) -> Result<usize> {
    let mut n = 0;
    if let Some(o) = v.as_object() {
        if let Some(quote) = v["quote"].as_str() {
            let url = nonempty(v, "url")?;
            let text = norm(
                pages[url]
                    .as_str()
                    .ok_or_else(|| format!("No evidence text for {url}"))?,
            );
            let mut pos = 0;
            for s in norm(quote).replace('…', "...").split("...") {
                let fragment = s.trim_matches([' ', '.', ',']);
                if fragment.is_empty() {
                    continue;
                }
                let offset = text[pos..]
                    .find(fragment)
                    .ok_or_else(|| format!("Quote missing from {url}"))?;
                pos += offset + fragment.len();
            }
            require(pos > 0, "Empty quote")?;
            n += 1;
        }
        for child in o.values() {
            n += check(child, pages)?;
        }
    } else {
        for child in items(v) {
            n += check(child, pages)?;
        }
    }
    Ok(n)
}
pub(super) fn evidence(v: &mut V, pages: &V) -> Result<()> {
    let count = check(v, pages)?;
    v["quotesChecked"] = (count > 0).into();
    v["verifiedQuoteCount"] = count.into();
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn units_comparators_and_evidence() -> Result<()> {
        let s = json!({"url":"https://example.org","quote":"A … B–C"});
        let mut r = json!({"id":3,"decision":"estimate","quantity":{"unit":"ft","value":200,"source":s},"stage":{"source":s},"benchmark":{"unit":"m","currency":"GBP","comparators":[{"quantity":100,"cost":300,"source":s},{"quantity":10,"cost":50,"source":s}]}});
        assert!(estimate(&mut r).is_err());
        r["benchmark"]["unit"] = "ft".into();
        estimate(&mut r)?;
        assert_eq!(number(&r["price"]), Some(800.));
        assert!(evidence(&mut r, &json!({"https://example.org":"B-c ... A"})).is_err());
        evidence(&mut r, &json!({"https://example.org":"A &amp; b-c"}))?;
        assert_eq!(r["verifiedQuoteCount"], 4);
        Ok(())
    }
    #[test]
    fn rejected_media_and_paths() {
        let c = json!({"file":"image.jpg","credit":"Example","sourcePage":"https://example.org"});
        let mut r = json!({"id":7059,"mediaCandidates":[c,c,c]});
        media(&mut r, None).unwrap();
        assert_eq!(items(&r["mediaCandidates"]).len(), 1);
        r["id"] = 5.into();
        r["mediaCandidates"][0]["file"] = "../danger.jpg".into();
        assert!(media(&mut r, None).is_err());
    }
}
