// Called from pages.rs after it checks the disposable network and schema.
use reqwest::Client;
use serde_json::{Value, json};
use sha1::{Digest, Sha1};
const SERVER: &str = "http://cp-test-web:3080";
async fn slot(client: &Client) -> Value {
    client
        .get(format!("{SERVER}/api/ads?slot=pin-side&pin=994881&lang=es"))
        .header("accept-language", "es-US")
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap()
}
pub(crate) async fn check(client: &Client, db: &tokio_postgres::Client) {
    let hash = hex::encode(Sha1::digest("Fixture paper ornaments"));
    db.batch_execute(r#"INSERT INTO "Pin"(id,"userId",title,"utcStartDateTime") VALUES(994881,994001,'Ad fixture Christmas','2026-12-25T00:00:00Z') ON CONFLICT(id) DO NOTHING;
 INSERT INTO "HolidayAd"(id,holiday,asin,url,title,brand,tier,price,rating,"reviewCount",image) VALUES(994881,'christmas','A999994881','https://www.amazon.com/dp/A999994881','Fixture paper ornaments','Ad fixture','value',9.99,4.5,505,'https://m.media-amazon.com/images/I/mock.jpg')
 ON CONFLICT(id) DO UPDATE SET title=excluded.title,status='ok';
 DELETE FROM "AdClick" WHERE "adKey"='h:994881'"#).await.unwrap();
    db.execute(r#"INSERT INTO "HolidayAdTranslation"("holidayAdId",locale,title,"sourceHash") VALUES (994881,'es','Adornos de papel',$1) ON CONFLICT ("holidayAdId",locale) DO UPDATE SET "sourceHash"=excluded."sourceHash",title=excluded.title"#,&[&hash]).await.unwrap();
    let r = slot(client).await;
    assert_eq!(r["store"], "US");
    let row = r["ads"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["key"] == "h:994881")
        .expect("Holiday on pin date");
    assert_eq!(row["title"], "Adornos de papel");
    assert!(!row["holiday"].as_str().unwrap().is_empty());
    assert!(row.get("tier").is_none() && row.get("offset").is_none());
    assert_eq!(row["price"], 9.99);
    let clicked = client
        .post(format!("{SERVER}/api/ads/click"))
        .json(&json!({"slot":"pin-side","key":"h:994881","pinId":994881,"store":"US"}))
        .send()
        .await
        .unwrap();
    assert_eq!(clicked.status(), 204);
    assert!(db.query_opt(r#"SELECT FROM "AdClick" c JOIN "AdImpression" i USING("adKey",store,tag,slot) WHERE c."adKey"='h:994881' AND c.url=$1"#,&[&row["url"].as_str().unwrap()]).await.unwrap().is_some());
    db.execute(
        r#"UPDATE "HolidayAd" SET title='Fixture new ornaments' WHERE id=994881"#,
        &[],
    )
    .await
    .unwrap();
    assert!(
        slot(client).await["ads"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["title"] == "Fixture new ornaments")
    );
    db.batch_execute(
        r#"DELETE FROM "HolidayAd" WHERE id=994881;
 DELETE FROM "AdClick" WHERE "adKey"='h:994881';
 DELETE FROM "AdImpression" WHERE "adKey"='h:994881';
 DELETE FROM "Pin" WHERE id=994881"#,
    )
    .await
    .unwrap();
}
