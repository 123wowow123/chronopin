use super::*;
fn token_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
fn youtube(rows: &Value, title: &str) -> Option<Value> {
    let wanted = norm(title);
    if wanted.len() < 3 {
        return None;
    }
    rows["items"].as_array()?.iter().find_map(|row|{
 let s=&row["snippet"];
 let name=s["title"].as_str()?;
 let title=norm(name);
 let suffix=title.strip_prefix(&wanted)?;
 if !matches!(suffix,"officialtrailer"|"trailer"|"officialteaser"|"officialteasertrailer"|"officiallaunchtrailer"|"launchtrailer"|"revealtrailer"|"announcementtrailer"|"officialrevealtrailer"|"officialannouncementtrailer"){return None}
 let video=row["id"]["videoId"].as_str().filter(|id|id.len()==11&&token_id(id))?;
 let channel=s["channelId"].as_str().filter(|id|token_id(id))?;
 Some(json!({"video":{"url":format!("https://www.youtube.com/watch?v={video}"),"authorName":s["channelTitle"],"authorUrl":format!("https://www.youtube.com/channel/{channel}")}}))
 })
}
fn clip(rows: &Value, id: &str, title: &str) -> Option<Value> {
    rows["data"].as_array()?.iter().filter(|r|r["game_id"]==id&&r["duration"].as_f64().is_some_and(|s|s>0.&&s<=90.))
 .filter_map(|r|{
 let slug=r["id"].as_str().filter(|s|token_id(s))?;
 let url=link(r,"url",&["twitch.tv"]).ok()?;
 let name=r["broadcaster_name"].as_str()?;
 let views=r["view_count"].as_u64()?;
 Some((views,json!({"video":{"url":format!("https://clips.twitch.tv/{slug}"),"authorName":name},"references":[{"url":url,"title":format!("{} - {name} playing {title} (Twitch clip)",r["title"].as_str()?),"confidence":40,"reasoning":format!("A Twitch gameplay clip with {views} views shows that {title} is playable. It does not establish the release date.")}]})))
 }).max_by_key(|x|x.0).map(|x|x.1)
}
async fn response(request: reqwest::RequestBuilder) -> Result<Value> {
    let mut r = request
        .send()
        .await
        .map_err(|_| "Video provider unavailable")?;
    if !r.status().is_success() {
        return Err(format!("Video provider returned {}", r.status()).into());
    }
    let mut body = vec![];
    while let Some(chunk) = r.chunk().await.map_err(|_| "Incomplete video response")? {
        if body.len() + chunk.len() > 2 * 1024 * 1024 {
            return Err("Oversize video response".into());
        }
        body.extend_from_slice(&chunk)
    }
    Ok(serde_json::from_slice(&body)?)
}
#[derive(Default)]
pub(super) struct Lookup {
    token: Option<String>,
}
impl Lookup {
    pub(super) async fn lookup(&mut self, twitch: bool, title: &str) -> Result<Option<Value>> {
        if env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
            return Err("Offline video discovery requires a file".into());
        }
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        if !twitch {
            let rows = response(
                client
                    .get("https://www.googleapis.com/youtube/v3/search")
                    .header(
                        "X-Goog-Api-Key",
                        env::var("YOUTUBE_API_KEY").map_err(|_| "Missing YOUTUBE_API_KEY")?,
                    )
                    .query(&[
                        ("type", "video"),
                        ("part", "snippet"),
                        ("videoEmbeddable", "true"),
                        ("maxResults", "10"),
                        ("q", &format!("{title} official trailer")),
                    ]),
            )
            .await?;
            return Ok(youtube(&rows, title));
        }
        let client_id = env::var("TWITCH_CLIENT_ID").map_err(|_| "Missing TWITCH_CLIENT_ID")?;
        if self.token.is_none() {
            let secret =
                env::var("TWITCH_CLIENT_SECRET").map_err(|_| "Missing TWITCH_CLIENT_SECRET")?;
            let data = response(client.post("https://id.twitch.tv/oauth2/token").form(&[
                ("client_id", client_id.as_str()),
                ("client_secret", &secret),
                ("grant_type", "client_credentials"),
            ]))
            .await?;
            self.token = Some(
                data["access_token"]
                    .as_str()
                    .ok_or("Twitch authentication failed")?
                    .to_owned(),
            );
        }
        let helix = |path: &str| {
            client
                .get(format!("https://api.twitch.tv/helix/{path}"))
                .header("Client-Id", &client_id)
                .bearer_auth(self.token.as_deref().unwrap())
        };
        let data = response(helix("search/categories").query(&[("query", title)])).await?;
        let Some(id) = data["data"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|r| r["name"].as_str().is_some_and(|n| exact(title, n)))
            .and_then(|r| r["id"].as_str())
        else {
            return Ok(None);
        };
        let now = chrono::Utc::now();
        for recent in [true, false] {
            let mut req = helix("clips").query(&[("game_id", id), ("first", "50")]);
            if recent {
                req = req.query(&[
                    (
                        "started_at",
                        (now - chrono::Duration::days(365)).to_rfc3339(),
                    ),
                    ("ended_at", now.to_rfc3339()),
                ])
            }
            if let Some(v) = clip(&response(req).await?, id, title) {
                return Ok(Some(v));
            }
        }
        Ok(None)
    }
}
#[test]
fn trailers() {
    let rows = json!({"items":[{"id":{"videoId":"abcde123456"},"snippet":{"channelId":"official","title":"Example 2 | Official Trailer"}}]});
    assert!(youtube(&rows, "Example").is_none());
    assert!(youtube(&rows, "Example 2").is_some());
}
#[test]
fn clips() {
    let mut row = json!({"game_id":"1","duration":90,"view_count":123,"id":"Clip","broadcaster_name":"Player","title":"Game","url":"https://clips.twitch.tv/Clip"});
    let good = row.clone();
    row["duration"] = json!(91);
    row["view_count"] = json!(124);
    row["id"] = json!("Long");
    let data = json!({"data":[good,row]});
    assert!(clip(&data, "2", "Game").is_none());
    assert_eq!(
        clip(&data, "1", "Game").unwrap()["video"]["url"],
        "https://clips.twitch.tv/Clip"
    );
}
