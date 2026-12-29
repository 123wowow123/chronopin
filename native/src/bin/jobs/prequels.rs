use super::*;
use std::{collections::BTreeSet, time::Duration};

const QUERY: &str = r#"query($ids:[Int],$page:Int){Page(page:$page,perPage:50){media(idMal_in:$ids,type:ANIME){idMal relations{edges{relationType node{idMal type}}}}}}"#;
const PINS: &str = r#"SELECT * FROM(
SELECT id,"parentId",(extract(epoch FROM "utcStartDateTime")*1000)::bigint,
coalesce(substring("sourceUrl" FROM 'myanimelist\.net/anime/(\d+)'),
(SELECT substring("url" FROM 'myanimelist\.net/anime/(\d+)') FROM "PinRating"
 WHERE "pinId"="Pin".id AND source='MyAnimeList' LIMIT 1))::int AS mal
FROM "Pin" WHERE "utcDeletedDateTime" IS NULL
) w WHERE mal IS NOT NULL ORDER BY 3,id"#;
type Cache = BTreeMap<i32, BTreeSet<i32>>;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Pin {
    id: i32,
    parent: Option<i32>,
    date: i64,
    mal: i32,
}
fn parse_pins(rows: Vec<tokio_postgres::Row>) -> Vec<Pin> {
    rows.into_iter()
        .map(|r| Pin {
            id: r.get(0),
            parent: r.get(1),
            date: r.get(2),
            mal: r.get(3),
        })
        .collect()
}
fn mal(v: &Value) -> Option<i32> {
    v["idMal"]
        .as_i64()
        .and_then(|n| n.try_into().ok())
        .filter(|&n| n > 0)
}
fn relations(v: &Value) -> Result<Cache> {
    let mut cache = Cache::new();
    for entry in v
        .pointer("/data/Page/media")
        .or_else(|| v.as_array().map(|_| v))
        .and_then(Value::as_array)
        .ok_or("Missing AniList media")?
    {
        let Some(id) = mal(entry) else { continue };
        cache.insert(
            id,
            entry["relations"]["edges"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|e| e["relationType"] == "PREQUEL" && e["node"]["type"] == "ANIME")
                .filter_map(|e| mal(&e["node"]))
                .collect(),
        );
    }
    Ok(cache)
}
async fn fetch(ids: BTreeSet<i32>) -> Result<Cache> {
    let mut cache = Cache::new();
    let mut todo = ids;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent("ChronopinBot/1.0 (+https://www.chronopin.com)")
        .build()?;
    for _ in 0..12 {
        if todo.is_empty() {
            break;
        }
        let list = todo.into_iter().collect::<Vec<_>>();
        let mut seen = BTreeSet::new();
        for batch in list.chunks(50) {
            if env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
                return Err("Supply --file with AniList records in offline mode".into());
            }
            for attempt in 0..=5 {
                let response = client
                    .post("https://graphql.anilist.co")
                    .json(&json!({"query":QUERY,"variables":{"ids":batch,"page":1}}))
                    .send()
                    .await?;
                if response.status() == 429 && attempt < 5 {
                    let secs = response
                        .headers()
                        .get("Retry-After")
                        .and_then(|h| h.to_str().ok())
                        .and_then(|s| s.parse::<u64>().ok())
                        .unwrap_or(60)
                        .clamp(1, 300);
                    tokio::time::sleep(Duration::from_secs(secs + 1)).await;
                    continue;
                }
                let records = relations(&response.error_for_status()?.json::<Value>().await?)?;
                for id in batch {
                    let prior = records.get(id).cloned().unwrap_or_default();
                    seen.extend(prior.iter().copied());
                    cache.insert(*id, prior);
                }
                break;
            }
        }
        todo = seen
            .into_iter()
            .filter(|k| !cache.contains_key(k))
            .collect();
    }
    Ok(cache)
}
fn distances(cache: &Cache, id: i32) -> BTreeMap<i32, u8> {
    let mut levels = BTreeMap::from([(id, 0)]);
    let mut todo = vec![id];
    for depth in 1..=12 {
        if todo.is_empty() {
            break;
        }
        let mut next = vec![];
        for key in todo {
            for &from in cache.get(&key).into_iter().flatten() {
                if let std::collections::btree_map::Entry::Vacant(e) = levels.entry(from) {
                    e.insert(depth);
                    next.push(from)
                }
            }
        }
        todo = next;
    }
    levels
}
fn choose(pin: Pin, pins: &[Pin], cache: &Cache, skip: &BTreeSet<i32>) -> Option<i32> {
    let levels = distances(cache, pin.mal);
    if let Some(parent) = pin.parent
        && !pins
            .iter()
            .any(|p| p.id == parent && levels.contains_key(&p.mal))
    {
        return None;
    }
    let best = pins
        .iter()
        .filter_map(|p| {
            let level = *levels.get(&p.mal)?;
            if p.id == pin.id
                || skip.contains(&p.id)
                || p.date > pin.date
                || (level == 0 && p.date == pin.date)
            {
                return None;
            }
            Some((std::cmp::Reverse(level), p.date, p.id))
        })
        .max()?
        .2;
    (pin.parent != Some(best)).then_some(best)
}
pub(super) async fn run(db: &mut Client, args: &[String]) -> Result<()> {
    let opts = parse(args, &["apply"], &["file", "ids"])?;
    let ids = opts
        .get("ids")
        .map(|s| {
            s.split(',')
                .map(|v| v.trim().parse::<i32>())
                .collect::<std::result::Result<BTreeSet<_>, _>>()
        })
        .transpose()?
        .unwrap_or_default();
    let select = |p: &&Pin| ids.is_empty() || ids.contains(&p.id);
    let pins = parse_pins(db.query(PINS, &[]).await?);
    let cache = if let Some(file) = opts.get("file") {
        relations(&serde_json::from_reader(fs::File::open(file)?)?)?
    } else {
        fetch(pins.iter().filter(select).map(|p| p.mal).collect()).await?
    };
    let tx = db
        .build_transaction()
        .isolation_level(tokio_postgres::IsolationLevel::Serializable)
        .start()
        .await?;
    if parse_pins(tx.query(PINS, &[]).await?) != pins {
        return Err("Anime pins changed during lookup, retry".into());
    }
    let query=tx.prepare(r#"WITH RECURSIVE replies(id) AS (
 SELECT id FROM "Pin" WHERE "parentId"=$1 UNION SELECT p.id FROM "Pin" p JOIN replies r ON p."parentId"=r.id)
 SELECT id FROM replies"#).await?;
    let apply = opts.contains_key("apply");
    let mut n = 0;
    for &p in pins.iter().filter(select) {
        let replies = tx
            .query(&query, &[&p.id])
            .await?
            .iter()
            .map(|r| r.get(0))
            .collect();
        if let Some(id) = choose(p, &pins, &cache, &replies) {
            println!("{} -> {id}", p.id);
            n += 1;
            if apply {
                tx.execute(
                    r#"UPDATE "Pin" SET "parentId"=$2 WHERE id=$1"#,
                    &[&p.id, &id],
                )
                .await?;
            }
        }
    }
    tx.commit().await?;
    println!(
        "{} {n} pins",
        if apply { "Threaded" } else { "Would thread" }
    );
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn same_show_and_cycles() {
        let cache=relations(&json!([{"idMal":3,"relations":{"edges":[{"relationType":"PREQUEL","node":{"type":"ANIME","idMal":2}},{"relationType":"PREQUEL","node":{"type":"MANGA","idMal":4}}]}},{"idMal":2,"relations":{"edges":[{"relationType":"PREQUEL","node":{"type":"ANIME","idMal":1}}]}}])).unwrap();
        let pins = [1, 2, 3, 4].map(|id| Pin {
            id,
            parent: None,
            mal: id,
            date: id as i64,
        });
        let pin = Pin {
            id: 5,
            parent: Some(1),
            mal: 3,
            date: 4,
        };
        assert_eq!(choose(pin, &pins, &cache, &BTreeSet::new()), Some(3));
        assert_eq!(choose(pin, &pins, &cache, &BTreeSet::from([3])), Some(2));
        assert_eq!(
            choose(
                Pin {
                    parent: Some(4),
                    ..pin
                },
                &pins,
                &cache,
                &BTreeSet::new()
            ),
            None
        );
        assert_eq!(choose(pins[2], &pins, &cache, &BTreeSet::new()), Some(2))
    }
}
