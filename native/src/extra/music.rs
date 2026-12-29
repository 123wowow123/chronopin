use super::*;
use axum::body::Bytes;
use regex::Regex;
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;
pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/api/music/playlist", get(playlist))
        .route("/api/music/preview/{id}", get(preview))
        .route("/api/podcasts/search", get(podcasts))
}
struct Catalog {
    tracks: HashMap<String, Bytes>,
    playlist: Bytes,
}
const REGIONS: [&str; 6] = [
    "North America",
    "Latin America",
    "Europe",
    "Africa",
    "Asia",
    "Oceania",
];
fn text<'a>(row: &'a V, key: &str) -> &'a str {
    row[key].as_str().unwrap_or_default()
}
fn code(row: &V) -> &str {
    row["originCountryCode"]
        .as_str()
        .unwrap_or_else(|| text(row, "countryCode"))
}
fn year(row: &V) -> std::cmp::Reverse<i64> {
    std::cmp::Reverse(row["year"].as_i64().unwrap_or_default())
}
fn rank(row: &V) -> u64 {
    row["rank"].as_u64().unwrap_or_default()
}
fn key(row: &V) -> (String, String) {
    static LEAD: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\s+(?:&|ft\.?|feat\.?|featuring|x|and|with|×)\s+|,\s*").unwrap()
    });
    static NOTES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\(.*?\)|\[.*?\]").unwrap());
    static OTHER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\p{L}\p{N}]+").unwrap());
    let norm = |s: &str| {
        OTHER
            .replace_all(
                &NOTES.replace_all(&s.to_lowercase().nfkd().collect::<String>(), " "),
                " ",
            )
            .trim()
            .to_owned()
    };
    (
        norm(text(row, "title")),
        norm(LEAD.split(text(row, "artist")).next().unwrap_or_default()),
    )
}
fn merged(mut entries: Vec<V>) -> Vec<V> {
    entries.sort_by_key(|r| (year(r), rank(r)));
    let mut grouped: HashMap<_, Vec<_>> = HashMap::new();
    for (i, row) in entries.into_iter().enumerate() {
        grouped.entry(key(&row)).or_default().push((i, row))
    }
    let mut result = vec![];
    for mut matches in grouped.into_values() {
        matches.sort_by_key(|(_, r)| (year(r), text(r, "countryCode") != code(r), rank(r)));
        let mut items = matches.into_iter();
        let (idx, mut lead) = items.next().expect("nonempty group");
        if items.len() > 0 {
            lead["alsoCharted"] = V::Array(
                items
                    .map(|(_, mut row)| {
                        row.as_object_mut().unwrap().retain(|k, _| {
                            matches!(
                                k.as_str(),
                                "id" | "pinId"
                                    | "year"
                                    | "rank"
                                    | "country"
                                    | "countryCode"
                                    | "countryFlag"
                                    | "chartName"
                            )
                        });
                        row
                    })
                    .collect(),
            )
        }
        result.push((idx, lead))
    }
    result.sort_by_key(|(i, _)| *i);
    result.into_iter().map(|(_, r)| r).collect()
}
// Imported music catalog, original pin IDs and production-country metadata.
// Index individual albums once and keep the player response pre-serialized.
fn load() -> Catalog {
    let mut data: V = serde_json::from_reader(flate2::read::GzDecoder::new(
        &include_bytes!("music.json.gz")[..],
    ))
    .expect("embedded catalog");
    let mut tracks = HashMap::new();
    let mut groups: Vec<(usize, String, f64, Vec<V>)> = vec![];
    for mut item in std::mem::take(data["rankings"].as_array_mut().unwrap()) {
        if let Some(list) = item
            .get_mut("album")
            .and_then(|a| a.get_mut("tracks"))
            .and_then(V::as_array_mut)
        {
            let songs = std::mem::take(list);
            let bytes = Bytes::from(serde_json::to_vec(&json!({"tracks":songs})).unwrap());
            tracks
                .entry(text(&item, "id").to_owned())
                .or_insert_with(|| bytes.clone());
            if let Some(pin) = item["pinId"].as_i64() {
                tracks.entry(pin.to_string()).or_insert(bytes);
            }
            if !songs.is_empty() && item["album"]["trackCount"].is_null() {
                item["album"]["trackCount"] = songs.len().into()
            }
        }
        let continent = item["originContinent"]
            .as_str()
            .unwrap_or_else(|| text(&item, "continent"));
        let country = item["originCountry"]
            .as_str()
            .unwrap_or_else(|| text(&item, "country"));
        if let Some(i) = REGIONS.iter().position(|s| *s == continent) {
            if let Some(g) = groups.iter_mut().find(|g| g.0 == i && g.1 == country) {
                g.3.push(item)
            } else {
                groups.push((
                    i,
                    country.to_owned(),
                    data["longitudes"][code(&item)].as_f64().unwrap_or_default(),
                    vec![item],
                ))
            }
        }
    }
    groups.sort_by(|a, b| a.0.cmp(&b.0).then(a.2.total_cmp(&b.2)));
    let playlist = groups
        .into_iter()
        .flat_map(|g| merged(g.3))
        .collect::<Vec<_>>();
    Catalog {
        tracks,
        playlist: Bytes::from(serde_json::to_vec(&json!({"playlist":playlist})).unwrap()),
    }
}
static CACHE: tokio::sync::OnceCell<Catalog> = tokio::sync::OnceCell::const_new();
async fn playlist(Query(q): Query<Params>) -> Result<Response> {
    let c = CACHE
        .get_or_try_init(|| async { tokio::task::spawn_blocking(load).await.map_err(db_error) })
        .await?;
    let body = if let Some(id) = q.get("albumId").filter(|s| !s.is_empty()) {
        c.tracks
            .get(id)
            .cloned()
            .unwrap_or_else(|| Bytes::from_static(br#"{"tracks":[]}"#))
    } else {
        c.playlist.clone()
    };
    Ok((
        [
            (
                "cache-control",
                "public, max-age=3600, stale-while-revalidate=86400",
            ),
            ("content-type", "application/json"),
        ],
        body,
    )
        .into_response())
}
async fn preview(Path(id): Path<String>) -> Result<Response> {
    if !(1..=12).contains(&id.len()) || !id.bytes().all(|b| b.is_ascii_digit()) {
        return Err(MISSING);
    }
    let track = external::json(&format!("https://api.deezer.com/track/{id}"), 600)
        .await
        .ok_or(S::BAD_GATEWAY)?;
    let value = track["preview"]
        .as_str()
        .filter(|s| {
            s.starts_with("https://")
                && url::Url::parse(s).is_ok_and(|u| {
                    u.domain().is_some() && u.username().is_empty() && u.password().is_none()
                })
        })
        .ok_or(MISSING)?;
    let link = header::HeaderValue::from_str(value).map_err(|_| MISSING)?;
    Ok((
        S::FOUND,
        [(header::LOCATION, link)],
        [("cache-control", "private, max-age=600")],
    )
        .into_response())
}
fn episode(row: &V) -> Option<V> {
    if row["wrapperType"] != "podcastEpisode" {
        return None;
    }
    let url = url::Url::parse(text(row, "trackViewUrl"))
        .ok()
        .map(|mut u| {
            let pairs: Vec<_> = u
                .query_pairs()
                .filter(|(k, _)| k != "uo")
                .map(|(k, v)| (k.into_owned(), v.into_owned()))
                .collect();
            u.set_query(None);
            if !pairs.is_empty() {
                u.query_pairs_mut().extend_pairs(pairs);
            }
            u.to_string()
        });
    let description = row["description"]
        .as_str()
        .filter(|s| !s.is_empty())
        .or_else(|| row["shortDescription"].as_str().filter(|s| !s.is_empty()));
    let mut v = json!({"id":row["trackId"],"title":row["trackName"],"show":row["collectionName"],"showId":row["collectionId"],"releaseDate":row["releaseDate"],"durationSeconds":row["trackTimeMillis"].as_u64().filter(|x|*x>0).map(|x|x.saturating_add(500)/1000),"description":description,"url":url,"audioUrl":row["episodeUrl"],"feedUrl":row["feedUrl"],"guid":row["episodeGuid"]});
    v.as_object_mut()?.retain(|_, v| !v.is_null());
    Some(v)
}
async fn podcasts(
    State(app): State<App>,
    h: HeaderMap,
    Query(q): Query<Params>,
) -> Result<Response> {
    actor(&app, &h, false).await?;
    let term = q
        .get("q")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .ok_or(BAD)?;
    let limit = integer(&q, "limit", 25, 200).to_string();
    let url = url::Url::parse_with_params(
        "https://itunes.apple.com/search",
        &[
            ("media", "podcast"),
            ("entity", "podcastEpisode"),
            ("term", term),
            ("limit", &limit),
            ("country", "us"),
        ],
    )
    .map_err(|_| BAD)?;
    let data = external::json(url.as_str(), 300)
        .await
        .ok_or(S::BAD_GATEWAY)?;
    Ok(private(V::Array(
        data["results"]
            .as_array()
            .ok_or(S::BAD_GATEWAY)?
            .iter()
            .filter_map(episode)
            .collect(),
    )))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn album_payloads() {
        let data = load();
        let v: V = serde_json::from_slice(&data.playlist).unwrap();
        let list = v["playlist"].as_array().unwrap();
        assert!(list.len() > 100);
        let entry = list
            .iter()
            .find(|r| r["album"]["trackCount"].as_u64().unwrap_or(0) > 1)
            .unwrap();
        assert_eq!(entry["album"]["tracks"], json!([]));
        let tracks: V = serde_json::from_slice(&data.tracks[text(entry, "id")]).unwrap();
        assert!(!tracks["tracks"].as_array().unwrap().is_empty())
    }
    #[test]
    fn prefer_home_and_strip_tracking() {
        let grouped = merged(vec![
            json!({"id":"a","artist":"Artist feat. Guest","title":"Hit [Radio]","countryCode":"CA","originCountryCode":"US","year":2024}),
            json!({"id":"b","title":"hit","artist":"artist","countryCode":"US","year":2024}),
        ]);
        assert_eq!(grouped.len(), 1);
        assert_eq!(grouped[0]["alsoCharted"][0]["id"], "a");
        let e=episode(&json!({"wrapperType":"podcastEpisode","trackViewUrl":"https://podcasts.apple.com/id1?i=2&uo=3","trackTimeMillis":1555})).unwrap();
        assert_eq!(e["durationSeconds"], 2);
        assert_eq!(e["url"], "https://podcasts.apple.com/id1?i=2")
    }
}
