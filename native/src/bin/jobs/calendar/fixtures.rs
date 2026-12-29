use super::*;
// All DML targets shadow tables. Identity sequences are also temporary.
const SETUP: &str = r#"
BEGIN;
SET LOCAL lock_timeout='2s';
CREATE TEMP TABLE "Pin" (LIKE public."Pin" INCLUDING ALL);
CREATE TEMP TABLE "PinTag" (LIKE public."PinTag" INCLUDING ALL);
CREATE TEMP TABLE "PinPlace" (LIKE public."PinPlace" INCLUDING ALL);
CREATE TEMP TABLE "PinEventInfo" (LIKE public."PinEventInfo" INCLUDING ALL);
CREATE TEMP TABLE "PinReference" (LIKE public."PinReference" INCLUDING ALL);
INSERT INTO "Pin" (title,"userId","utcStartDateTime","sourceUrl",address,location)
 VALUES ('2028 Example Eclipse',994991,'2028-09-01','https://example.invalid/story','1 Example Rd',ST_MakePoint(-120,50)::geography),
 ('2028 Example Eclipse',994991,'2028-09-01','https://example.invalid/manual','1 Example Rd',ST_MakePoint(-120,50)::geography);
INSERT INTO "PinTag"("pinId",name,kind,source) VALUES(1,'Festival','category','user');
"#;

#[tokio::test]
#[ignore = "requires private PostGIS test network"]
async fn calendar_sql_cycle() -> Result<()> {
    let url = env::var("DATABASE_URL")?;
    let parsed = url::Url::parse(&url)?;
    assert_eq!(parsed.host_str(), Some("cp-rust-test-db"));
    assert_eq!(parsed.path(), "/chronopin");
    assert!(parsed.query().is_none());
    let (db, connection) = tokio_postgres::connect(&url, tokio_postgres::NoTls).await?;
    tokio::spawn(connection);
    db.batch_execute(SETUP).await?;
    let url = "https://example.invalid/story";
    assert_eq!(discovery::existing(&db, url).await?, Some(1));
    let date = NaiveDate::from_ymd_opt(2028, 9, 1).unwrap();
    for row in [
        db.query_one(eclipses::EXISTING, &[&date, &url]).await?,
        db.query_one(sports::EXISTING, &[&url, &"Example", &2028i32])
            .await?,
    ] {
        assert_eq!(row.get::<_, i32>(0), 2);
        assert!(!row.get::<_, bool>(1));
    }
    let ids = vec![1i32];
    let event: Value = db
        .query_one(events::PINS, &[&ids, &0i32, &50i64])
        .await?
        .get(0);
    assert_eq!(event["event"], true);
    let ticket = json!({"performers":[],"ticketUrl":"https://example.invalid/book","source":"markup","tiers":[],"itinerary":[]});
    events::save_result(&db, 1, &ticket, None).await?;
    events::save_result(&db, 1, &json!({"source":"markup"}), None).await?;
    db.batch_execute(
        r#"UPDATE "PinEventInfo" SET source='hand',"ticketUrl"='https://example.invalid/manual'"#,
    )
    .await?;
    events::save_result(&db, 1, &ticket, None).await?;
    assert_eq!(
        db.query_one(r#"SELECT "ticketUrl" FROM "PinEventInfo""#, &[])
            .await?
            .get::<_, String>(0),
        "https://example.invalid/manual"
    );
    db.query_one(places::RESOLVE, &[&ids, &"Festival", &50i64])
        .await?;
    let place = "ChIJtesting12345";
    let none = None::<String>;
    db.execute(places::ATTACH, &[&1i32, &place, &none]).await?;
    db.execute(
        places::UPDATE,
        &[&1i32, &place, &4.5f64, &"Open", &"Example"],
    )
    .await?;
    let args: [&(dyn tokio_postgres::types::ToSql + Sync); 3] = [&ids, &0i32, &50i64];
    let rating = || db.query_one(places::REFRESH, &args);
    assert_eq!(rating().await?.get::<_, Option<f64>>(3), Some(4.5));
    db.execute(places::ATTACH, &[&1i32, &"ChIJtesting67890", &none])
        .await?;
    assert_eq!(rating().await?.get::<_, Option<f64>>(3), None);
    db.batch_execute(r#"UPDATE "PinPlace" SET "resolvedBy"='hand'"#)
        .await?;
    assert_eq!(
        db.execute(places::ATTACH, &[&1i32, &place, &none]).await?,
        0
    );
    db.batch_execute("ROLLBACK").await?;
    Ok(())
}
