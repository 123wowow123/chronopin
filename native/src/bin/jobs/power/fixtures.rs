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
        "Source",
        "PinSource",
        "SourceWiki",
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
    tx.batch_execute(r#"INSERT INTO "User"("userName","firstName","lastName") VALUES ('@TechDesk','Tech','Desk');"#).await?;
    let dir = env::temp_dir().join(format!(
        "power-test-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_micros()
    ));
    fs::create_dir(&dir)?;
    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(dir.clone());
    fs::write(
        dir.join("data_centers.csv"),
        "Name,Owner,Address,Current power (MW),Current H100 equivalents,Current total capital cost (2025 USD billions)\nTest Facility,Operator,\"Austin, TX\",100,9000,2.5\n",
    )?;
    fs::write(
        dir.join("data_center_timelines.csv"),
        "Data center,Date,IT power (MW),Construction status\nTest Facility,2026-01-01,50,Groundbreaking\nTest Facility,2026-08-01,100,Open\n",
    )?;
    fs::write(dir.join("epoch_map_unwrapped.json"),json!({"dataCenters":[{"id":"Test Facility","lngLat":[-97.5,30.2],"shapes":{"features":[{"properties":{"type":"building"},"geometry":{"type":"Polygon","coordinates":[[[-97.5,30.2],[-97.6,30.2],[-97.5,30.3],[-97.5,30.2]]]}}]}}]}).to_string())?;
    let flags = Flags::from([("dir".into(), dir.to_string_lossy().into_owned())]);
    let created = execute(&tx, root, "power:epoch", &flags, &[], true).await?;
    assert_eq!(created.len(), 2);
    let campus = ident(&created[0]["id"])?;
    assert!(
        execute(&tx, root, "power:epoch", &flags, &[], true)
            .await?
            .is_empty()
    );
    assert_eq!(
        execute(&tx, root, "power:site-shapes", &flags, &[], true)
            .await?
            .len(),
        1
    );
    let saved = execute(&tx, root, "power:export", &f, &[campus], false).await?;
    assert_eq!(
        number(&saved[0]["datacenter"]["waterGallonsPerDay"]),
        Some(119828.)
    );
    assert_eq!(saved[0]["site-shape"]["source"], "Epoch AI");
    let path = dir.join("facilities.json");
    fs::write(&path,json!({"facilities":[{"pinId":3,"sourceUrl":"https://example.invalid/c","title":"Mica","timelineDate":"2026-01-03","datacenter":{"generators":30},"backingWikis":[{"title":"Mica","summary":"Site plans include thirty active generators.","tags":["power"],"url":"https://example.invalid/c"}]}]}).to_string())?;
    let flags = Flags::from([("file".into(), path.to_string_lossy().into_owned())]);
    for cmd in ["power:backfill", "power:wikis"] {
        assert_eq!(
            execute(&tx, root, cmd, &flags, &[3], true).await?.len(),
            1,
            "{cmd}"
        );
        assert!(
            execute(&tx, root, cmd, &flags, &[3], true)
                .await?
                .is_empty(),
            "{cmd}"
        );
    }
    tx.rollback().await?;
    Ok(())
}
