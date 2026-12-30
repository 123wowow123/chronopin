// Only fixed provider hosts are reachable through this client. Provider URLs
// are assembled here on the server, never taken from an arbitrary pin URL.
use super::*;
use std::{
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::Semaphore;
const HOSTS: &[&str] = &[
    "places.googleapis.com",
    "api.yelp.com",
    "api.ebay.com",
    "api.nasdaq.com",
    "query1.finance.yahoo.com",
    "www.sec.gov",
    "data.sec.gov",
    "efts.sec.gov",
    "api.frankfurter.dev",
    "fred.stlouisfed.org",
    "api.steampowered.com",
    "store.steampowered.com",
    "api.polymarket.us",
    "gateway.polymarket.us",
    "gamma-api.polymarket.com",
    "clob.polymarket.com",
    "api.elections.kalshi.com",
    "api.open-meteo.com",
    "archive-api.open-meteo.com",
    "geocoding-api.open-meteo.com",
    "itunes.apple.com",
    "api.deezer.com",
    "nominatim.openstreetmap.org",
    "photon.komoot.io",
    "api.wikimedia.org",
    "www.wikidata.org",
    "api.eia.gov",
    "www.eia.gov",
    "epoch.ai",
    "metr.org",
    "01.me",
    "openrouter.ai",
    "datasets-server.huggingface.co",
    "data.ornn.com",
];
const MAX_BYTES: usize = 5_000_000;
pub(super) static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(5))
        .connect_timeout(Duration::from_secs(2))
        .user_agent("ChronoPin/1.0 (+https://chronopin.com; tech@chronopin.com)")
        .build()
        .expect("HTTPS client")
});
static SLOTS: Semaphore = Semaphore::const_new(24);
type Cache = HashMap<String, (Instant, Arc<str>)>;
static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(|| Mutex::new(HashMap::new()));
fn allowed(url: &url::Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.host_str().is_some_and(|h| HOSTS.contains(&h))
}
pub(super) async fn text(raw: &str, ttl: u64) -> Option<Arc<str>> {
    let url = url::Url::parse(raw).ok()?;
    if !allowed(&url) {
        return None;
    }
    let now = Instant::now();
    if let Some(hit) = CACHE.lock().ok()?.get(raw).filter(|row| row.0 > now) {
        return Some(hit.1.clone());
    }
    if cfg!(test) || std::env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
        return None;
    }
    let _slot = tokio::time::timeout(Duration::from_secs(2), SLOTS.acquire())
        .await
        .ok()?
        .ok()?;
    let mut req = CLIENT.get(url.clone());
    if url.host_str() == Some("api.nasdaq.com") {
        req=req.header(header::USER_AGENT,"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/128.0 Safari/537.36").header(header::ACCEPT,"application/json, text/plain, */*");
    }
    match url.host_str() {
        Some("places.googleapis.com") => {
            req = req
                .header(
                    "X-Goog-Api-Key",
                    std::env::var("GOOGLE_PLACES_API_KEY").ok()?,
                )
                .header(
                    "X-Goog-FieldMask",
                    "rating,userRatingCount,googleMapsUri,currentOpeningHours",
                )
        }
        Some("api.yelp.com") => req = req.bearer_auth(std::env::var("YELP_API_KEY").ok()?),
        Some("api.ebay.com") => {
            let campaign =
                std::env::var("EBAY_CAMPAIGN_ID").unwrap_or_else(|_| "5338380156".into());
            req = req
                .bearer_auth(commerce::token().await?)
                .header("X-EBAY-C-MARKETPLACE-ID", "EBAY_US")
                .header(
                    "X-EBAY-C-ENDUSERCTX",
                    format!("affiliateCampaignId={campaign}"),
                );
        }
        _ => {}
    }
    let sec = url.host_str().is_some_and(|h| h.ends_with(".sec.gov"));
    if sec {
        req = req
            .timeout(Duration::from_secs(20))
            .header(
                header::USER_AGENT,
                "chronopin-dev/1.0 (contact@chronopin.local)",
            )
            .header(header::ACCEPT, "application/json")
    }
    let max = if sec { 32_000_000 } else { MAX_BYTES };
    let response = req.send().await.ok()?;
    if response.status() == S::UNAUTHORIZED && url.host_str() == Some("api.ebay.com") {
        commerce::expire().await
    }
    let mut response = response.error_for_status().ok()?;
    if !response.status().is_success() || response.content_length().is_some_and(|n| n > max as u64)
    {
        return None;
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if chunk.len() + body.len() > max {
            return None;
        }
        body.extend_from_slice(&chunk)
    }
    let text: Arc<str> = String::from_utf8(body).ok()?.into();
    if ttl > 0 {
        let mut cache = CACHE.lock().ok()?;
        cache.retain(|_, r| r.0 > now);
        if cache.len() >= 512
            || cache.values().map(|r| r.1.len()).sum::<usize>() + text.len() > 48_000_000
        {
            cache.clear()
        }
        cache.insert(
            raw.to_owned(),
            (now + Duration::from_secs(ttl), text.clone()),
        );
    }
    Some(text)
}
pub(crate) async fn json(raw: &str, ttl: u64) -> Option<V> {
    serde_json::from_str(&text(raw, ttl).await?).ok()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn restrict_hosts_and_use_cached_mock() {
        for u in [
            "http://api.nasdaq.com/test",
            "https://api.nasdaq.com.evil.test/",
            "https://api.nasdaq.com@localhost/",
            "https://api.nasdaq.com:1234/",
        ] {
            assert!(!allowed(&url::Url::parse(u).unwrap()))
        }
        let u = "https://api.nasdaq.com/api/mock";
        CACHE.lock().unwrap().insert(
            u.into(),
            (
                Instant::now() + Duration::from_secs(30),
                r#"{"price":19}"#.into(),
            ),
        );
        assert_eq!(json(u, 300).await.unwrap()["price"], 19);
    }
}
