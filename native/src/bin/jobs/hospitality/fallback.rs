use super::*;
pub(super) async fn check(db: &mut Client) -> Result<()> {
    let url = url::Url::parse(&env::var("DATABASE_URL")?)?;
    if !matches!(
        url.host_str(),
        Some("cp-rust-test-db" | "localhost" | "127.0.0.1" | "[::1]")
    ) || url.query().is_some()
    {
        return Err("Local database required".into());
    }
    let tx = db.transaction().await?;
    tx.batch_execute(include_str!("fallback.sql")).await?;
    let sql = include_str!("../../../../sql/timeline.sql")
        .trim_end()
        .trim_end_matches(',')
        .replace("{order}", "DESC")
        .replace("{op}", "<")
        .replace("$2::timestamptz", "$2::text::timestamptz")
        .replace("$4::timestamptz", "$4::text::timestamptz")
        + " SELECT id FROM picked ORDER BY id";
    for (i, expected) in [
        &[2, 3, 5, 8, 10][..],
        &[1, 2, 3, 5, 8, 10],
        &[2, 4, 5, 8, 10],
        &[2, 3, 5, 7, 10],
        &[9],
        &[],
        &[1],
        &[2, 3, 5, 8, 10],
    ]
    .iter()
    .enumerate()
    {
        if i == 7 {
            tx.batch_execute(r#"UPDATE "Pin" SET "allDay"=true WHERE id=2"#)
                .await?;
        }
        let zone = if matches!(i, 1 | 6 | 7) {
            "America/Los_Angeles"
        } else {
            "UTC"
        };
        let cursor = if matches!(i, 5 | 6) {
            "2026-11-01T05:00Z"
        } else {
            "2027-01-01Z"
        };
        let got = tx
            .query(
                &sql,
                &[
                    &0i32,
                    &cursor,
                    &0i32,
                    &(i == 3).then_some("2026-10-10Z"),
                    &100i64,
                    &(i != 2).then_some(70i32),
                    &(i == 4).then_some("POINT(0 0)"),
                    &1000f64,
                    &zone,
                    &0i32,
                ],
            )
            .await?
            .iter()
            .map(|r| r.get::<_, i32>(0))
            .collect::<Vec<_>>();
        if got != *expected {
            return Err(format!("Timeline case {i} got {got:?} expected {expected:?}").into());
        }
    }
    tx.rollback().await?;
    println!("8 timeline fixture checks passed");
    Ok(())
}
#[tokio::test]
#[ignore = "isolated database only"]
async fn hospitality_sql_cycle() -> Result<()> {
    let url = env::var("DATABASE_URL")?;
    let parsed = url::Url::parse(&url)?;
    assert_eq!(parsed.host_str(), Some("cp-rust-test-db"));
    assert_eq!(parsed.path(), "/chronopin");
    assert!(parsed.query().is_none());
    let (mut db, c) = tokio_postgres::connect(&url, tokio_postgres::NoTls).await?;
    tokio::spawn(c);
    check(&mut db).await
}
