use super::*;
use scraper::{ElementRef, Html, Selector};
use std::time::Duration;
fn text(root: ElementRef<'_>, s: &str) -> String {
    root.select(&Selector::parse(s).unwrap())
        .next()
        .map(|v| {
            v.text()
                .collect::<String>()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default()
}
fn attr(root: ElementRef<'_>, s: &str, k: &str) -> String {
    root.select(&Selector::parse(s).unwrap())
        .next()
        .and_then(|v| v.attr(k))
        .unwrap_or_default()
        .to_owned()
}
fn capture(s: &str, pattern: &str) -> Option<String> {
    Regex::new(pattern)
        .unwrap()
        .captures(s)
        .map(|c| c[1].replace(',', ""))
}
fn stars(s: &str) -> Option<f64> {
    capture(s, r"([0-5](?:\.\d+)?) out of 5")?.parse().ok()
}
fn reviews(s: &str) -> Option<i32> {
    let raw = s
        .split_whitespace()
        .next()?
        .replace(',', "")
        .to_ascii_lowercase();
    let (number, scale) = if let Some(n) = raw.strip_suffix('k') {
        (n, 1000.)
    } else if let Some(n) = raw.strip_suffix('m') {
        (n, 1000000.)
    } else {
        (raw.as_str(), 1.)
    };
    let n = number.parse::<f64>().ok()? * scale;
    (n.is_finite() && n >= 0. && n <= i32::MAX as f64).then_some(n.round() as i32)
}
fn price(s: &str) -> Option<f64> {
    capture(s, r"\$([\d,]+(?:\.\d\d)?)")?.parse().ok()
}
pub(super) fn asin(raw: &str) -> Option<String> {
    let u = url::Url::parse(raw).ok()?;
    let d = u.domain()?;
    if !matches!(u.scheme(), "http" | "https") || !(d == "amazon.com" || d.ends_with(".amazon.com"))
    {
        return None;
    }
    Some(
        capture(
            u.path(),
            r"(?i)/(?:dp|gp/product|gp/aw/d|exec/obidos/ASIN)/([a-z0-9]{10})(?:/|$)",
        )?
        .to_ascii_uppercase(),
    )
}
fn selected(s: &str) -> Option<f64> {
    let v: Value = serde_json::from_str(s).ok()?;
    for variants in v["sortedDimValuesForAllDims"].as_object()?.values() {
        for variant in variants
            .as_array()
            .into_iter()
            .flatten()
            .filter(|v| v["dimensionValueState"] == "SELECTED")
        {
            for slot in variant["slots"].as_array().into_iter().flatten() {
                let d = &slot["displayData"];
                if d["offerType"] == "newOffer"
                    && let Some(p) = d["priceWithoutCurrencySymbol"]
                        .as_str()
                        .and_then(|s| s.replace(',', "").parse::<f64>().ok())
                        .filter(|p| *p > 0.0)
                {
                    return Some(p);
                }
            }
        }
    }
    None
}
fn facts(s: &str) -> Option<Value> {
    let document = Html::parse_document(s);
    let root = document.root_element();
    let title = text(root, "#productTitle");
    if title.is_empty() {
        return None;
    }
    let available = text(root, "#availability");
    let amount =
        serde_json::from_str::<Value>(&text(root, "#twister-plus-buying-options-price-data"))
            .ok()
            .and_then(|v| v["desktop_buybox_group_1"][0]["priceAmount"].as_f64())
            .filter(|p| *p > 0.)
            .or_else(|| {
                price(&text(
                    root,
                    r#"#aod-ingress-link[href*="condition=NEW"] .a-offscreen"#,
                ))
            })
            .or_else(|| {
                selected(&text(
                    root,
                    r#"script[data-a-state*="desktop-twister-sort-filter-data"]"#,
                ))
            });
    if amount.is_none()
        && !available.to_lowercase().contains("currently unavailable")
        && root
            .select(&Selector::parse("#outOfStock").unwrap())
            .next()
            .is_none()
    {
        return None;
    }
    let urgency = capture(&available, r"(?i)only\s+(\d{1,3})\s+left in stock")
        .map(|n| format!("left:{n}"))
        .or_else(|| {
            capture(
                s,
                r"(?i)lowest price in (?:the )?(?:last |past )?(\d{1,3}) days",
            )
            .or_else(|| capture(s, r"(?i)(\d{1,3})-day low price"))
            .map(|n| format!("low:{n}"))
        });
    let mut byline = text(root, "#bylineInfo");
    if byline.is_empty() {
        byline = capture(s, r#"Visit the ([^<>"]{1,60}?) Store"#).unwrap_or_default()
    }
    let brand = Regex::new(r"(?i)^(Visit the |Brand:\s*)|\s+Store$")
        .unwrap()
        .replace_all(&byline, "");
    let image = ["data-old-hires", "src"]
        .into_iter()
        .find_map(|key| {
            capture(
                &attr(root, "#landingImage", key),
                r"^https://m\.media-amazon\.com/images/I/([\w%+-]+)\.",
            )
        })
        .or_else(|| {
            capture(
                s,
                r#"["']hiRes["']\s*:\s*["']https://m\.media-amazon\.com/images/I/([\w%+-]+)\."#,
            )
        })
        .map(|id| format!("https://m.media-amazon.com/images/I/{id}._AC_SL300_.jpg"));
    let rating = stars(&attr(root, "#acrPopover", "title"));
    let count = reviews(&attr(root, "#acrCustomerReviewText", "aria-label"));
    Some(
        json!({"title":title.chars().take(300).collect::<String>(),"brand":brand.trim().chars().take(120).collect::<String>(),"rating":rating,"reviewCount":count,"price":amount,"image":image,"urgency":urgency}),
    )
}
fn results(s: &str) -> Vec<Value> {
    let doc = Html::parse_document(s);
    doc.select(&Selector::parse("[data-asin]").unwrap()).filter_map(|e|{
 let id=e.attr("data-asin")?;
 if id.len()!=10||!id.bytes().all(|b|b.is_ascii_alphanumeric()){return None}
 let title=text(e,"h2"); if title.is_empty(){return None}
 let heading=text(e,".a-icon-alt");
 let rating=stars(&heading).or_else(||stars(&attr(e,r#"[aria-label*="out of 5"]"#,"aria-label")));
 let count=reviews(&attr(e,r#"[aria-label$="ratings"],[aria-label$="reviews"],[aria-label$="Reviews"]"#,"aria-label")).or_else(||reviews(&text(e,".s-underline-text"))).or_else(||reviews(&text(e,".a-size-small .a-size-base")));
 let amount=price(&text(e,".a-price .a-offscreen"));
 let sponsored=e.attr("class").unwrap_or("").contains("AdHolder")||e.select(&Selector::parse(".puis-sponsored-label").unwrap()).next().is_some()||e.text().any(|t|t.trim()=="Sponsored");
 Some(json!({"asin":id,"title":title,"rating":rating,"reviews":count,"price":amount,"sponsored":sponsored}))
 }).collect()
}
pub(super) struct Reader {
    dir: Option<PathBuf>,
    http: reqwest::Client,
    last: Option<tokio::time::Instant>,
}
impl Reader {
    pub(super) fn new(dir: Option<PathBuf>) -> Result<Self> {
        Ok(Self {
            dir,
            last: None,
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(16))
                .redirect(reqwest::redirect::Policy::none())
                .user_agent("Chronopin/1.0 listing checker")
                .build()?,
        })
    }
    async fn read(&mut self, file: &str, url: url::Url) -> Option<String> {
        const MAX: usize = 20 * 1024 * 1024;
        if let Some(dir) = &self.dir {
            let p = dir.join(file);
            if p.with_extension("404").is_file() {
                return Some(String::new());
            }
            if fs::metadata(&p).ok()?.len() > MAX as u64 {
                return None;
            }
            return fs::read_to_string(p).ok().filter(|s| !s.is_empty());
        }
        if env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
            return None;
        }
        if let Some(at) = self.last {
            tokio::time::sleep_until(at + Duration::from_millis(1500)).await
        }
        self.last = Some(tokio::time::Instant::now());
        let mut res = self
            .http
            .get(url)
            .header("Accept-Language", "en-US")
            .send()
            .await
            .ok()?;
        if res.status() == 404 {
            return Some(String::new());
        }
        if !res.status().is_success() {
            return None;
        }
        let mut data = vec![];
        while let Some(block) = res.chunk().await.ok()? {
            if data.len() + block.len() > MAX {
                return None;
            }
            data.extend_from_slice(&block)
        }
        if data.is_empty() {
            return None;
        }
        Some(String::from_utf8_lossy(&data).into_owned())
    }
    pub(super) async fn listing(&mut self, id: &str) -> Option<Value> {
        let url = url::Url::parse(&format!("https://www.amazon.com/dp/{id}")).ok()?;
        for attempt in 0..4 {
            let page = self.read(&format!("{id}.html"), url.clone()).await?;
            if page.is_empty() {
                return Some(Value::Null);
            }
            if let Some(v) = facts(&page) {
                return Some(v);
            }
            if self.dir.is_some() || attempt == 3 {
                break;
            }
            tokio::time::sleep(Duration::from_secs(3)).await;
        }
        None
    }
    pub(super) async fn search(&mut self, q: &str) -> Option<Vec<Value>> {
        let url = url::Url::parse_with_params("https://www.amazon.com/s", &[("k", q)]).ok()?;
        let hits = results(&self.read(&format!("search-{}.html", hash(q)), url).await?);
        (!hits.is_empty()).then_some(hits)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fixed_host_and_structured_facts() {
        assert_eq!(
            asin("https://www.amazon.com/an-item/dp/ABCDEF1234?tracking=y").as_deref(),
            Some("ABCDEF1234")
        );
        assert_eq!(asin("https://notamazon.com/dp/ABCDEF1234"), None);
        assert!(facts("<div id='productTitle'>Only a title</div>").is_none());
        let f=facts(r#"<div id='productTitle'>Tea &amp; Coffee</div><div id='twister-plus-buying-options-price-data'>{"desktop_buybox_group_1":[{"priceAmount":24.99}]}</div><a id="bylineInfo">Visit the Garden Store</a><i id="acrPopover" title="4.7 out of 5 stars"></i><a id="acrCustomerReviewText" aria-label="2,134 Reviews"></a><img id="landingImage" src="https://m.media-amazon.com/images/I/ABC.jpg"><div id="availability">Only 4 left in stock.</div>"#).unwrap();
        assert_eq!(
            f,
            json!({"title":"Tea & Coffee","price":24.99,"brand":"Garden","rating":4.7,"reviewCount":2134,"urgency":"left:4","image":"https://m.media-amazon.com/images/I/ABC._AC_SL300_.jpg"})
        );
        assert!(
            facts("<div id='productTitle'>Item</div><div id='outOfStock'></div>").unwrap()["price"]
                .is_null()
        );
    }
    #[test]
    fn hits() {
        let hit = results(
            "<div data-asin='ABCDEF1234'><h2>Red Envelopes</h2><span class='a-icon-alt'>4.5 out of 5</span><a aria-label='123 reviews'>123</a><span class='a-price'><i class='a-offscreen'>$23.10</i></span></div>",
        );
        assert_eq!(hit[0]["reviews"], 123);
        assert_eq!(hit[0]["price"], 23.10);
    }
}
