// Only run with the disposable database and web server on a private network.
// The command below creates its fixtures exclusively inside cp-rust-test-db.
use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::{Client, Method};
use serde_json::{Value, json};

// Keep split UTF-8 and multiple SSE events per HTTP chunk intact.
struct Events(reqwest::Response, Vec<u8>);
impl Events {
    async fn next(&mut self, kind: &str) -> Value {
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            loop {
                if let Some(end) = self.1.windows(2).position(|w| w == b"\n\n") {
                    let frame = String::from_utf8(self.1.drain(..end + 2).collect()).unwrap();
                    if frame.lines().any(|line| {
                        line.strip_prefix("event:")
                            .is_some_and(|s| s.trim() == kind)
                    }) {
                        let data = frame
                            .lines()
                            .find_map(|line| line.strip_prefix("data:"))
                            .unwrap();
                        return serde_json::from_str(data).unwrap();
                    }
                } else {
                    let chunk = self.0.chunk().await.unwrap().expect("unexpected SSE end");
                    self.1.extend_from_slice(&chunk);
                    assert!(self.1.len() <= 4 * 1024 * 1024);
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("missing {kind} event"))
    }
}

#[tokio::test]
#[ignore = "requires the disposable PostGIS test stack"]
async fn alert_cycle() {
    let url = std::env::var("DATABASE_URL").unwrap();
    assert_eq!(
        url::Url::parse(&url).unwrap().host_str(),
        Some("cp-rust-test-db")
    );
    let (db, connection) = tokio_postgres::connect(&url, tokio_postgres::NoTls)
        .await
        .unwrap();
    tokio::spawn(async move { connection.await.unwrap() });
    // The timer remains disabled. Check the exact worker queries on shadow tables
    // without reaching a stock provider or dispatching an alert.
    db.batch_execute("BEGIN").await.unwrap();
    for table in [
        "SearchAlert",
        "SearchAlertMatch",
        "OwnTicker",
        "Favorite",
        "User",
        "Pin",
        "UserBlock",
        "CompanyBlock",
        "MoveAlert",
        "Notification",
        "PrepaidPlan",
        "PremiumSubscription",
    ] {
        db.batch_execute(&format!(
            r#"CREATE TEMP TABLE "{table}" (LIKE public."{table}" INCLUDING ALL) ON COMMIT DROP"#
        ))
        .await
        .unwrap();
    }
    db.batch_execute(r#"
    INSERT INTO "User"(id,"userName","firstName","lastName","remindBeforeStart",role)
      VALUES (1,'@author','A','User',false,'user'),(2,'@watcher','B','User',true,'admin'),(3,'@blocked','C','User',true,'admin'),(4,'@lapser','D','User',false,'user');
    INSERT INTO "UserBlock"("blockerId","blockedId") VALUES(1,3),(2,3);
    INSERT INTO "Pin"(id,"userId",title,"utcStartDateTime","allDay")
      VALUES (1,1,'Now',now(),false),(2,1,'Soon',now()+interval '14 minutes',false),(3,1,'Old',now()-interval '11 minutes',false),(4,1,'All day',date_trunc('day',now(),'UTC'),true);
    INSERT INTO "Favorite"("userId","pinId") VALUES (2,1),(2,2),(2,3),(2,4),(3,1),(4,2);
    INSERT INTO "MoveAlert"(id,"userId","pinId",kind,subject,label,threshold,baseline)
      SELECT id,id,1,'stock','TEST','Test',5,'{"price":100}' FROM "User" WHERE id>1;"#).await.unwrap();
    let reminders = include_str!("../src/extra/reminders.sql");
    let due = db.query(reminders, &[]).await.unwrap();
    assert_eq!(due.len(), 2);
    assert!(due.iter().all(|r| r.get::<_, i32>(0) == 2));
    assert!(
        due.iter()
            .any(|r| r.get::<_, &str>(2) == "soon" && r.get::<_, i32>(5) == 14)
    );
    assert!(db.query(reminders, &[]).await.unwrap().is_empty());
    let eligible = include_str!("../src/extra/eligible.sql");
    let candidate = db.query_one(eligible, &[]).await.unwrap();
    assert_eq!(candidate.get::<_, i32>(0), 2);
    let claim = concat!(
        "WITH eligible AS (",
        include_str!("../src/extra/eligible.sql"),
        include_str!("../src/extra/claim.sql")
    );
    let from = json!({"price":100});
    let to = json!({"price":110});
    let movement =
        json!({"kind":"stock","label":"Test","outcome":null,"unit":"percent","from":100,"to":110});
    for n in [1, 0] {
        let rows = db
            .query(
                claim,
                &[&2i32, &candidate.get::<_, &str>(9), &from, &to, &movement],
            )
            .await
            .unwrap();
        assert_eq!(rows.len(), n);
    }
    assert_eq!(
        db.query_one(r#"SELECT move FROM "Notification" WHERE type='move'"#, &[])
            .await
            .unwrap()
            .get::<_, Value>(0),
        movement
    );
    let saved=db.query_one(r#"INSERT INTO "SearchAlert" ("userId",query,"utcLastCheckedDateTime") VALUES(2,'Test',now()-interval '1 day') RETURNING id,"utcLastCheckedDateTime",now(),xmin::text"#,&[]).await.unwrap();
    let (search_id, start, end, version): (
        i32,
        chrono::DateTime<chrono::Utc>,
        chrono::DateTime<chrono::Utc>,
        &str,
    ) = (saved.get(0), saved.get(1), saved.get(2), saved.get(3));
    db.batch_execute(r#"INSERT INTO "Pin"(id,"userId",title,"utcStartDateTime","allDay") VALUES (5,3,'Blocked',now(),false),(6,2,'Self',now(),false);
    INSERT INTO "OwnTicker"("userId",symbol,"utcCreatedDateTime") VALUES(2,'TEST','2026-01-01'),(4,'TEST','2026-07-01')"#).await.unwrap();
    for expected in [1, 0] {
        let added = db
            .execute(
                include_str!("../src/extra/search-sweep.sql"),
                &[&search_id, &start, &end, &version, &vec![1i32, 5, 6]],
            )
            .await
            .unwrap();
        assert_eq!(added, expected);
        let tickers = db
            .query(
                include_str!("../src/extra/ticker-claim.sql"),
                &[
                    &"TEST",
                    &json!({"symbol":"TEST","day":"2026-04-03","change":0.12,"multiple":2.5}),
                ],
            )
            .await
            .unwrap();
        assert_eq!(tickers.len(), expected as usize);
    }
    let matches = db
        .query_one(
            r#"SELECT array_agg("pinId" ORDER BY "pinId") FROM "SearchAlertMatch""#,
            &[],
        )
        .await
        .unwrap()
        .get::<_, Vec<i32>>(0);
    assert_eq!(matches, vec![1, 6]);
    db.batch_execute("ROLLBACK").await.unwrap();
    let salt = b"local-test-only!";
    let mut hash = [0; 64];
    pbkdf2::pbkdf2_hmac::<sha2::Sha512>(b"fixture-only", salt, 210000, &mut hash);
    let encoded = format!("pbkdf2$210000${}", STANDARD.encode(hash));
    db.execute(r#"INSERT INTO "User" (id,"userName","firstName","lastName",email,password,salt) VALUES
 (995001,'@alertone','Test','One','alertone@example.invalid',$1,$2),(995002,'@alerttwo','Test','Two','alerttwo@example.invalid',$1,$2) ON CONFLICT(id) DO UPDATE SET password=$1,salt=$2"#,&[&encoded,&STANDARD.encode(salt)]).await.unwrap();
    db.batch_execute(r#"
 INSERT INTO "Company"(id,name) VALUES(995001,'Alert fixture') ON CONFLICT DO NOTHING;
 INSERT INTO "Pin"(id,"userId",title,"utcStartDateTime","companyId") VALUES(995001,995001,'Alert timeline','2026-12-01',995001) ON CONFLICT DO NOTHING;
 UPDATE "User" SET "emailVerifiedDateTime"=NULL,role='user' WHERE id IN (995001,995002);
 DELETE FROM "OwnTicker" WHERE "userId" IN (995001,995002);
 INSERT INTO "MoveAlert"(id,"userId","pinId",kind,subject,label,threshold) VALUES(995001,995001,995001,'stock','TEST','Test',5) ON CONFLICT (id) DO UPDATE SET "utcDeletedDateTime"=NULL;"#).await.unwrap();
    let client = Client::new();
    let base = "http://cp-test-web:3080";
    let mut tokens = Vec::new();
    for email in ["alertone@example.invalid", "alerttwo@example.invalid"] {
        let res = client
            .post(format!("{base}/auth/local"))
            .json(&json!({"email":email,"password":"fixture-only"}))
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), 200);
        tokens.push(
            res.json::<Value>().await.unwrap()["token"]
                .as_str()
                .unwrap()
                .to_owned(),
        );
    }
    let request = |n: usize, m: Method, path: &str| {
        client
            .request(m, format!("{base}/api/{path}"))
            .bearer_auth(&tokens[n])
    };
    let post = request(0, Method::POST, "own-tickers")
        .json(&json!({"symbols":["ABC","def","ABC"]}))
        .send()
        .await
        .unwrap();
    assert_eq!(post.status(), 200);
    assert_eq!(
        post.json::<Value>().await.unwrap()["symbols"],
        json!(["ABC", "DEF"])
    );
    for (user, count) in [(0, 1), (1, 0)] {
        let list = request(user, Method::GET, "move-alerts?pinId=995001")
            .send()
            .await
            .unwrap()
            .json::<Value>()
            .await
            .unwrap();
        assert_eq!(list["alerts"].as_array().unwrap().len(), count);
    }
    for (user, code) in [(1, 404), (0, 204), (0, 404)] {
        assert_eq!(
            request(user, Method::DELETE, "move-alerts/995001")
                .send()
                .await
                .unwrap()
                .status(),
            code
        );
    }
    assert_eq!(
        request(0, Method::POST, "move-alerts")
            .json(&json!({}))
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    for (user, expected) in [(1, json!([])), (0, json!(["DEF"]))] {
        assert_eq!(
            request(user, Method::DELETE, "own-tickers?symbol=ABC")
                .send()
                .await
                .unwrap()
                .json::<Value>()
                .await
                .unwrap()["symbols"],
            expected
        );
    }
    let body = json!({"endpoint":"https://example.invalid/extra","keys":{"auth":"fixture","p256dh":"fixture"}});
    for (user, method, count) in [
        (0, Method::POST, 1_i64),
        (1, Method::DELETE, 1),
        (0, Method::DELETE, 0),
    ] {
        assert_eq!(
            request(user, method, "push/subscription")
                .json(&body)
                .send()
                .await
                .unwrap()
                .status(),
            204
        );
        assert_eq!(
            db.query_one(
                r#"SELECT count(*) FROM "PushSubscription" WHERE "userId"=995001"#,
                &[]
            )
            .await
            .unwrap()
            .get::<_, i64>(0),
            count
        );
    }
    db.batch_execute(r#"
 DELETE FROM "AiFeedback" WHERE "userId"=995001;
 INSERT INTO "Pin"(id,"userId",title,"utcStartDateTime","companyId","sourceUrl") VALUES (995002,995001,'Candidate','2026-12-01',995001,'https://example.invalid/candidate') ON CONFLICT DO NOTHING;
 UPDATE "Pin" SET "utcCreatedDateTime"=now()-interval '2 hours' WHERE id=995001;
 UPDATE "Pin" SET "utcCreatedDateTime"=now() WHERE id=995002;
 DELETE FROM "PinReference" WHERE "pinId"=995001 AND url='https://example.invalid/candidate';
 DELETE FROM "PinUpdate" WHERE "pinId"=995001 AND "relatedPinId"=995002;
 INSERT INTO "PinDuplicate"("pinId","otherPinId",reason) VALUES (995001,995002,'similar') ON CONFLICT("pinId","otherPinId") DO UPDATE SET status='suggested';"#).await.unwrap();
    let suggest = "pins/995001/ai-feedback";
    assert_eq!(
        request(0, Method::POST, suggest)
            .json(&json!({"feedback":"   "}))
            .send()
            .await
            .unwrap()
            .status(),
        400
    );
    assert_eq!(
        request(0, Method::POST, suggest)
            .json(&json!({"feedback":"Missing detail"}))
            .send()
            .await
            .unwrap()
            .status(),
        201
    );
    for path in [suggest, "pins/995001/duplicates"] {
        for (user, n) in [(1, 0), (0, 1)] {
            let res = request(user, Method::GET, path).send().await.unwrap();
            assert_eq!(res.status(), 200, "{path}");
            assert_eq!(
                res.json::<Value>().await.unwrap().as_array().unwrap().len(),
                n
            );
        }
    }
    let matches = request(
        0,
        Method::GET,
        "pins/duplicates?start=2026-12-01&sourceUrl=http://example.invalid/candidate",
    )
    .send()
    .await
    .unwrap();
    assert_eq!(matches.status(), 200);
    assert_eq!(
        matches.json::<Value>().await.unwrap()[0]["reason"],
        "sourceUrl"
    );
    for (user, state, code) in [
        (1, "confirmed", 403),
        (0, "confirmed", 200),
        (0, "confirmed", 200),
        (0, "rejected", 200),
    ] {
        assert_eq!(
            request(user, Method::PUT, "pins/995002/duplicates/995001")
                .json(&json!({"status":state}))
                .send()
                .await
                .unwrap()
                .status(),
            code
        );
    }
    let feed=db.query_one(r#"SELECT
    (SELECT count(*) FROM "PinReference" WHERE "pinId"=995001 AND url='https://example.invalid/candidate'),
    (SELECT count(*) FROM "PinUpdate" WHERE "pinId"=995001 AND "relatedPinId"=995002 AND kind='duplicate')"#,&[]).await.unwrap();
    assert_eq!((feed.get::<_, i64>(0), feed.get::<_, i64>(1)), (1, 1));
    let flight = "00101".repeat(370);
    let controls = &flight[..1848];
    let guest = client
        .post(format!("{base}/api/jinsei"))
        .json(&json!({"controls":controls}))
        .send()
        .await
        .unwrap();
    assert_eq!(guest.status(), 200);
    let cookie = guest.headers().get("set-cookie").unwrap().to_str().unwrap();
    assert!(cookie.starts_with("jinsei-guest=") && cookie.contains("HttpOnly"));
    for input in [controls, &"0".repeat(1848)] {
        let res = request(0, Method::POST, "jinsei")
            .json(&json!({"controls":input,"score":30}))
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), 200);
        assert!(res.headers().get("set-cookie").is_none());
    }
    assert_eq!(db.query_one(r#"SELECT score FROM "JinseiScore" WHERE "userId"=995001 AND day=(now() AT TIME ZONE 'UTC')::date"#,&[]).await.unwrap().get::<_,i16>(0),3);
    let account = "users/995001/wiki";
    for method in [Method::GET, Method::POST] {
        assert_eq!(
            request(1, method, account).send().await.unwrap().status(),
            403
        );
    }
    assert_eq!(
        request(0, Method::POST, account)
            .send()
            .await
            .unwrap()
            .status(),
        201
    );
    let res = request(0, Method::GET, account).send().await.unwrap();
    assert_eq!(res.status(), 200);
    assert_eq!(res.headers()["cache-control"], "private, no-store");
    assert!(res.json::<Value>().await.unwrap()["files"]["users/index.md"].is_string());
    assert_eq!(
        request(1, Method::POST, "companies/995001/wiki")
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    db.execute(
        r#"UPDATE "User" SET role='admin',"emailVerifiedDateTime"=now() WHERE id=995001"#,
        &[],
    )
    .await
    .unwrap();
    assert_eq!(
        request(1, Method::GET, "pins/995002/sources")
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    assert_eq!(
        request(0, Method::POST, "pins/995002/sources")
            .json(&json!({"refetch":"bad"}))
            .send()
            .await
            .unwrap()
            .status(),
        400
    );
    let response = request(0, Method::POST, "pins/995002/sources")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    let refreshed = response.json::<Value>().await.unwrap();
    assert_eq!(refreshed["sources"][0]["status"], "pending");
    assert_eq!(
        refreshed["ingested"]
            .as_object()
            .unwrap()
            .values()
            .next()
            .unwrap(),
        "skipped"
    );
    let export = request(0, Method::GET, "pins/995002/okf")
        .send()
        .await
        .unwrap();
    assert_eq!(export.status(), 200);
    assert!(export.json::<Value>().await.unwrap()["files"]["index.md"].is_string());
    assert_eq!(
        request(0, Method::POST, "ebay/account-deletion")
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    assert_eq!(
        request(0, Method::POST, "pins/995002/shop-click")
            .json(&json!({"url":"https://example.invalid/","store":"Example"}))
            .send()
            .await
            .unwrap()
            .status(),
        204
    );
    db.batch_execute(r#"INSERT INTO "Pin"(id,"userId",title,"utcStartDateTime","companyId") VALUES(995003,995001,'Claude Opus 4.5','2026-12-02',995001),(995004,995001,'Claude Opus 4.6','2026-12-03',995001)"#).await.unwrap();
    db.batch_execute(r#"INSERT INTO "ThreadWatch"("userId","pinId") VALUES(995001,995003),(995002,995003) ON CONFLICT DO NOTHING;"#).await.unwrap();
    let stream = request(1, Method::GET, "live")
        .header("accept-encoding", "identity")
        .send()
        .await
        .unwrap();
    assert_eq!(stream.status(), 200);
    let mut events = Events(stream, vec![]);
    assert!(events.next("hello").await["id"].is_string());
    // The initial private count proves the recipient has subscribed before sending.
    assert_eq!(events.next("messages").await["unreadCount"], 0);
    let sent = request(0, Method::POST, "messages/995002")
        .json(&json!({"body":"fixture message"}))
        .send()
        .await
        .unwrap();
    assert_eq!(sent.status(), 201);
    let mid = sent.json::<Value>().await.unwrap()["message"]["id"]
        .as_i64()
        .unwrap();
    let msg = events.next("dm").await;
    assert_eq!(msg["kind"], "message");
    assert_eq!(msg["with"]["id"], 995001);
    assert_eq!(msg["message"]["body"], "fixture message");
    assert_eq!(events.next("messages").await["unreadCount"], 1);
    let read = request(1, Method::POST, "messages/995001/read")
        .send()
        .await
        .unwrap();
    assert_eq!(read.status(), 204);
    let receipt = events.next("dm").await;
    assert_eq!(receipt["kind"], "read");
    assert_eq!(receipt["messageId"], mid);
    assert_eq!(receipt["userId"], 995002);
    assert_eq!(events.next("messages").await["unreadCount"], 0);
    let unsent = request(0, Method::DELETE, &format!("messages/995002/{mid}"))
        .send()
        .await
        .unwrap();
    assert_eq!(unsent.status(), 200);
    let update = events.next("dm").await;
    assert_eq!(update["kind"], "update");
    assert_eq!(update["message"]["body"], "");
    assert_eq!(update["message"]["unsent"], true);
    let thread = "pins/995004/thread-suggestion";
    assert_eq!(
        request(1, Method::GET, thread)
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    let suggestion = request(0, Method::GET, thread).send().await.unwrap();
    assert_eq!(suggestion.status(), 200);
    assert_eq!(
        suggestion.json::<Value>().await.unwrap()["parent"]["id"],
        995003
    );
    for (parent, status) in [(995002, 409), (995003, 200), (995003, 409)] {
        assert_eq!(
            request(0, Method::PUT, thread)
                .json(&json!({"parentId":parent}))
                .send()
                .await
                .unwrap()
                .status(),
            status
        );
    }
    let alert = events.next("alert").await;
    assert_eq!(alert["type"], "thread");
    assert_eq!(alert["pinId"], 995004);
    assert!(alert.get("userId").is_none());
    drop(events);
    let post=request(0,Method::POST,"pins").json(&json!({"title":"Thread welcome test","parentId":995003,"utcStartDateTime":"2027-12-03T00:00:00Z","sourceUrl":"https://example.invalid/new-thread-reply"})).send().await.unwrap();
    assert_eq!(post.status(), 201);
    let posted_id = post.json::<Value>().await.unwrap()["id"].as_i64().unwrap() as i32;
    for id in [995004, posted_id] {
        let notified=db.query_one(r#"SELECT
        (SELECT count(*) FROM "Favorite" WHERE "userId"=995002 AND "pinId"=$1 AND "utcDeletedDateTime" IS NULL),
        (SELECT count(*) FROM "Notification" WHERE "userId"=995002 AND "actorId"=995001 AND "pinId"=$1 AND type='thread'),
        (SELECT count(*) FROM "Notification" WHERE "userId"=995001 AND "pinId"=$1 AND type='thread')"#,&[&id]).await.unwrap();
        assert_eq!(
            (
                notified.get::<_, i64>(0),
                notified.get::<_, i64>(1),
                notified.get::<_, i64>(2)
            ),
            (1, 1, 0)
        );
    }
    // Exercise the same statement as a real article rewrite without paid generation.
    let rewrite = include_str!("../src/bin/jobs/sources/rewrite.sql");
    let new_rows = db
        .query(rewrite, &[&posted_id, &"New pin article", &"Initial"])
        .await
        .unwrap();
    assert!(new_rows.is_empty());
    db.batch_execute(
        r#"UPDATE "Pin" SET "utcCreatedDateTime"=now()-interval '2 hours' WHERE id=995004;
        INSERT INTO "PinUpdate" ("pinId",kind,"userId") VALUES (995004,'edit',995001);"#,
    )
    .await
    .unwrap();
    for (text, expected) in [("First", 1), ("Second", 0), ("Second", 0)] {
        let alerts = db
            .query(rewrite, &[&995004, &text, &"Updated"])
            .await
            .unwrap();
        assert_eq!(alerts.len(), expected);
        if expected == 1 {
            assert_eq!(alerts[0].get::<_, i32>(0), 995002);
        }
    }
    let history=db.query_one(r#"SELECT
      (SELECT count(*) FROM "PinUpdate" WHERE "pinId"=995004 AND changes @> '[{"field":"longFormSummary"}]'::jsonb),
      (SELECT count(*) FROM "Notification" WHERE "pinId"=995004 AND type='update' AND "userId"=995002)"#,&[]).await.unwrap();
    assert_eq!((history.get::<_, i64>(0), history.get::<_, i64>(1)), (2, 1));
    for (viewer, path, code) in [
        (0, "stocks/AAPL/hurdle", 404),
        (1, "stocks/AAPL/hurdle", 403),
        (0, "stocks/INVALIDINVALID/hurdle", 400),
        (0, "youtube/transcript?url=bad", 400),
        // The unverified account is stopped before parsing the URL.
        (1, "podcasts/transcript?url=http://127.0.0.1", 403),
        (0, "podcasts/transcript?url=http://127.0.0.1", 400),
    ] {
        assert_eq!(
            request(viewer, Method::GET, path)
                .send()
                .await
                .unwrap()
                .status(),
            code,
            "{path}"
        );
    }
    let person = request(0, Method::POST, "people")
        .json(&json!({"name":"Alert Fixture Citizen"}))
        .send()
        .await
        .unwrap();
    assert_eq!(person.status(), 201);
    let id = person.json::<Value>().await.unwrap()["id"]
        .as_i64()
        .unwrap();
    for path in [format!("people/{id}"), format!("people/{id}/wiki")] {
        let edit = request(0, Method::PUT, &path)
            .json(&json!({"office":"Test Office"}))
            .send()
            .await
            .unwrap();
        assert_eq!(edit.status(), 200, "{path}");
    }
    assert_eq!(
        request(0, Method::POST, &format!("people/{id}/wiki"))
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    assert_eq!(
        request(0, Method::POST, "companies/995001/wiki")
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    let slug: String = db
        .query_one(
            r#"SELECT slug::text FROM "Person" WHERE id=$1"#,
            &[&(id as i32)],
        )
        .await
        .unwrap()
        .get(0);
    for viewer in [0, 1] {
        let maps = request(viewer, Method::GET, &format!("valuation-maps/{slug}"))
            .send()
            .await
            .unwrap();
        assert_eq!(maps.status(), 200);
        assert_eq!(maps.headers()["cache-control"], "private, no-store");
        let body = maps.json::<Value>().await.unwrap();
        if viewer == 0 {
            assert_eq!(body, json!({"locked":false,"maps":[],"iv15":[]}))
        } else {
            assert_eq!(body, json!({"locked":true}))
        }
    }
    let holdings = format!("people/{id}/holdings");
    assert_eq!(
        request(0, Method::PUT, &holdings)
            .json(&json!({"portfolios":[]}))
            .send()
            .await
            .unwrap()
            .status(),
        428
    );
    db.execute(r#"UPDATE "User" SET role='user' WHERE id=995001"#, &[])
        .await
        .unwrap();
}
