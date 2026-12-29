use super::*;
#[test]
fn guards() {
    for s in ["", "0", "1,", "-10", "2,hello"] {
        assert!(ids(Some(&s.into())).is_err())
    }
    assert!(options("power:titles", &["--apply".into(), "--dry".into()]).is_err());
    assert!(options("power:titles", &["--prod".into()]).is_err());
    assert!(options("power:export", &[]).is_err());
}
#[tokio::test]
#[ignore = "requires private PostGIS test stack"]
async fn power_sql_cycle() -> Result<()> {
    let url = env::var("DATABASE_URL")?;
    let parsed = url::Url::parse(&url)?;
    assert_eq!(parsed.host_str(), Some("cp-rust-test-db"));
    assert_eq!(parsed.path(), "/chronopin");
    assert!(parsed.query().is_none());
    let (mut db, connection) = tokio_postgres::connect(&url, NoTls).await?;
    tokio::spawn(connection);
    let tx = db.transaction().await?;
    for name in [
        "Pin",
        "PinPower",
        "PinEnergy",
        "PinProject",
        "PinTag",
        "PinPerf",
        "PinSiteShape",
        "PinDatacenter",
        "PinReference",
        "Company",
        "User",
    ] {
        tx.batch_execute(&format!(
            r#"CREATE TEMP TABLE "{name}" (LIKE public."{name}" INCLUDING ALL) ON COMMIT DROP"#
        ))
        .await?;
    }
    tx.batch_execute(r#"INSERT INTO "Pin"(title,"userId","utcStartDateTime","sourceUrl",location) VALUES
 ('Iris 750 MWac Solar',1,'2026-01-01','https://example.invalid/a',ST_MakePoint(-75,41)::geography),
 ('600-Unit Housing',2,'2026-01-02','https://example.invalid/b',NULL),
 ('Mica 100 MW AI Campus',3,'2026-01-03','https://example.invalid/c',ST_MakePoint(-76,41)::geography),
 ('Solar 20 MW',1,'2026-01-01','https://example.invalid/d',NULL);
 INSERT INTO "PinTag"("pinId",name,kind,source) VALUES (1,'Solar','topic','user'),(2,'Housing','topic','user');
 INSERT INTO "PinPower"("pinId",source,kind,megawatts) VALUES (4,'hand','generation',40);
 INSERT INTO "PinDatacenter"("pinId",cooling,"powerSource") VALUES (3,'closed · water','gas, grid');"#).await?;
    let root = Path::new(".");
    let f = Flags::new();
    for (cmd, count) in [
        ("power:titles", 2),
        ("construction:titles", 1),
        ("power:normalize", 1),
    ] {
        for (apply, want) in [(false, count), (true, count), (true, 0)] {
            assert_eq!(
                execute(&tx, root, cmd, &f, &[], apply).await?.len(),
                want,
                "{cmd}"
            );
        }
    }
    let data = execute(&tx, root, "power:export", &f, &[], false).await?;
    assert_eq!(data.len(), 4);
    assert_eq!(data[1]["project"]["units"], 600);
    assert_eq!(
        data[2]["datacenter"]["cooling"],
        "Closed-loop water cooling"
    );
    assert_eq!(number(&data[3]["power"]["megawatts"]), Some(40.));
    assert_eq!(pins(&tx, &[], true).await?.len(), 1);
    tx.rollback().await?;
    Ok(())
}
