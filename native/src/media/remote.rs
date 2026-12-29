//! Common transport checks for user imports and the activity photo jobs.
use axum::http::StatusCode as S;
use std::{net::IpAddr, time::Duration};
use url::Url;
type Result<T> = std::result::Result<T, S>;
const BAD: S = S::BAD_REQUEST;
const OFF: S = S::SERVICE_UNAVAILABLE;
const LARGE: S = S::PAYLOAD_TOO_LARGE;
pub(crate) fn address(s: &str) -> Result<Url> {
    if s.len() > 4096 || s.chars().any(char::is_control) {
        return Err(BAD);
    }
    let u = Url::parse(s).map_err(|_| BAD)?;
    let host = u.domain().ok_or(BAD)?.trim_end_matches('.');
    if !matches!(u.scheme(), "http" | "https")
        || u.port().is_some()
        || !host.contains('.')
        || host.ends_with(".local")
        || host.ends_with(".localhost")
        || host.ends_with(".internal")
        || !u.username().is_empty()
        || u.password().is_some()
    {
        return Err(BAD);
    }
    Ok(u)
}
async fn fetch(mut url: Url, limit: usize, timeout: Duration) -> Result<(Url, Vec<u8>)> {
    if std::env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
        return Err(OFF);
    }
    for _ in 0..5 {
        let host = url.domain().ok_or(BAD)?;
        let port = url.port_or_known_default().ok_or(BAD)?;
        // Resolve once per hop and pin the transport to the approved address.
        let addrs = tokio::net::lookup_host((host, port))
            .await
            .map_err(|_| BAD)?
            .collect::<Vec<_>>();
        if addrs.is_empty() || !addrs.iter().all(|a| public(a.ip())) {
            return Err(BAD);
        }
        let client = reqwest::Client::builder()
            .no_proxy()
            .resolve_to_addrs(host, &addrs)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(timeout)
            .user_agent("Chronopin/1.0")
            .build()
            .map_err(|_| OFF)?;
        let mut r = client
            .get(url.clone())
            .send()
            .await
            .map_err(|_| S::BAD_GATEWAY)?;
        if r.status().is_redirection() {
            let next = r
                .headers()
                .get("location")
                .and_then(|h| h.to_str().ok())
                .ok_or(BAD)?;
            url = address(url.join(next).map_err(|_| BAD)?.as_str())?;
            continue;
        }
        if !r.status().is_success() {
            return Err(S::BAD_GATEWAY);
        }
        if r.content_length().is_some_and(|n| n > limit as u64) {
            return Err(LARGE);
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = r.chunk().await.map_err(|_| S::BAD_GATEWAY)? {
            if bytes.len() + chunk.len() > limit {
                return Err(LARGE);
            }
            bytes.extend_from_slice(&chunk);
        }
        return Ok((url, bytes));
    }
    Err(BAD)
}
pub(super) fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let [a, b, c, _] = v.octets();
            !v.is_private()
                && !v.is_link_local()
                && !v.is_loopback()
                && !v.is_documentation()
                && a != 0
                && a < 224
                && !(a == 100 && (64..=127).contains(&b))
                && !(a == 198 && matches!(b, 18 | 19))
                && !(a == 192 && ((b == 0 && c == 0) || (b == 88 && c == 99)))
        }
        IpAddr::V6(v) => {
            let [a, b, ..] = v.segments();
            (0x2000..0x4000).contains(&a)
                && a != 0x2002
                && !(a == 0x2001 && (b < 0x200 || b == 0xdb8))
                && a != 0x3fff
        }
    }
}
pub(crate) async fn bounded(url: Url, limit: usize) -> Result<(Url, Vec<u8>)> {
    bounded_with_timeout(url, limit, Duration::from_secs(12), Duration::from_secs(20)).await
}
pub(crate) async fn bounded_with_timeout(
    url: Url,
    limit: usize,
    per_request: Duration,
    total: Duration,
) -> Result<(Url, Vec<u8>)> {
    tokio::time::timeout(total, fetch(url, limit, per_request))
        .await
        .map_err(|_| S::GATEWAY_TIMEOUT)?
}
