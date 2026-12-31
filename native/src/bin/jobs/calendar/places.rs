use super::*;
#[path = "busy.rs"]
mod busy;
use scraper::{Html, Selector};
pub(super) const RESOLVE: &str = r#"SELECT p.id,p.title::text,p.address::text,ST_Y(p.location::geometry),ST_X(p.location::geometry),c.name::text
 FROM "Pin" p LEFT JOIN "Company" c ON c.id=p."companyId" LEFT JOIN "PinPlace" pp ON pp."pinId"=p.id
 WHERE p."utcDeletedDateTime" IS NULL AND p.location IS NOT NULL AND pp."resolvedBy" IS DISTINCT FROM 'hand'
 AND (($1::int[] IS NOT NULL AND p.id=ANY($1)) OR ($1::int[] IS NULL AND EXISTS(SELECT FROM "PinTag" t WHERE t."pinId"=p.id AND t.kind='category' AND t.name=$2::text::citext))) ORDER BY p.id LIMIT $3"#;
pub(super) const REFRESH: &str = r#"SELECT p.id,p.title::text,pp."googlePlaceId"::text,pp."googleRating"::float8
 FROM "PinPlace" pp JOIN "Pin" p ON p.id=pp."pinId" WHERE p."utcDeletedDateTime" IS NULL AND pp."googlePlaceId" IS NOT NULL
 AND (($1::int[] IS NOT NULL AND p.id=ANY($1)) OR ($1::int[] IS NULL AND (pp."checkedAt" IS NULL OR pp."checkedAt"<now()-make_interval(hours=>$2))))
 ORDER BY pp."checkedAt" NULLS FIRST,p.id LIMIT $3"#;
pub(super) const ATTACH: &str = r#"INSERT INTO "PinPlace" AS p ("pinId","googlePlaceId","yelpBusinessId","resolvedBy") VALUES($1,$2,$3,'auto')
 ON CONFLICT ("pinId") DO UPDATE SET
 "googlePlaceId"=coalesce(excluded."googlePlaceId",p."googlePlaceId"),
 "yelpBusinessId"=coalesce(excluded."yelpBusinessId",p."yelpBusinessId"),
 "googleRating"=CASE WHEN coalesce(excluded."googlePlaceId",p."googlePlaceId") IS NOT DISTINCT FROM p."googlePlaceId" THEN p."googleRating" END,
 "googleRatingCount"=CASE WHEN coalesce(excluded."googlePlaceId",p."googlePlaceId") IS NOT DISTINCT FROM p."googlePlaceId" THEN p."googleRatingCount" END,
 "googleName"=CASE WHEN coalesce(excluded."googlePlaceId",p."googlePlaceId") IS NOT DISTINCT FROM p."googlePlaceId" THEN p."googleName" END,
 "googleHours"=CASE WHEN coalesce(excluded."googlePlaceId",p."googlePlaceId") IS NOT DISTINCT FROM p."googlePlaceId" THEN p."googleHours" END,
 "checkedAt"=CASE WHEN coalesce(excluded."googlePlaceId",p."googlePlaceId") IS NOT DISTINCT FROM p."googlePlaceId" THEN p."checkedAt" END,
 "utcUpdatedDateTime"=now() WHERE p."resolvedBy"='auto'"#;
pub(super) const UPDATE: &str = r#"UPDATE "PinPlace" SET "googleRating"=$3::float8,"googleHours"=left($4,80),"googleName"=coalesce(left($5,200),"googleName"),"checkedAt"=now()
 WHERE "pinId"=$1 AND "googlePlaceId"=$2"#;
fn name(title: &str, company: &str) -> String {
    static VERB: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\s+(?:reopens|reopened|reopening|opens|opened|opening|closes|closed|closing|launches|launched|debuts|debuted|arrives|arrived|relaunches|unveils|serves|served|begins|returns|takes over|moves|adds|earns|wins|loses|drops|becomes)\b").unwrap()
    });
    let start = VERB.find(title).map(|m| m.start());
    let candidate = title[..start.unwrap_or(title.len())]
        .trim()
        .trim_end_matches([',', ':', '–', '—', '-'])
        .trim();
    let company = company.trim();
    if !company.is_empty()
        && (start.is_none()
            || candidate.is_empty()
            || Regex::new(&format!(r"(?i)\b{}\b", regex::escape(company)))
                .is_ok_and(|re| re.is_match(title)))
    {
        company.to_owned()
    } else {
        candidate.to_owned()
    }
}
fn town(label: &str) -> String {
    let parts = label
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    if parts.len() < 2 {
        return String::new();
    }
    let city = parts[usize::from(parts.len() > 2)];
    let country = parts[parts.len() - 1];
    if city == country {
        city.to_owned()
    } else {
        format!("{city}, {country}")
    }
}
fn handle(s: Option<&str>) -> Option<&str> {
    s.filter(|v| {
        !v.is_empty() && v.len() <= 255 && !v.chars().any(|c| c.is_whitespace() || c.is_control())
    })
}
fn maps_id(data: &str) -> Option<Value> {
    static ID: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#""(ChIJ[A-Za-z0-9_-]{10,})""#).unwrap());
    static ADDRESS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#""((?:[0-9]+|[A-Z][^"\\]{2,40}\s[0-9]+)[^"\\]{0,70},[^"\\]{2,70})""#).unwrap()
    });
    static TITLE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"\[\["([^"\\]{2,120})""#).unwrap());
    let id = ID.captures(data)?.get(1)?;
    let address = ADDRESS
        .captures_iter(&data[id.end()..])
        .filter_map(|v| v.get(1))
        .map(|m| m.as_str())
        .find(|s| s.len() <= 120 && !s.contains(['!', '?', '\'', '’']) && !s.contains(". "));
    Some(
        json!({"placeId":id.as_str(),"name":TITLE.captures(data).map(|v|v[1].to_string()),"address":address}),
    )
}
async fn resolve(
    src: &Sources,
    id: i32,
    query: &str,
    address: &str,
    lat: f64,
    lon: f64,
) -> Result<Value> {
    if let Some(dir) = &src.dir {
        return read(&dir.join(format!("resolve-{id}.json")));
    }
    let mut result = json!({});
    if let Some(key) = env::var("GOOGLE_PLACES_API_KEY")
        .ok()
        .filter(|s| !s.is_empty())
    {
        let response:Value=src.http.post("https://places.googleapis.com/v1/places:searchText").header("X-Goog-Api-Key",key).header("X-Goog-FieldMask","places.id,places.displayName,places.formattedAddress").json(&json!({"textQuery":query,"maxResultCount":1,"locationBias":{"circle":{"center":{"latitude":lat,"longitude":lon},"radius":500}}})).send().await?.error_for_status()?.json().await?;
        let hit = &response["places"][0];
        result["google"] = json!({"placeId":hit["id"],"name":hit["displayName"]["text"],"address":hit["formattedAddress"]});
    } else {
        let mut url = url::Url::parse("https://www.google.com/maps/search/")?;
        url.path_segments_mut()
            .map_err(|_| "Invalid search URL")?
            .pop_if_empty()
            .push(format!("{query} {}", town(address)).trim())
            .push("");
        if let Ok(shell) = src.load("", url.as_str(), 0).await {
            let re = Regex::new(r#"href="(/search\?tbm=map[^"]*)""#)?;
            if let Some(m) = re.captures(&shell) {
                let endpoint = url.join(&html_escape::decode_html_entities(&m[1]))?;
                if endpoint.origin() == url.origin()
                    && let Ok(data) = src.load("", endpoint.as_str(), 0).await
                {
                    result["google"] = maps_id(&data).unwrap_or_default();
                }
            }
        }
    }
    if let Some(key) = env::var("YELP_API_KEY").ok().filter(|s| !s.is_empty()) {
        let response: Value = src
            .http
            .get("https://api.yelp.com/v3/businesses/search")
            .bearer_auth(key)
            .query(&[
                ("term", query.to_string()),
                ("latitude", lat.to_string()),
                ("longitude", lon.to_string()),
                ("radius", "1000".into()),
                ("limit", "1".into()),
            ])
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let hit = &response["businesses"][0];
        result["yelp"] = json!({"businessId":hit["alias"],"name":hit["name"],"address":hit["location"]["display_address"]});
    }
    Ok(result)
}
fn rating(html: &str) -> Option<(f64, Option<String>, Option<String>)> {
    static STARS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^\s*([0-5](?:\.\d)?)\s*stars?\b").unwrap());
    static HOURS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:Open|Closed|Closes|Opens|Temporarily closed|Permanently closed)\b[^\n]{0,40}").unwrap()
    });
    let dom = Html::parse_document(html);
    let panel = dom
        .select(&Selector::parse("[role=main]").unwrap())
        .next()
        .unwrap_or_else(|| dom.root_element());
    let value = panel
        .select(&Selector::parse("[aria-label]").unwrap())
        .filter_map(|n| n.attr("aria-label"))
        .find_map(|s| STARS.captures(s).and_then(|m| m[1].parse::<f64>().ok()))
        .filter(|v| *v <= 5.)?;
    let heading = panel
        .select(&Selector::parse("h1").unwrap())
        .next()
        .map(|h| h.text().collect::<Vec<_>>().join(" ").trim().to_owned())
        .filter(|s| !s.is_empty());
    let content = panel
        .text()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let hours = HOURS.find(&content).map(|m| m.as_str().trim().to_owned());
    Some((value, hours, heading))
}
async fn panel(root: &Path, src: &Sources, id: i32, place: &str) -> Result<String> {
    let mut url = url::Url::parse("https://www.google.com/maps/place/")?;
    url.query_pairs_mut()
        .append_pair("q", &format!("place_id:{place}"))
        .append_pair("hl", "en")
        .append_pair("gl", "us");
    let Some(browser) = env::var_os("CHRONOPIN_CHROME").filter(|_| src.dir.is_none()) else {
        return src.load(&format!("place-{id}.html"), url.as_str(), 0).await;
    };
    if offline() {
        return Err("Network disabled".into());
    }
    let folder = root
        .join(".scrape")
        .canonicalize()?
        .join(format!("places-{}-{id}", std::process::id()));
    fs::create_dir(&folder)?;
    let output = std::process::Command::new(browser)
        .args([
            "--headless",
            // Ephemeral profiles must not request the owner's macOS login keychain.
            #[cfg(target_os = "macos")]
            "--use-mock-keychain",
            "--no-first-run",
            "--disable-background-networking",
            "--disable-extensions",
            "--disable-sync",
            "--virtual-time-budget=6000",
            "--timeout=30000",
            "--dump-dom",
        ])
        .arg(format!("--user-data-dir={}", folder.display()))
        .arg(url.as_str())
        .env("TMPDIR", &folder)
        .output();
    let _ = fs::remove_dir_all(folder);
    let output = output?;
    if !output.status.success() {
        return Err("Could not render public place page".into());
    }
    Ok(String::from_utf8(output.stdout)?)
}
pub(super) async fn run(db: &Client, root: &Path, cmd: &str, args: &[String]) -> Result<()> {
    let f = parse(
        args,
        &["apply", "dry-run"],
        &["ids", "fixtures", "category", "limit", "pause", "hours"],
    )?;
    let apply = f.contains_key("apply");
    if apply && f.contains_key("dry-run") {
        return Err("Choose --apply or --dry-run".into());
    }
    let refresh = cmd == "places:refresh";
    let src = Sources::new(&f)?;
    let ids = f
        .get("ids")
        .map(|s| {
            s.split(',')
                .map(|v| v.trim().parse::<i32>())
                .collect::<std::result::Result<Vec<_>, _>>()
        })
        .transpose()?;
    let hours = f
        .get("hours")
        .map(|s| s.parse())
        .transpose()?
        .unwrap_or(24i32);
    let limit = f
        .get("limit")
        .map(|s| s.parse())
        .transpose()?
        .unwrap_or(200i64);
    let pause = f
        .get("pause")
        .map(|s| s.parse())
        .transpose()?
        .unwrap_or(if refresh { 2000u64 } else { 400u64 });
    let category = f
        .get("category")
        .map(String::as_str)
        .unwrap_or("Food & Beverage");
    if hours < 0 || limit < 0 {
        return Err("Negative limit or hours".into());
    }
    let rows = if refresh {
        db.query(REFRESH, &[&ids, &hours, &limit]).await?
    } else {
        db.query(RESOLVE, &[&ids, &category, &limit]).await?
    };
    for row in rows {
        let id: i32 = row.get(0);
        let title: &str = row.get(1);
        if src.dir.is_none() {
            tokio::time::sleep(Duration::from_millis(pause)).await;
        }
        if refresh {
            let key: &str = row.get(2);
            let html = panel(root, &src, id, key).await?;
            if apply
                && src.dir.is_none()
                && !offline()
                && let Err(error) = busy::publish(key, &html)
            {
                eprintln!("Place {id} occupancy unavailable: {error}")
            }
            let Some((rating, hours, heading)) = rating(&html) else {
                eprintln!("{id} {title}: no rating");
                continue;
            };
            println!(
                "{id} {title}: {:?} → {rating} ({heading:?} {hours:?})",
                row.get::<_, Option<f64>>(3)
            );
            if apply {
                db.execute(UPDATE, &[&id, &key, &rating, &hours, &heading])
                    .await?;
            }
        } else {
            let company = row.get::<_, Option<&str>>(5).unwrap_or_default();
            let query = name(title, company);
            if query.is_empty() {
                continue;
            }
            let label = row.get::<_, Option<&str>>(2).unwrap_or_default();
            let result = resolve(&src, id, &query, label, row.get(3), row.get(4)).await?;
            println!("{id} {title}: {label} → {result}");
            let google = handle(result["google"]["placeId"].as_str());
            let yelp = handle(result["yelp"]["businessId"].as_str());
            if apply && (google.is_some() || yelp.is_some()) {
                db.execute(ATTACH, &[&id, &google, &yelp]).await?;
            }
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn venue_and_operator() {
        assert_eq!(
            name(
                "Mikiya Wagyu Shabu House Opens on Convoy Street",
                "Chubby Group"
            ),
            "Mikiya Wagyu Shabu House"
        );
        assert_eq!(name("Wolfgang Puck Opens Spago", "Spago"), "Spago");
        assert_eq!(town("123 Main St, Portland, OR, USA"), "Portland, USA");
    }
    #[test]
    fn panel_reading() {
        let (score,hours,title)=rating(r#"<div role="main"><h1>Garden</h1><b aria-label="4.6 stars"></b>Open · Closes 8 PM</div>"#).unwrap();
        assert_eq!(score, 4.6);
        assert_eq!(hours.as_deref(), Some("Open · Closes 8 PM"));
        assert_eq!(title.as_deref(), Some("Garden"));
        assert_eq!(
            maps_id(r#"[["Garden","ChIJabcdefghijk","412 Center St, Portland"]]"#).unwrap()["placeId"],
            "ChIJabcdefghijk"
        );
    }
}
