//! Database-independent, immutable cache of reviewed agency source downloads.
use super::super::media::activity_photos::remote;
use super::{
    catalog::{Source, sources},
    *,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    io::{Cursor, Write},
    time::Duration,
};
const MAX: usize = 256 * 1024 * 1024;
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Collection {
    #[serde(default)]
    exceeded_transfer_limit: bool,
    number_matched: Option<usize>,
    features: Vec<Feature>,
}
#[derive(Deserialize)]
struct Feature {
    #[serde(default)]
    id: Value,
    #[serde(default)]
    properties: Value,
    geometry: Option<Geometry>,
}
// Leave the raw coordinates on disk. The boundary importer validates polygons
// after preparation, including the final projection and simplification.
#[derive(Deserialize)]
struct Geometry {
    #[serde(rename = "type")]
    kind: String,
    #[serde(rename = "coordinates")]
    parts: Vec<serde::de::IgnoredAny>,
}
fn identifier(v: &Value) -> Result<String> {
    match v {
        Value::String(s) if !s.trim().is_empty() => Ok(s.clone()),
        Value::Number(n) => Ok(n.to_string()),
        _ => Err("Missing feature identifier".into()),
    }
}
fn check(source: &Source, bytes: &[u8]) -> Result<BTreeSet<String>> {
    let mut ids = BTreeSet::new();
    if source.name.ends_with(".zip") || source.name.ends_with(".xlsx") {
        let z = zip::ZipArchive::new(Cursor::new(bytes))?;
        if z.is_empty() {
            return Err("Empty ZIP archive".into());
        }
        if source.name.ends_with(".xlsx") && !z.file_names().any(|s| s == "xl/workbook.xml") {
            return Err("Missing workbook".into());
        }
    } else if source.name.ends_with(".csv") {
        let mut csv = csv::Reader::from_reader(bytes);
        let headers = csv.headers()?.clone();
        let index = |s: &str| {
            headers
                .iter()
                .position(|v| v.trim() == s)
                .ok_or("Missing CEC columns")
        };
        let (name, area) = (index("選舉區")?, index("選舉區範圍")?);
        for row in csv.records() {
            let row = row?;
            if row[name].trim().is_empty() || row[area].trim().is_empty() {
                return Err("Missing district descriptions".into());
            }
            ids.insert(row[name].trim().to_owned());
        }
        if ids.is_empty() {
            return Err("Empty district table".into());
        }
    } else if let Some(count) = source.count {
        let collection: Collection = serde_json::from_slice(bytes)?;
        if collection.exceeded_transfer_limit
            || collection.features.len() != count
            || source.spain && collection.number_matched != Some(8213)
        {
            return Err(format!(
                "Expected {count} complete features, received {}",
                collection.features.len()
            )
            .into());
        }
        for feature in collection.features {
            if source.name.ends_with(".geojson") {
                let g = feature.geometry.ok_or("Missing geometry")?;
                if g.parts.is_empty() {
                    return Err("Empty coordinate array".into());
                }
                if !matches!(g.kind.as_str(), "Polygon" | "MultiPolygon") {
                    return Err("Expected polygonal geometry".into());
                }
            }
            let value = if let Some(k) = &source.id {
                &feature.properties[k]
            } else if source.spain {
                &feature.id
            } else {
                continue;
            };
            if !ids.insert(identifier(value)?) {
                return Err("Duplicate feature identifier".into());
            }
        }
        if !source.expected.iter().all(|id| ids.contains(id)) {
            return Err("Unexpected jurisdiction identifiers".into());
        }
    } else {
        let meta: Value = serde_json::from_slice(bytes)?;
        if meta
            .as_object()
            .is_none_or(|o| o.is_empty() || o.contains_key("error"))
        {
            return Err("Invalid agency metadata".into());
        }
    }
    Ok(ids)
}
fn stage(dest: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(dir) = dest.parent() {
        fs::create_dir_all(dir)?
    }
    let mut file = fs::File::create_new(dest)?;
    if let Err(error) = file.write_all(bytes).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(dest);
        return Err(error.into());
    }
    Ok(())
}
fn limited(path: &Path) -> Result<Vec<u8>> {
    let meta = path.symlink_metadata()?;
    if !meta.is_file() || meta.len() > MAX as u64 {
        return Err("Expected regular file no larger than 256 MiB".into());
    }
    Ok(fs::read(path)?)
}
async fn acquire(
    source: &Source,
    dir: &Path,
    fixtures: Option<&Path>,
    apply: bool,
) -> Result<(Option<Vec<u8>>, &'static str)> {
    let file = dir.join(&source.name);
    if let Some(fixtures) = fixtures {
        let data = limited(&fixtures.join(&source.name))?;
        if file.try_exists()? && limited(&file)? != data {
            return Err("Fixture conflicts with cached snapshot. Use a fresh --dir".into());
        }
        return Ok((Some(data), "fixture"));
    }
    if file.try_exists()? {
        return Ok((Some(limited(&file)?), "cache"));
    }
    if !apply {
        return Ok((None, "missing"));
    }
    online()?;
    let (url, data) = remote::bounded_with_timeout(
        source.url.clone(),
        MAX,
        Duration::from_secs(180),
        Duration::from_secs(190),
    )
    .await
    .map_err(|status| format!("Download failed ({status})"))?;
    if url.scheme() != "https" {
        return Err("Expected HTTPS response".into());
    }
    Ok((Some(data), "download"))
}
pub(super) async fn run(root: &Path, cmd: &str, args: &[String]) -> Result<()> {
    let f = parse(
        args,
        &["apply"],
        &["group", "fixtures", "dir", "catalog", "out", "only"],
    )?;
    let group = match cmd.strip_prefix("boundaries:fetch-") {
        None => arg(&f, "group")?,
        Some(_) if f.contains_key("group") => {
            return Err("Group already provided by command".into());
        }
        Some(s) => s,
    };
    if group != "us-redraws" && f.contains_key("catalog") {
        return Err("Only US redraws accept a catalog".into());
    }
    let apply = f.contains_key("apply");
    let dir = f
        .get("dir")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join(".scrape/boundaries"));
    let fixtures = f.get("fixtures").map(Path::new);
    let mut files = sources(group, root, &f)?;
    let mut unique = BTreeSet::new();
    if !files.iter().all(|s| unique.insert(s.name.clone())) {
        return Err("Ambiguous output filename".into());
    }
    if let Some(filter) = f.get("only") {
        let names = filter.split(',').map(str::trim).collect::<BTreeSet<_>>();
        files.retain(|s| names.contains(s.name.as_str()));
        if files.len() != names.len() {
            return Err("Unknown --only filename".into());
        }
    }
    if let Some(out) = f.get("out")
        && Path::new(out).exists()
    {
        return Err("Output file already exists".into());
    }
    let mut report = vec![];
    let mut missing = 0;
    let mut inventory = BTreeSet::new();
    let mut pages = BTreeSet::new();
    for source in files {
        let (data, origin) = acquire(&source, &dir, fixtures, apply)
            .await
            .map_err(|e| format!("{}: {e}", source.name))?;
        let mut row = json!({"file":source.name,"url":source.url.as_str(),"expectedFeatures":source.count,"origin":origin});
        if let Some(data) = data {
            let ids = check(&source, &data).map_err(|e| format!("{}: {e}", source.name))?;
            if source.spain {
                if source.name.ends_with(".json") {
                    inventory = ids
                } else {
                    if !ids.is_disjoint(&pages) {
                        return Err("Overlapping IGN municipality pages".into());
                    }
                    if !inventory.is_empty() && !ids.is_subset(&inventory) {
                        return Err("IGN municipality absent from inventory".into());
                    }
                    pages.extend(ids);
                }
            }
            row["bytes"] = json!(data.len());
            row["sha256"] = json!(format!("{:x}", Sha256::digest(&data)));
            let dest = dir.join(&source.name);
            if apply && origin != "cache" && !dest.try_exists()? {
                stage(&dest, &data)?
            }
        } else {
            missing += 1
        }
        if !f.contains_key("out") {
            println!("{row}")
        }
        report.push(row);
    }
    if group == "spain"
        && missing == 0
        && !f.contains_key("only")
        && (pages.len() != 8213 || pages != inventory)
    {
        return Err("IGN inventory and page membership differ".into());
    }
    println!(
        "{} files checked, {missing} missing",
        report.len() - missing
    );
    if let Some(path) = f.get("out") {
        save(
            path,
            &json!({"group":group,"missing":missing,"files":report}),
        )?
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn feature(id: &str) -> Value {
        json!({"type":"Feature","id":id,"properties":{"GEOID":id},"geometry":{"type":"Polygon","coordinates":[[[0,0],[0,1],[1,1],[0,0]]]}})
    }
    fn collection(ids: &[&str]) -> Value {
        json!({"type":"FeatureCollection","features":ids.iter().map(|s|feature(s)).collect::<Vec<_>>()})
    }
    #[test]
    fn geojson_checks() -> Result<()> {
        let files = sources("ballot-jurisdictions", Path::new("."), &Flags::new())?;
        let source = &files[3];
        for ids in [
            &["0644000", "0644000"][..],
            &["0644000"],
            &["0644000", "0000000"],
        ] {
            assert!(check(source, &serde_json::to_vec(&collection(ids))?).is_err())
        }
        let mut v = collection(&["0644000", "0666000"]);
        assert_eq!(check(source, &serde_json::to_vec(&v)?)?.len(), 2);
        v["exceededTransferLimit"] = json!(true);
        assert!(check(source, &serde_json::to_vec(&v)?).is_err());
        Ok(())
    }
    #[test]
    fn inventory_and_binary_files() -> Result<()> {
        let mut files = sources("spain", Path::new("."), &Flags::new())?;
        let mut page = files.pop().unwrap();
        page.count = Some(2);
        let mut data = collection(&["i", "j"]);
        data["numberMatched"] = json!(8212);
        assert!(check(&page, &serde_json::to_vec(&data)?).is_err());
        data["numberMatched"] = json!(8213);
        assert_eq!(check(&page, &serde_json::to_vec(&data)?)?.len(), 2);
        let xlsx = &files[1];
        assert!(check(xlsx, b"PK").is_err());
        let mut writer = zip::ZipWriter::new(Cursor::new(vec![]));
        writer.start_file("xl/workbook.xml", zip::write::SimpleFileOptions::default())?;
        writer.write_all(b"<workbook/>")?;
        check(xlsx, &writer.finish()?.into_inner())?;
        let csv = &sources("large2", Path::new("."), &Flags::new())?[2];
        assert!(check(csv, b"wrong,name\n1,2").is_err());
        assert_eq!(check(csv, "選舉區,選舉區範圍\nA,B\n".as_bytes())?.len(), 1);
        Ok(())
    }
    #[tokio::test]
    async fn spain_cache_membership() -> Result<()> {
        let root = env::temp_dir().join(format!(
            "cp-spain-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_micros()
        ));
        fs::create_dir(&root)?;
        let fixtures = root.join("fixtures");
        fs::create_dir(&fixtures)?;
        let files = sources("spain", &root, &Flags::new())?;
        let mut writer = zip::ZipWriter::new(Cursor::new(vec![]));
        writer.start_file("xl/workbook.xml", zip::write::SimpleFileOptions::default())?;
        writer.write_all(b"<workbook/>")?;
        fs::write(fixtures.join(&files[1].name), writer.finish()?.into_inner())?;
        let index = (0..8213).map(|id| json!({"id":id})).collect::<Vec<_>>();
        save(
            fixtures.join(&files[0].name),
            &json!({"numberMatched":8213,"features":index}),
        )?;
        let mut offset = 0;
        for file in &files[2..] {
            let n = file.count.unwrap();
            let features=(offset..offset+n).map(|id|json!({"id":id,"geometry":{"type":"Polygon","coordinates":[[[1,1],[1,2],[2,2],[1,1]]]}})).collect::<Vec<_>>();
            save(
                fixtures.join(&file.name),
                &json!({"numberMatched":8213,"features":features}),
            )?;
            offset += n;
        }
        let report = root.join("report.json");
        let flags = vec![
            "--fixtures".into(),
            fixtures.display().to_string(),
            "--group".into(),
            "spain".into(),
            "--out".into(),
            report.display().to_string(),
        ];
        run(&root, "boundaries:fetch", &flags).await?;
        assert_eq!(read(&report)?["missing"], 0);
        assert_eq!(read(&report)?["files"].as_array().unwrap().len(), 85);
        let last = fixtures.join("spain-ign-round2-8200.geojson");
        let mut data = read(&last)?;
        data["features"][0]["id"] = json!(0);
        fs::write(last, serde_json::to_vec(&data)?)?;
        fs::remove_file(report)?;
        assert!(
            run(&root, "boundaries:fetch", &flags)
                .await
                .unwrap_err()
                .to_string()
                .contains("Overlapping")
        );
        fs::remove_dir_all(root)?;
        Ok(())
    }
    #[tokio::test]
    async fn fixture_replay() -> Result<()> {
        let root = env::temp_dir().join(format!(
            "cp-boundary-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_micros()
        ));
        fs::create_dir(&root)?;
        let name = "large-places2026-full.geojson";
        let fixtures = root.join("fixtures");
        let output = root.join(".scrape/boundaries").join(name);
        let data = collection(&["0644000", "0666000"]);
        save(fixtures.join(name), &data)?;
        let mut args = vec![
            "--only".into(),
            name.into(),
            "--fixtures".into(),
            fixtures.display().to_string(),
        ];
        run(&root, "boundaries:fetch-ballot-jurisdictions", &args).await?;
        assert!(!output.exists());
        args.push("--apply".into());
        run(&root, "boundaries:fetch-ballot-jurisdictions", &args).await?;
        assert_eq!(read(&output)?, data);
        fs::write(fixtures.join(name), b"{}")?;
        assert!(
            run(&root, "boundaries:fetch-ballot-jurisdictions", &args)
                .await
                .is_err()
        );
        assert_eq!(read(&output)?, data);
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
