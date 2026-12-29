use super::*;
use regex::Regex;
use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::OnceCell;
type Preview = (f64, String);
type Cache = HashMap<String, (Instant, Arc<OnceCell<Option<Preview>>>)>;
// Keys must appear in the fixed watch and shoe catalog. Both the pending
// request and its failure are shared, so a busy ad slot cannot fan out.
static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(|| Mutex::new(HashMap::new()));
fn featured(response: &Value, shoes: bool) -> Option<Preview> {
    static ACCESSORY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:box only|empty box|laces|shoelaces|insoles|keychain|socks|poster)\b")
            .unwrap()
    });
    response["itemSummaries"]
        .as_array()?
        .iter()
        .find_map(|item| {
            let title = field(item, "title");
            if title.trim().is_empty()
                || shoes && ACCESSORY.is_match(title)
                || item["price"]["currency"] != "USD"
            {
                return None;
            }
            let price = item["price"]["value"]
                .as_f64()
                .or_else(|| field(&item["price"], "value").parse().ok())?;
            if !price.is_finite() || price < if shoes { 30. } else { 300. } {
                return None;
            }
            let image = item["image"]["imageUrl"]
                .as_str()
                .filter(|s| !s.is_empty())
                .or_else(|| item["thumbnailImages"][0]["imageUrl"].as_str())?;
            let u = Url::parse(image).ok()?;
            (u.scheme() == "https"
                && u.domain().is_some()
                && u.username().is_empty()
                && u.password().is_none())
            .then(|| (price, image.into()))
        })
}
async fn lookup(program: &str) -> Option<Preview> {
    let q = rank::PROGRAMS[program]["title"].as_str()?;
    let shoes = program.starts_with("sneaker_");
    if !shoes && !program.starts_with("watch_") {
        return None;
    }
    let cell = {
        let mut cache = CACHE.lock().ok()?;
        let pair = cache
            .entry(program.into())
            .or_insert_with(|| (Instant::now(), Arc::default()));
        if pair.0.elapsed() >= Duration::from_secs(1800) {
            *pair = (Instant::now(), Arc::default())
        }
        pair.1.clone()
    };
    cell.get_or_init(|| async {
        let url = Url::parse_with_params(
            "https://api.ebay.com/buy/browse/v1/item_summary/search",
            &[
                ("q", q),
                ("category_ids", if shoes { "15709" } else { "31387" }),
                ("limit", "25"),
                (
                    "filter",
                    "buyingOptions:{FIXED_PRICE},priceCurrency:USD,deliveryCountry:US",
                ),
            ],
        )
        .ok()?;
        let result = crate::extra::provider_json(url.as_str(), 1800).await?;
        featured(&result, shoes)
    })
    .await
    .clone()
}
pub(super) async fn enrich(ads: &mut [Value]) {
    let work = ads
        .iter_mut()
        .filter(|v| matches!(field(v, "kind"), "watch" | "sneaker"))
        .map(|v| async move {
            let program = field(v, "program").to_owned();
            // If 1200 ms elapse the fetch continues to warm the shared cache.
            let task = tokio::spawn(async move { lookup(&program).await });
            if let Ok(Ok(Some((price, image)))) =
                tokio::time::timeout(Duration::from_millis(1200), task).await
            {
                v["price"] = price.into();
                v["currency"] = "USD".into();
                v["imageUrl"] = image.into();
            }
        });
    futures_util::future::join_all(work).await;
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sample() {
        let item = |title: &str, p: &str, c: &str| json!({"title":title,"price":{"currency":c,"value":p},"thumbnailImages":[{"imageUrl":"https://i.ebayimg.com/sample"}]});
        let response = json!({"itemSummaries":[item("empty box","90","USD"),item("cheap","22","USD"),item("Nike","40","CAD"),item("new with box","60","USD"),item("watch","400","USD")]});
        assert_eq!(featured(&response, true).unwrap().0, 60.);
        assert_eq!(featured(&response, false).unwrap().0, 400.);
    }
    #[tokio::test]
    async fn mock_and_fallback() {
        CACHE.lock().unwrap().insert(
            "watch_omega".into(),
            (
                Instant::now(),
                Arc::new(OnceCell::new_with(Some(Some((
                    995.,
                    "https://i.ebayimg.com/mock".into(),
                ))))),
            ),
        );
        let mut ads = vec![
            json!({"kind":"watch","program":"watch_omega","url":"search"}),
            json!({"kind":"watch","program":"unknown"}),
        ];
        enrich(&mut ads).await;
        assert_eq!(ads[0]["price"], 995.);
        assert_eq!(ads[0]["url"], "search");
        assert_eq!(ads[0]["currency"], "USD");
        assert!(ads[1]["price"].is_null());
    }
}
