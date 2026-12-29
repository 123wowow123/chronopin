use super::*;
fn provider(raw: &str) -> Option<&'static str> {
    let url = remote::address(raw).ok()?;
    if url.scheme() != "https" {
        return None;
    }
    let host = url.domain()?;
    for (domain, label) in [
        ("netflix.com", "Netflix"),
        ("crunchyroll.com", "Crunchyroll"),
        ("hbomax.com", "HBO Max"),
        ("max.com", "HBO Max"),
        ("disneyplus.com", "Disney+"),
        ("hulu.com", "Hulu"),
        ("primevideo.com", "Prime Video"),
        ("tv.apple.com", "Apple TV"),
        ("peacocktv.com", "Peacock"),
        ("paramountplus.com", "Paramount+"),
        ("hidive.com", "HIDIVE"),
        ("amazon.com", "Prime Video"),
    ] {
        if (host == domain || host.ends_with(&format!(".{domain}")))
            && (domain != "amazon.com" || url.path().starts_with("/gp/video/"))
        {
            return Some(label);
        }
    }
    None
}
pub(super) fn links(rows: &Value) -> Vec<Value> {
    let mut seen = BTreeSet::new();
    rows.as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let raw = r["url"].as_str()?;
            let service = provider(raw)?;
            seen.insert(service)
                .then(|| json!({"label":service,"url":raw}))
        })
        .collect()
}
pub(super) fn project(row: &mut Value, skip: bool, only: bool) {
    let urls = links(&row["streaming"]);
    if only {
        *row = json!({"pinId":row["pinId"]});
    } else if skip && let Some(obj) = row.as_object_mut() {
        obj.remove("video");
    }
    row["streaming"] = json!(urls);
}
pub(super) async fn save(tx: &Transaction<'_>, pin: i32, v: &Value) -> Result<()> {
    let mut have = tx
        .query(r#"SELECT url FROM "Merchant" WHERE "pinId"=$1"#, &[&pin])
        .await?
        .iter()
        .filter_map(|r| provider(r.get(0)))
        .collect::<BTreeSet<_>>();
    for row in links(&v["streaming"]) {
        let url = row["url"].as_str().unwrap();
        let label = provider(url).unwrap();
        if have.insert(label) {
            tx.execute(
                r#"INSERT INTO "Merchant" ("pinId",label,url) VALUES($1,$2,$3)"#,
                &[&pin, &label, &url],
            )
            .await?;
        }
    }
    if let Some(name) = v["adaptedFrom"]
        .as_str()
        .map(str::trim)
        .filter(|t| !t.is_empty() && t.chars().count() <= 80)
    {
        tx.execute(r#"INSERT INTO "PinTag" ("pinId",name,kind,source) VALUES($1,$2::text,'topic','user') ON CONFLICT ("pinId",name) DO NOTHING"#,&[&pin,&name]).await?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known_services_only() {
        let mut row = json!({"pinId":11,"ratings":[{}],"video":{},"episodes":{},"streaming":[{"url":"https://hulu.com/show"},{"url":"https://www.hulu.com/duplicate"},{"url":"https://nothulu.com/no"},{"url":"https://amazon.com/shop/test"},{"url":"https://amazon.com/gp/video/one"}]});
        project(&mut row, true, false);
        assert!(row.get("video").is_none() && row.get("ratings").is_some());
        project(&mut row, false, true);
        assert_eq!(
            row,
            json!({"pinId":11,"streaming":[{"label":"Hulu","url":"https://hulu.com/show"},{"label":"Prime Video","url":"https://amazon.com/gp/video/one"}]})
        );
    }
}
