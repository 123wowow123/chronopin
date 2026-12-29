// Shared by the HTTP server and administrative CLI.
fn txt<'a>(v: &'a V, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}
fn items(v: &V) -> &[V] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn compact(mut v: V) -> V {
    if let Some(o) = v.as_object_mut() {
        o.retain(|_, v| !v.is_null())
    }
    v
}
fn clean(raw: &str) -> String {
    Html::parse_fragment(raw)
        .root_element()
        .text()
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
fn full(rows: &[V]) -> String {
    rows.iter()
        .map(|r| txt(r, "text"))
        .collect::<Vec<_>>()
        .join(" ")
}
async fn fetch(raw: &str) -> Result<String> {
    let url = address(raw)?;
    if cfg!(test) {
        return Err(S::SERVICE_UNAVAILABLE);
    }
    let (_, bytes) = bounded(url, 8 * 1024 * 1024).await?;
    String::from_utf8(bytes).map_err(|_| S::BAD_GATEWAY)
}
pub(super) fn video_id(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let id = if let Ok(url) = Url::parse(raw) {
        let host = url.domain()?;
        let path = url.path_segments()?.collect::<Vec<_>>();
        if matches!(host, "youtu.be" | "www.youtu.be") {
            path.first()?.to_string()
        } else if matches!(
            host,
            "youtube.com"
                | "www.youtube.com"
                | "m.youtube.com"
                | "music.youtube.com"
                | "www.youtube-nocookie.com"
        ) {
            if matches!(path.first(), Some(&"embed" | &"shorts" | &"live" | &"v")) {
                path.get(1)?.to_string()
            } else {
                url.query_pairs().find(|(k, _)| k == "v")?.1.into_owned()
            }
        } else {
            return None;
        }
    } else {
        raw.to_owned()
    };
    (id.len() == 11
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-')))
    .then_some(id)
}
fn base(s: &str) -> &str {
    s.split('-').next().unwrap_or_default()
}
fn choose<'a>(tracks: &'a [V], lang: Option<&str>) -> Option<&'a V> {
    let target = lang.unwrap_or("en");
    tracks
        .iter()
        .filter_map(|track| {
            let code = txt(track, "languageCode");
            let rank = if target.eq_ignore_ascii_case(code) {
                0
            } else if base(target).eq_ignore_ascii_case(base(code)) {
                1
            } else if lang.is_none() {
                2
            } else {
                return None;
            };
            Some(((rank, track["kind"] == "asr"), track))
        })
        .min_by_key(|(rank, _)| *rank)
        .map(|(_, track)| track)
}
fn label(track: &V) -> V {
    let runs = items(&track["name"]["runs"])
        .iter()
        .map(|r| txt(r, "text"))
        .collect::<String>();
    let name = track["name"]["simpleText"].as_str().unwrap_or_else(|| {
        if runs.is_empty() {
            txt(track, "languageCode")
        } else {
            &runs
        }
    });
    json!({"languageCode":track["languageCode"],"name":name,"isGenerated":track["kind"]=="asr"})
}
fn timed(xml: &str) -> Vec<V> {
    static P: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<p\b([^>]*)>(.*?)</p>").unwrap());
    static TIME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"\b([td])="(\d+)""#).unwrap());
    P.captures_iter(xml)
        .filter_map(|c| {
            let text = clean(&c[2]);
            if text.is_empty() {
                return None;
            }
            let mut start = 0.;
            let mut duration = 0.;
            for m in TIME.captures_iter(&c[1]) {
                let t = m[2].parse::<u32>().unwrap_or_default() as f64 / 1000.;
                if &m[1] == "t" {
                    start = t
                } else {
                    duration = t
                }
            }
            Some(json!({"start":start,"duration":duration,"text":text}))
        })
        .collect()
}
pub(super) async fn video(raw: &str, lang: Option<&str>) -> Result<V> {
    let id = video_id(raw).ok_or(BAD)?;
    if cfg!(test) || std::env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
        return Err(S::SERVICE_UNAVAILABLE);
    }
    let player=external::CLIENT.post("https://www.youtube.com/youtubei/v1/player?prettyPrint=false")
 .json(&json!({"context":{"client":{"clientName":"ANDROID","clientVersion":"20.10.38","androidSdkVersion":30,"hl":"en"}},"videoId":id}))
 .send().await.and_then(reqwest::Response::error_for_status).map_err(|_|S::BAD_GATEWAY)?.json::<V>().await.map_err(|_|S::BAD_GATEWAY)?;
    if player["playabilityStatus"]["status"]
        .as_str()
        .is_some_and(|s| s != "OK")
    {
        return Err(MISSING);
    }
    let tracks = items(&player["captions"]["playerCaptionsTracklistRenderer"]["captionTracks"]);
    let track = choose(tracks, lang).ok_or(MISSING)?;
    let mut url = address(txt(track, "baseUrl"))?;
    let pairs = url
        .query_pairs()
        .filter(|(k, _)| k != "fmt")
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect::<Vec<_>>();
    url.query_pairs_mut()
        .clear()
        .extend_pairs(pairs)
        .append_pair("fmt", "srv3");
    let segments = timed(&fetch(url.as_str()).await?);
    let details = &player["videoDetails"];
    Ok(compact(
        json!({"videoId":id,"title":details["title"],"channel":details["author"],"lengthSeconds":txt(details,"lengthSeconds").parse::<u32>().ok(),"track":label(track),"tracks":tracks.iter().map(label).collect::<Vec<_>>(),"text":full(&segments),"segments":segments}),
    ))
}
fn stamp(raw: &str) -> Option<f64> {
    raw.trim()
        .replace(',', ".")
        .split(':')
        .try_fold(0., |n, v| Some(n * 60. + v.parse::<f64>().ok()?))
}
fn parse(raw: &str, mime: &str) -> Vec<V> {
    let raw = raw.trim();
    if (raw.starts_with('{') || mime.contains("json"))
        && let Ok(doc) = serde_json::from_str::<V>(raw)
    {
        let rows = items(&doc["segments"]);
        let words = rows
            .iter()
            .filter(|r| !txt(r, "body").trim().contains(' '))
            .count()
            * 2
            >= rows.len();
        let mut out = Vec::<V>::new();
        for row in rows {
            let text = txt(row, "body").trim();
            if text.is_empty() {
                continue;
            }
            let start = row["startTime"].as_f64();
            let end = row["endTime"].as_f64();
            if words
                && let Some(last) = out.last_mut()
                && last["speaker"] == row["speaker"]
                && !txt(last, "text").ends_with(['.', '?', '!'])
                && txt(last, "text").ends_with(char::is_alphanumeric)
                    == text.starts_with(char::is_alphanumeric)
            {
                last["text"] = format!("{} {text}", txt(last, "text")).into();
                if let (Some(a), Some(b)) = (last["start"].as_f64(), end) {
                    last["duration"] = (b - a).into()
                }
            } else {
                out.push(compact(json!({"text":text,"speaker":row["speaker"],"start":start,"duration":start.zip(end).map(|(a,b)|b-a)})))
            }
        }
        return out;
    }
    if raw.contains("-->")
        && (raw.starts_with("WEBVTT")
            || raw.lines().take(3).any(|s| s.contains("-->"))
            || ["vtt", "srt", "subrip"].iter().any(|s| mime.contains(s)))
    {
        return raw
            .replace("\r\n", "\n")
            .split("\n\n")
            .filter_map(|block| {
                let mut lines = block.lines();
                let (a, b) = lines.find_map(|s| s.split_once("-->"))?;
                let start = stamp(a)?;
                let duration = stamp(b.split_whitespace().next()?)? - start;
                let text = clean(&lines.collect::<Vec<_>>().join(" "));
                (!text.is_empty()).then(|| json!({"start":start,"duration":duration,"text":text}))
            })
            .collect();
    }
    let body = if mime.contains("html") || raw.starts_with('<') {
        clean(raw)
    } else {
        raw.to_owned()
    };
    static SPEAKER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^([A-Z][\w.' -]{1,40}?)(?:\s*\([\d:]+\))?:\s+(.+)$").unwrap()
    });
    body.lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| {
            if let Some(m) = SPEAKER.captures(s) {
                json!({"speaker":&m[1],"text":&m[2]})
            } else {
                json!({"text":s})
            }
        })
        .collect()
}
fn words(s: &str) -> HashSet<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase)
        .collect()
}
fn similar(a: &str, b: &str) -> bool {
    let a = words(a);
    let b = words(b);
    !a.is_empty() && !b.is_empty() && a.intersection(&b).count() * 5 >= a.len().max(b.len()) * 4
}
fn page_title(body: &str) -> Option<String> {
    let html = Html::parse_document(body);
    if let Some(tag) = html
        .select(&Selector::parse("meta[property='og:title']").ok()?)
        .next()
    {
        return tag.attr("content").map(str::to_owned);
    }
    Some(
        html.select(&Selector::parse("title").ok()?)
            .next()?
            .text()
            .collect(),
    )
}
async fn resolve(raw: &str) -> Result<V> {
    let u = address(raw)?;
    let mut id = None;
    let mut title = String::new();
    let lookup = if u.domain() == Some("podcasts.apple.com") {
        let show = u
            .path_segments()
            .and_then(|p| {
                p.filter_map(|s| s.strip_prefix("id")?.parse::<u64>().ok())
                    .next()
            })
            .ok_or(BAD)?;
        id = Some(
            u.query_pairs()
                .find(|(k, _)| k == "i")
                .and_then(|(_, v)| v.parse::<u64>().ok())
                .ok_or(BAD)?,
        );
        format!("https://itunes.apple.com/lookup?id={show}&entity=podcastEpisode&limit=200")
    } else {
        title = page_title(&fetch(raw).await?).ok_or(MISSING)?;
        format!(
            "https://itunes.apple.com/search?entity=podcastEpisode&country=us&limit=10&term={}",
            url::form_urlencoded::byte_serialize(title.as_bytes()).collect::<String>()
        )
    };
    let doc = external::json(&lookup, 900).await.ok_or(MISSING)?;
    let r = items(&doc["results"])
        .iter()
        .find(|r| {
            if let Some(n) = id {
                return r["trackId"] == n && r["wrapperType"] == "podcastEpisode";
            }
            similar(txt(r, "trackName"), &title)
                || similar(
                    &format!("{} {}", txt(r, "collectionName"), txt(r, "trackName")),
                    &title,
                )
        })
        .ok_or(MISSING)?;
    Ok(compact(
        json!({"id":r["trackId"],"title":r["trackName"],"show":r["collectionName"],"showId":r["collectionId"],"releaseDate":r["releaseDate"],"durationSeconds":r["trackTimeMillis"].as_u64().map(|n|(n+500)/1000),"description":r["description"].as_str().or(r["shortDescription"].as_str()),"url":r["trackViewUrl"],"audioUrl":r["episodeUrl"],"feedUrl":r["feedUrl"],"guid":r["episodeGuid"]}),
    ))
}
fn link(feed: &str, episode: &V, lang: &str) -> Option<V> {
    let item = Regex::new(r"(?is)<item\b[^>]*>(.*?)</item>").ok()?;
    let title = Regex::new(r"(?is)<title[^>]*>(.*?)</title>").ok()?;
    let guid = Regex::new(r"(?is)<guid[^>]*>(.*?)</guid>").ok()?;
    let block = item.captures_iter(feed).find(|c| {
        let extract = |pattern: &Regex| {
            pattern
                .captures(&c[1])
                .map(|t| {
                    clean(
                        t[1].trim()
                            .trim_start_matches("<![CDATA[")
                            .trim_end_matches("]]>"),
                    )
                })
                .unwrap_or_default()
        };
        let unique = extract(&guid);
        if !unique.is_empty() && episode["guid"].is_string() {
            return episode["guid"] == unique;
        }
        similar(&extract(&title), txt(episode, "title"))
    })?;
    let doc = Html::parse_fragment(&block[1]);
    let links = Selector::parse(r"podcast\:transcript").ok()?;
    let formats = [
        "application/json",
        "text/vtt",
        "application/x-subrip",
        "application/srt",
        "text/srt",
        "text/html",
        "text/plain",
    ];
    doc.select(&links)
        .filter_map(|el| {
            let url = el.attr("url")?;
            let language = el.attr("language");
            let mime = el.attr("type").unwrap_or(url);
            let mismatch = language.is_some_and(|v| !base(v).eq_ignore_ascii_case(base(lang)));
            let rank = formats
                .iter()
                .position(|s| *s == mime)
                .unwrap_or(formats.len());
            Some((
                (mismatch, rank),
                json!({"url":url,"language":language,"type":mime}),
            ))
        })
        .min_by_key(|(rank, _)| *rank)
        .map(|(_, link)| link)
}
async fn feed(episode: &V, lang: &str) -> Result<V> {
    let feed = fetch(episode["feedUrl"].as_str().ok_or(MISSING)?).await?;
    let link = link(&feed, episode, lang).ok_or(MISSING)?;
    let segments = parse(&fetch(txt(&link, "url")).await?, txt(&link, "type"));
    if segments.is_empty() {
        return Err(MISSING);
    }
    Ok(compact(
        json!({"episode":episode,"source":"feed","transcriptUrl":link["url"],"language":link["language"],"text":full(&segments),"segments":segments}),
    ))
}
fn find_video(v: &V, episode: &V) -> Option<V> {
    if let Some(row) = v.get("videoRenderer") {
        let title = txt(&row["title"]["runs"][0], "text");
        let channel = txt(&row["ownerText"]["runs"][0], "text");
        let seconds = stamp(txt(&row["lengthText"], "simpleText"));
        let duration = episode["durationSeconds"]
            .as_f64()
            .zip(seconds)
            .is_some_and(|(a, b)| (a - b).abs() < 120.);
        let same = similar(channel, txt(episode, "show"));
        if (same || duration) && similar(title, txt(episode, "title")) {
            let id = video_id(txt(row, "videoId"))?;
            return Some(
                json!({"videoId":id,"title":title,"channel":channel,"durationSeconds":seconds,"matchedBy":if same{"channel and title"}else{"title and length"},"url":format!("https://www.youtube.com/watch?v={id}")}),
            );
        }
    }
    match v {
        V::Array(a) => a.iter().find_map(|v| find_video(v, episode)),
        V::Object(o) => o.values().find_map(|v| find_video(v, episode)),
        _ => None,
    }
}
pub(super) async fn episode(raw: &str, lang: Option<&str>) -> Result<V> {
    let ep = resolve(raw).await?;
    if let Ok(result) = feed(&ep, lang.unwrap_or("en")).await {
        return Ok(result);
    }
    let search = format!("{} {}", txt(&ep, "show"), txt(&ep, "title"));
    let encoded = url::form_urlencoded::byte_serialize(search.as_bytes()).collect::<String>();
    let html = fetch(&format!(
        "https://www.youtube.com/results?search_query={encoded}"
    ))
    .await?;
    let raw = html.split_once("ytInitialData = ").ok_or(MISSING)?.1;
    let data = serde_json::Deserializer::from_str(raw)
        .into_iter::<V>()
        .next()
        .and_then(|r| r.ok())
        .ok_or(MISSING)?;
    let chosen = find_video(&data, &ep).ok_or(MISSING)?;
    let result = video(txt(&chosen, "videoId"), lang).await?;
    Ok(
        json!({"episode":ep,"source":"youtube","video":chosen,"language":result["track"]["languageCode"],"isGenerated":result["track"]["isGenerated"],"segments":result["segments"],"text":result["text"]}),
    )
}
