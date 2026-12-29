use super::*;
use crate::remote_admin::Admin;
use std::sync::LazyLock;
fn plain(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}
fn article(title: &str, company: &str, product: &str) -> bool {
    static SUFFIX: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:[\s,]+(?:inc|incorporated|ltd|limited|llc|plc|corp|corporation|company|co|group|holdings|ag|sa|se|nv|gmbh|kk)\.?)+$").unwrap()
    });
    let title = plain(
        title
            .strip_suffix(')')
            .and_then(|s| s.rsplit_once('('))
            .map_or(title, |p| p.0),
    );
    let name = plain(product);
    let maker = plain(&SUFFIX.replace(company.trim(), ""));
    !name.is_empty()
        && (title == name
            || !maker.is_empty()
                && title.contains(&name)
                && title.replacen(&name, "", 1).contains(&maker))
}
fn link(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| {
        s.len() <= 4000
            && Url::parse(s).is_ok_and(|u| {
                matches!(u.scheme(), "https" | "http")
                    && u.domain().is_some()
                    && u.username().is_empty()
                    && u.password().is_none()
            })
    })
}
fn wiki_hit(data: &Value, company: &str, product: &str) -> Option<Value> {
    for page in data["query"]["pages"].as_array()? {
        if page.get("missing").is_some() || page["pageprops"].get("disambiguation").is_some() {
            continue;
        }
        if let (Some(title), Some(pic)) =
            (page["title"].as_str(), link(&page["thumbnail"]["source"]))
            && article(title, company, product)
        {
            let page = format!(
                "https://en.wikipedia.org/wiki/{}",
                percent_encoding::utf8_percent_encode(
                    &title.replace(' ', "_"),
                    percent_encoding::NON_ALPHANUMERIC
                )
            );
            return Some(json!({"pictureUrl":pic,"source":"wikipedia","pageUrl":page}));
        }
    }
    None
}
fn google_hit(data: &Value) -> Option<Value> {
    for item in data["items"].as_array()? {
        let i = &item["image"];
        if let (Some(w), Some(h), Some(url)) = (
            i["width"].as_f64(),
            i["height"].as_f64(),
            link(&i["thumbnailLink"]),
        ) && w.min(h) >= 150.
            && w.max(h) <= 2.5 * w.min(h)
        {
            return Some(
                json!({"pictureUrl":url,"source":"google","pageUrl":link(&i["contextLink"])}),
            );
        }
    }
    None
}
async fn lookup(http: &reqwest::Client, company: &str, product: &str) -> Result<Option<Value>> {
    let query = format!("{company} {product}");
    for words in [query.as_str(), product] {
        let data = get(
            http,
            WIKI,
            &[("list", "search"), ("srlimit", "8"), ("srsearch", words)],
        )
        .await?;
        let titles = data["query"]["search"]
            .as_array()
            .ok_or("Invalid Wikipedia search")?
            .iter()
            .filter_map(|v| v["title"].as_str())
            .filter(|s| article(s, company, product))
            .collect::<Vec<_>>();
        if titles.is_empty() {
            continue;
        }
        let pages = get(
            http,
            WIKI,
            &[
                ("prop", "pageimages|pageprops"),
                ("piprop", "thumbnail"),
                ("pithumbsize", "330"),
                ("ppprop", "disambiguation"),
                ("redirects", "1"),
                ("titles", &titles.join("|")),
            ],
        )
        .await?;
        if let Some(hit) = wiki_hit(&pages, company, product) {
            return Ok(Some(hit));
        }
    }
    if let (Ok(key), Ok(engine)) = (
        env::var("GOOGLE_SEARCH_API_KEY"),
        env::var("GOOGLE_SEARCH_ENGINE_ID"),
    ) && !key.is_empty()
        && !engine.is_empty()
    {
        let data = get(
            http,
            "https://www.googleapis.com/customsearch/v1",
            &[
                ("key", &key),
                ("cx", &engine),
                ("q", &query),
                ("searchType", "image"),
                ("num", "10"),
                ("safe", "active"),
                ("imgType", "photo"),
            ],
        )
        .await
        .map_err(|_| "Google image lookup failed")?;
        return Ok(Some(google_hit(&data).unwrap_or_else(
            || json!({"pictureUrl":null,"source":null,"pageUrl":null}),
        )));
    }
    Ok(None)
}
pub(crate) async fn run(db: &mut Client, args: &[String]) -> Result<()> {
    let f = parse(
        args,
        &["dry-run", "retry", "prod"],
        &[
            "company-id",
            "base",
            "token-file",
            "export",
            "apply",
            "delay",
        ],
    )?;
    let company = f.get("company-id").map(|s| s.parse::<i32>()).transpose()?;
    let retry = f.contains_key("retry");
    let dry = f.contains_key("dry-run");
    let offline = env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1");
    let api = if f.contains_key("prod") {
        Some(Admin::new(
            f.get("base").ok_or("Missing --base")?,
            f.get("token-file").map(fs::read_to_string).transpose()?,
        )?)
    } else {
        None
    };
    let mut found = vec![];
    let mut misses = vec![];
    if let Some(file) = f.get("apply") {
        for mut v in serde_json::from_reader::<_, Vec<Value>>(fs::File::open(file)?)? {
            if link(&v["pictureUrl"]).is_none()
                || !v["pageUrl"].is_null() && link(&v["pageUrl"]).is_none()
            {
                return Err("Invalid picture or attribution URL".into());
            }
            v["source"] = json!("hand");
            found.push(v)
        }
    } else {
        let products = if let Some(api) = &api {
            let mut params = url::form_urlencoded::Serializer::new(String::new());
            if retry {
                params.append_pair("retry", "1");
            }
            if let Some(id) = company {
                params.append_pair("companyId", &id.to_string());
            }
            let path = format!("/api/products/pictures?{}", params.finish());
            serde_json::from_value::<Vec<Value>>(api.call("GET", &path, None).await?)?
        } else {
            db.query(
                &format!(
                    "SELECT row_to_json(t) FROM ({}) t",
                    include_str!("picture_queue.sql")
                ),
                &[&company, &retry],
            )
            .await?
            .iter()
            .map(|r| r.get(0))
            .collect::<Vec<_>>()
        };
        let http = reqwest::Client::builder()
            .user_agent("Chronopin/1.0 (https://www.chronopin.com)")
            .timeout(Duration::from_secs(12))
            .build()?;
        let delay = f
            .get("delay")
            .map(|s| s.parse::<u64>())
            .transpose()?
            .unwrap_or(1)
            .min(60);
        for p in products {
            let maker = p["company"].as_str().ok_or("Missing maker")?;
            let product = p["product"].as_str().ok_or("Missing product")?;
            let hit = if offline {
                None
            } else {
                tokio::time::sleep(Duration::from_secs(delay)).await;
                lookup(&http, maker, product).await?
            };
            if hit.as_ref().is_none_or(|h| h["pictureUrl"].is_null()) {
                misses.push(json!({"companyId":p["companyId"],"company":maker,"product":product,"pictureUrl":null,"pageUrl":null}));
            }
            if let Some(mut item) = hit {
                item["companyId"] = p["companyId"].clone();
                item["product"] = p["product"].clone();
                found.push(item)
            }
        }
    }
    if let Some(out) = f.get("export") {
        serde_json::to_writer_pretty(fs::File::create_new(out)?, &misses)?
    }
    for item in &found {
        if item["companyId"].as_i64().is_none_or(|n| {
            n <= 0 || n > i32::MAX as i64 || company.is_some_and(|id| i64::from(id) != n)
        }) || item["product"]
            .as_str()
            .is_none_or(|s| s.trim().is_empty() || s.chars().count() > 80)
        {
            return Err("Invalid company or product".into());
        }
    }
    if !dry {
        if let Some(api) = api {
            for batch in found.chunks(50) {
                let result = api
                    .call("PUT", "/api/products/pictures", Some(&json!(batch)))
                    .await?;
                if result["refused"].as_array().is_some_and(|a| !a.is_empty()) {
                    return Err("The API refused some pictures".into());
                }
            }
        } else {
            let tx = db.transaction().await?;
            for item in &found {
                tx.execute(r#"INSERT INTO "ProductPicture" ("companyId", product, "pictureUrl", source, "pageUrl","utcCheckedDateTime")
 VALUES ($1,$2::text::citext,$3,$4,$5,now()) ON CONFLICT("companyId",product) DO UPDATE SET "pictureUrl"=excluded."pictureUrl",source=excluded.source,"pageUrl"=excluded."pageUrl","utcCheckedDateTime"=now()"#,&[&(item["companyId"].as_i64().unwrap() as i32),&item["product"].as_str(),&item["pictureUrl"].as_str(),&item["source"].as_str(),&item["pageUrl"].as_str()]).await?;
            }
            tx.commit().await?;
        }
    }
    println!("{} results, {} misses", found.len(), misses.len());
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_product() {
        assert!(article("Example Widget (device)", "Example Inc.", "Widget"));
        assert!(!article("Widget Magazine", "Example", "Widget"));
        assert!(!article("Widget", "Example", ""));
    }
    #[test]
    fn skip_banners() {
        let data = json!({"items":[{"image":{"width":1600,"height":100,"thumbnailLink":"https://example.org/banner"}},{"image":{"width":300,"height":300,"thumbnailLink":"https://example.org/item"}}]});
        assert_eq!(
            google_hit(&data).unwrap()["pictureUrl"],
            "https://example.org/item"
        );
    }
}
