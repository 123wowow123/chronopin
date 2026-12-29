fn source_key(input: &str) -> &str {
    let s = input.trim();
    for prefix in ["https://", "http://"] {
        if s.get(..prefix.len())
            .is_some_and(|p| p.eq_ignore_ascii_case(prefix))
        {
            return &s[prefix.len()..];
        }
    }
    s
}
fn hits(v: &V) -> Vec<(i32, f64)> {
    v["res"]
        .as_array()
        .into_iter()
        .flatten()
        .take(10)
        .filter_map(|r| {
            let id = i32::try_from(r["index"].as_i64()?).ok()?;
            let score = r["match"].as_f64()?;
            (id > 0 && score >= 0.8).then_some((id, score))
        })
        .collect()
}
async fn nearest(text: &str) -> Option<Vec<(i32, f64)>> {
    if text.trim().is_empty()
        || cfg!(test)
        || std::env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1")
    {
        return None;
    }
    let base = std::env::var("FAISS_URL").ok()?;
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(6))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .ok()?;
    let res = client
        .get(format!("{}/faiss/search", base.trim_end_matches('/')))
        .query(&[("q", text), ("model", "both"), ("k", "10")])
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    Some(hits(&res.json().await.ok()?))
}
