//! Score one item per request. The reply can set scores and product names,
//! never IDs, SQL tables, hashes, URLs, or any other identity fields.
use super::*;
use futures_util::{StreamExt, stream};
struct Provider {
    http: reqwest::Client,
    key: String,
    model: String,
    replay: Option<Value>,
}
fn prompt(kind: &str, v: &Value, known: &[String]) -> (&'static str, Value) {
    match kind {
        "pins" => (
            include_str!("../pin_sentiment.txt"),
            json!({"company":v["company"],"knownProducts":known.iter().take(40).collect::<Vec<_>>(),"title":v["title"],"summary":v["summary"]}),
        ),
        "comments" => {
            let mut input = json!({"pin":v["pin"],"comment":v["text"]});
            if v["replyingTo"].is_string() {
                input["replyingTo"] = v["replyingTo"].clone();
            }
            (include_str!("../comment_sentiment.txt"), input)
        }
        _ => (
            include_str!("../review_sentiment.txt"),
            json!({"product":v["pin"],"reviewTitle":v["title"],"quote":v["quote"]}),
        ),
    }
}
fn payload(kind: &str, v: &Value, known: &[String], model: &str) -> Value {
    let (rubric, input) = prompt(kind, v, known);
    let mut schema = json!({"type":"object","properties":{"sentiment":{"type":"number"}},"required":["sentiment"],"additionalProperties":false});
    if kind == "pins" {
        schema["properties"]["product"] = json!({"type":"string"});
        schema["required"] = json!(["sentiment", "product"]);
    }
    json!({"model":model,"system":rubric.trim(),"max_tokens":4000,"output_config":{"effort":"low","format":{"type":"json_schema","schema":schema}},"messages":[{"role":"user","content":input.to_string()}]})
}
fn decode(kind: &str, row: &Value, reply: &Value) -> Option<Value> {
    if reply["stop_reason"] == "refusal" || reply["stop_reason"] == "max_tokens" {
        return None;
    }
    let parsed;
    let data = if let Some(parts) = reply["content"].as_array() {
        let s = parts.iter().find(|p| p["type"] == "text")?["text"].as_str()?;
        parsed = serde_json::from_str::<Value>(s).ok()?;
        &parsed
    } else {
        reply
    };
    let mut out = row.clone();
    out["sentiment"] = json!(score(&data["sentiment"])?);
    if kind == "pins" {
        out["product"] = json!(data["product"].as_str()?);
    }
    Some(out)
}
impl Provider {
    fn new(f: &Flags) -> Result<Self> {
        let replay = f
            .get("responses")
            .map(|p| -> Result<Value> { Ok(serde_json::from_reader(fs::File::open(p)?)?) })
            .transpose()?;
        if replay.as_ref().is_some_and(|r| !r.is_array()) {
            return Err("Expected --responses JSON array in export order".into());
        }
        if replay.is_none() && env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
            return Err("Use --responses, --export or --dry-run in offline mode".into());
        }
        let key = if replay.is_none() {
            env::var("ANTHROPIC_API_KEY")
                .map_err(|_| "Set ANTHROPIC_API_KEY or use --export or --dry-run")?
        } else {
            String::new()
        };
        Ok(Self {
            http: reqwest::Client::builder()
                .https_only(true)
                .redirect(reqwest::redirect::Policy::none())
                .timeout(std::time::Duration::from_secs(90))
                .build()?,
            key,
            model: env::var("JOBS_MODEL").unwrap_or_else(|_| "claude-opus-5".into()),
            replay,
        })
    }
    async fn request(&self, kind: &str, i: usize, row: &Value, known: &[String]) -> Result<Value> {
        let reply = if let Some(arr) = &self.replay {
            arr[i].clone()
        } else {
            let mut r = self
                .http
                .post("https://api.anthropic.com/v1/messages")
                .header("anthropic-version", "2023-06-01")
                .header("x-api-key", &self.key)
                .json(&payload(kind, row, known, &self.model))
                .send()
                .await?
                .error_for_status()?;
            let mut data = vec![];
            while let Some(part) = r.chunk().await? {
                if data.len() + part.len() > 1_048_576 {
                    return Err("Oversize score response".into());
                }
                data.extend_from_slice(&part);
            }
            serde_json::from_slice(&data)?
        };
        decode(kind, row, &reply).ok_or_else(|| "Missing score or declined request".into())
    }
}
pub(super) async fn score_all(
    db: &mut Client,
    f: &Flags,
    data: &Value,
    kind: &str,
    products: bool,
) -> Result<()> {
    let rows = data[kind].as_array().ok_or("Expected pending scores")?;
    if rows.is_empty() {
        return Ok(());
    }
    let provider = Provider::new(f)?;
    if let Some(a) = provider.replay.as_ref().and_then(Value::as_array)
        && a.len() != rows.len()
    {
        return Err("Response count must equal pending count".into());
    }
    let workers = f
        .get("workers")
        .map(|s| s.parse::<usize>())
        .transpose()?
        .unwrap_or(if products { 6 } else { 1 })
        .clamp(1, 20);
    let mut grouped = BTreeMap::<String, Vec<(usize, &Value)>>::new();
    for (i, row) in rows.iter().enumerate() {
        let group = row["company"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| format!("{i:08}"));
        grouped.entry(group).or_default().push((i, row));
    }
    let mut tasks = stream::iter(grouped)
        .map(|(company, group)| {
            let mut known: Vec<String> = data["knownProducts"][&company]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect();
            let provider = &provider;
            async move {
                let mut batch = vec![];
                let mut failed = 0;
                for (i, row) in group {
                    match provider.request(kind, i, row, &known).await {
                        Ok(item) => {
                            if let Some(name) = item["product"].as_str().and_then(product)
                                && !known.contains(&name)
                            {
                                known.insert(0, name);
                            }
                            batch.push(item)
                        }
                        Err(e) => {
                            failed += 1;
                            eprintln!("Score {}: {e}", i + 1);
                        }
                    }
                }
                (batch, failed)
            }
        })
        .buffer_unordered(workers);
    let mut counts = (0, 0, 0);
    while let Some((batch, failed)) = tasks.next().await {
        counts.2 += failed;
        if !batch.is_empty() {
            let result = record(db, &json!({(kind):batch}), None, products, false).await?;
            counts.0 += result[kind].as_i64().unwrap_or_default();
            counts.1 += result["skipped"].as_i64().unwrap_or_default();
        }
    }
    println!(
        "{}",
        json!({"scored":counts.0,"skipped":counts.1,"failed":counts.2})
    );
    if counts.2 > 0 {
        return Err("Some rows could not be scored and remain pending".into());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reply_cannot_redirect_a_score() {
        let row = json!({"id":1,"textHash":"abc"});
        let data = json!({"content":[{"type":"text","text":"{\"id\":2,\"sentiment\":0.315,\"product\":\"Phone\"}"}]});
        let item = decode("pins", &row, &data).unwrap();
        assert_eq!(item["id"], 1);
        assert_eq!(item["sentiment"], 0.32);
        assert_eq!(item["textHash"], "abc");
        assert!(decode("pins", &row, &json!({"sentiment":1})).is_none());
        assert!(
            decode(
                "comments",
                &row,
                &json!({"stop_reason":"refusal","sentiment":1})
            )
            .is_none()
        );
    }
    #[test]
    fn context_matches_rubric() {
        let (_, v) = prompt(
            "comments",
            &json!({"text":"yes","replyingTo":"a","pin":"P"}),
            &[],
        );
        assert_eq!(v, json!({"pin":"P","replyingTo":"a","comment":"yes"}));
        let v = payload(
            "reviews",
            &json!({"pin":"X","title":"Y","quote":"Z"}),
            &[],
            "local",
        );
        assert_eq!(
            v["output_config"]["format"]["schema"]["required"],
            json!(["sentiment"])
        );
        assert_eq!(
            serde_json::from_str::<Value>(v["messages"][0]["content"].as_str().unwrap()).unwrap()["product"],
            "X"
        );
    }
}
