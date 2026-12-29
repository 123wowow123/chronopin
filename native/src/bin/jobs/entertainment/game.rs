use super::*;
use regex::Regex;
use std::collections::BTreeMap;
fn platform(s: &str) -> Option<&'static str> {
    let key = norm(s);
    [
        "switch2",
        "switch",
        "steamdeck",
        "playstation5",
        "playstation4",
        "playstation3",
        "xboxseries",
        "xboxone",
        "xbox360",
        "macos",
        "osx",
        "linux",
        "windows",
        "ps5",
        "ps4",
        "ps3",
    ]
    .into_iter()
    .zip([
        "switch2",
        "switch",
        "steam-deck",
        "ps5",
        "ps4",
        "ps3",
        "xbox-series",
        "xbox-one",
        "xbox-360",
        "macos",
        "macos",
        "linux",
        "windows",
        "ps5",
        "ps4",
        "ps3",
    ])
    .find_map(|(pat, v)| key.contains(pat).then_some(v))
}
fn esrb(raw: &str) -> Option<&'static str> {
    let name = norm(raw);
    let key = name.trim_start_matches("esrb");
    Some(match key {
        "ao" | "adultsonly" | "adultsonly18" | "aoadultsonly" => "Adults Only 18+",
        "m" | "mature" | "mature17" | "mmature" => "Mature 17+",
        "t" | "teen" | "tteen" => "Teen",
        "e10" | "everyone10" => "Everyone 10+",
        "e" | "everyone" | "eeveryone" => "Everyone",
        "ec" | "earlychildhood" => "Early Childhood",
        _ => return None,
    })
}
fn field<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k]["value"]
        .as_str()
        .or_else(|| v[k].as_str())
        .unwrap_or("")
}
fn entity<'a>(v: &'a Value, k: &str) -> &'a str {
    field(v, k).rsplit('/').next().unwrap_or("")
}
fn rows(v: &Value) -> &[Value] {
    v["results"]["bindings"]
        .as_array()
        .or_else(|| v.as_array())
        .map(Vec::as_slice)
        .unwrap_or_default()
}
fn select<'a>(
    v: &'a Value,
    title: &str,
    app: Option<i32>,
    year: Option<i32>,
) -> Option<(String, Vec<&'a Value>)> {
    let mut choices = BTreeMap::<String, Vec<&Value>>::new();
    let key = steam::clean(title);
    for r in rows(v) {
        let id = entity(r, "item");
        if !id
            .strip_prefix('Q')
            .is_some_and(|s| s.parse::<u64>().is_ok())
            || entity(r, "type") != "Q7889"
        {
            continue;
        }
        if let Some(n) = app {
            if field(r, "app").parse::<i32>().ok() != Some(n) {
                continue;
            }
        } else if key.is_empty() || steam::clean(field(r, "itemLabel")) != key {
            continue;
        }
        choices.entry(id.to_owned()).or_default().push(r)
    }
    choices.retain(|_, rows| {
        let first = rows
            .iter()
            .filter_map(|r| field(r, "year").parse::<i32>().ok())
            .min();
        if let (Some(y), Some(pin)) = (first, year) {
            y <= pin.saturating_add(1)
        } else {
            true
        }
    });
    if choices.len() > 1
        && let Some(y) = year
    {
        let exact = choices
            .iter()
            .filter(|(_, rs)| {
                rs.iter()
                    .filter_map(|r| field(r, "year").parse::<i32>().ok())
                    .min()
                    == Some(y)
            })
            .map(|(id, _)| id.clone())
            .collect::<Vec<_>>();
        if let [id] = exact.as_slice() {
            choices.retain(|k, _| k == id)
        }
    }
    if choices.len() != 1 {
        return None;
    }
    choices.into_iter().next()
}
fn sparql(title: &str, app: Option<i32>) -> String {
    let pick = if let Some(id) = app {
        format!(r#"?item wdt:P1733 ?app . FILTER(?app = "{id}")"#)
    } else {
        format!(
            r#"SERVICE wikibase:mwapi {{ bd:serviceParam wikibase:endpoint "www.wikidata.org"; wikibase:api "EntitySearch"; mwapi:search {}; mwapi:language "en"; wikibase:limit 10 . ?item wikibase:apiOutputItem mwapi:item . }}"#,
            json!(title)
        )
    };
    format!(
        r#"SELECT ?item ?itemLabel ?type ?app ?year ?plLabel ?esrbLabel ?pegiLabel ?score ?by ?rank ?date ?methodLabel ?mc ?oc WHERE {{
 {pick}
 ?item wdt:P31 ?type. FILTER(?type=wd:Q7889)
 OPTIONAL {{ ?item wdt:P577 ?published . BIND(YEAR(?published) AS ?year) }}
 OPTIONAL {{ ?item wdt:P400 ?pl }} OPTIONAL {{ ?item wdt:P852 ?esrb }} OPTIONAL {{ ?item wdt:P908 ?pegi }}
 OPTIONAL {{ ?item wdt:P1712 ?mc }} OPTIONAL {{ ?item wdt:P2864 ?oc }}
 OPTIONAL {{ ?item p:P444 ?st . ?st ps:P444 ?score ; pq:P447 ?by ; wikibase:rank ?rank .
 FILTER(?rank != wikibase:DeprecatedRank && ?by IN (wd:Q150248,wd:Q21039459))
 OPTIONAL {{ ?st pq:P459 ?method }} OPTIONAL {{ ?st pq:P585 ?date }} }}
 SERVICE wikibase:label {{ bd:serviceParam wikibase:language "en,mul". }}
 }} LIMIT 2500"#
    )
}
async fn fetch(cache: &mut Value, key: String, url: Url, html: bool, pause: u64) -> Option<Value> {
    if let Some(v) = cache.get(&key) {
        return Some(v.clone());
    }
    if cfg!(test) || env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
        return None;
    }
    tokio::time::sleep(Duration::from_millis(pause)).await;
    let (_, bytes) = remote::bounded(url, 4 * 1024 * 1024).await.ok()?;
    let v = if html {
        json!(open_score(&String::from_utf8_lossy(&bytes))?)
    } else {
        serde_json::from_slice(&bytes).ok()?
    };
    cache[key] = v.clone();
    Some(v)
}
fn open_score(html: &str) -> Option<f64> {
    let clean = html.replace("&q;", "\"").replace("&quot;", "\"");
    let score = Regex::new(r#""topCriticScore"\s*:\s*([0-9]+(?:\.[0-9]+)?)\s*,\s*"percentile""#)
        .ok()?
        .captures(&clean)?[1]
        .parse::<f64>()
        .ok()?;
    (score > 0. && score <= 100.).then_some(score.round())
}
fn score(s: &str) -> Option<f64> {
    let (v, max) = if let Some(percent) = s.strip_suffix('%') {
        (percent, 100.)
    } else {
        let (value, max) = s.split_once('/')?;
        (value, max.trim().parse::<f64>().ok()?)
    };
    let scaled = v.trim().parse::<f64>().ok()? * 100. / max;
    (max > 0. && scaled > 0. && scaled <= 100.).then_some(scaled)
}
fn rating(source: &str, n: f64, url: &str) -> Value {
    json!({"source":source,"score":n,"scoreMax":100,"url":url})
}
fn reviews(v: &Value) -> Option<f64> {
    let data = if v["query_summary"].is_object() {
        &v["query_summary"]
    } else {
        v
    };
    let pos = data["total_positive"].as_u64()?;
    let total = pos.checked_add(data["total_negative"].as_u64()?)?;
    (total >= 50).then_some((pos as f64 * 100. / total as f64).round())
}
fn independent(list: &[&Value], name: &str, site: &str, fallback: &str) -> Option<Value> {
    let (row, value) = list
        .iter()
        .copied()
        .filter(|r| entity(r, "by") == site && !field(r, "rank").ends_with("DeprecatedRank"))
        .filter_map(|r| Some((r, score(field(r, "score"))?)))
        .max_by_key(|(r, _)| {
            (
                field(r, "methodLabel").eq_ignore_ascii_case("Metascore"),
                field(r, "rank").ends_with("PreferredRank"),
                field(r, "date").to_owned(),
            )
        })?;
    let mc = field(row, "mc");
    let oc = field(row, "oc");
    let url = if name == "Metacritic"
        && mc.starts_with("game/")
        && mc
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_/".contains(&b))
    {
        format!("https://www.metacritic.com/{mc}/")
    } else if name == "OpenCritic" && oc.parse::<u32>().is_ok() {
        format!("https://opencritic.com/game/{oc}")
    } else {
        fallback.to_owned()
    };
    Some(rating(name, value, &url))
}
pub(super) async fn build(
    cache: &mut Value,
    title: &str,
    product: Option<&str>,
    year: Option<i32>,
    id: Option<i32>,
    pause: u64,
) -> Result<Option<Value>> {
    let d = id
        .and_then(|n| cache.get(n.to_string()))
        .cloned()
        .unwrap_or(Value::Null);
    let mut platforms = vec![];
    let mut ratings = vec![];
    let mut source = String::new();
    let mut url = String::new();
    let mut board = "ESRB";
    let mut maturity = d["maturityRating"].as_str().and_then(esrb);
    let descriptors = d["descriptors"].as_array().cloned().unwrap_or_default();
    if let Some(app) = id {
        source = "steam".to_string();
        url = format!("https://store.steampowered.com/app/{app}/");
        for raw in d["platforms"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            if let Some(k) = platform(raw)
                && !platforms.contains(&k)
            {
                platforms.push(k)
            }
        }
        let meta = &d["metacritic"];
        if let Some(n) = meta["score"].as_f64().filter(|n| *n > 0. && *n <= 100.) {
            let link = meta["url"]
                .as_str()
                .and_then(|s| s.split('?').next())
                .filter(|s| s.starts_with("https://www.metacritic.com/game/"))
                .unwrap_or(&url);
            ratings.push(rating("Metacritic", n, link))
        }
        let endpoint = Url::parse(&format!(
            "https://store.steampowered.com/appreviews/{app}?json=1&language=all&purchase_type=all&num_per_page=0"
        ))?;
        if let Some(v) = fetch(cache, format!("reviews:{app}"), endpoint, false, pause).await
            && let Some(n) = reviews(&v)
        {
            ratings.push(rating("Steam", n, &url))
        }
    }
    let mut candidates = vec![];
    if let Some(app) = id {
        candidates.push((Some(app), title.to_string()))
    }
    let mut seen = BTreeSet::new();
    for name in [d["name"].as_str(), product, Some(title)]
        .into_iter()
        .flatten()
    {
        if name.trim().is_empty() || !seen.insert(steam::clean(name)) {
            continue;
        }
        candidates.push((None, name.to_owned()));
    }
    for (app, name) in candidates {
        let query = sparql(&name, app);
        let endpoint = Url::parse_with_params(
            "https://query.wikidata.org/sparql",
            &[("format", "json"), ("query", query.as_str())],
        )?;
        let key = app
            .map(|n| format!("game:app:{n}"))
            .unwrap_or_else(|| format!("game:{name}"));
        let Some(data) = fetch(cache, key, endpoint, false, pause).await else {
            continue;
        };
        let Some((item, records)) = select(&data, &name, app, year) else {
            continue;
        };
        let wiki = format!("https://www.wikidata.org/wiki/{item}");
        if id.is_none() {
            source = "wikidata".to_string();
            url = wiki.clone()
        }
        for row in &records {
            if let Some(p) = platform(field(row, "plLabel"))
                && !platforms.contains(&p)
            {
                platforms.push(p)
            }
        }
        if maturity.is_none() {
            maturity = records.iter().find_map(|r| esrb(field(r, "esrbLabel")))
        }
        if maturity.is_none()
            && let Some(age) = records.iter().find_map(|r| {
                field(r, "pegiLabel")
                    .split(|c: char| !c.is_ascii_digit())
                    .find(|s| matches!(*s, "3" | "7" | "12" | "16" | "18"))
            })
        {
            board = "PEGI";
            maturity = Some(match age {
                "3" => "3",
                "7" => "7",
                "12" => "12",
                "16" => "16",
                _ => "18",
            });
        }
        if ratings.iter().all(|v| v["source"] != "Metacritic")
            && let Some(r) = independent(&records, "Metacritic", "Q150248", &wiki)
        {
            ratings.push(r)
        }
        let mut open = independent(&records, "OpenCritic", "Q21039459", &wiki);
        if let Some(oc) = records
            .iter()
            .find_map(|r| field(r, "oc").parse::<u32>().ok())
        {
            let link = format!("https://opencritic.com/game/{oc}");
            if let Some(page) = fetch(
                cache,
                format!("opencritic:{oc}"),
                Url::parse(&link)?,
                true,
                pause,
            )
            .await
                && let Some(n) = page
                    .as_f64()
                    .or_else(|| open_score(page.as_str()?))
                    .filter(|n| *n > 0. && *n <= 100.)
            {
                open = Some(rating("OpenCritic", n.round(), &link))
            }
        }
        ratings.extend(open);
        break;
    }
    let facts = maturity.is_some() || !platforms.is_empty();
    if !facts && ratings.is_empty() {
        return Ok(None);
    }
    let mut body = if facts {
        json!({"source":source,"sourceUrl":url,"maturityBoard":maturity.map(|_|board),"maturityRating":maturity,"platforms":platforms,"descriptors":descriptors})
    } else {
        json!({})
    };
    body["ratings"] = json!(ratings);
    Ok(Some(body))
}
pub(super) async fn store(db: &Client, pin: i32, v: &Value) -> Result<()> {
    db.execute(r#"WITH live AS (SELECT id FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL FOR UPDATE),
 facts AS (INSERT INTO "PinGameInfo" ("pinId","maturityBoard","maturityRating",descriptors,platforms,source,"sourceUrl")
 SELECT id,$2::jsonb->>'maturityBoard',$2::jsonb->>'maturityRating',$2::jsonb->'descriptors',$2::jsonb->'platforms',$2::jsonb->>'source',$2::jsonb->>'sourceUrl' FROM live WHERE $2::jsonb->>'source' IN ('steam','wikidata')
 ON CONFLICT ("pinId") DO UPDATE SET "maturityBoard"=excluded."maturityBoard","maturityRating"=excluded."maturityRating",descriptors=excluded.descriptors,platforms=excluded.platforms,source=excluded.source,"sourceUrl"=excluded."sourceUrl","checkedAt"=now()
 WHERE "PinGameInfo".source='wikidata' OR ("PinGameInfo".source='steam' AND excluded.source='steam'))
 INSERT INTO "PinRating" ("pinId",source,score,"scoreMax",url)
 SELECT id,r.source,r.score,r."scoreMax",r.url FROM live CROSS JOIN jsonb_to_recordset($2::jsonb->'ratings') AS r(source text,score float8,"scoreMax" float8,url text)
 ON CONFLICT ("pinId",source) DO UPDATE SET score=excluded.score,"scoreMax"=excluded."scoreMax",url=excluded.url"#,&[&pin,v]).await?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn console_and_scores() {
        let mut cache = json!({"game:Example":[{"item":"Q12","type":"Q7889","itemLabel":"Example","year":"2026","esrbLabel":"ESRB Mature 17+","plLabel":"Nintendo Switch 2","by":"Q150248","score":"86/100","oc":"11"},{"item":"Q13","type":"Q7889","itemLabel":"Example","year":"2031"}],"opencritic:11":"&q;topCriticScore&q;:88.8,&q;percentile&q;"});
        let data = build(&mut cache, "Example", None, Some(2026), None, 0)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(data["platforms"], json!(["switch2"]));
        assert_eq!(data["maturityRating"], "Mature 17+");
        assert_eq!(data["ratings"][1]["score"], 89.);
        let bad = json!([{"item":"Q12","type":"Q7889","itemLabel":"Example"},{"item":"Q13","type":"Q7889","itemLabel":"Example"}]);
        assert!(select(&bad, "Example", None, None).is_none());
        assert!(select(&bad, "Example II", None, None).is_none());
        assert!(select(&bad, "Example", Some(12), None).is_none());
    }
    #[test]
    fn review_threshold_and_bounds() {
        assert_eq!(
            reviews(&json!({"total_positive":44,"total_negative":5})),
            None
        );
        assert_eq!(
            reviews(&json!({"total_positive":44,"total_negative":6})),
            Some(88.)
        );
        assert_eq!(open_score(r#"{"topCriticScore":59,"other":0}"#), None);
        assert!(score("220%").is_none());
    }
}
