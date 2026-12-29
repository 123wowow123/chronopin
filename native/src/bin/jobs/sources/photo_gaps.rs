//! Read-only scan of cited market leaders. Hints must be reviewed for identity
//! and licensing before an operator supplies a local image to outcome-photos.
use super::*;
use std::collections::BTreeSet;
use unicode_normalization::UnicodeNormalization;
fn strval<'a>(v: &'a V, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default().trim()
}
fn list(v: &V) -> &[V] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn read(path: &str) -> Job<V> {
    Ok(serde_json::from_reader(fs::File::open(path)?)?)
}
fn output(f: &BTreeMap<String, String>, v: V) -> Job<()> {
    if let Some(p) = f.get("out") {
        serde_json::to_writer_pretty(fs::File::create_new(p)?, &v)?
    } else {
        println!("{}", serde_json::to_string_pretty(&v)?)
    }
    Ok(())
}
fn norm(s: &str) -> String {
    let mut after_letter = false;
    let mut out = String::new();
    for ch in s.nfd().filter(|c| !('\u{300}'..='\u{36f}').contains(c)) {
        if ch != '.' || !after_letter {
            out.push(ch);
        }
        after_letter = ch.is_alphabetic();
    }
    out.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
fn title(s: &str) -> String {
    let mut start = true;
    let mut out = String::new();
    for c in s.to_lowercase().chars() {
        if start && c.is_alphabetic() {
            out.extend(c.to_uppercase());
        } else {
            out.push(c);
        }
        start = c.is_whitespace() || ".'’-".contains(c);
    }
    out
}
fn usable(s: &str, kind: &str) -> bool {
    static BAD: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)[0-9$%↑↓<>]|^(before|after|above|below|under|over|yes|no|tie|other|none|any|field)\b").unwrap()
    });
    static RATE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(hike|cut)\b").unwrap());
    !s.is_empty() && !BAD.is_match(s) && (kind != "person" || !RATE.is_match(s))
}
fn checked(raw: &str) -> Option<Url> {
    let u = address(raw).ok()?;
    (u.scheme() == "https" && raw.len() <= 2000).then_some(u)
}
fn wiki(data: &V, label: &str) -> Option<V> {
    let q = &data["query"];
    for name in [label, &title(label)] {
        let mut name = name;
        for key in ["normalized", "redirects"] {
            if let Some(step) = list(&q[key]).iter().find(|r| r["from"] == name) {
                name = strval(step, "to");
            }
        }
        let Some(page) = q["pages"]
            .as_object()?
            .values()
            .find(|p| p["title"] == name)
        else {
            continue;
        };
        let Some(mut src) = checked(strval(&page["original"], "source")) else {
            continue;
        };
        let Some(page) = checked(strval(page, "fullurl")) else {
            continue;
        };
        if page.domain() != Some("en.wikipedia.org") || src.domain() != Some("upload.wikimedia.org")
        {
            continue;
        }
        src.set_query(None);
        return Some(json!({"imageSource":src.as_str(),"pageUrl":page.as_str()}));
    }
    None
}
async fn hints(labels: &[String], cache: Option<&V>, online: bool) -> BTreeMap<String, V> {
    let mut found = BTreeMap::new();
    for (i, batch) in labels.chunks(20).enumerate() {
        let data;
        let reply = if let Some(v) = cache {
            v
        } else if online {
            if i > 0 {
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
            let names = batch
                .iter()
                .filter(|s| s.chars().count() <= 200 && !s.contains('|'))
                .flat_map(|s| [s.clone(), title(s)])
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>()
                .join("|");
            if names.is_empty() {
                continue;
            }
            let mut url = Url::parse("https://en.wikipedia.org/w/api.php").unwrap();
            url.query_pairs_mut().extend_pairs([
                ("action", "query"),
                ("titles", &names),
                ("prop", "pageimages|info"),
                ("piprop", "original"),
                ("inprop", "url"),
                ("redirects", "1"),
                ("format", "json"),
            ]);
            let Some(v) = external::json(url.as_str(), 60).await else {
                eprintln!("Wikipedia hints unavailable for {} labels", batch.len());
                continue;
            };
            data = v;
            &data
        } else {
            continue;
        };
        for label in batch {
            if let Some(h) = wiki(reply, label) {
                found.insert(label.clone(), h);
            }
        }
    }
    found
}
fn missing(odds: &V, have: &HashSet<String>, kind: &str) -> Vec<V> {
    let mut rows = list(&odds["outcomes"]).iter().collect::<Vec<_>>();
    if rows.len() < 3 || odds["closed"] == true {
        return vec![];
    }
    let chance = |v: &V| {
        v["probability"]
            .as_f64()
            .filter(|n| (0.0..=1.0).contains(n))
    };
    rows.sort_by(|a, b| {
        chance(b)
            .unwrap_or(-1.)
            .total_cmp(&chance(a).unwrap_or(-1.))
    });
    rows.truncate(10);
    if rows
        .iter()
        .filter(|r| !usable(strval(r, "label"), kind))
        .count()
        * 2
        > rows.len()
    {
        return vec![];
    }
    rows.iter()
        .filter_map(|o| {
            let label = strval(o, "label");
            if !usable(label, kind) || have.contains(&norm(label)) {
                return None;
            }
            Some(json!({"label":label,"chance":chance(o).map(|p|(p*1000.).round()/10.)}))
        })
        .collect()
}
fn ids(s: Option<&String>) -> Job<Vec<i32>> {
    s.into_iter()
        .flat_map(|s| s.split(','))
        .map(|v| {
            v.trim()
                .parse::<i32>()
                .ok()
                .filter(|n| *n > 0)
                .ok_or_else(|| "Expected positive IDs".into())
        })
        .collect()
}
fn category(s: &str) -> Job<&str> {
    match s {
        "person" | "logo" | "cover" => Ok(s),
        _ => Err("Expected person, logo or cover".into()),
    }
}
const CANDIDATES: &str = r#"SELECT p.id,p.title,p."sourceUrl",
 ARRAY(SELECT r.url::text FROM "PinReference" r WHERE r."pinId"=p.id ORDER BY r.id),
 ARRAY(SELECT o.label::text FROM "PinOutcomePhoto" o WHERE o."pinId"=p.id)
 FROM "Pin" p WHERE p."utcDeletedDateTime" IS NULL AND (cardinality($1::int[])=0 OR p.id=ANY($1))
 AND NOT(p.id=ANY($2::int[])) AND (p."sourceUrl" ~* '(polymarket|kalshi)' OR EXISTS(SELECT FROM "PinReference" r WHERE r."pinId"=p.id AND r.url ~* '(polymarket|kalshi)'))
 ORDER BY EXISTS(SELECT FROM "PinOutcomePhoto" o WHERE o."pinId"=p.id) DESC,p."marketVolume" DESC NULLS LAST,p.id"#;
pub(crate) async fn run(db: &Client, cmd: &str, args: &[String]) -> Job<()> {
    if cmd == "markets:photo-ids" {
        let f = parse(args, &[], &["out"])?;
        let rows=db.query(r#"SELECT "pinId",count(*),max(kind)::text FROM "PinOutcomePhoto" GROUP BY 1 ORDER BY 1"#,&[]).await?;
        return output(&f,json!(rows.iter().map(|r|json!({"pinId":r.get::<_,i32>(0),"count":r.get::<_,i64>(1),"kind":r.get::<_,String>(2)})).collect::<Vec<_>>()));
    }
    let f = parse(
        args,
        &["no-hints"],
        &["kind", "ids", "skip", "limit", "odds", "wiki", "out"],
    )?;
    let result = scan(db, &f).await?;
    output(&f, result)
}
pub(crate) async fn scan(db: &Client, f: &BTreeMap<String, String>) -> Job<V> {
    let kind = category(f.get("kind").map(String::as_str).unwrap_or("person"))?;
    let include = ids(f.get("ids"))?;
    let skip = ids(f.get("skip"))?;
    let limit = f
        .get("limit")
        .map(|n| n.parse::<usize>())
        .transpose()?
        .unwrap_or(5);
    let cache = f.get("odds").map(|p| read(p)).transpose()?;
    if cache.is_none() && !online() {
        return Err("Supply --odds FILE for offline scans".into());
    }
    if cache.as_ref().is_some_and(|v| !v.is_object()) {
        return Err("Expected odds keyed by market URL".into());
    }
    let wiki = f.get("wiki").map(|p| read(p)).transpose()?;
    let mut gaps = vec![];
    let mut remaining = 0;
    for row in db.query(CANDIDATES, &[&include, &skip]).await? {
        let pin: i32 = row.try_get(0)?;
        let title: &str = row.try_get(1)?;
        let stored: Vec<String> = row.try_get(4)?;
        let have = stored.iter().map(|s| norm(s)).collect::<HashSet<_>>();
        let mut seen = HashSet::new();
        for url in row
            .try_get::<_, Option<String>>(2)?
            .into_iter()
            .chain(row.try_get::<_, Vec<String>>(3)?)
        {
            let Some(m) = trading::parse(&url) else {
                continue;
            };
            if !seen.insert(trading::ref_key(&m)) {
                continue;
            }
            let data;
            let odds = if let Some(v) = &cache {
                &v[&url]
            } else {
                let Ok(Some(v)) = trading::odds(m).await else {
                    eprintln!("No odds for pin {pin}");
                    continue;
                };
                data = v;
                &data
            };
            let missing = missing(odds, &have, kind);
            if missing.is_empty() {
                continue;
            }
            if gaps.len() >= limit {
                remaining += 1;
                continue;
            }
            gaps.push(json!({"pinId":pin,"title":title,"market":odds["title"],"marketUrl":url,"have":stored.len(),"missing":missing}));
        }
    }
    if kind == "person" && !f.contains_key("no-hints") {
        let labels = gaps
            .iter()
            .flat_map(|g| list(&g["missing"]))
            .map(|m| strval(m, "label").to_owned())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        let leads = hints(&labels, wiki.as_ref(), cache.is_none() && online()).await;
        for gap in &mut gaps {
            for row in gap["missing"].as_array_mut().unwrap() {
                if let Some(h) = leads.get(strval(row, "label")) {
                    row["hint"] = h.clone();
                }
            }
        }
    }
    Ok(json!({"gaps":gaps,"remaining":remaining}))
}

fn candidate(r: &V, title: &str, provider: &V) -> Job<Option<V>> {
    let answer = if let Some(code) = r["flag"].as_str() {
        if code.len() != 2 || !code.bytes().all(|b| b.is_ascii_lowercase()) {
            return Err("Expected a two-letter flag code".into());
        }
        json!({"imageSource":format!("https://flagcdn.com/w640/{code}.png"),"authorUrl":"https://flagcdn.com","authorName":"Flagcdn"})
    } else if let Some(app) = r["steam"].as_u64().filter(|v| *v > 0) {
        json!({"imageSource":format!("https://cdn.akamai.steamstatic.com/steam/apps/{app}/library_600x900.jpg"),"authorUrl":format!("https://store.steampowered.com/app/{app}"),"authorName":"Steam store art"})
    } else if let Some(icon) = r["icon"].as_str() {
        let color = strval(r, "color");
        if color.len() != 6
            || !color.bytes().all(|c| c.is_ascii_hexdigit())
            || icon.is_empty()
            || !icon.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        {
            return Err("Invalid icon or color".into());
        }
        json!({"imageSource":format!("https://cdn.simpleicons.org/{icon}/{color}"),"authorUrl":format!("https://simpleicons.org/?q={icon}"),"authorName":format!("Simple Icons ({title} logo)")})
    } else if r["team"] == true {
        let teams = list(&provider["sports"])
            .iter()
            .flat_map(|s| list(&s["leagues"]))
            .flat_map(|l| list(&l["teams"]))
            .map(|t| &t["team"]);
        let Some(t) = teams
            .into_iter()
            .find(|t| norm(strval(t, "displayName")) == norm(title))
        else {
            return Ok(None);
        };
        json!({"imageSource":t["logos"][0]["href"],"authorName":"ESPN team logo","authorUrl":t["links"][0]["href"].as_str().unwrap_or("https://www.espn.com")})
    } else if let Some(artist) = r["artist"].as_str() {
        let Some(album) = list(&provider["results"]).iter().find(|a| {
            norm(strval(a, "artistName")) == norm(artist)
                && norm(strval(a, "collectionName")) == norm(title)
        }) else {
            return Ok(None);
        };
        json!({"imageSource":strval(album,"artworkUrl100").replace("100x100bb","600x600bb"),"authorName":format!("Apple Music / iTunes, {artist}"),"authorUrl":album["collectionViewUrl"]})
    } else if r["imageSource"].is_string() {
        json!({"imageSource":r["imageSource"],"authorName":r["authorName"],"authorUrl":r["authorUrl"]})
    } else {
        return Ok(None);
    };
    if checked(strval(&answer, "imageSource")).is_none()
        || checked(strval(&answer, "authorUrl")).is_none()
        || strval(&answer, "authorName").is_empty()
    {
        return Err(format!("Invalid image or credit for {title}").into());
    }
    Ok(Some(answer))
}
pub(crate) async fn leads(args: &[String]) -> Job<()> {
    let f = parse(args, &[], &["file", "wiki", "provider", "out"])?;
    let input = read(
        f.get("file")
            .ok_or("Provide --file with pinId and labels")?,
    )?;
    let wiki = f.get("wiki").map(|p| read(p)).transpose()?;
    let provider = f
        .get("provider")
        .map(|p| read(p))
        .transpose()?
        .unwrap_or_default();
    output(&f, plan(&input, wiki.as_ref(), &provider).await?)
}
async fn plan(input: &V, wiki: Option<&V>, provider: &V) -> Job<V> {
    let pin = input["pinId"]
        .as_i64()
        .filter(|n| (1..=i32::MAX as i64).contains(n))
        .ok_or("Expected pinId")?;
    let kind = category(input["kind"].as_str().unwrap_or("person"))?;
    let labels = list(&input["labels"]);
    if labels.is_empty() || labels.len() > 500 {
        return Err("Provide 1 to 500 labels".into());
    }
    let mut seen = HashSet::new();
    let mut selected = vec![];
    let mut lookup = vec![];
    for r in labels {
        let label = r.as_str().unwrap_or_else(|| strval(r, "label")).trim();
        let title = r["title"].as_str().unwrap_or(label).trim();
        if title.is_empty()
            || label.is_empty()
            || label.chars().count() > 200
            || title.chars().count() > 200
            || !seen.insert(norm(label))
        {
            return Err("Empty, duplicate or too-long label/title".into());
        }
        let row = candidate(r, title, provider)?;
        if row.is_none() && !r["artist"].is_string() && r["team"] != true {
            lookup.push(title.to_string());
        }
        selected.push((label, title, row));
    }
    let hints = hints(&lookup, wiki, provider.is_null() && online()).await;
    let mut photos = vec![];
    let mut unresolved = vec![];
    for (i, (label, title, row)) in selected.into_iter().enumerate() {
        let Some(mut photo)=row.or_else(||hints.get(title).map(|h|json!({"imageSource":h["imageSource"],"authorUrl":h["pageUrl"],"authorName":format!("Wikipedia, {title} (lead image)")})))else{
            unresolved.push(label);continue
        };
        photo["label"] = label.into();
        photo["person"] = title.into();
        photo["kind"] = kind.into();
        photo["file"] = format!("photo-{:03}.jpg", i + 1).into();
        photos.push(photo);
    }
    Ok(json!({"pinId":pin,"photos":photos,"unresolved":unresolved}))
}

#[path = "photo_batches.rs"]
mod batches;
pub(crate) use batches::batch;
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn market_heads() {
        assert_eq!(norm("  J.   D. O'Bríen  "), "j d o'brien");
        assert_eq!(
            title("O’BRIEN-SMITH AND D'ANGELO"),
            "O’Brien-Smith And D'Angelo"
        );
        let have = HashSet::from([norm("Renée")]);
        let mut v = json!({"outcomes":[{"label":"RENEE","probability":0.55},{"label":"Cut","probability":0.05},{"label":"Alpha","probability":0.35477},{"label":"Beta"}]});
        assert_eq!(
            missing(&v, &have, "person"),
            vec![
                json!({"label":"Alpha","chance":35.5}),
                json!({"label":"Beta","chance":null})
            ]
        );
        assert_eq!(missing(&v, &have, "logo").len(), 3);
        v["closed"] = true.into();
        assert!(missing(&v, &have, "logo").is_empty());
        assert!(
            missing(
                &json!({"outcomes":[{"label":"Tie"},{"label":"Under 5"},{"label":"Alice"}]}),
                &have,
                "person"
            )
            .is_empty()
        );
    }
    #[test]
    fn leading_ten() {
        let outcomes=(0..12).map(|i|json!({"label":format!("Entry {}",char::from(b'A'+i)),"probability":f64::from(i)/20.})).collect::<Vec<_>>();
        let rows = missing(&json!({"outcomes":outcomes}), &HashSet::new(), "cover");
        assert_eq!(rows.len(), 10);
        assert_eq!(rows[0]["label"], "Entry L");
    }
    #[test]
    fn redirects_and_provenance() {
        let mut data = json!({"query":{"normalized":[{"from":"Anna Bell","to":"Anna_Bell"}],"redirects":[{"from":"Anna_Bell","to":"Ann"}],"pages":{"1":{"title":"Ann","fullurl":"https://en.wikipedia.org/wiki/Ann","original":{"source":"https://upload.wikimedia.org/one.jpg?width=2"}}}}});
        assert_eq!(
            wiki(&data, "ANNA BELL").unwrap()["imageSource"],
            "https://upload.wikimedia.org/one.jpg"
        );
        data["query"]["pages"]["1"]["original"]["source"] =
            "https://unrelated.example/one.jpg".into();
        assert!(wiki(&data, "ANNA BELL").is_none());
    }
    #[test]
    fn cached_artwork() -> Job<()> {
        let provider = json!({"sports":[{"leagues":[{"teams":[{"team":{"displayName":"Montréal Canadiens","logos":[{"href":"https://a.espncdn.com/team.png"}]}}]}]}],"results":[{"artistName":"AB","collectionName":"CD","artworkUrl100":"https://is1.mzstatic.com/100x100bb.jpg","collectionViewUrl":"https://music.apple.com/title"}]});
        assert_eq!(
            candidate(&json!({"team":true}), "Montreal Canadiens", &provider)?.unwrap()["authorName"],
            "ESPN team logo"
        );
        assert_eq!(
            candidate(&json!({"artist":"AB"}), "CD", &provider)?.unwrap()["imageSource"],
            "https://is1.mzstatic.com/600x600bb.jpg"
        );
        assert!(candidate(&json!({"flag":"../"}), "A", &provider).is_err());
        assert!(candidate(&json!({"imageSource":"http://127.0.0.1"}), "A", &provider).is_err());
        Ok(())
    }
}
