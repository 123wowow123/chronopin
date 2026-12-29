//! Interpret the forwarding chain only behind explicitly trusted proxies.
use axum::http::HeaderMap;
use std::{net::IpAddr, sync::LazyLock};

static PROXIES: LazyLock<Vec<IpAddr>> = LazyLock::new(|| {
    std::env::var("CHRONOPIN_TRUSTED_PROXIES")
        .unwrap_or_default()
        .split(',')
        .filter_map(|s| s.trim().parse().ok())
        .collect()
});

pub(crate) fn resolve(peer: IpAddr, headers: &HeaderMap) -> IpAddr {
    forwarded(peer, headers, &PROXIES)
}

/// Authentication and regional limits share a budget for IPv4 and mapped IPv6.
pub(crate) fn canonical(peer: IpAddr, headers: &HeaderMap) -> IpAddr {
    resolve(peer.to_canonical(), headers).to_canonical()
}

// A trusted reverse proxy appends the real client address. Stop at the
// rightmost untrusted hop to ignore client-supplied prefixes.
fn forwarded(peer: IpAddr, h: &HeaderMap, trusted: &[IpAddr]) -> IpAddr {
    let mut current = peer;
    for raw in h.get_all("x-forwarded-for").iter().rev() {
        let Ok(line) = raw.to_str() else { return peer };
        for token in line.rsplit(',') {
            if !trusted.contains(&current) {
                return current;
            }
            let Ok(ip) = token.trim().parse::<IpAddr>() else {
                return peer;
            };
            current = ip;
        }
    }
    current
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forwarded_address_requires_explicit_proxy() {
        let mut h = HeaderMap::new();
        h.insert(
            "x-forwarded-for",
            "1.1.1.1, 192.0.2.7, 10.0.0.2".parse().unwrap(),
        );
        let peer = "10.0.0.1".parse().unwrap();
        assert_eq!(forwarded(peer, &h, &[]), peer);
        assert_eq!(
            forwarded(peer, &h, &[peer, "10.0.0.2".parse().unwrap()]).to_string(),
            "192.0.2.7"
        );
    }

    #[test]
    fn follows_multiple_headers_from_the_last_hop() {
        let mut headers = HeaderMap::new();
        headers.append(
            "x-forwarded-for",
            "192.0.2.3, 198.51.100.5".parse().unwrap(),
        );
        headers.append("x-forwarded-for", "10.0.0.2".parse().unwrap());
        let peer = "10.0.0.1".parse().unwrap();
        let trusted = [peer, "10.0.0.2".parse().unwrap()];
        assert_eq!(
            forwarded(peer, &headers, &trusted).to_string(),
            "198.51.100.5"
        );
    }

    #[test]
    fn malformed_trusted_chain_falls_back_to_the_peer() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-forwarded-for",
            "192.0.2.3, invalid, 10.0.0.2".parse().unwrap(),
        );
        let peer = "10.0.0.1".parse().unwrap();
        let trusted = [peer, "10.0.0.2".parse().unwrap()];
        assert_eq!(forwarded(peer, &headers, &trusted), peer);
    }
}
