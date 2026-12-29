use super::*;
pub(super) fn year(data: &Value) -> Option<i32> {
    data["release_date"]["date"]
        .as_str()?
        .split(|c: char| !c.is_ascii_digit())
        .find_map(|s| s.parse::<i32>().ok().filter(|n| (1900..2100).contains(n)))
}
pub(super) fn clean(s: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    norm(&s.replace(['™', '®', '©'], "").nfkd().collect::<String>())
}
fn titles(title: &str, product: Option<&str>) -> Vec<String> {
    let mut out = vec![];
    let mut seen = BTreeSet::new();
    let mut add = |s: &str, short: bool| {
        let name = s.trim_matches(|c: char| c.is_whitespace() || "“”\"‘’,!?".contains(c));
        let key = clean(name);
        if !key.is_empty()
            && (short || name.contains(' ') || name.chars().count() >= 6)
            && seen.insert(key)
        {
            out.push(name.to_owned())
        }
    };
    if let Some(p) = product {
        add(p, true)
    }
    for (l, r) in [('“', '”'), ('"', '"'), ('‘', '’')] {
        if let Some((_, after)) = title.split_once(l)
            && let Some((s, _)) = after.split_once(r)
        {
            add(s, true)
        }
    }
    add(title, true);
    let parts = title.split_whitespace().collect::<Vec<_>>();
    for n in (1..=parts.len().min(4)).rev() {
        if !parts[n - 1].ends_with([':', '–', '—', '-'])
            && !parts.get(n).is_some_and(|s| matches!(*s, "–" | "—" | "-"))
        {
            add(&parts[..n].join(" "), false)
        }
    }
    out
}
pub(super) fn fits(data: &Value, year: Option<i32>) -> bool {
    data["releaseYear"]
        .as_i64()
        .zip(year)
        .is_none_or(|(a, b)| a.abs_diff(b.into()) <= 1)
}
async fn candidates(cache: &mut Value, title: &str, pause: u64) -> Result<Value> {
    let key = format!("search:{title}");
    if let Some(v) = cache.get(&key) {
        return Ok(v.clone());
    }
    if env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
        return Ok(json!([]));
    }
    tokio::time::sleep(Duration::from_millis(pause)).await;
    let url = Url::parse_with_params(
        "https://store.steampowered.com/api/storesearch/",
        &[("term", title), ("cc", "us"), ("l", "en")],
    )?;
    let (_, bytes) = remote::bounded(url, 2 * 1024 * 1024)
        .await
        .map_err(|_| "Steam search unavailable")?;
    let mut body: Value = serde_json::from_slice(&bytes)?;
    let items = body["items"].take();
    cache[key] = items.clone();
    Ok(items)
}
pub(super) async fn search(
    cache: &mut Value,
    title: &str,
    product: Option<&str>,
    year: Option<i32>,
    pause: u64,
) -> Result<Option<i32>> {
    let mut seen = BTreeSet::new();
    for query in titles(title, product).into_iter().take(7) {
        let items = candidates(cache, &query, pause).await?;
        let mut ids = vec![];
        for item in items.as_array().into_iter().flatten().take(32) {
            if item["type"] != "app"
                || item["name"]
                    .as_str()
                    .is_none_or(|s| clean(s) != clean(&query))
            {
                continue;
            }
            let Some(id) = item["id"]
                .as_i64()
                .and_then(|n| i32::try_from(n).ok())
                .filter(|n| *n > 0)
            else {
                continue;
            };
            if !seen.insert(id) {
                continue;
            }
            if seen.len() > 8 {
                return Err("Too many Steam candidates".into());
            }
            let data = lookup(cache, id).await?;
            if data["type"] == "game"
                && data["name"]
                    .as_str()
                    .is_some_and(|s| clean(s) == clean(&query))
                && fits(&data, year)
            {
                ids.push(id)
            }
        }
        match ids.as_slice() {
            [id] => return Ok(Some(*id)),
            [] => {}
            _ => return Err("Ambiguous Steam titles".into()),
        }
    }
    Ok(None)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn verify_store_against_details() {
        let mut cache = json!({"search:Game":[{"id":1,"name":"Game","type":"app"},{"id":2,"name":"Game","type":"app"},{"id":3,"name":"Game","type":"app"}],"1":{"name":"Game","type":"dlc"},"2":{"name":"Game","type":"game","releaseYear":2010},"3":{"name":"Game™","type":"game","releaseYear":2027}});
        assert_eq!(
            search(&mut cache, "Game", None, Some(2026), 0)
                .await
                .unwrap(),
            Some(3)
        );
        cache["2"]["releaseYear"] = json!(2026);
        assert!(
            search(&mut cache, "Game", None, Some(2026), 0)
                .await
                .is_err()
        );
    }
    #[test]
    fn avoid_subtitle_truncation() {
        assert!(!titles("Kingdom Come: Deliverance", None).contains(&"Kingdom Come".to_string()));
        assert!(titles("Guildrun releases today", None).contains(&"Guildrun".to_string()));
        assert_eq!(
            year(&json!({"release_date":{"date":"Dec 20, 2025"}})),
            Some(2025)
        );
    }
}
