//! Match saved search and collection responses without contacting providers.
use super::*;
use unicode_normalization::UnicodeNormalization;
fn norm(s: &str) -> String {
    s.nfkd()
        .filter(|c| c.is_alphanumeric())
        .collect::<String>()
        .to_lowercase()
}
fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn available(cache: &Value, s: &str) -> bool {
    url(s) && cache["available"][s] != false
}
fn score(v: &Value, preview: &str) -> i32 {
    let name = get(v, "collectionName").to_lowercase();
    let kind = if name.ends_with(" - single") {
        10
    } else if name.ends_with(" - ep") {
        20
    } else {
        30
    };
    let bonus = if get(v, "previewUrl") == preview {
        5
    } else {
        0
    };
    let penalty = if [
        "deluxe",
        "expanded",
        "edition",
        "tour",
        "live",
        "remix",
        "karaoke",
        "instrumental",
    ]
    .iter()
    .any(|s| name.contains(s))
    {
        4
    } else {
        0
    };
    kind + bonus - penalty
}
fn release(v: &Value) -> (&str, &str) {
    let s = get(v, "collectionName");
    for (kind, suffix) in [("single", " - single"), ("ep", " - ep")] {
        if s.to_ascii_lowercase().ends_with(suffix) {
            return (&s[..s.len() - suffix.len()], kind);
        }
    }
    (s, "album")
}
fn album(data: &Value, id: u64, cache: &Value) -> Option<Value> {
    let all = list(&data["results"]);
    let col = all
        .iter()
        .find(|r| r["wrapperType"] == "collection" && r["collectionId"] == id)?;
    let mut tracks = all
        .iter()
        .filter(|r| r["wrapperType"] == "track" && r["kind"] == "song" && r["collectionId"] == id)
        .collect::<Vec<_>>();
    let total = tracks.len();
    tracks.retain(|r| available(cache, get(r, "previewUrl")));
    if tracks.is_empty() {
        return None;
    }
    tracks.sort_by_key(|r| {
        (
            r["discNumber"].as_u64().unwrap_or(1),
            r["trackNumber"].as_u64().unwrap_or(u64::MAX),
        )
    });
    let tracks=tracks.iter().enumerate().map(|(i,r)|json!({"n":i+1,"title":r["trackName"],"previewUrl":r["previewUrl"],"durationMs":r["trackTimeMillis"]})).collect::<Vec<_>>();
    let (title, kind) = release(col);
    let mut album = json!({"title":title,"kind":kind,"trackCount":col["trackCount"].as_u64().unwrap_or(total as u64),"tracks":tracks});
    let art = get(col, "artworkUrl100");
    if available(cache, art) {
        album["artworkUrl"] = json!(art.replace("100x100bb", "600x600bb"))
    }
    let link = get(col, "collectionViewUrl");
    if url(link) {
        album["url"] = json!(link)
    }
    if let Some(day) = get(col, "releaseDate")
        .get(..10)
        .filter(|s| s.parse::<chrono::NaiveDate>().is_ok())
    {
        album["releaseDate"] = json!(day)
    }
    Some(album)
}
fn apply(id: &str, song: &mut Value, cache: &Value) {
    let artist = norm(&primary(get(song, "artist")));
    let title = norm(get(song, "title"));
    if artist.is_empty() || title.is_empty() {
        return;
    }
    if get(song, "originCountryCode").is_empty() {
        let matches = list(&cache["musicbrainz"]["artists"])
            .iter()
            .filter(|r| {
                r["score"].as_u64().unwrap_or_default() >= 90
                    && (norm(get(r, "name")) == artist
                        || list(&r["aliases"])
                            .iter()
                            .any(|a| norm(get(a, "name")) == artist))
            })
            .collect::<Vec<_>>();
        if let [found] = matches.as_slice() {
            let code = get(found, "country");
            if ORIGINS.contains_key(code) {
                let area = found["area"]["name"]
                    .as_str()
                    .or(found["begin-area"]["name"].as_str());
                metadata(
                    id,
                    song,
                    &Value::Null,
                    &json!({(id):{"code":code,"area":area}}),
                );
            }
        }
    }
    let old = get(song, "audioUrl").to_owned();
    let best = list(&cache["itunes"]["results"])
        .iter()
        .filter(|r| {
            let artist_name = norm(&primary(get(r, "artistName")));
            artist_name == artist
                && norm(get(r, "trackName")) == title
                && available(cache, get(r, "previewUrl"))
        })
        .max_by_key(|r| score(r, &old));
    if let Some(best) = best {
        if !available(cache, &old) {
            song["audioUrl"] = best["previewUrl"].clone()
        }
        if !available(cache, get(song, "artworkUrl"))
            && available(cache, get(best, "artworkUrl100"))
        {
            song["artworkUrl"] = json!(get(best, "artworkUrl100").replace("100x100bb", "600x600bb"))
        }
        if !song["album"].is_object()
            && let Some(cid) = best["collectionId"].as_u64()
            && let Some(a) = album(&cache["collections"][cid.to_string()], cid, cache)
        {
            song["album"] = a;
        }
    }
    if !valid_video(get(song, "youtubeId")) && valid_video(get(cache, "youtubeId")) {
        song["youtubeId"] = cache["youtubeId"].clone()
    }
}
pub(super) fn load(rows: &mut BTreeMap<String, Value>, file: &Path) -> Result<()> {
    let input = read(file)?;
    for (id, cache) in input
        .as_object()
        .ok_or("Expected provider responses keyed by chart ID")?
    {
        let song = rows
            .get_mut(id)
            .ok_or_else(|| format!("Unknown chart ID {id}"))?;
        apply(id, song, cache);
    }
    Ok(())
}
#[test]
fn match_provider() {
    let mut song =
        json!({"artist":"Björk feat. Guest","title":"Intro","audioUrl":"https://example.org/old"});
    let mut data = json!({"itunes":{"results":[
    {"artistName":"Someone","trackName":"Intro","previewUrl":"https://example.org/other"},
    {"artistName":"Bjork","trackName":"INTRO","previewUrl":"https://example.org/new","collectionName":"First","collectionId":123},
    {"artistName":"Bjork","trackName":"INTRO","previewUrl":"https://example.org/alt","collectionName":"First - Single","collectionId":456}
    ]},"musicbrainz":{"artists":[{"score":99,"name":"Bjork","country":"IS"}]},"collections":{"123":{"results":[
    {"wrapperType":"collection","collectionId":123,"collectionName":"First","trackCount":3},
    {"wrapperType":"track","kind":"song","trackName":"Other","collectionId":123,"discNumber":2,"previewUrl":"https://example.org/b"},
    {"wrapperType":"track","kind":"song","trackName":"Intro","collectionId":123,"discNumber":1,"previewUrl":"https://example.org/a"}
    ]}}});
    apply("xx", &mut song, &data);
    assert_eq!(song["audioUrl"], "https://example.org/old");
    data["available"]["https://example.org/old"] = json!(false);
    apply("xx", &mut song, &data);
    assert_eq!(song["audioUrl"], "https://example.org/new");
    assert_eq!(song["album"]["tracks"][0]["title"], "Intro");
    assert_eq!(song["album"]["trackCount"], 3);
}
