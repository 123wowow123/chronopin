// Only for the private, disposable PostGIS network in isolated.sh.
use hmac::{Hmac, Mac};
use serde_json::{Value, json};
use sha2::Sha256;

#[tokio::test]
#[ignore = "requires private network"]
async fn payment_cycle() {
    let url = std::env::var("DATABASE_URL").unwrap();
    assert_eq!(
        url::Url::parse(&url).unwrap().host_str(),
        Some("cp-rust-test-db")
    );
    let (db, conn) = tokio_postgres::connect(&url, tokio_postgres::NoTls)
        .await
        .unwrap();
    tokio::spawn(async move { conn.await.unwrap() });
    db.execute(r#"INSERT INTO "User" (id,"userName","firstName","lastName") VALUES(996001,'@testpayments','Test','Payments') ON CONFLICT DO NOTHING"#,&[]).await.unwrap();
    let client = reqwest::Client::new();
    let send = |object: Value, signed: bool| {
        let data =
            json!({"type":"checkout.session.completed","data":{"object":object}}).to_string();
        let t = chrono::Utc::now().timestamp();
        let mut mac = Hmac::<Sha256>::new_from_slice(if signed {
            b"test-events-only"
        } else {
            b"wrong"
        })
        .unwrap();
        mac.update(format!("{t}.{data}").as_bytes());
        client
            .post("http://cp-test-web:3080/api/billing/webhook")
            .header(
                "stripe-signature",
                format!("t={t},v1={:x}", mac.finalize().into_bytes()),
            )
            .body(data)
            .send()
    };
    let seed = chrono::Utc::now().timestamp_micros();
    for (plan, meta) in [
        (
            "premium",
            json!({"prepaidPlan":"premium","prepaidUserId":"996001"}),
        ),
        (
            "heavy",
            json!({"heavyUserId":"996001","heavyMethod":"wechat"}),
        ),
    ] {
        let sid = format!("cs_{plan}_{seed}");
        let event = json!({"id":sid,"mode":"payment","payment_status":"paid","metadata":meta});
        assert_eq!(send(event.clone(), false).await.unwrap().status(), 400);
        assert_eq!(
            db.query_one(
                r#"SELECT count(*) FROM "PaymentReceipt" WHERE reference=$1"#,
                &[&sid]
            )
            .await
            .unwrap()
            .get::<_, i64>(0),
            0
        );
        for _ in 0..2 {
            assert_eq!(send(event.clone(), true).await.unwrap().status(), 200)
        }
        assert_eq!(db.query_one(r#"SELECT count(*) FROM "PrepaidPlan" WHERE "stripeSessionId"=$1 AND "userId"=996001 AND plan=$2 AND "utcEndDateTime"-"utcStartDateTime"=interval '30 days'"#,&[&sid,&plan]).await.unwrap().get::<_,i64>(0),1);
    }
    let ad:i32=db.query_one(r#"INSERT INTO "SponsoredAd" ("userId",title,body,url,"priceCents","impressionsBought",status,"stripeSessionId") VALUES (996001,'Fixture','Test','https://example.invalid',500,1000,'draft',$1) RETURNING id"#,&[&format!("cs_live_{seed}")]).await.unwrap().get(0);
    for (prefix, state) in [("stale", "draft"), ("live", "in_review")] {
        let event = json!({"id":format!("cs_{prefix}_{seed}"),"mode":"payment","payment_status":"paid","metadata":{"sponsoredAdId":ad.to_string()}});
        assert_eq!(send(event, true).await.unwrap().status(), 200);
        assert_eq!(
            db.query_one(r#"SELECT status FROM "SponsoredAd" WHERE id=$1"#, &[&ad])
                .await
                .unwrap()
                .get::<_, String>(0),
            state
        );
    }
}
