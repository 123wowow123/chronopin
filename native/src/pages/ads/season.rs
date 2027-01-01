use super::*;
use crate::api::calendar::{HOLIDAYS, data};
use chrono::{NaiveDate, Utc};
use rank::Ad;
use std::collections::{BTreeMap, HashSet};
#[path = "window.rs"]
mod window;

pub(super) async fn pool(
    tx: &Transaction<'_>,
    slot: &str,
    pins: &[i32],
    only: Option<&str>,
) -> Result<Vec<Ad>> {
    let active = if let Some(key) = only {
        if !key.starts_with("h:") {
            return Ok(vec![]);
        }
        BTreeMap::new()
    } else if matches!(slot, "pin-side" | "pin-strip") {
        let Some(pin) = pins.first() else {
            return Ok(vec![]);
        };
        let row=tx.query_opt(r#"SELECT ("utcStartDateTime" AT TIME ZONE 'UTC')::date FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL"#,&[pin]).await.map_err(db_error)?;
        let Some(day) = row.and_then(|r| r.get::<_, Option<NaiveDate>>(0)) else {
            return Ok(vec![]);
        };
        window::active(&HOLIDAYS, day, 0, 0)
            .into_keys()
            .map(|k| (k, 0))
            .collect()
    } else {
        window::active(&HOLIDAYS, Utc::now().date_naive(), 45, 7)
    };
    if active.is_empty() && only.is_none() {
        return Ok(vec![]);
    }
    let ids = active.keys().cloned().collect::<Vec<_>>();
    let rows=tx.query(r#"SELECT jsonb_build_object('key','h:'||id,'kind','product','weight',1,'url',url,'title',title,'brand',brand,'company',brand,'rating',rating,'reviews',"reviewCount",'price',price,'imageUrl',image,'holiday',holiday,'tier',tier,'store','US','program',null,'pinId',null,'category',null,'urgency',null) FROM "HolidayAd"
 WHERE status='ok' AND (holiday=ANY($1::text[]) OR 'h:'||id=$2::text) ORDER BY id"#,&[&ids,&only]).await.map_err(db_error)?;
    Ok(rows
        .iter()
        .filter_map(|r| {
            let mut row: Value = r.get(0);
            row["offset"] = active
                .get(field(&row, "holiday"))
                .copied()
                .unwrap_or_default()
                .into();
            Ad::new(row)
        })
        .collect())
}
fn weighted<'a, T>(v: &[&'a T], w: impl Fn(&T) -> f64, roll: f64) -> Option<&'a T> {
    let mut left = roll * v.iter().map(|x| w(x)).sum::<f64>();
    for &x in v {
        left -= w(x);
        if left < 0. {
            return Some(x);
        }
    }
    v.last().copied()
}
fn proximity(offset: i64) -> f64 {
    match offset.unsigned_abs() {
        ..=3 => 4.,
        4..=10 => 2.,
        _ => 1.,
    }
}
pub(super) fn pick<'a>(
    pool: &'a [Ad],
    n: usize,
    avoid: &HashSet<String>,
    initial: &[&Ad],
    mut random: impl FnMut() -> f64,
) -> Vec<&'a Ad> {
    let mut groups = BTreeMap::<&str, Vec<&Ad>>::new();
    for ad in pool {
        if !initial
            .iter()
            .any(|p| p.product == ad.product || p.variant(ad))
        {
            groups
                .entry(field(&ad.data, "holiday"))
                .or_default()
                .push(ad)
        }
    }
    let fresh = |ad: &&Ad| !avoid.contains(&ad.product);
    let mut groups = groups.values().collect::<Vec<_>>();
    if groups.iter().any(|g| g.iter().any(fresh)) {
        groups.retain(|g| g.iter().any(fresh))
    }
    let Some(group) = weighted(
        &groups,
        |g| proximity(g[0].data["offset"].as_i64().unwrap_or_default()),
        random(),
    ) else {
        return vec![];
    };
    let tiers = ["value", "mid", "premium"];
    let mut order = tiers
        .into_iter()
        .filter(|t| group.iter().any(|a| a.data["tier"] == *t))
        .collect::<Vec<_>>();
    for i in (1..order.len()).rev() {
        order.swap(i, (random() * (i + 1) as f64) as usize)
    }
    let mut picks: Vec<&Ad> = vec![];
    for band in order
        .into_iter()
        .map(Some)
        .chain(std::iter::repeat_n(None, n))
    {
        if picks.len() >= n {
            break;
        }
        let mut choices = group
            .iter()
            .copied()
            .filter(|a| {
                band.is_none_or(|t| a.data["tier"] == t)
                    && !picks.iter().any(|p| p.product == a.product || p.variant(a))
            })
            .collect::<Vec<_>>();
        if choices.iter().any(fresh) {
            choices.retain(fresh)
        }
        if let Some(ad) = weighted(&choices, |a| a.quality, random()) {
            picks.push(ad)
        }
    }
    picks.sort_by_key(|ad| tiers.iter().position(|t| ad.data["tier"] == *t));
    picks
}
pub(super) fn label(ad: &mut Value, lang: &str) {
    let id = field(ad, "holiday");
    let name = field(&HOLIDAYS["defs"][id], "name");
    ad["holiday"] = if name.is_empty() {
        Value::Null
    } else {
        let label = if lang == "en" {
            None
        } else {
            data(&format!("culturalDays.{lang}"))
                .ok()
                .and_then(|l| l[name].as_str())
                .filter(|s| !s.is_empty())
        };
        label.unwrap_or(name).into()
    };
    for k in ["offset", "tier"] {
        ad.as_object_mut().unwrap().remove(k);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn holiday_draw() {
        let ad = |id: i32, brand: &str, band: &str, event: &str| {
            Ad::new(json!({"key":format!("h:{id}"),"url":format!("https://www.amazon.com/dp/B00000000{id}"),"brand":brand,"kind":"product","weight":1,"reviews":40,"rating":4.5,"tier":band,"holiday":event})).unwrap()
        };
        let pool = [
            ad(1, "A", "premium", "christmas"),
            ad(2, "B", "mid", "christmas"),
            ad(3, "C", "value", "christmas"),
            ad(4, "A", "premium", "christmas"),
            ad(5, "D", "mid", "diwali"),
        ];
        let avoid = HashSet::from([pool[4].product.clone()]);
        let picked = pick(&pool, 6, &avoid, &[], || 0.99);
        assert_eq!(
            picked
                .iter()
                .map(|a| field(&a.data, "tier"))
                .collect::<Vec<_>>(),
            ["value", "mid", "premium"]
        );
        assert!(picked.iter().all(|a| a.data["holiday"] == "christmas"));
        let mut shown = picked[0].data.clone();
        label(&mut shown, "en");
        assert!(field(&shown, "holiday").starts_with("Christmas"));
        assert!(shown.get("tier").is_none());
        assert_eq!(proximity(-3), 4.);
        assert_eq!(proximity(4), 2.);
        assert_eq!(proximity(8), 2.);
        assert_eq!(proximity(-10), 2.);
        assert_eq!(proximity(11), 1.);
        assert_eq!(proximity(12), 1.);
    }
}
