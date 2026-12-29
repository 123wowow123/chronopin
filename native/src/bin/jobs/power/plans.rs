// Export plans from reviewed catalogs. No credentials, DB mutation, or network.
use super::*;
use sha2::{Digest, Sha256};
#[path = "projects.rs"]
mod projects;
fn require(ok: bool, message: &str) -> Result<()> {
    if !ok {
        return Err(message.to_owned().into());
    }
    Ok(())
}
fn nonempty<'a>(v: &'a V, key: &str) -> Result<&'a str> {
    let s = txt(v, key);
    if s.is_empty() {
        return Err(format!("Missing {key}").into());
    }
    Ok(s)
}
fn link(v: &V, key: &str) -> Result<()> {
    let url = url::Url::parse(nonempty(v, key)?)?;
    require(
        url.scheme() == "https"
            && url.host_str().is_some()
            && url.username().is_empty()
            && url.password().is_none(),
        "Expected HTTPS source without credentials",
    )
}
fn local(v: &V) -> Result<&V> {
    let mut local = items(&v["environments"]).iter().filter(|e| {
        url::Url::parse(txt(e, "base"))
            .is_ok_and(|u| matches!(u.host_str(), Some("127.0.0.1" | "localhost" | "[::1]")))
    });
    let env = local.next().ok_or("No loopback environment in manifest")?;
    require(local.next().is_none(), "Ambiguous loopback environments")?;
    Ok(env)
}
fn status(v: &V) -> Result<&str> {
    let s = nonempty(v, "status")?;
    require(
        matches!(s, "Completed" | "In Progress" | "Proposed"),
        "Unexpected construction status",
    )?;
    Ok(s)
}
fn power(v: &V) -> Result<()> {
    link(v, "sourceUrl")?;
    require(
        positive(&v["megawatts"]).is_some()
            && matches!(txt(v, "kind"), "generation" | "storage")
            && nonempty(v, "note")?.encode_utf16().count() <= 500,
        "Invalid power profile",
    )
}
fn money(v: &V) -> Result<()> {
    let code = txt(v, "priceCurrency");
    require(
        (v["price"].is_null() && v["priceCurrency"].is_null())
            || (positive(&v["price"]).is_some()
                && code.len() == 3
                && code.bytes().all(|c| c.is_ascii_uppercase())),
        "Invalid price and currency",
    )
}
fn research(report: &V, cmd: &str) -> Result<Vec<V>> {
    let checked = txt(report, "checkedAt");
    let mut rows = vec![];
    let mut records = HashMap::new();
    for r in items(&report["research"]) {
        require(
            records.insert(ident(&r["id"])?, r).is_none(),
            "Duplicate research pin",
        )?;
    }
    for entry in items(&local(report)?["pins"]) {
        let id = ident(&entry["id"])?;
        let title = nonempty(entry, "title")?;
        let wanted = status(entry)?;
        let mut row = json!({"id":id,"title":title,"status":wanted,"expectedAuthorId":entry["expectedAuthorId"],"identityChecked":false});
        if cmd != "construction:status" {
            let r = records
                .remove(&id)
                .ok_or_else(|| format!("Missing research for {id}"))?;
            if cmd == "construction:power" && r["power"].is_null() {
                continue;
            }
            ident(&entry["expectedAuthorId"])?;
            require(wanted == status(r)?, "Inconsistent researched status")?;
            let sources = items(&r["sources"]);
            require(!sources.is_empty(), "Research requires sources")?;
            checked.parse::<NaiveDate>()?;
            for s in sources {
                link(s, "url")?;
                nonempty(s, "quote")?;
                require(txt(s, "openedAt") == checked, "Opening date mismatch")?;
            }
            row["sources"] = r["sources"].clone();
            row["identity"] = json!({"title":entry["expectedOriginalTitle"],"before":entry["expectedPinSha256"],"after":entry["savedPinSha256"]});
            if cmd == "construction:power" {
                power(&r["power"])?;
                require(
                    sources.iter().any(|s| s["url"] == r["power"]["sourceUrl"]),
                    "Power source is missing from evidence",
                )?;
                let rm = &r["removeCalculatedEnergy"];
                require(
                    rm.is_null() || rm["basis"] == "calculated",
                    "Only calculated energy is eligible for removal",
                )?;
                for key in ["power", "expectedPower", "removeCalculatedEnergy"] {
                    row[key] = r[key].clone();
                }
            } else {
                money(r)?;
                let mut patch = r["patch"].clone();
                require(
                    patch.as_object().is_some_and(|o| {
                        o.keys().all(|k| {
                            matches!(
                                k.as_str(),
                                "priceLowerBound"
                                    | "priceUpperBound"
                                    | "dateConfidenceReasoning"
                                    | "dateConfidence"
                                    | "title"
                                    | "description"
                                    | "utcStartDateTime"
                            )
                        })
                    }),
                    "Unexpected research patch field",
                )?;
                patch["price"] = r["price"].clone();
                patch["priceCurrency"] = r["priceCurrency"].clone();
                let escape = |s: &str| html_escape::encode_double_quoted_attribute(s).to_string();
                let citations = sources
                    .iter()
                    .map(|s| {
                        format!(
                            r#"<li>{}: <q>{}</q><cite data-ref="{}"></cite></li>"#,
                            escape(txt(s, "title")),
                            escape(txt(s, "quote")),
                            escape(txt(s, "url"))
                        )
                    })
                    .collect::<String>();
                row["summaryPrefix"]=format!("<h3>Construction research — October 24, 2026</h3><p>{}</p><ul>{citations}</ul><h3>Earlier pin evidence</h3>",escape(nonempty(r,"note")?)).into();
                row["patch"] = patch;
            }
        } else {
            for k in ["reason", "sourceUrl", "evidence"] {
                if !entry[k].is_null() {
                    row[k] = entry[k].clone();
                }
            }
        }
        rows.push(row)
    }
    require(
        cmd == "construction:status" || records.is_empty(),
        "Research outside selected environment",
    )?;
    Ok(rows)
}
fn compare(row: &mut V, before: &V) -> Result<()> {
    let id = ident(&row["id"])?;
    require(
        before["id"] == id
            && (before["title"] == row["title"] || before["title"] == row["identity"]["title"])
            && (!before["title"].is_null())
            && (row["expectedAuthorId"].is_null() || before["userId"] == row["expectedAuthorId"]),
        "Pin identity mismatch",
    )?;
    let hash = hex::encode(Sha256::digest(serde_json::to_vec(before)?));
    let guard = &row["identity"];
    if !guard.is_null() {
        require(
            guard["before"] == hash || guard["after"] == hash,
            "Pin snapshot differs from reviewed revision",
        )?;
    }
    if !row["patch"].is_null() {
        let earlier = before["longFormSummary"].as_str().unwrap_or("");
        let earlier = if earlier.starts_with("<h3>Construction research — October 24, 2026</h3>")
        {
            earlier
                .split_once("<h3>Earlier pin evidence</h3>")
                .ok_or("Missing original evidence separator")?
                .1
        } else {
            earlier
        };
        row["patch"]["longFormSummary"] =
            format!("{}{earlier}", row["summaryPrefix"].as_str().unwrap_or("")).into();
        if !row["patch"]["utcStartDateTime"].is_null() && !before["utcEndDateTime"].is_null() {
            let time = |v: &V, k: &str| chrono::DateTime::parse_from_rfc3339(txt(v, k));
            let duration = time(before, "utcEndDateTime")? - time(before, "utcStartDateTime")?;
            require(duration >= chrono::Duration::zero(), "Negative interval")?;
            row["patch"]["utcEndDateTime"] = (time(&row["patch"], "utcStartDateTime")? + duration)
                .with_timezone(&chrono::Utc)
                .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
                .into();
        }
    }
    row["identityChecked"] = true.into();
    Ok(())
}
fn nuclear(report: &V) -> Result<Vec<V>> {
    let env = local(report)?;
    let mut rows = vec![];
    let mut add = |p: &V, plant: &str, detail: &V, references: &V, media: &V| -> Result<()> {
        let id = ident(&p["id"])?;
        let title = nonempty(p, "title")?;
        let date = nonempty(p, "date")?
            .split('T')
            .next()
            .unwrap()
            .parse::<NaiveDate>()?;
        power(&p["power"])?;
        if !p["parentId"].is_null() {
            require(
                rows.iter().any(|r: &V| {
                    r["id"] == p["parentId"]
                        && r["thread"] == plant
                        && txt(r, "date") <= date.to_string().as_str()
                }),
                "Missing or later nuclear parent",
            )?;
        }
        rows.push(json!({"id":id,"title":title,"date":date,"thread":plant,"parentId":p["parentId"],"power":p["power"],"event":detail,"references":references,"media":media,"expectedAuthorId":p["authorId"]}));
        Ok(())
    };
    if report["plants"].is_array() {
        for plant in items(&report["plants"]) {
            let thread = items(&env["threads"])
                .iter()
                .find(|t| t["key"] == plant["key"])
                .ok_or("Missing nuclear thread")?;
            for event in items(&plant["events"]) {
                let pin = items(&thread["pins"])
                    .iter()
                    .find(|p| p["key"] == event["key"])
                    .ok_or("Missing nuclear event")?;
                require(
                    pin["title"] == event["title"]
                        && pin["date"] == event["date"]
                        && pin["power"]["megawatts"] == event["megawatts"]
                        && pin["power"]["sourceUrl"]
                            == report["sources"][txt(event, "powerSourceKey")]["url"],
                    "Nuclear snapshot mismatch",
                )?;
                if !event["cost"].is_null() {
                    money(&event["cost"])?;
                    nonempty(&event["cost"], "quote")?;
                }
                let mut sources = json!({});
                for key in items(&event["referenceKeys"]).iter().chain([
                    &event["sourceKey"],
                    &event["powerSourceKey"],
                    &event["annual"]["sourceKey"],
                    &event["cost"]["sourceKey"],
                ]) {
                    if key.is_null() {
                        continue;
                    }
                    let k = key.as_str().ok_or("Missing source key")?;
                    let s = &report["sources"][k];
                    link(s, "url")?;
                    nonempty(s, "facts")?;
                    sources[k] = s.clone();
                }
                add(
                    pin,
                    nonempty(plant, "name")?,
                    event,
                    &sources,
                    &plant["media"],
                )?;
            }
        }
    } else {
        for p in items(&env["pins"]) {
            let event = items(&report["events"])
                .iter()
                .find(|e| e["title"] == p["title"])
                .unwrap_or(p);
            require(
                report["sources"]
                    .as_object()
                    .is_some_and(|o| o.values().any(|s| s[0] == p["power"]["sourceUrl"])),
                "Uncited generating capacity",
            )?;
            add(
                p,
                "Three Mile Island",
                event,
                &report["sources"],
                &report["media"],
            )?;
        }
    }
    Ok(rows)
}
pub(super) fn supports(cmd: &str) -> bool {
    matches!(
        cmd,
        "construction:research"
            | "construction:power"
            | "construction:status"
            | "construction:estimates"
            | "construction:dams"
            | "construction:media"
            | "construction:timelines"
            | "power:nuclear"
    )
}
pub(super) fn export(root: &Path, cmd: &str, f: &Flags, selected: &[i32]) -> Result<Vec<V>> {
    let mut data = vec![];
    let mut paths = vec![];
    if let Some(p) = f.get("manifest") {
        let p = Path::new(p);
        if p.is_dir() {
            for e in fs::read_dir(p)? {
                let path = e?.path();
                if path.extension().is_some_and(|s| s == "json")
                    && path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .is_some_and(|s| s.parse::<i32>().is_ok())
                {
                    paths.push(path);
                }
            }
            paths.sort();
            require(!paths.is_empty(), "No numbered JSON drafts")?;
        } else {
            paths.push(p.to_owned())
        }
    } else {
        match cmd {
            "construction:status" => paths.push(root.join("scripts/construction/status.json")),
            "construction:power" | "construction:research" => {
                for i in 1..=10 {
                    let round = if i == 1 {
                        String::new()
                    } else {
                        format!("-round{i}")
                    };
                    paths.push(root.join(format!(
                        "scripts/construction/research{round}-2026-10-24.json"
                    )));
                }
            }
            "power:nuclear" => {
                for name in ["nuclear-restart-threads", "three-mile-island-thread"] {
                    paths.push(root.join(format!("docs/research/{name}-2026-10-24.json")));
                }
            }
            _ => {
                let embedded: V = serde_json::from_str(include_str!("projects.json"))?;
                data = items(&embedded[cmd.split_once(':').unwrap().1]).to_vec();
            }
        }
    }
    for path in paths {
        let mut v = read(&path)?;
        match cmd {
            "power:nuclear" => data.extend(nuclear(&v)?),
            "construction:status" | "construction:research" | "construction:power" => {
                data.extend(research(&v, cmd)?)
            }
            _ => {
                if v.is_array() {
                    data.extend(items(&v).iter().cloned())
                } else {
                    if let Some(id) = path
                        .file_stem()
                        .and_then(|s| s.to_str()?.parse::<i32>().ok())
                    {
                        require(
                            v.is_object() && (v["id"].is_null() || v["id"] == id),
                            "Filename and pin mismatch",
                        )?;
                        v["id"] = id.into();
                    }
                    data.push(v);
                }
            }
        }
    }
    let evidence = f.get("evidence").map(|s| read(Path::new(s))).transpose()?;
    let snapshot = f.get("snapshot").map(|s| read(Path::new(s))).transpose()?;
    let mut seen = HashSet::new();
    let mut plan = vec![];
    for mut row in data {
        let id = ident(&row["id"])?;
        require(seen.insert(id), "Duplicate pin ID")?;
        if !selected.is_empty() && !selected.contains(&id) {
            continue;
        }
        if matches!(
            cmd,
            "construction:status" | "construction:research" | "construction:power"
        ) {
            if let Some(ref snap) = snapshot {
                let mut pins = items(&snap["pins"]).iter().filter(|p| p["id"] == id);
                compare(&mut row, pins.next().ok_or("Missing snapshot pin")?)?;
                require(pins.next().is_none(), "Ambiguous pin snapshot")?;
                if cmd == "construction:status" {
                    let tags = items(&snap["tags"])
                        .iter()
                        .filter(|t| {
                            t["pinId"] == id
                                && matches!(
                                    txt(t, "name").to_lowercase().as_str(),
                                    "completed" | "in progress" | "proposed"
                                )
                        })
                        .collect::<Vec<_>>();
                    let keep = tags
                        .iter()
                        .find(|t| t["name"] == row["status"])
                        .map(|t| &t["id"]);
                    row["removeStatusTagIds"] = json!(
                        tags.iter()
                            .filter(|t| Some(&t["id"]) != keep)
                            .map(|t| &t["id"])
                            .collect::<Vec<_>>()
                    );
                    row["addStatus"] = keep.is_none().into();
                }
                if cmd == "construction:power" {
                    let current = &snap["power"][id.to_string()];
                    let energy = &snap["energy"][id.to_string()];
                    let matches = |v: &V, expected: &V| {
                        expected
                            .as_object()
                            .map_or(v.is_null() && expected.is_null(), |o| {
                                o.iter().all(|(k, x)| &v[k] == x)
                            })
                    };
                    require(
                        snap["power"].get(id.to_string()).is_some()
                            && (matches(current, &row["power"])
                                || matches(current, &row["expectedPower"])),
                        "Conflicting generation profile",
                    )?;
                    if !row["removeCalculatedEnergy"].is_null() {
                        require(
                            snap["energy"].get(id.to_string()).is_some()
                                && (energy.is_null()
                                    || matches(energy, &row["removeCalculatedEnergy"])),
                            "Conflicting energy profile",
                        )?;
                    }
                }
            }
        } else if cmd != "power:nuclear" {
            projects::validate(cmd, &mut row, f)?;
        }
        if let Some(ref pages) = evidence {
            projects::evidence(&mut row, pages)?;
        }
        row["planOnly"] = true.into();
        plan.push(row);
    }
    require(
        selected.iter().all(|id| seen.contains(id)),
        "Unknown selected pin",
    )?;
    Ok(plan)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_catalogs() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        for (cmd, n) in [
            ("construction:dams", 8),
            ("construction:estimates", 5),
            ("construction:media", 18),
            ("construction:timelines", 17),
            ("construction:research", 303),
            ("construction:power", 3),
            ("construction:status", 68),
            ("power:nuclear", 79),
        ] {
            if cmd == "construction:research"
                && !root.join("scripts/construction/status.json").exists()
            {
                break;
            }
            let plan = export(root, cmd, &Flags::new(), &[]).map_err(|e| format!("{cmd}: {e}"))?;
            assert_eq!(plan.len(), n, "{cmd}");
        }
        Ok(())
    }
    #[test]
    fn snapshots_protect_author_and_duration() -> Result<()> {
        let mut row = json!({"id":2,"title":"Building","expectedAuthorId":4,"summaryPrefix":"before: ","patch":{"utcStartDateTime":"2026-06-11T00:00:00Z"}});
        let mut original = json!({"id":2,"title":"Building","userId":3,"longFormSummary":"original","utcStartDateTime":"2026-06-01T00:00:00Z","utcEndDateTime":"2026-06-04T00:00:00Z"});
        assert!(compare(&mut row, &original).is_err());
        original["userId"] = 4.into();
        compare(&mut row, &original)?;
        assert_eq!(row["patch"]["utcEndDateTime"], "2026-06-14T00:00:00.000Z");
        assert_eq!(row["patch"]["longFormSummary"], "before: original");
        assert!(options("construction:status", &["--apply".into()]).is_err());
        Ok(())
    }
}
