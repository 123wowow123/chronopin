//! Verify the public sample before taking the standby out of service.
use super::{Result, Target, release};
use std::time::Duration;

pub(super) fn origin(value: &str) -> Result<url::Url> {
    let u = url::Url::parse(value).map_err(|_| "Invalid proxy origin")?;
    if u.scheme() != "https"
        || u.host_str().is_none()
        || !u.username().is_empty()
        || u.password().is_some()
        || u.path() != "/"
        || u.query().is_some()
        || u.fragment().is_some()
        || value.trim_end_matches('/') != u.origin().ascii_serialization()
    {
        return Err(
            "Use a canonical HTTPS origin without credentials, path, query or fragment".into(),
        );
    }
    Ok(u)
}

fn validate_sample(body: &[u8], pin: u32) -> Result<()> {
    let v: serde_json::Value =
        serde_json::from_slice(body).map_err(|_| "Proxy returned invalid JSON")?;
    if v["id"].as_u64() != Some(u64::from(pin)) {
        return Err("Proxy returned a different sample pin".into());
    }
    Ok(())
}

pub(super) async fn probe_once(
    client: &reqwest::Client,
    origin: &url::Url,
    pin: u32,
    revision: &str,
) -> Result<()> {
    let nonce = format!("{:032x}", rand::random::<u128>());
    let expected = release::marker(revision, "primary", &nonce).ok_or("Invalid build revision")?;
    let mut url = origin.clone();
    url.set_path(&format!("/api/pins/{pin}"));
    url.query_pairs_mut().append_pair(release::QUERY, &nonce);
    let mut response = client
        .get(url)
        .header("cache-control", "no-cache, no-store")
        .header("accept", "application/json")
        .send()
        .await
        .map_err(|_| "Proxy request failed")?;
    if response.status() != reqwest::StatusCode::OK {
        return Err(format!(
            "Unexpected proxy HTTP status {}",
            response.status()
        ));
    }
    let mut headers = response.headers().get_all(release::HEADER).iter();
    if headers.next().and_then(|v| v.to_str().ok()) != Some(expected.as_str())
        || headers.next().is_some()
    {
        return Err(
            "Proxy did not return a fresh response from the expected primary release".into(),
        );
    }
    let mut data = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "Incomplete proxy response")?
    {
        if data.len() + chunk.len() > 8 * 1024 * 1024 {
            return Err("Proxy sample exceeds 8 MiB".into());
        }
        data.extend_from_slice(&chunk);
    }
    validate_sample(&data, pin)
}

// Multiple fresh connections allow the proxy time to switch away from the
// standby. An intermittent fallback resets the success streak.
pub(super) async fn confirm(
    mut probe: impl AsyncFnMut() -> Result<()>,
    pause: Duration,
) -> Result<()> {
    let mut consecutive = 0;
    let mut last_error = String::from("No stable proxy response");
    for attempt in 0..6 {
        if attempt > 0 {
            tokio::time::sleep(pause).await
        }
        match probe().await {
            Ok(()) => {
                consecutive += 1;
                if consecutive == 2 {
                    return Ok(());
                }
            }
            Err(err) => {
                consecutive = 0;
                last_error = err;
            }
        }
    }
    Err(format!(
        "{last_error}. Proxy verification failed, leaving app-next running."
    ))
}

pub(super) fn verify_proxy(t: &Target) -> Result<()> {
    let pin = t.pin.ok_or("Missing sample pin")?;
    let revision = t.image.rsplit_once(':').ok_or("Missing image revision")?.1;
    if !t.apply {
        let origin = t
            .proxy
            .as_ref()
            .map(|u| u.as_str())
            .unwrap_or("https://PUBLIC_HOST/");
        println!(
            "Verify {origin}api/pins/{pin} twice via the primary at revision {revision} before stopping standby"
        );
        return Ok(());
    }
    let origin = t.proxy.as_ref().ok_or("Missing proxy origin")?;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let result = rt.block_on(async {
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .https_only(true)
            .pool_max_idle_per_host(0)
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(8))
            .build()
            .map_err(|_| "Could not initialize HTTPS probe")?;
        confirm(
            async || probe_once(&client, origin, pin, revision).await,
            Duration::from_secs(2),
        )
        .await
    });
    rt.shutdown_timeout(Duration::from_secs(1));
    result
}
