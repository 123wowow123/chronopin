use super::*;
use chrono::{Datelike, NaiveDate, Utc};
use std::collections::BTreeSet;
#[path = "../../pages/sky.rs"]
mod sky;
const SIGNS: [&str; 12] = [
    "capricorn",
    "aquarius",
    "pisces",
    "aries",
    "taurus",
    "gemini",
    "cancer",
    "leo",
    "virgo",
    "libra",
    "scorpio",
    "sagittarius",
];
fn sign(d: NaiveDate) -> &'static str {
    let today = d.month() * 100 + d.day();
    let start = [
        120, 219, 321, 420, 521, 621, 723, 823, 923, 1023, 1122, 1222,
    ];
    SIGNS[start.partition_point(|&key| key <= today) % 12]
}
pub(super) async fn needed(db: &Client) -> Result<Value> {
    let now = Utc::now().date_naive();
    let days = vec![now, now.succ_opt().ok_or("Missing next day")?];
    let mut have = BTreeSet::new();
    for r in db
        .query(
            r#"SELECT day,transits FROM "TransitHoroscope" WHERE day=ANY($1::date[])
UNION ALL SELECT day,sign FROM "DailyHoroscope" WHERE day=ANY($1::date[])"#,
            &[&days],
        )
        .await?
    {
        have.insert((r.get::<_, NaiveDate>(0), r.get::<_, String>(1)));
    }
    let mut groups = BTreeMap::new();
    for row in db.query(r#"SELECT u.birthday::date,jsonb_build_object('time',to_char(b."birthTime",'HH24:MI'),'timeZone',b."birthTimeZone",'latitude',b."birthLatitude",'longitude',b."birthLongitude")
 FROM "User" u LEFT JOIN "UserBirth" b ON b."userId"=u.id WHERE u."utcDeletedDateTime" IS NULL AND u.birthday IS NOT NULL"#,&[]).await?{
let birth:NaiveDate=row.get(0);
let chart:Value=row.get(1);
for &day in &days{
let (mut key,aspects)=sky::transits(birth,&chart,day);
let fallback=key.is_empty();
if fallback{key=sign(birth).to_owned()}
if have.contains(&(day,key.clone())){continue}
let (count,_)=groups.entry((day,key)).or_insert((0_usize,if fallback{None}else{Some(aspects)}));
*count+=1;
}
}
    let mut signs = vec![];
    let mut transits = vec![];
    for ((day, key), (users, details)) in groups {
        if let Some(list) = details {
            let aspects = list
                .iter()
                .map(|a| {
                    format!(
                        "{} {} natal {} (orb {}°)",
                        a["planet"].as_str().unwrap_or_default(),
                        a["aspect"].as_str().unwrap_or_default(),
                        a["natal"].as_str().unwrap_or_default(),
                        a["orb"]
                    )
                })
                .collect::<Vec<_>>();
            transits.push(json!({"day":day,"key":key,"users":users,"aspects":aspects}));
        } else {
            signs.push(json!({"day":day,"sign":key,"users":users}));
        }
    }
    for rows in [&mut signs, &mut transits] {
        rows.sort_by_key(|v| std::cmp::Reverse(v["users"].as_u64()));
    }
    Ok(
        json!({"days":days,"signs":signs,"transits":transits,"totalMissing":signs.len()+transits.len()}),
    )
}
pub(super) async fn save(db: &mut Client, id: i32, v: &Value) -> Result<Value> {
    let day = string(v, "day")?.parse::<NaiveDate>()?;
    let text = string(v, "text")?.trim();
    if text.is_empty() {
        return Err("Empty reading".into());
    }
    let sign = v["sign"].as_str().unwrap_or_default().to_ascii_lowercase();
    let (key, sql) = if let Some(key) = v["transits"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        (
            key,
            r#"INSERT INTO "TransitHoroscope"(transits,day,text) VALUES($1,$2,$3) ON CONFLICT(transits,day) DO UPDATE SET text=excluded.text"#,
        )
    } else if SIGNS.contains(&sign.as_str()) {
        (
            sign.as_str(),
            r#"INSERT INTO "DailyHoroscope"(sign,day,text) VALUES($1,$2,$3) ON CONFLICT(sign,day) DO UPDATE SET text=excluded.text"#,
        )
    } else {
        return Err("Invalid sun sign".into());
    };
    let tx = db.transaction().await?;
    tx.execute(sql, &[&key, &day, &text]).await?;
    let action =
        json!([{"at":stamp(),"tool":"save_horoscope","detail":cut(&format!("{key} {day}"),120)}]);
    if tx
        .execute(
            r#"UPDATE "JobRun" SET actions=actions||$2::jsonb WHERE id=$1 AND status='running'"#,
            &[&id, &action],
        )
        .await?
        != 1
    {
        return Err("Run closed".into());
    }
    tx.commit().await?;
    Ok(json!({"saved":true,"production":false}))
}
#[cfg(test)]
#[test]
fn sun_signs() {
    for (day, expected) in [
        ("2000-02-29", "pisces"),
        ("2001-01-19", "capricorn"),
        ("2000-12-22", "capricorn"),
        ("2000-03-21", "aries"),
    ] {
        assert_eq!(sign(day.parse().unwrap()), expected)
    }
}
