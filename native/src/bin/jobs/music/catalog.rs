use super::*;
#[path = "providers.rs"]
mod providers;
use regex::Regex;
static ORIGINS: LazyLock<BTreeMap<String, (String, String, f64)>> =
    LazyLock::new(|| serde_json::from_str(include_str!("origins.json")).unwrap());
const REGIONS: [&str; 6] = [
    "North America",
    "Latin America",
    "Europe",
    "Africa",
    "Asia",
    "Oceania",
];
fn primary(s: &str) -> String {
    static NOTES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*\(.*?\)\s*").unwrap());
    static SEP: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\s+(?:&|ft\.?|feat\.?|featuring|x|and|with|×)\s+|,\s*").unwrap()
    });
    SEP.split(&NOTES.replace_all(s, " "))
        .next()
        .unwrap_or(s)
        .trim()
        .to_lowercase()
}
fn optional(file: &Path) -> Result<Value> {
    if file.try_exists()? {
        read(file)
    } else {
        Ok(json!({}))
    }
}
fn fields(v: &Value, keep: &[&str]) -> Value {
    Value::Object(
        keep.iter()
            .filter_map(|k| Some((k.to_string(), v.get(*k)?.clone())))
            .collect(),
    )
}
fn metadata(id: &str, row: &mut Value, cache: &Value, overrides: &Value) {
    let key = primary(get(row, "artist"));
    let origin = overrides
        .get(id)
        .or_else(|| overrides.get(&key))
        .unwrap_or(&cache["__origins"][&key]);
    let code = origin["code"]
        .as_str()
        .unwrap_or(get(origin, "countryCode"));
    if let Some((country, region, _)) = ORIGINS.get(code) {
        row["originCountry"] = json!(country);
        row["originCountryCode"] = json!(code);
        row["originContinent"] = json!(region);
        row["originFlag"] = json!(
            code.bytes()
                .filter_map(|b| char::from_u32(0x1f1a5 + u32::from(b)))
                .collect::<String>()
        );
        if origin["area"].is_string() {
            row["originArea"] = origin["area"].clone();
        } else {
            row.as_object_mut().unwrap().remove("originArea");
        }
    }
    let album = &cache[id]["album"];
    if overrides[id]["album"] == false {
        row.as_object_mut().unwrap().remove("album");
    } else if let Some(tracks) = album["tracks"].as_array().filter(|a| !a.is_empty()) {
        let mut record = fields(
            album,
            &[
                "title",
                "kind",
                "url",
                "artworkUrl",
                "releaseDate",
                "trackCount",
            ],
        );
        record["tracks"] = Value::Array(
            tracks
                .iter()
                .map(|t| fields(t, &["n", "title", "previewUrl", "durationMs"]))
                .collect(),
        );
        if row["album"]["title"] == record["title"] && !row["album"]["stats"].is_null() {
            record["stats"] = row["album"]["stats"].clone()
        }
        row["album"] = record;
    }
}
fn statistics(id: &str, row: &mut Value, stats: &Value) {
    let mut song = fields(
        &stats["song"],
        &[
            "peak",
            "weeksOnChart",
            "weeksAtNumberOne",
            "chart",
            "sourceUrl",
            "asOf",
        ],
    );
    if id == "fr-2026-1" && url(get(&song, "sourceUrl")) {
        row["weeksAtNumberOne"] = json!(17)
    }
    if !row["weeksAtNumberOne"].is_null() {
        song["weeksAtNumberOne"] = row["weeksAtNumberOne"].clone()
    }
    let numeric = ["peak", "weeksOnChart", "weeksAtNumberOne"];
    let valid = numeric
        .iter()
        .all(|k| song[k].is_null() || song[k].as_u64().is_some_and(|n| n > 0 || *k != "peak"))
        && numeric.iter().any(|k| !song[k].is_null());
    if valid
        && song["weeksAtNumberOne"].as_u64()
            <= Some(song["weeksOnChart"].as_u64().unwrap_or(u64::MAX))
        && url(get(&song, "sourceUrl"))
    {
        row["songStats"] = song;
    }
    // These albums were corrected after the original statistics were compiled.
    const REPLACED: &str = "ng-2026-1 de-2023-1 de-2022-1 it-2022-1 es-2020-1 za-2019-1 it-2024-1 es-2021-1 fr-2022-1 fr-2021-1 es-2018-1 tw-2017-1 gb-2018-1";
    let a = &stats["album"];
    if REPLACED.split_whitespace().any(|s| s == id)
        || !row["album"].is_object()
        || !url(get(a, "sourceUrl"))
    {
        return;
    }
    let certs = a["certifications"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| !get(c, "body").is_empty() && !get(c, "level").is_empty())
        .collect::<Vec<_>>();
    let peak = (!get(&a["peak"], "chart").is_empty()
        && a["peak"]["position"].as_u64().is_some_and(|n| n > 0))
    .then_some(&a["peak"]);
    if !certs.is_empty() || peak.is_some() || !a["units"].is_null() {
        row["album"]["stats"] = json!({"certifications":certs,"peak":peak,"units":a["units"],"sourceUrl":a["sourceUrl"]})
    }
}
fn enrich(rows: &mut BTreeMap<String, Value>, dir: &Path) -> Result<()> {
    let previews = optional(&dir.join("musicAudioPreviews.json"))?;
    let youtube = optional(&dir.join("musicYoutubeMap.json"))?;
    let cache = optional(&dir.join("originAlbum.json"))?;
    let overrides = optional(&dir.join("originOverrides.json"))?;
    let mut stats = json!({});
    let sub = dir.join("stats");
    if sub.is_dir() {
        let mut files = fs::read_dir(&sub)?.collect::<std::io::Result<Vec<_>>>()?;
        files.sort_by_key(|e| e.file_name());
        for file in files {
            let name = file.file_name();
            let name = name.to_string_lossy();
            if name.starts_with("output-") && name.ends_with(".json") {
                stats.as_object_mut().unwrap().extend(
                    read(&file.path())?
                        .as_object()
                        .ok_or("Expected stats object")?
                        .clone(),
                );
            }
        }
        for (id, entry) in optional(&sub.join("browser-findings.json"))?
            .as_object()
            .ok_or("Expected findings object")?
        {
            if let Some(song) = entry["song"].as_object() {
                for (k, v) in song {
                    stats[id]["song"][k] = v.clone();
                }
            }
        }
    }
    for (id, row) in rows {
        if get(row, "audioUrl").is_empty() && previews[id].is_string() {
            row["audioUrl"] = previews[id].clone()
        }
        if get(row, "youtubeId").is_empty() && valid_video(get(&youtube[id], "youtubeId")) {
            row["youtubeId"] = youtube[id]["youtubeId"].clone()
        }
        metadata(id, row, &cache, &overrides);
        statistics(id, row, &stats[id]);
    }
    Ok(())
}
fn sort_key(row: &Value) -> (std::cmp::Reverse<u64>, usize, &str, u64) {
    (
        std::cmp::Reverse(row["year"].as_u64().unwrap()),
        REGIONS
            .iter()
            .position(|r| *r == get(row, "continent"))
            .unwrap_or(99),
        get(row, "country"),
        row["rank"].as_u64().unwrap(),
    )
}
pub(super) fn build(mut rows: BTreeMap<String, Value>, dir: &Path, f: &Flags) -> Result<()> {
    let mut additions = vec![];
    if let Some(waves) = f.get("waves") {
        for s in waves.split(',') {
            let wave = s.trim().parse::<u16>()?;
            additions.push(dir.join(format!("wave{wave}Enriched.json")));
        }
    }
    if let Some(file) = f.get("append") {
        additions.push(file.into())
    }
    for file in additions {
        for (id, row) in index(read(&file)?)? {
            rows.entry(id).or_insert(row);
        }
    }
    if f.contains_key("enrich") {
        enrich(&mut rows, dir)?
    }
    if let Some(file) = f.get("providers") {
        providers::load(&mut rows, Path::new(file))?;
    }
    if let Some(file) = f.get("patch") {
        let updates = read(Path::new(file))?;
        for (id, changes) in updates
            .as_object()
            .ok_or("Use an object keyed by chart ID")?
        {
            let row = rows
                .get_mut(id)
                .ok_or_else(|| format!("Unknown chart ID {id}"))?;
            for (k, v) in changes
                .as_object()
                .ok_or("Use a JSON object for each correction")?
            {
                if k == "id" {
                    return Err("Chart IDs cannot change".into());
                }
                if v.is_null() {
                    row.as_object_mut().unwrap().remove(k);
                } else {
                    row[k] = v.clone();
                }
            }
        }
    }
    if let Some(file) = f.get("map") {
        let input = read(Path::new(file))?;
        if !input.is_object() {
            return Err("Expected a pin mapping object".into());
        }
        for (id, row) in &mut rows {
            row.as_object_mut().unwrap().remove("pinId");
            if let Some(pin) = input.get(id) {
                row["pinId"] = pin.clone();
            }
        }
    }
    let mut songs = rows.into_values().collect::<Vec<_>>();
    let mut pins = BTreeSet::new();
    let mut video = json!({});
    let mut previews = json!({});
    for song in &mut songs {
        validate(song)?;
        let id = get(song, "id").to_owned();
        if let Some(pin) = song.get("pinId") {
            let n = pin
                .as_i64()
                .filter(|n| *n > 0 && *n <= i64::from(i32::MAX))
                .ok_or("Invalid pin ID")?;
            if !pins.insert(n) {
                return Err(format!("Multiple chart entries point to pin {n}").into());
            }
        }
        let yt = get(song, "youtubeId");
        if !yt.is_empty() {
            song["youtubeUrl"] = json!(format!("https://www.youtube.com/watch?v={yt}"));
            video[&id] = fields(song, &["youtubeId", "youtubeUrl"]);
        }
        if !get(song, "audioUrl").is_empty() {
            previews[&id] = song["audioUrl"].clone()
        }
    }
    songs.sort_by(|a, b| sort_key(a).cmp(&sort_key(b)));
    let longitudes = ORIGINS
        .iter()
        .map(|(k, (_, _, lon))| (k.clone(), json!(lon)))
        .collect::<serde_json::Map<_, _>>();
    println!(
        "{} songs, {} previews, {} videos, {} pin mappings",
        songs.len(),
        previews.as_object().unwrap().len(),
        video.as_object().unwrap().len(),
        pins.len()
    );
    let result = json!({"rankings":songs,"longitudes":longitudes});
    if let Some(file) = f.get("out") {
        write(Path::new(file), &result)?
    }
    if let Some(folder) = f.get("bundle") {
        let path = Path::new(folder);
        fs::create_dir(path)?;
        write(&path.join("music.json.gz"), &result)?;
        write(&path.join("musicAudioPreviews.json"), &previews)?;
        write(&path.join("musicYoutubeMap.json"), &video)?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn artist_override() {
        let mut row = json!({"artist":"Sam (Live) feat. John","album":{}});
        metadata(
            "song",
            &mut row,
            &json!({}),
            &json!({"sam":{"code":"US"},"song":{"code":"SG","album":false}}),
        );
        assert_eq!(row["originFlag"], "🇸🇬");
        assert!(row.get("album").is_none());
        assert_eq!(primary("Sam (Live) feat. John"), "sam");
    }
    #[test]
    fn reject_bad_stats() {
        let mut row = json!({});
        statistics(
            "track",
            &mut row,
            &json!({"song":{"weeksAtNumberOne":7,"weeksOnChart":3,"sourceUrl":"https://example.org/chart"}}),
        );
        assert!(row.get("songStats").is_none());
        statistics(
            "track",
            &mut row,
            &json!({"song":{"peak":1,"sourceUrl":"https://example.org/chart"}}),
        );
        assert_eq!(row["songStats"]["peak"], 1);
    }
    #[test]
    fn existing_catalog() -> Result<()> {
        build(index(embedded()?)?, Path::new("."), &Flags::new())
    }

    #[test]
    fn archived_inputs() -> Result<()> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/music");
        if !dir.join("wave6Enriched.json").is_file() {
            return Ok(());
        }
        let opts = Flags::from([
            ("enrich".into(), "true".into()),
            ("waves".into(), "2,3,4,5,6".into()),
        ]);
        build(index(embedded()?)?, &dir, &opts)
    }
}
