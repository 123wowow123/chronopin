// Shared by the live regional slots and the offline relevance audit.
use regex::Regex;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};
use tokio_postgres::{Error, Transaction};
#[path = "identity.rs"]
mod identity;
use identity::{brand, same, words};
const POOL: &str = r#"WITH candidates AS (
 SELECT 'ad:'||a.id AS key,a.kind::text,a.program::text,a.url::text,NULL::text AS title,NULL::int AS "pinId",NULL::float8 AS price,NULL::text AS "imageUrl",NULL::text AS brand,NULL::float8 AS rating,NULL::text AS urgency,a.categories[1]::text AS category,a.weight::float8 AS weight,a.categories::text[] AS topics,NULL::text AS company,a."rewardUsd"::float8 AS reward,NULL::int AS reviews,a.store::text AS store,(($1::int IS NOT NULL) AND (a."targetAgeFrom" IS NOT NULL OR a."targetAgeTo" IS NOT NULL) AND $1 BETWEEN coalesce(a."targetAgeFrom",0) AND coalesce(a."targetAgeTo",200)) AS targeted
 FROM "Ad" a WHERE active AND weight>0 AND ($2::text IS NOT NULL OR store=$4::text OR (store='US' AND a.url~*'^https?://(www\.|m\.)?ebay\.com/')) AND ($1::int IS NULL OR $1>=a."minAge")
 UNION ALL SELECT 'p:'||a.id,'product',NULL,a.url,a.title,a."pinId",a.price,a.image,a.brand,a.rating,a.urgency,NULL,1.5,NULL,a.brand,NULL,a."reviewCount",'US',false
 FROM "PinAd" a JOIN "Pin" p ON p.id=a."pinId" WHERE p."utcDeletedDateTime" IS NULL AND a.status='ok' AND a.image IS NOT NULL
 UNION ALL SELECT 'm:'||m.id,'product',NULL,m.url,coalesce(nullif(p."productName",''),p.title),m."pinId",m.price,NULL,m.brand,m.rating,NULL,NULL,1,NULL,c.name::text,NULL,m."reviewCount",'US',false
 FROM "Merchant" m JOIN "Pin" p ON p.id=m."pinId" LEFT JOIN "Company" c ON c.id=p."companyId"
 WHERE p."utcDeletedDateTime" IS NULL AND m.url~*'^https?://(www\.|smile\.)?amazon\.com/' AND m.url!~*'/gp/video/'
 UNION ALL SELECT 's:'||s.id,'product',NULL,s.url,s.title,NULL,s.price,s.image,s.brand,s.rating,s.urgency,s.categories[1],1.5,s.categories,s.brand,NULL,s."reviewCount",'US',false
 FROM "ProductAd" s WHERE s.status='ok' AND s.image IS NOT NULL)
 SELECT (to_jsonb(c)-'topics')||jsonb_build_object('topics',coalesce(c.topics,(SELECT array_agg(t.name::text ORDER BY t.id) FROM "PinTag" t WHERE t."pinId"=c."pinId"),'{}'))
 FROM candidates c WHERE ($5::bool OR kind<>'product' OR $2 IS NOT NULL) AND ($2::text IS NULL OR key=$2) AND NOT key=ANY($3::text[]) ORDER BY key"#;
const CONTEXT: &str = r#"SELECT p.id,c.name::text,coalesce(array_agg(t.name::text) FILTER(WHERE t.kind='category'),'{}'),coalesce(array_agg(t.name::text) FILTER(WHERE t.kind<>'category'),'{}')
 FROM "Pin" p LEFT JOIN "Company" c ON c.id=p."companyId" LEFT JOIN "PinTag" t ON t."pinId"=p.id WHERE p."utcDeletedDateTime" IS NULL AND ($1::int[] IS NULL OR p.id=ANY($1)) GROUP BY p.id,c.name ORDER BY p.id"#;
pub(super) async fn inventory(
    tx: &Transaction<'_>,
    age: Option<i32>,
    only: Option<&str>,
    avoid: &[&str],
    store: &str,
    products: bool,
) -> Result<Vec<Ad>, Error> {
    Ok(tx
        .query(POOL, &[&age, &only, &avoid, &store, &products])
        .await?
        .into_iter()
        .filter_map(|r| Ad::new(r.get(0)))
        .collect())
}
pub(super) async fn contexts(tx: &Transaction<'_>, ids: Option<&[i32]>) -> Result<Vec<Pin>, Error> {
    Ok(tx
        .query(CONTEXT, &[&ids])
        .await?
        .into_iter()
        .map(|r| {
            Pin::new(
                r.get(0),
                r.get::<_, Option<&str>>(1).unwrap_or_default(),
                r.get(2),
                r.get(3),
            )
        })
        .collect())
}
fn field<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}
fn topic(name: &str) -> String {
    let n = name.to_lowercase();
    match n.trim() {
        "sneaker" | "sneakers" | "shoe" | "footwear" => "shoes",
        "watch" | "smartwatch" | "smartwatches" => "watches",
        "book" | "books" => "literature",
        "bricks" | "lego sets" | "building sets" => "lego",
        "game" | "games" | "video games" => "gaming",
        "movies" | "film" | "films" => "movie",
        "television" => "tv",
        s => s,
    }
    .to_string()
}
pub(super) static PROGRAMS: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("programs.json")).unwrap());
fn seller(program: &str) -> &str {
    let ad = &PROGRAMS[program];
    ad["brand"]
        .as_str()
        .or_else(|| ad["title"].as_str())
        .unwrap_or_default()
}
pub(super) struct Pin {
    pub id: i32,
    #[allow(dead_code)] // Used by the diagnostic binary.
    pub categories: Vec<String>,
    company: String,
    names: HashSet<String>,
    tags: HashSet<String>,
}
impl Pin {
    pub(super) fn merge(pins: &mut Vec<Self>) {
        let Some(mut first) = pins.pop() else { return };
        first.id = -1;
        for pin in pins.drain(..) {
            if first.company != pin.company {
                first.company.clear()
            }
            first.names.extend(pin.names);
            first.tags.extend(pin.tags);
            first.categories.extend(pin.categories);
        }
        pins.push(first)
    }
    pub(super) fn new(id: i32, company: &str, categories: Vec<String>, tags: Vec<String>) -> Self {
        let useful = |s: &String| {
            !matches!(
                s.as_str(),
                "release"
                    | "launch"
                    | "announcement"
                    | "debut"
                    | "premiere"
                    | "opening"
                    | "update"
                    | "delay"
            )
        };
        let tags: HashSet<_> = tags.iter().map(|s| topic(s)).filter(useful).collect();
        let names = categories
            .iter()
            .map(|s| topic(s))
            .filter(useful)
            .chain(tags.iter().cloned())
            .collect();
        Self {
            id,
            company: brand(company),
            categories,
            names,
            tags,
        }
    }
}
pub(super) struct Ad {
    pub data: Value,
    pub category: String,
    pub product: String,
    topics: HashSet<String>,
    company: String,
    kind: String,
    maker: String,
    reviews: i64,
    words: HashSet<String>,
    weight: f64,
    boost: f64,
    reward_known: bool,
    pub(super) quality: f64,
    chosen: bool,
    pin: Option<i32>,
}
impl Ad {
    pub(super) fn new(mut data: Value) -> Option<Self> {
        static ASIN: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?i)/(?:dp|gp/product|gp/aw/d|exec/obidos/ASIN)/([A-Z0-9]{10})(?:/|$)")
                .unwrap()
        });
        static WATCH: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(?i)\b(?:watches|watch|smartwatch)\b").unwrap());
        static SHOE: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(?i)\b(?:sneakers?|shoes?|footwear)\b").unwrap());
        let url = url::Url::parse(field(&data, "url")).ok()?;
        if !matches!(url.scheme(), "http" | "https")
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return None;
        }
        let program = &PROGRAMS[field(&data, "program")];
        if !program.is_null() {
            data["title"] = program["title"].clone();
            data["brand"] = program["brand"].clone();
        }
        if data["kind"] == "product" && data["category"].is_null() {
            data["category"] = data["topics"][0].clone()
        }
        if data["kind"] == "product" && data["brand"].is_null() {
            data["brand"] = data["company"].clone()
        }
        let key = field(&data, "key");
        let product = url
            .domain()
            .filter(|d| *d == "amazon.com" || d.ends_with(".amazon.com"))
            .and_then(|_| ASIN.captures(url.path()))
            .map(|m| format!("asin:{}", m[1].to_uppercase()))
            .unwrap_or_else(|| key.into());
        let chosen = key.starts_with("p:");
        let kind = field(&data, "kind").to_string();
        let name = field(&data, "program");
        let title = field(&data, "title");
        let labels = data["topics"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(topic)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>();
        let mut topics = labels.iter().cloned().collect::<HashSet<_>>();
        let category = if kind == "watch" || topics.contains("watches") || WATCH.is_match(title) {
            "watches".into()
        } else if kind == "sneaker" || topics.contains("shoes") || SHOE.is_match(title) {
            "shoes".into()
        } else if matches!(kind.as_str(), "lego" | "business" | "hunting") {
            kind.clone()
        } else {
            labels.first().cloned().unwrap_or_else(|| {
                if name.is_empty() {
                    "products".into()
                } else {
                    topic(name)
                }
            })
        };
        topics.insert(category.clone());
        let company = brand(data["company"].as_str().unwrap_or_else(|| seller(name)));
        let maker = data["brand"]
            .as_str()
            .map(brand)
            .unwrap_or_else(|| company.clone());
        let reviews = data["reviews"].as_i64().unwrap_or_default();
        let words = words(title)
            .split_whitespace()
            .filter(|s| !s.bytes().all(|c| c.is_ascii_digit()))
            .map(str::to_owned)
            .collect();
        let weight = data["weight"].as_f64().filter(|w| *w > 0.)?;
        let share = match kind.as_str() {
            "special" => 4.,
            "tradein" | "bonus" | "product" => 2.,
            "sponsored" => 3.,
            _ => 1.,
        };
        let reward = data["reward"]
            .as_f64()
            .filter(|r| *r > 0.)
            .map(|r| (r / 10.).sqrt().clamp(0.75, 1.5))
            .unwrap_or(1.);
        let quality = data["rating"]
            .as_f64()
            .filter(|s| *s > 0.)
            .map(|s| {
                2f64.powf((s - 4.3) * 2.).clamp(0.5, 2.)
                    * ((data["reviews"].as_f64().unwrap_or_default() + 10.).log10() / 3.)
                        .clamp(0.5, 1.6)
            })
            .unwrap_or(1.);
        let pin = data["pinId"].as_i64().map(|n| n as i32);
        let reward_known = data["reward"].is_number();
        let target = if data["targeted"] == true { 2. } else { 1. };
        for k in [
            "topics", "company", "weight", "reward", "reviews", "targeted",
        ] {
            data.as_object_mut()?.remove(k);
        }
        Some(Self {
            data,
            product,
            category,
            topics,
            company,
            kind,
            maker,
            reviews,
            words,
            weight,
            boost: share * reward * quality * target,
            quality,
            reward_known,
            pin,
            chosen,
        })
    }
    pub(super) fn personalize(&mut self, preference: &Value, lift: f64) {
        let affinity = |k: &str, company: bool| {
            preference[k]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|v| {
                    let name = field(v, "name");
                    if company {
                        !self.company.is_empty() && brand(name) == self.company
                    } else {
                        self.topics.contains(&topic(name))
                    }
                })
                .filter_map(|v| v["share"].as_f64())
                .sum::<f64>()
                .clamp(0., 1.)
        };
        self.boost *=
            lift * (1. + 2. * (affinity("companies", true) + affinity("categories", false)));
    }
    pub(super) fn variant(&self, other: &Self) -> bool {
        if self.kind != "product" || other.kind != "product" || !same(&self.maker, &other.maker) {
            return false;
        }
        if self.reviews > 0
            && self.reviews == other.reviews
            && self.data["rating"] == other.data["rating"]
        {
            return true;
        }
        let n = self.words.len().min(other.words.len());
        n >= 3 && self.words.intersection(&other.words).count() * 5 >= n * 4
    }
    pub(super) fn allowed(&self, pins: &[Pin]) -> bool {
        self.chosen || !pins.iter().any(|p| self.pin == Some(p.id))
    }
    fn relevance(&self, pins: &[Pin]) -> (bool, usize, bool, usize) {
        pins.iter()
            .map(|p| {
                let own = self.chosen && self.pin == Some(p.id);
                let matched = same(&self.company, &p.company);
                let tags = self.topics.intersection(&p.tags).count();
                let total = self.topics.intersection(&p.names).count();
                (
                    own,
                    tags,
                    matched,
                    3 * (total.min(2) + tags.min(2))
                        + 4 * usize::from(matched)
                        + usize::from(own) * if matched { 20 } else { 12 },
                )
            })
            .max()
            .unwrap_or_default()
    }
    #[allow(dead_code)] // Used by the diagnostic binary.
    pub(super) fn related(&self, pins: &[Pin]) -> bool {
        self.relevance(pins).3 > 0
    }
}
#[allow(dead_code)]
pub(super) fn pick<'a>(
    inventory: &'a [Ad],
    pins: &[Pin],
    n: usize,
    random: impl FnMut() -> f64,
) -> Vec<&'a Ad> {
    choose(inventory, pins, n, &[], &HashSet::new(), random)
}
pub(super) fn choose<'a>(
    inventory: &'a [Ad],
    pins: &[Pin],
    n: usize,
    initial: &[&'a Ad],
    avoid: &HashSet<String>,
    mut random: impl FnMut() -> f64,
) -> Vec<&'a Ad> {
    let mut totals = HashMap::new();
    let allowed = inventory
        .iter()
        .filter(|ad| ad.allowed(pins))
        .collect::<Vec<_>>();
    for a in &allowed {
        *totals.entry(&a.kind).or_insert(0.) += a.weight;
    }
    let mut programs = allowed.iter().filter(|a| a.kind != "product");
    let equal = programs.next().is_some_and(|first| {
        !first.reward_known && programs.all(|a| !a.reward_known && a.weight == first.weight)
    });
    let mut scored = allowed
        .into_iter()
        .map(|a| {
            let (own, tags, brand, r) = a.relevance(pins);
            let adjust = if equal && a.kind != "product" {
                let share = match a.kind.as_str() {
                    "special" => 4.,
                    "bonus" | "tradein" => 2.,
                    _ => 1.,
                };
                share * a.weight / totals[&a.kind]
            } else {
                1.
            };
            let score = -(1. - random()).ln() * adjust * totals[&a.kind]
                / (a.weight * a.boost * (1 + r) as f64);
            (a, own, tags, brand, r > 0, score)
        })
        .collect::<Vec<_>>();
    scored.sort_by(|a, b| {
        (b.1, b.2, b.3, b.4)
            .cmp(&(a.1, a.2, a.3, a.4))
            .then(a.5.total_cmp(&b.5))
    });
    let mut counts = HashMap::new();
    let mut seen = HashSet::new();
    for a in initial {
        *counts.entry(&a.category).or_insert(0) += 1;
        seen.insert(&a.product);
    }
    let mut picks: Vec<&Ad> = vec![];
    for _ in 0..n {
        let cap = if n + initial.len() <= 2 { 1 } else { 2 };
        let Some((a, ..)) = scored
            .iter()
            .filter(|(a, ..)| !seen.contains(&a.product))
            .min_by_key(|(a, _, _, _, related, _)| {
                let used = counts.get(&a.category).copied().unwrap_or(0);
                (
                    used >= cap,
                    avoid.contains(&a.product),
                    !*related,
                    initial
                        .iter()
                        .chain(picks.iter())
                        .any(|prior| a.variant(prior)),
                    used,
                )
            })
        else {
            break;
        };
        *counts.entry(&a.category).or_insert(0) += 1;
        seen.insert(&a.product);
        picks.push(*a);
    }
    picks
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prefer_distinct_families_before_filling_slots() {
        let ads=["Pocket Daily Journal 1 Pack","Pocket Daily Journal 8 Pack","Undated Sketch Pad"].into_iter().enumerate().map(|(i,title)|Ad::new(serde_json::json!({"key":format!("s:{i}"),"brand":"Hélios Inc.","url":format!("https://example.org/{i}"),"title":title,"kind":"product","weight":1})).unwrap()).collect::<Vec<_>>();
        let chosen = pick(&ads, &[], 3, || 0.5);
        assert_eq!(chosen.len(), 3);
        assert_eq!(chosen[1].product, "s:2");
        assert!(same(&brand("HELIOS"), &ads[0].maker));
    }
}
