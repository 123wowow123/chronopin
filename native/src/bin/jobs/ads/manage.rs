use super::*;
use identity::{brand, same, words};
pub(super) fn str_at<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}
fn variant(a: &Value, b: &Value) -> bool {
    if !same(&brand(str_at(a, "brand")), &brand(str_at(b, "brand"))) {
        return false;
    }
    if a["reviewCount"].as_i64().unwrap_or_default() > 0
        && a["reviewCount"] == b["reviewCount"]
        && a["rating"] == b["rating"]
    {
        return true;
    }
    let tokens = |v: &Value| {
        words(str_at(v, "title"))
            .split_whitespace()
            .filter(|w| !w.bytes().all(|b| b.is_ascii_digit()))
            .map(str::to_owned)
            .collect::<HashSet<_>>()
    };
    let x = tokens(a);
    let y = tokens(b);
    let n = x.len().min(y.len());
    n >= 3 && x.intersection(&y).count() * 5 >= 4 * n
}
fn problem(v: &Value, table: &str, id: &str, refresh: bool) -> Option<String> {
    static NICHE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(blu-?ray|dvd|manga|manhwa|light novel|vol(?:ume|\.)?\s*\d+|kindle edition|ebook)\b").unwrap()
    });
    let holiday = table == "HolidayAd";
    let product = table == "ProductAd";
    let stars = if holiday {
        4.0
    } else if product && id == "B0B89P16MC" {
        4.2
    } else {
        4.3
    };
    let needed = if holiday {
        5
    } else if NICHE.is_match(str_at(v, "title")) {
        30
    } else {
        100
    };
    if v.is_null() {
        return Some("Amazon has no such listing (404).".into());
    }
    if v["price"].as_f64().is_none_or(|p| p <= 0.) {
        return Some("out of stock or no buy-box price".into());
    }
    if str_at(v, "brand").is_empty() {
        return Some("no brand on the listing".into());
    }
    let (Some(rating), Some(count)) = (v["rating"].as_f64(), v["reviewCount"].as_i64()) else {
        return Some("no reviews yet".into());
    };
    if count < needed {
        return Some(format!("only {count} reviews (need {needed})"));
    }
    if rating < stars {
        return Some(format!("rated {rating} (need {stars})"));
    }
    if (product || !refresh && !holiday) && v["image"].is_null() {
        return Some("no product image on the listing".into());
    }
    None
}
pub(super) async fn action(
    tx: &tokio_postgres::Transaction<'_>,
    run: Option<i32>,
    tool: &str,
    pin: Option<i32>,
    title: &str,
    detail: &str,
) -> Result<()> {
    if let Some(run) = run {
        let v = json!([{"tool":tool,"at":chrono::Utc::now(),"pinId":pin,"title":title,"detail":detail}]);
        if tx.execute(r#"UPDATE "JobRun" SET actions=actions||$2::jsonb WHERE id=$1 AND status='running'"#,&[&run,&v]).await?!=1{return Err("Job already closed".into())}
    }
    Ok(())
}
impl Ads {
    async fn save(self, tx: &tokio_postgres::Transaction<'_>, v: &Value) -> Result<Value> {
        let (fields, keys, extra) = match self.table {
            "PinAd" => (r#""pinId","#, r#""pinId",asin"#, ""),
            "HolidayAd" => ("holiday,tier,", "holiday,asin", "tier=excluded.tier,"),
            "ProductAd" => ("categories,", "asin", "categories=excluded.categories,"),
            _ => unreachable!(),
        };
        let table = self.table;
        let sql = format!(
            r#"INSERT INTO "{table}" AS a ({fields}asin,url,title,brand,price,rating,"reviewCount",image,urgency)
 SELECT {fields}asin,url,title,brand,price,rating,"reviewCount",image,urgency FROM jsonb_populate_record(NULL::"{table}",$1::jsonb)
 ON CONFLICT ({keys}) DO UPDATE SET {extra}title=excluded.title,brand=excluded.brand,price=excluded.price,rating=excluded.rating,"reviewCount"=excluded."reviewCount",image=coalesce(excluded.image,a.image),urgency=excluded.urgency,status='ok',problem=NULL,"checkedDateTime"=now()
 RETURNING to_jsonb(a)"#
        );
        Ok(tx.query_one(&sql, &[&v]).await?.get(0))
    }
    pub(super) async fn add(
        self,
        db: &mut Client,
        reader: &mut Reader,
        v: &Value,
        run: Option<i32>,
        tool: &str,
    ) -> Result<Value> {
        let Some(id) = listing::asin(str_at(v, "url")) else {
            return Ok(json!({"rejected":"Not an amazon.com product link (/dp/<ASIN>)."}));
        };
        let holiday = str_at(v, "holiday");
        let pin = v["pinId"]
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .filter(|n| *n > 0);
        if self.table == "HolidayAd" && SHOPS.get(holiday).is_none() {
            return Ok(json!({"rejected":"Holiday has no shop searches"}));
        }
        let company = if self.table == "PinAd" {
            let Some(row)=db.query_opt(r#"SELECT c.name::text FROM "Pin" p LEFT JOIN "Company" c ON p."companyId"=c.id WHERE p.id=$1 AND p."utcDeletedDateTime" IS NULL"#,&[&pin]).await?else{return Ok(json!({"rejected":"No live pin"}))};
            row.get::<_, Option<String>>(0).unwrap_or_default()
        } else {
            String::new()
        };
        let Some(mut facts) = reader.listing(&id).await else {
            return Ok(json!({"rejected":"The listing could not be read. Try again later."}));
        };
        if let Some(reason) = problem(&facts, self.table, &id, false) {
            return Ok(json!({"rejected":reason}));
        }
        facts["asin"] = id.clone().into();
        facts["url"] = format!("https://www.amazon.com/dp/{id}").into();
        facts["pinId"] = v["pinId"].clone();
        facts["categories"] = v["categories"].clone();
        let tx = db.transaction().await?;
        if self.table == "HolidayAd" {
            tx.query_one(
                "SELECT pg_advisory_xact_lock(hashtext($1)::bigint)",
                &[&holiday],
            )
            .await?;
            for r in tx
                .query(
                    r#"SELECT to_jsonb(a) FROM "HolidayAd" a WHERE holiday=$1 AND asin<>$2"#,
                    &[&holiday, &id],
                )
                .await?
            {
                let old: Value = r.get(0);
                if variant(&old, &facts) {
                    return Ok(json!({"rejected":format!("Already advertised as {}",old["asin"])}));
                }
            }
            facts["holiday"] = holiday.into();
            facts["tier"] = stock::tier(holiday, &facts).into();
        }
        let added = self.save(&tx, &facts).await?;
        action(
            &tx,
            run,
            tool,
            pin,
            str_at(&facts, "title"),
            &format!(
                "{holiday} {} {} ({}, {} stars / {} reviews)",
                str_at(&facts, "tier"),
                str_at(v, "reason"),
                str_at(&facts, "brand"),
                facts["rating"],
                facts["reviewCount"]
            ),
        )
        .await?;
        tx.commit().await?;
        if let Some(id) = added["id"].as_i64() {
            self.auto(db, &[id as i32]).await;
        }
        let mut output = json!({"added":added});
        if self.table == "PinAd" {
            output["brandMatchesPin"] =
                same(&brand(&company), &brand(str_at(&facts, "brand"))).into()
        }
        Ok(output)
    }
    pub(super) async fn check(
        self,
        db: &mut Client,
        reader: &mut Reader,
        all: bool,
        limit: i64,
    ) -> Result<Value> {
        let table = self.table;
        let live = if table == "PinAd" {
            r#"JOIN "Pin" p ON p.id=a."pinId" AND p."utcDeletedDateTime" IS NULL"#
        } else {
            ""
        };
        let photo = if table == "PinAd" {
            " OR a.image IS NULL"
        } else {
            ""
        };
        let sql = format!(
            r#"SELECT to_jsonb(a) FROM "{table}" a {live} WHERE $1::bool OR a."checkedDateTime"<now()-interval '11 hours' {photo} ORDER BY a."checkedDateTime",a.id LIMIT $2"#
        );
        let rows = db.query(&sql, &[&all, &limit]).await?;
        let mut refreshed = vec![];
        let mut broken = vec![];
        let mut ok = 0;
        let mut unread = 0;
        for r in &rows {
            let mut row: Value = r.get(0);
            let id: i32 = serde_json::from_value(row["id"].clone())?;
            let Some(asin) = listing::asin(str_at(&row, "url")).filter(|asin| row["asin"] == *asin)
            else {
                unread += 1;
                continue;
            };
            let Some(facts) = reader.listing(&asin).await else {
                unread += 1;
                continue;
            };
            let tx = db.transaction().await?;
            if tx.query_opt(&format!(r#"SELECT 1 FROM "{table}" a WHERE id=$1 AND to_jsonb(a)=$2::jsonb FOR UPDATE"#),&[&id,&row]).await?.is_none(){unread+=1;continue}
            if let Some(why) = problem(&facts, table, &asin, true) {
                tx.execute(&format!(r#"UPDATE "{table}" SET status='broken',problem=$2,"checkedDateTime"=now() WHERE id=$1"#),&[&id,&why]).await?;
                if table == "ProductAd" {
                    broken.push(json!({"id":id,"problem":why}))
                } else if row["status"] != "broken" {
                    let mut problem =
                        json!({"adId":id,"title":row["title"],"url":row["url"],"problem":why});
                    let k = if table == "HolidayAd" {
                        "holiday"
                    } else {
                        "pinId"
                    };
                    problem[k] = row[k].clone();
                    broken.push(problem)
                }
            } else {
                row.as_object_mut()
                    .unwrap()
                    .extend(facts.as_object().unwrap().clone());
                if table == "HolidayAd" {
                    row["tier"] = stock::tier(str_at(&row, "holiday"), &row).into()
                }
                self.save(&tx, &row).await?;
                refreshed.push(id);
                ok += 1;
            }
            tx.commit().await?;
        }
        self.auto(db, &refreshed).await;
        let key = if table == "ProductAd" {
            "broken"
        } else {
            "newlyBroken"
        };
        Ok(json!({"checked":rows.len(),"ok":ok,"unread":unread,(key):broken}))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn thresholds() {
        let mut v = json!({"brand":"Bandai","price":1.0,"rating":4.2,"reviewCount":100,"title":"Gundam Mini Kit","image":"abc"});
        assert!(problem(&v, "PinAd", "x", false).is_some());
        assert!(problem(&v, "ProductAd", "B0B89P16MC", false).is_none());
        v["reviewCount"] = 5.into();
        assert!(problem(&v, "HolidayAd", "x", false).is_none());
        v["reviewCount"] = 30.into();
        v["rating"] = 4.4.into();
        v["title"] = "Gundam Manga".into();
        assert!(problem(&v, "PinAd", "x", false).is_none());
        assert!(variant(
            &v,
            &json!({"brand":"Bandai Namco","reviewCount":30,"rating":4.4})
        ));
    }
}
