use super::*;
use futures_util::{StreamExt, stream};
pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/api/industry-forecasts", get(forecasts))
        .route("/api/pins/{id}/players", get(players))
        .route(
            "/api/ebay/account-deletion",
            get(ebay).post(|| async { S::OK }),
        )
}
async fn ebay(Query(q): Query<Params>) -> Result<Json<V>> {
    use sha2::{Digest, Sha256};
    let code = q
        .get("challenge_code")
        .filter(|s| !s.is_empty())
        .ok_or(BAD)?;
    let token = std::env::var("EBAY_VERIFICATION_TOKEN")
        .ok()
        .filter(|s| !s.is_empty())
        .ok_or(BAD)?;
    let response = Sha256::new()
        .chain_update(code)
        .chain_update(token)
        .chain_update("https://www.chronopin.com/api/ebay/account-deletion")
        .finalize();
    Ok(Json(json!({"challengeResponse":hex::encode(response)})))
}

fn fred_url(raw: &str) -> Option<String> {
    let id = raw.trim().to_ascii_uppercase();
    let (ticker, units) = id.split_once(':').unwrap_or((&id, "LIN"));
    if !(1..=40).contains(&ticker.len())
        || !ticker
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        || !matches!(units, "LIN" | "PC1" | "PCH" | "PCA" | "CHG" | "CH1")
    {
        return None;
    }
    Some(format!(
        "https://fred.stlouisfed.org/graph/fredgraph.csv?id={ticker}&transformation={}",
        units.to_ascii_lowercase()
    ))
}
fn fred_points(text: &str) -> Vec<V> {
    let mut points = text
        .lines()
        .filter_map(|line| {
            let (day, val) = line.split_once(',')?;
            NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()?;
            let value = val.trim().parse::<f64>().ok().filter(|v| v.is_finite())?;
            Some(json!({"x":day,"value":value}))
        })
        .collect::<Vec<_>>();
    points.sort_by(|a, b| a["x"].as_str().cmp(&b["x"].as_str()));
    points.drain(..points.len().saturating_sub(40));
    points
}
fn single(item: &V) -> bool {
    let lines = |key: &str| item[key].as_array().map_or(0, Vec::len);
    let points = |line: &V| line["points"].as_array().map_or(0, Vec::len);
    lines("live") == 0
        && lines("earlier") == 0
        && item["lines"]
            .as_array()
            .into_iter()
            .flatten()
            .map(points)
            .sum::<usize>()
            + points(&item["projection"])
            <= 1
}
async fn forecasts(State(app): State<App>, Query(p): Query<Params>) -> Result<Response> {
    let slugs: Vec<&str> = p
        .get("slugs")
        .into_iter()
        .flat_map(|s| s.split(','))
        .map(str::trim)
        .filter(|s| {
            (1..=80).contains(&s.len())
                && s.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
        .take(100)
        .collect();
    if slugs.is_empty() {
        return Ok(public(json!([])));
    }
    let mut data=rows(&app,r#"SELECT slug,industry,title,tags,prefix,suffix,live,snapshot,projection,earlier,sources,note,"checkedAt" FROM "IndustryForecast" WHERE slug=ANY($1::text[]) ORDER BY array_position($1,slug::text)"#,&[&slugs]).await?;
    let urls = data
        .iter()
        .flat_map(|v| v["live"].as_array().into_iter().flatten())
        .filter_map(|line| fred_url(line["fredId"].as_str()?))
        .collect::<HashSet<_>>();
    let fetched = stream::iter(urls)
        .map(|url| async move {
            let points = external::text(&url, 3600)
                .await
                .map(|s| fred_points(&s))
                .unwrap_or_default();
            (url, points)
        })
        .buffer_unordered(6)
        .collect::<HashMap<_, _>>()
        .await;
    for v in &mut data {
        let mut lines = vec![];
        for line in v["live"].as_array().into_iter().flatten() {
            if let Some(points) = line["fredId"]
                .as_str()
                .and_then(fred_url)
                .and_then(|url| fetched.get(&url))
                .filter(|p| !p.is_empty())
            {
                lines.push(json!({"kind":"live","label":line["label"],"points":points}));
            }
        }
        if let Some(V::Array(history)) = v.as_object_mut().and_then(|m| m.remove("snapshot")) {
            for mut line in history {
                line["kind"] = "snapshot".into();
                lines.push(line)
            }
        }
        v["lines"] = lines.into();
        if let Some(earlier) = v["earlier"].as_array_mut() {
            for line in earlier {
                line["kind"] = "earlier".into()
            }
        }
        timestamp(v, "checkedAt");
    }
    data.sort_by_key(single);
    Ok(public(data.into()))
}
async fn steam(mut app: V) -> Option<V> {
    let id = app["appId"].as_i64()?;
    let empty = app["days"].as_array()?.is_empty();
    if empty && app["kind"] == "game" {
        let url = format!(
            "https://store.steampowered.com/api/appdetails?appids={id}&filters=release_date&l=en"
        );
        let body = external::json(&url, 3600).await?;
        let record = &body[id.to_string()];
        if record["success"] != true || record["data"]["release_date"]["coming_soon"] != false {
            return None;
        }
    }
    let uri = format!(
        "https://api.steampowered.com/ISteamUserStats/GetNumberOfCurrentPlayers/v1/?appid={id}"
    );
    let current = external::json(&uri, 300).await.and_then(|v| {
        let r = &v["response"];
        (r["result"] == 1)
            .then(|| r["player_count"].as_u64())
            .flatten()
    });
    if current.is_none() && empty {
        return None;
    }
    app["sourceUrl"] = format!("https://store.steampowered.com/app/{id}/").into();
    app["current"] = current.into();
    Some(app)
}
pub(crate) async fn players(State(app): State<App>, Path(id): Path<i32>) -> Result<Response> {
    let apps=rows(&app,r#"SELECT a."appId",a.kind,ARRAY(SELECT json_build_object('day',d.day,'peak',d.peak,'average',round(d.total::numeric/NULLIF(d.samples,0)),'samples',d.samples)
 FROM (SELECT day,peak,total,samples FROM "SteamPlayerDay" WHERE "appId"=a."appId" ORDER BY day DESC LIMIT 365) d ORDER BY day) AS days
 FROM "PinSteamApp" a WHERE a."pinId"=$1 ORDER BY (a.kind='demo'),a."appId""#,&[&id]).await?;
    let apps = stream::iter(apps)
        .map(steam)
        .buffered(4)
        .filter_map(|v| async move { v })
        .collect::<Vec<_>>()
        .await;
    Ok(if apps.is_empty() {
        S::NO_CONTENT.into_response()
    } else {
        public(apps.into())
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fred_import() {
        assert!(fred_url("ABC:bad").is_none());
        assert!(fred_url("../a").is_none());
        assert_eq!(
            fred_points("day,val\n2025-02-01,3.9\n2025-01-01,1.2\n2025-03-01,.")[0]["value"],
            1.2
        );
        assert!(single(&json!({"lines":[{"points":[1]}]})));
    }
    #[tokio::test]
    async fn historical_steam_data_survives_outage() {
        let game = json!({"appId":123,"days":[{"peak":1}],"kind":"game"});
        let out = steam(game).await.unwrap();
        assert!(out["current"].is_null());
        assert_eq!(out["days"][0]["peak"], 1);
    }
}
