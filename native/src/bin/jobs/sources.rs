// HTTP and CLI callers share the same source readers and rendering rules.
use super::{BTreeMap, Client, Path, PathBuf, Result as Job, Value as V, env, fs, json, parse};
use axum::http::StatusCode as S;
use chrono::{DateTime, NaiveDate, SecondsFormat, Utc};
use futures_util::{StreamExt, stream};
use regex::Regex;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
    time::Duration,
};
use tokio_postgres::Transaction;
use url::Url;
#[path = "../../media/remote.rs"]
mod remote;
#[path = "../../pages/source_wiki.rs"]
#[allow(dead_code)]
pub(crate) mod shared;
use remote::{address, bounded};
use shared::wiki_key;
type Result<T> = std::result::Result<T, S>;
const BAD: S = S::BAD_REQUEST;
const MISSING: S = S::NOT_FOUND;
fn db_error(e: tokio_postgres::Error) -> S {
    eprintln!("Database request failed: {e}");
    S::INTERNAL_SERVER_ERROR
}
fn timestamp(v: &mut V, k: &str) {
    if let Some(t) = v[k]
        .as_str()
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
    {
        v[k] = t
            .to_utc()
            .to_rfc3339_opts(SecondsFormat::Millis, true)
            .into()
    }
}
fn pin_path(id: i32, title: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    let s = title
        .nfkd()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .collect::<String>()
        .to_ascii_lowercase();
    let slug = s
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let short = &slug[..slug.len().min(80)];
    format!("/pin/{id}/{}", short.trim_end_matches('-'))
        .trim_end_matches('/')
        .into()
}
fn online() -> bool {
    !cfg!(test) && env::var("CHRONOPIN_OFFLINE").as_deref() != Ok("1")
}
mod external {
    use super::*;
    pub(super) static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
        reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .https_only(true)
            .timeout(Duration::from_secs(15))
            .user_agent("Chronopin/1.0 (+https://chronopin.com)")
            .build()
            .expect("client")
    });
    pub(super) async fn json(raw: &str, _ttl: u64) -> Option<V> {
        if !online() {
            return None;
        }
        let url = address(raw).ok()?;
        if url.scheme() != "https"
            || !matches!(
                url.domain()?,
                "api.nasdaq.com"
                    | "itunes.apple.com"
                    | "site.api.espn.com"
                    | "api.elections.kalshi.com"
                    | "gateway.polymarket.us"
                    | "clob.polymarket.com"
                    | "gamma-api.polymarket.com"
                    | "en.wikipedia.org"
                    | "archive.org"
            )
        {
            return None;
        }
        let mut req = CLIENT.get(url.clone()).header("accept", "application/json");
        if url.domain() == Some("api.nasdaq.com") {
            req=req.header("user-agent","Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/128.0.0.0 Safari/537.36");
        }
        let mut response = req.send().await.ok()?;
        if !response.status().is_success() {
            return None;
        }
        let mut bytes = vec![];
        while let Some(chunk) = response.chunk().await.ok()? {
            if bytes.len() + chunk.len() > 8 * 1024 * 1024 {
                return None;
            }
            bytes.extend_from_slice(&chunk)
        }
        serde_json::from_slice(&bytes).ok()
    }
}
mod transcript {
    use super::*;
    use scraper::{Html, Selector};
    include!("sources/captions.rs");
}
include!("sources/bundle.rs");
include!("sources/reader.rs");
#[path = "sources/editions.rs"]
mod editions;
#[path = "sources/feed.rs"]
mod feed;
#[path = "sources/maintenance.rs"]
mod maintenance;
#[path = "sources/okf.rs"]
mod okf;
#[path = "sources/photo_gaps.rs"]
pub(super) mod photo_gaps;
#[path = "sources/podcasts.rs"]
mod podcasts;
#[path = "sources/replacements.rs"]
pub(crate) mod replacements;
#[path = "sources/review.rs"]
mod review;
#[path = "sources/trading.rs"]
mod trading;
fn repeated(args: &[String], key: &str) -> Job<(Vec<String>, Vec<String>)> {
    let mut rest = vec![];
    let mut vals = vec![];
    let mut it = args.iter();
    while let Some(v) = it.next() {
        if v == key {
            vals.push(
                it.next()
                    .filter(|s| !s.starts_with("--"))
                    .ok_or_else(|| format!("Expected value for {key}"))?
                    .clone(),
            )
        } else if let Some(val) = v.strip_prefix(&format!("{key}=")) {
            vals.push(val.to_owned())
        } else {
            rest.push(v.clone())
        }
    }
    Ok((rest, vals))
}
fn selected(args: &[String], key: &str) -> Job<(Vec<String>, Vec<i32>)> {
    let (rest, values) = repeated(args, key)?;
    let mut ids = vec![];
    for s in values.iter().flat_map(|s| s.split(',')) {
        let n = s.trim().parse::<i32>()?;
        if n <= 0 {
            return Err("Expected a positive ID".into());
        }
        if !ids.contains(&n) {
            ids.push(n)
        }
    }
    Ok((rest, ids))
}
fn number(opts: &BTreeMap<String, String>, key: &str, default: usize) -> Job<usize> {
    Ok(opts
        .get(key)
        .map(|n| n.parse::<usize>())
        .transpose()?
        .unwrap_or(default))
}
fn as_job<T>(r: Result<T>) -> Job<T> {
    r.map_err(|s| format!("Source operation failed with {s}").into())
}
pub(super) async fn run(db: &mut Client, root: &Path, cmd: &str, args: &[String]) -> Job<()> {
    match cmd {
        "markets:volume" => trading::volume_job(db, args).await,
        "stocks:sync" => trading::stocks(db, args).await,
        "references:podcasts" => podcasts::check(db, args).await,
        "okf:export" => okf::export(db, args).await,
        "okf:lint" => okf::lint(db, args).await,
        "wiki:sync" => maintenance::sync(db, args).await,
        "wiki:recover-dead" | "wiki:refetch-blocked" | "wiki:transcripts" => {
            maintenance::recover(db, cmd, args).await
        }
        "duplicates:suggest" | "duplicates:verify" | "duplicates:feed" | "suggestions:review" => {
            review::run(db, cmd, args).await
        }
        _ => offline(root, cmd, args).await,
    }
}
pub(super) async fn offline(root: &Path, cmd: &str, args: &[String]) -> Job<()> {
    match cmd {
        "wiki:prod" => editions::run(root, args).await,
        "okf:lint" => okf::directory(args),
        _ => Err(format!("Unknown command {cmd}").into()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selection_never_broadens_invalid_input() {
        let (rest, ids) = selected(
            &[
                "--pin".into(),
                "42,12".into(),
                "--pin=12".into(),
                "--fix".into(),
            ],
            "--pin",
        )
        .unwrap();
        assert_eq!(rest, ["--fix"]);
        assert_eq!(ids, [42, 12]);
        assert!(selected(&["--pin=x".into()], "--pin").is_err());
        assert!(selected(&["--pin".into(), "--fix".into()], "--pin").is_err());
    }
}

pub(crate) async fn confirmed_pair(
    tx: &tokio_postgres::Transaction<'_>,
    lo: i32,
    hi: i32,
) -> std::result::Result<Option<i32>, tokio_postgres::Error> {
    feed::feed(tx, lo, hi, None, wiki_key).await
}

pub(crate) fn market_key(raw: &str) -> Option<(&'static str, String)> {
    trading::parse(raw).map(|m| trading::ref_key(&m))
}
pub(crate) async fn prediction_odds(raw: &str) -> Option<V> {
    trading::odds(trading::parse(raw)?).await.ok().flatten()
}
pub(crate) async fn market_json(raw: &str) -> Option<V> {
    external::json(raw, 20).await
}

#[path = "sources/person_links.rs"]
pub(crate) mod person_links;
