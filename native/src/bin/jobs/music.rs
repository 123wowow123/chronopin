//! Offline catalog maintenance and local chart pin imports.
use super::*;
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use std::{collections::BTreeSet, sync::LazyLock};
#[path = "music/catalog.rs"]
mod catalog;
#[path = "music/pins.rs"]
mod pins;
fn get<'a>(row: &'a Value, k: &str) -> &'a str {
    row[k].as_str().unwrap_or_default().trim()
}
fn read(file: &Path) -> Result<Value> {
    let f = fs::File::open(file)?;
    Ok(if file.extension().is_some_and(|x| x == "gz") {
        serde_json::from_reader(GzDecoder::new(f))?
    } else {
        serde_json::from_reader(f)?
    })
}
fn write(file: &Path, v: &Value) -> Result<()> {
    let f = fs::File::create_new(file)?;
    if file.extension().is_some_and(|x| x == "gz") {
        let mut gz = GzEncoder::new(f, Compression::best());
        serde_json::to_writer(&mut gz, v)?;
        gz.finish()?;
    } else {
        serde_json::to_writer_pretty(f, v)?
    }
    Ok(())
}
fn url(s: &str) -> bool {
    url::Url::parse(s).is_ok_and(|u| {
        u.scheme() == "https"
            && u.host_str().is_some()
            && u.username().is_empty()
            && u.password().is_none()
    })
}
fn valid_video(s: &str) -> bool {
    s.len() == 11
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}
fn validate(row: &Value) -> Result<()> {
    let id = get(row, "id");
    if id.is_empty()
        || id.len() > 80
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err("Invalid song ID".into());
    }
    for k in [
        "artist",
        "title",
        "chartName",
        "country",
        "continent",
        "summary",
    ] {
        if get(row, k).is_empty() {
            return Err(format!("Missing {k} on {id}").into());
        }
    }
    if !row["year"]
        .as_u64()
        .is_some_and(|n| (1000..=9999).contains(&n))
        || row["rank"].as_u64().is_none_or(|n| n == 0)
        || !row["genres"]
            .as_array()
            .is_some_and(|a| a.iter().all(Value::is_string))
    {
        return Err(format!("Invalid chart fields on {id}").into());
    }
    if !url(get(row, "sourceUrl"))
        || get(row, "releaseDate")
            .parse::<chrono::NaiveDate>()
            .is_err()
    {
        return Err(format!("Invalid date or citation on {id}").into());
    }
    for field in ["audioUrl", "artworkUrl", "youtubeUrl"] {
        if !get(row, field).is_empty() && !url(get(row, field)) {
            return Err(format!("Invalid {field} on {id}").into());
        }
    }
    if !get(row, "youtubeId").is_empty() && !valid_video(get(row, "youtubeId")) {
        return Err(format!("Invalid YouTube ID on {id}").into());
    }
    Ok(())
}
fn index(input: Value) -> Result<BTreeMap<String, Value>> {
    let mut rows = BTreeMap::new();
    for item in input
        .as_array()
        .or_else(|| input["rankings"].as_array())
        .ok_or("Expected rankings array")?
    {
        let id = get(item, "id");
        if id.is_empty() || rows.insert(id.to_owned(), item.clone()).is_some() {
            return Err(format!("Missing or duplicate chart ID {id}").into());
        }
    }
    Ok(rows)
}
fn embedded() -> Result<Value> {
    Ok(serde_json::from_reader(GzDecoder::new(
        &include_bytes!("../../extra/music.json.gz")[..],
    ))?)
}
pub(super) async fn run(
    db: Option<&mut Client>,
    root: &Path,
    command: &str,
    args: &[String],
) -> Result<()> {
    let f = match command {
        "music:catalog" => parse(
            args,
            &["enrich"],
            &[
                "file",
                "dir",
                "out",
                "append",
                "waves",
                "patch",
                "map",
                "bundle",
                "providers",
            ],
        )?,
        "music:drafts" => parse(args, &[], &["file", "dir", "out", "ids", "limit"])?,
        "music:seed" | "music:media" => parse(
            args,
            &["apply"],
            &["file", "dir", "out", "ids", "limit", "user-id"],
        )?,
        "music:wikis" => parse(
            args,
            &["apply", "rewrite"],
            &["file", "dir", "wikis", "ids", "limit", "user-id"],
        )?,
        _ => return Err("Unknown music command".into()),
    };
    let dir = f
        .get("dir")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("scripts/music"));
    let input = if let Some(file) = f.get("file") {
        read(Path::new(file))?
    } else {
        embedded()?
    };
    let mut rows = index(input)?;
    if command == "music:catalog" {
        return catalog::build(rows, &dir, &f);
    }
    if let Some(ids) = f.get("ids") {
        let select = ids.split(',').map(str::trim).collect::<BTreeSet<_>>();
        if let Some(bad) = select.iter().find(|id| !rows.contains_key(**id)) {
            return Err(format!("Unknown chart ID {bad}").into());
        }
        rows.retain(|k, _| select.contains(k.as_str()));
    }
    let limit = f
        .get("limit")
        .map(|n| n.parse::<usize>())
        .transpose()?
        .unwrap_or(usize::MAX);
    let verdicts = if dir.join("musicAuditVerdicts.json").exists() {
        read(&dir.join("musicAuditVerdicts.json"))?
    } else {
        json!({})
    };
    // Keep the archived audit warnings even when the data directory is not mounted.
    const FLAGGED: &[&str] = &[
        "ar-2017-1",
        "cn-2017-1",
        "cn-2026-1",
        "co-2026-1",
        "es-2026-1",
        "jp-2026-1",
        "jp-2026-2",
        "kr-2026-1",
        "kr-2026-2",
        "mx-2026-1",
        "ng-2017-1",
        "ng-2018-1",
        "ng-2019-1",
        "nz-2026-1",
        "se-2026-1",
        "sg-2017-1",
        "us-2026-1",
        "us-2026-2",
        "us-2026-3",
        "za-2017-1",
        "za-2018-1",
    ];
    let mut drafts = Vec::new();
    for (id, row) in rows.into_iter().take(limit) {
        validate(&row)?;
        let bad = verdicts[&id] == "unverifiable"
            || (verdicts[&id].is_null() && FLAGGED.contains(&id.as_str()))
            || get(&row, "summary").starts_with("Unverified:");
        drafts.push(pins::draft(&row, bad));
    }
    if command == "music:drafts" {
        write(
            Path::new(f.get("out").ok_or("Provide --out FILE")?),
            &json!({"userName":"@MusicDesk","pins":drafts}),
        )?;
        println!("{} drafts", drafts.len());
        return Ok(());
    }
    development()?;
    pins::run(
        db.ok_or("This music job requires DATABASE_URL")?,
        &dir,
        &f,
        command,
        drafts,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_catalog() -> Result<()> {
        let rows = index(embedded()?)?;
        assert!(rows.len() >= 589);
        for row in rows.values() {
            validate(row)?
        }
        Ok(())
    }
    #[test]
    fn duplicate_ids() {
        assert!(index(json!([{"id":"x"},{"id":"x"}])).is_err());
        assert!(valid_video("abcdefg-123"));
        assert!(!valid_video("abcdefg/123"));
    }
}
