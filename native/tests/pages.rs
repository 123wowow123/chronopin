mod ads_season;
#[path = "daily/pins.rs"]
mod job_pins;
// Run on the same disposable container network as native/tests/isolated.sh.
#[path = "pages_browser/seed.rs"]
mod seed;
#[path = "pages_browser/sharing.rs"]
mod sharing;
use reqwest::{Client, redirect::Policy};
use serde_json::{Value, json};
const SERVER: &str = "http://cp-test-web:3080";

async fn token(client: &Client, email: &str) -> String {
    let r = client
        .post(format!("{SERVER}/auth/local"))
        .json(&json!({"email":email,"password":"fixture-pages"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    r.json::<Value>().await.unwrap()["token"]
        .as_str()
        .unwrap()
        .to_owned()
}
#[path = "pages_browser/routes.rs"]
mod routes;
use routes::path_for;

#[tokio::test]
#[ignore = "requires the isolated stack with a disposable schema"]
async fn render_legacy_pages() {
    let dsn = std::env::var("DATABASE_URL").unwrap();
    let target = url::Url::parse(&dsn).unwrap();
    assert_eq!(target.host_str(), Some("cp-rust-test-db"));
    assert_eq!(target.path(), "/chronopin");
    assert!(target.query().is_none());
    let (db, conn) = tokio_postgres::connect(&dsn, tokio_postgres::NoTls)
        .await
        .unwrap();
    tokio::spawn(async move { conn.await.unwrap() });
    let hash = seed::pages(&db, "fixture-pages").await;
    let client = Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .build()
        .unwrap();
    let admin = token(&client, "adminpages@example.invalid").await;
    let reader = token(&client, "readerpages@example.invalid").await;
    trader_profiles(&db, &client, &admin, &reader).await;
    for kind in ["users", "companies"] {
        let url = format!("{SERVER}/api/{kind}/994001/block");
        // A rerun after an interrupted assertion starts with no fixture block.
        assert_eq!(
            client
                .delete(&url)
                .bearer_auth(&reader)
                .send()
                .await
                .unwrap()
                .status(),
            204
        );
    }
    assert_pin_visibility(&client, &reader, true).await;
    for kind in ["users", "companies"] {
        let url = format!("{SERVER}/api/{kind}/994001/block");
        assert!(
            client
                .put(&url)
                .bearer_auth(&reader)
                .send()
                .await
                .unwrap()
                .status()
                .is_success()
        );
        assert_pin_visibility(&client, &reader, false).await;
        assert_pin_visibility(&client, &admin, true).await;
        assert_eq!(
            client
                .delete(&url)
                .bearer_auth(&reader)
                .send()
                .await
                .unwrap()
                .status(),
            204
        );
        assert_pin_visibility(&client, &reader, true).await;
    }
    let mut count = 0;
    for file in include_str!("legacy-paths.txt")
        .lines()
        .filter(|f| f.ends_with("/page.tsx"))
    {
        let path = path_for(file);
        let mut request = client.get(format!("{SERVER}{path}"));
        if path.starts_with("/admin/") {
            request = request.bearer_auth(&admin);
        } else if file.contains("(account)")
            && path != "/signup"
            && path != "/login"
            && path != "/verify-email"
        {
            request = request.bearer_auth(if path.starts_with("/update/") {
                &admin
            } else {
                &reader
            });
        }
        let response = request.send().await.unwrap();
        if matches!(
            path.as_str(),
            "/person"
                | "/on-this-day"
                | "/admin/lint"
                | "/restaurants/china"
                | "/restaurants/japan"
                | "/restaurants/hainan"
                | "/restaurants/south-korea"
                | "/restaurants/taiwan"
        ) {
            assert!(
                response.status().is_redirection(),
                "{path}: {}",
                response.status()
            );
            assert!(
                response.headers()["location"]
                    .to_str()
                    .unwrap()
                    .starts_with('/')
            );
        } else {
            assert_eq!(response.status(), 200, "{path}");
            assert!(
                response.headers()["content-type"]
                    .to_str()
                    .unwrap()
                    .starts_with("text/html"),
                "{path}"
            );
            let body = response.text().await.unwrap();
            assert!(
                body.contains("<main") && body.contains("Chronopin"),
                "{path}"
            );
            assert!(
                !body.contains(&hash) && !body.contains("<script>alert(9)</script>"),
                "{path}"
            );
        }
        count += 1;
    }
    assert_eq!(count, 80);
    for (route, marker) in [
        ("/es", "/es/map"),
        ("/es/?pin=994001", "/es/map"),
        (
            "/?around=2028-02-29&created_within=2w&f=watch",
            "2028-02-29 · 2w · Watching",
        ),
        (
            "/ja/login?redirect=%2Fcreate",
            r#"data-landing="/ja/create""#,
        ),
        (
            "/de/login?redirect=%2F%2Fexample.invalid",
            r#"data-landing="/de""#,
        ),
        ("/login?oauth=failed", "Provider sign-in was unavailable"),
        ("/es/search?q=pin%3A994001", "/es/pin/994001/first-page"),
        ("/ar/map", r#"dir="rtl""#),
        (
            "/fr/map?show=market&listing=994002",
            r#"type="hidden" name="show" value="market""#,
        ),
        ("/de/map?pin=994001", r#"name="to" value="""#),
        ("/profile", r#"/profile/password"#),
        (
            "/search?q=pin%3A994001&f=watch",
            r#"type="hidden" name="f" value="watch""#,
        ),
        ("/ja/companies", "/ja/company/page-works"),
        ("/de/pin/994001/first-page", "/de/?pin=994001"),
        ("/es/admin/settings", "/es/admin/users"),
    ] {
        let response = client
            .get(format!("{SERVER}{route}"))
            .bearer_auth(&admin)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200, "{route}");
        let body = response.text().await.unwrap();
        assert!(body.contains(marker), "{route} missing {marker}");
    }
    for path in ["/pin/994001", "/pin/994001/outdated-title"] {
        let query = "play=1&from=pin%3A1";
        let res = client
            .get(format!("{SERVER}{path}?{query}"))
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), 308);
        assert_eq!(
            res.headers()["location"],
            format!("/pin/994001/first-page?{query}")
        );
    }
    let res = client
        .get(format!("{SERVER}/es/profile"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.headers()["location"], "/es/login?redirect=%2Fprofile");
    let watched = client
        .get(format!("{SERVER}/es/?hasFavorite=1"))
        .send()
        .await
        .unwrap();
    assert_eq!(
        watched.headers()["location"],
        "/es/login?redirect=%2F%3FhasFavorite%3D1"
    );
    let res = client
        .get(format!("{SERVER}/fr/api/users/994001"))
        .bearer_auth(&admin)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 404);

    for path in [
        "/admin/restaurants",
        "/admin/users",
        "/admin/settings",
        "/admin/jobs/lint",
        "/update/994001",
        "/api/users/994001/following",
    ] {
        let res = client
            .get(format!("{SERVER}{path}"))
            .bearer_auth(&reader)
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), 403, "{path}");
    }
    for path in [
        "/profile",
        "/messages",
        "/notifications",
        "/admin/settings",
        "/create",
    ] {
        let res = client.get(format!("{SERVER}{path}")).send().await.unwrap();
        assert_eq!(
            res.headers()["location"].to_str().unwrap(),
            format!("/login?redirect={}", path.replace('/', "%2F")),
            "{path}"
        );
    }
    for path in [
        "/admin/restaurants",
        "/listings?new=item",
        "/listings?new=job",
        "/listings?new=vehicle",
        "/listings?new=home",
        "/embed/pin/994001",
        "/embed/pin/994001?view=thread",
        "/profile/search-alerts?q=%3Cscript%3E",
        "/profile",
        "/admin/jobs/lint?check=a&severity=b",
    ] {
        let res = client
            .get(format!("{SERVER}{path}"))
            .bearer_auth(&admin)
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), 200, "{path}");
        if path.starts_with("/embed/") {
            assert_eq!(
                res.headers()["content-security-policy"],
                "frame-ancestors *"
            );
        } else {
            assert_eq!(res.headers()["cache-control"], "private, no-store");
        }
        let body = res.text().await.unwrap();
        assert!(!body.contains("<script>alert(9)</script>"), "{path}");
    }
    for (path, status, marker) in [
        ("/pin-not-found?lang=es", 404, "Pin no encontrado"),
        ("/pin-not-found?lang=ar&page", 404, "dir=\"rtl\""),
        ("/sitemap-restaurants.xml", 200, "<urlset"),
        (
            "/robots.txt",
            200,
            "Sitemap: http://cp-test-web:3080/sitemap.xml",
        ),
        (
            "/es/login",
            200,
            r#"<link rel="manifest" href="/manifest.webmanifest">"#,
        ),
        ("/es/map", 200, "http://cp-test-web:3080/og/site"),
        (
            "/pin/994001/first-page",
            200,
            "http://cp-test-web:3080/og/pin/994001",
        ),
        ("/pin/994001/first-page", 200, "noindex, follow"),
        ("/sitemap.xml?part=9999", 404, ""),
        ("/llms.txt", 200, "## Upcoming dates"),
        ("/api/horoscope?sign=unknown", 400, ""),
        ("/api/horoscope/me", 401, ""),
    ] {
        let response = client.get(format!("{SERVER}{path}")).send().await.unwrap();
        assert_eq!(response.status(), status, "{path}");
        assert!(response.text().await.unwrap().contains(marker), "{path}");
    }
    let manifest = client
        .get(format!("{SERVER}/manifest.webmanifest"))
        .send()
        .await
        .unwrap();
    assert!(
        manifest.headers()["content-type"]
            .to_str()
            .unwrap()
            .starts_with("application/manifest+json")
    );
    let manifest: Value = manifest.json().await.unwrap();
    assert_eq!(manifest["display"], "standalone");
    assert_eq!(manifest["icons"].as_array().unwrap().len(), 3);
    for icon in manifest["icons"].as_array().unwrap() {
        let icon = client
            .get(format!("{SERVER}{}", icon["src"].as_str().unwrap()))
            .send()
            .await
            .unwrap();
        assert_eq!(icon.status(), 200);
        assert_eq!(icon.headers()["content-type"], "image/png");
    }
    let map = client
        .get(format!("{SERVER}/sitemap.xml"))
        .send()
        .await
        .unwrap();
    assert_eq!(map.status(), 200);
    assert!(
        map.headers()["content-type"]
            .to_str()
            .unwrap()
            .starts_with("application/xml")
    );
    let body = map.text().await.unwrap();
    for slug in [
        "/on-this-day/02-29",
        "/pin/994029/indexed-page",
        "/forecasts/pages",
        "/person/page-person",
        "/activities/new-york",
        "/restaurants/seattle",
    ] {
        assert!(
            body.contains(&format!("<loc>{SERVER}{slug}</loc>")),
            "{slug}"
        );
    }
    assert!(!body.contains("/pin/994001/first-page"));
    assert!(body.ends_with("</urlset>"));
    db.execute(r#"INSERT INTO "DailyHoroscope"(sign,day,text) VALUES ('aries',(now() AT TIME ZONE 'UTC')::date,'Fixture text') ON CONFLICT(sign,day) DO UPDATE SET text=excluded.text"#,&[]).await.unwrap();
    let daily = client
        .get(format!("{SERVER}/api/horoscope?sign=aries"))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(daily["text"], "Fixture text");
    for (token, expected) in [(&admin, json!("aries")), (&reader, Value::Null)] {
        let response = client
            .get(format!("{SERVER}/api/horoscope/me"))
            .bearer_auth(token)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        let data = response.json::<Value>().await.unwrap();
        assert_eq!(data["sign"], expected);
        assert!(data["transits"].as_array().unwrap().len() <= 3);
        assert!(data.get("birthday").is_none());
    }
    let source = format!(
        "https://fixture.invalid/{}",
        chrono::Utc::now().timestamp_micros()
    );
    for (kind, profile) in [
        (
            "specials",
            json!({"pinSourceUrl":source,"name":"Fixture","checkedAt":"2026-01-01","menus":[],"specials":[]}),
        ),
        (
            "content",
            json!({"pinSourceUrl":source,"details":{"pinSourceUrl":source,"name":"Fixture","checkedAt":"2026-01-01","phone":null,"websiteUrl":null,"openingHours":[]}}),
        ),
    ] {
        let url = format!("{SERVER}/api/admin/restaurant-{kind}");
        let mut body = json!({"profile":profile});
        let create = |token: &str| client.post(&url).bearer_auth(token).json(&body);
        assert_eq!(create(&reader).send().await.unwrap().status(), 403);
        let created = create(&admin).send().await.unwrap();
        assert_eq!(created.status(), 201, "{kind}");
        let row = created.json::<Value>().await.unwrap();
        let id = row["id"].as_i64().unwrap();
        assert_eq!(create(&admin).send().await.unwrap().status(), 409);
        let by_id = format!("{url}/{id}");
        body["revision"] = row["revision"].clone();
        let update = client
            .put(&by_id)
            .bearer_auth(&admin)
            .json(&body)
            .send()
            .await
            .unwrap();
        assert_eq!(update.status(), 200);
        let updated = update.json::<Value>().await.unwrap();
        assert_eq!(
            client
                .delete(&by_id)
                .bearer_auth(&admin)
                .json(&body)
                .send()
                .await
                .unwrap()
                .status(),
            409
        );
        let archive = client
            .delete(&by_id)
            .bearer_auth(&admin)
            .json(&json!({"revision":updated["revision"]}))
            .send()
            .await
            .unwrap();
        assert_eq!(archive.status(), 200);
        let archived = archive.json::<Value>().await.unwrap();
        assert_eq!(archived["enabled"], false);
        let revision = &archived["revision"];
        let patch = client
            .patch(&by_id)
            .bearer_auth(&admin)
            .json(&json!({"enabled":true,"revision":revision}))
            .send()
            .await
            .unwrap();
        assert_eq!(patch.status(), 200);
        let current = client
            .get(&by_id)
            .bearer_auth(&admin)
            .send()
            .await
            .unwrap()
            .json::<Value>()
            .await
            .unwrap();
        assert_eq!(current["enabled"], true);
        let table = if kind == "specials" {
            "RestaurantSpecialVenue"
        } else {
            "RestaurantContent"
        };
        let count:i64=db.query_one(r#"SELECT count(*) FROM "AdminAudit" WHERE "userId"=994001 AND "table"=$1 AND "key"->>'id'=$2"#,&[&table,&id.to_string()]).await.unwrap().get(0);
        assert_eq!(count, 4);
    }
    let seed = |token: &str| {
        client
            .post(format!("{SERVER}/api/admin/restaurant-seed"))
            .bearer_auth(token)
    };
    let preview = json!({"dryRun":true,"userId":994001});
    assert_eq!(
        seed(&reader).json(&preview).send().await.unwrap().status(),
        403
    );
    assert_eq!(
        seed(&admin)
            .json(&json!({"dryRun":true,"regions":["not-a-place"]}))
            .send()
            .await
            .unwrap()
            .status(),
        400
    );
    let res = seed(&admin).json(&preview).send().await.unwrap();
    assert_eq!(res.status(), 200, "catalog preview");
    let result = res.json::<Value>().await.unwrap();
    assert_eq!(result["dryRun"], true);
    assert!(result["venuesValidated"].as_u64().unwrap() > 100);
    assert_eq!(result["pinsAdded"], json!([]));
    assert!(!result["pinsWouldAdd"].as_array().unwrap().is_empty());
    ad_cycle(&client, &admin, &reader, &db).await;
    ads_season::check(&client, &db).await;
    translation_cycle(&client, &admin, &reader, &db).await;
    sharing::check(&client, &db).await;
    metrics_cycle(&client, &reader, &db).await;
    operations_cycle(&client, &admin, &reader, &db).await;
    company_cycle(&client, &admin, &reader, &db).await;
    editor_cycle(&client, &admin, &reader, &db).await;
    job_pins::check(&db, &admin).await;
    ranked_search(&db, &client).await;
}

async fn ranked_search(db: &tokio_postgres::Client, client: &Client) {
    // Reverse event order relative to publication. Two posts with identical
    // timestamps straddle the page boundary. The newest is a weaker match.
    db.batch_execute(
        r#"
        INSERT INTO "Pin"(id,"userId",title,description,"utcStartDateTime","utcCreatedDateTime")
        SELECT 994700+i,994001,
            CASE WHEN i=27 THEN 'Description only' ELSE 'Rankfixture ' || i END,
            'Rankfixture',date '2026-01-01' + i,
            date '2025-01-01' + CASE WHEN i=27 THEN 30 WHEN i<=2 THEN 1 ELSE 29-i END
        FROM generate_series(1,27) AS i ON CONFLICT DO NOTHING"#,
    )
    .await
    .unwrap();
    for (params, expected) in [
        (
            "sort=relevance",
            (994703..=994726).chain([994702]).collect::<Vec<_>>(),
        ),
        ("sort=relevance&offset=25", vec![994701, 994727]),
        ("sort=date", (994703..=994727).rev().collect()),
    ] {
        let data = client
            .get(format!("{SERVER}/api/search?q=Rankfixture&{params}"))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json::<Value>()
            .await
            .unwrap();
        let ids = data["pins"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["id"].as_i64().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(ids, expected, "{params}");
    }
    let fragment = client
        .get(format!(
            "{SERVER}/search?q=Rankfixture&fragment=results&offset=25"
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .text()
        .await
        .unwrap();
    let cards = fragment
        .split(r#"data-pin-id=""#)
        .skip(1)
        .map(|s| s.split('"').next().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(cards, ["994701", "994727"]);
}

async fn assert_pin_visibility(client: &Client, token: &str, expected: bool) {
    for endpoint in ["/api/main", "/api/pins/search?q=pin%3A994001&sort=date"] {
        let response = client
            .get(format!("{SERVER}{endpoint}"))
            .bearer_auth(token)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200, "{endpoint}");
        let data = response.json::<Value>().await.unwrap();
        let visible = data["pins"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["id"] == 994001);
        assert_eq!(visible, expected, "{endpoint} visibility mismatch");
    }
}

async fn ad_cycle(client: &Client, admin: &str, user: &str, db: &tokio_postgres::Client) {
    let own = format!("{SERVER}/api/advertise/ads");
    let moderation = format!("{SERVER}/api/admin/sponsored-ads");
    // A fixture account in the disposable test DB, never a deployed ad.
    db.batch_execute(
        r#"UPDATE "User" SET "emailVerifiedDateTime"=now() WHERE id=994002;
 DELETE FROM "SponsoredAd" WHERE "userId"=994002 AND url='https://campaign.invalid/start';"#,
    )
    .await
    .unwrap();
    let fields = json!({"title":"Campaign","body":"Launch","impressions":1000,"url":"https://campaign.invalid/start","priceCents":1,"status":"active"});
    assert_eq!(
        client
            .get(&moderation)
            .bearer_auth(user)
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    assert_eq!(
        client
            .post(&moderation)
            .bearer_auth(user)
            .json(&fields)
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    let created = client
        .post(&own)
        .bearer_auth(user)
        .json(&fields)
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), 201);
    let campaign = created.json::<Value>().await.unwrap();
    assert_eq!(campaign["status"], "draft");
    assert_eq!(campaign["priceCents"], 500);
    let id = campaign["id"].as_i64().unwrap();
    let url = format!("{own}/{id}");
    let manage = format!("{moderation}/{id}");
    let translations = format!("{manage}/translations");
    let key = format!("u:{id}");
    assert_eq!(
        client
            .patch(&url)
            .bearer_auth(admin)
            .json(&fields)
            .send()
            .await
            .unwrap()
            .status(),
        404
    );
    let send = |v: Value| client.patch(&url).bearer_auth(user).json(&v);
    let translate = |endpoint: &str, token: &str, enabled: bool| {
        client
            .patch(endpoint)
            .bearer_auth(token)
            .json(&json!({"autoTranslate":enabled}))
    };
    assert_eq!(
        translate(&manage, user, false)
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    assert_eq!(
        translate(&url, admin, false).send().await.unwrap().status(),
        404
    );
    assert_eq!(
        send(json!({"autoTranslate":"false"}))
            .send()
            .await
            .unwrap()
            .status(),
        422
    );
    // Translation switches must leave a pending draft checkout intact.
    db.execute(
        r#"UPDATE "SponsoredAd" SET "stripeSessionId"='fixture-session' WHERE id=$1"#,
        &[&(id as i32)],
    )
    .await
    .unwrap();
    for (endpoint, token, enabled) in [(&url, user, false), (&manage, admin, true)] {
        let ad = translate(endpoint, token, enabled)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json::<Value>()
            .await
            .unwrap();
        assert_eq!(ad["status"], "draft");
        assert_eq!(ad["autoTranslate"], enabled);
        assert_eq!(ad["priceCents"], 500);
        let row = db
            .query_one(
                r#"SELECT "autoTranslate","stripeSessionId" FROM "SponsoredAd" WHERE id=$1"#,
                &[&(id as i32)],
            )
            .await
            .unwrap();
        assert_eq!(row.get::<_, bool>(0), enabled);
        assert_eq!(row.get::<_, Option<&str>>(1), Some("fixture-session"));
    }
    assert_eq!(
        send(json!({"dailyLimit":0})).send().await.unwrap().status(),
        422
    );
    assert_eq!(
        send(json!({"dailyLimit":1})).send().await.unwrap().status(),
        200
    );
    let source = client
        .get(&translations)
        .bearer_auth(admin)
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let payload = json!({"sourceHash":source["sourceHash"],"translations":{"es":{"title":"Campaña","body":"Lanzamiento"}}});
    assert_eq!(
        client
            .post(&translations)
            .bearer_auth(admin)
            .json(&payload)
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    let pending = client
        .get(format!("{moderation}/translations"))
        .bearer_auth(admin)
        .send()
        .await
        .unwrap();
    assert_eq!(pending.status(), 200);
    assert_eq!(
        client
            .patch(&manage)
            .bearer_auth(admin)
            .json(&json!({"status":"in_review"}))
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    assert_eq!(send(fields.clone()).send().await.unwrap().status(), 409);
    let approve = || {
        client
            .post(&manage)
            .bearer_auth(admin)
            .json(&json!({"action":"approve"}))
    };
    assert_eq!(approve().send().await.unwrap().status(), 200);
    assert_eq!(approve().send().await.unwrap().status(), 409);
    for (endpoint, token, enabled) in [(&manage, admin, false), (&url, user, true)] {
        let ad = translate(endpoint, token, enabled)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json::<Value>()
            .await
            .unwrap();
        assert_eq!(ad["status"], "active");
        assert_eq!(ad["autoTranslate"], enabled);
        let stored = client
            .get(&manage)
            .bearer_auth(admin)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json::<Value>()
            .await
            .unwrap();
        assert_eq!(stored["autoTranslate"], enabled);
    }
    for paused in [true, false] {
        assert_eq!(
            send(json!({"paused":paused}))
                .send()
                .await
                .unwrap()
                .status(),
            200
        )
    }
    // A regional program must carry its own tracking ID in the destination,
    // impression and click. The US sponsored campaign is not spent abroad.
    db.batch_execute(r#"INSERT INTO "AppSetting"(key,value,"utcUpdatedDateTime") VALUES ('amazonTags','{"GB":"testuk-21"}',now())
        ON CONFLICT(key) DO UPDATE SET value=excluded.value;"#).await.unwrap();
    let avoid=db.query_one(r#"SELECT coalesce(string_agg('ad:'||id,','),'') FROM "Ad" WHERE store='US' AND url~*'^https?://(www\.|m\.)?ebay\.com/'"#,&[]).await.unwrap().get::<_,String>(0);
    let data = client
        .get(format!(
            "{SERVER}/api/ads?slot=pin-side&lang=es&not={avoid}"
        ))
        .header("accept-language", "en-GB")
        .header("cf-ipcountry", "DE")
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(data["store"], "GB");
    let pool = data["ads"].as_array().unwrap();
    assert!(
        pool.iter()
            .all(|a| a["store"] == "GB" && a["key"] != key && a.get("_tag").is_none())
    );
    let regional = pool
        .iter()
        .find(|a| {
            a["url"]
                .as_str()
                .unwrap_or_default()
                .starts_with("https://www.amazon.co.uk/")
        })
        .unwrap();
    assert!(regional["url"].as_str().unwrap().contains("tag=testuk-21"));
    let ad_key = regional["key"].as_str().unwrap();
    let clicked = client
        .post(format!("{SERVER}/api/ads/click"))
        .json(&json!({"slot":"pin-side","key":ad_key,"store":"GB"}))
        .send()
        .await
        .unwrap();
    assert_eq!(clicked.status(), 204);
    assert!(db.query_opt(r#"SELECT FROM "AdClick" c JOIN "AdImpression" i USING("adKey",store,tag,slot) WHERE c.store='GB' AND c.tag='testuk-21' AND c."adKey"=$1 AND c.url=$2 LIMIT 1"#,&[&ad_key,&regional["url"].as_str().unwrap()]).await.unwrap().is_some());
    let serve = || {
        client
            .get(format!("{SERVER}/api/ads?slot=pin-side&lang=es"))
            .header("accept-language", "es-US")
    };
    let bots = serve()
        .header("user-agent", "fixturebot")
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(bots["ads"], json!([]));
    for (viewer, expected) in [(admin, true), (user, true), (user, false)] {
        let res = serve().bearer_auth(viewer).send().await.unwrap();
        assert_eq!(res.status(), 200);
        let data = res.json::<Value>().await.unwrap();
        let found = data["ads"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["key"] == key);
        assert_eq!(found.is_some(), expected);
        if let Some(ad) = found {
            assert_eq!(ad["title"], "Campaña");
            assert!(ad.get("userId").is_none())
        }
    }
    for viewer in [admin, user, user] {
        let res = client
            .post(format!("{SERVER}/api/ads/click"))
            .bearer_auth(viewer)
            .json(&json!({"slot":"pin-side","key":key,"page":"/pin/994001"}))
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), 204)
    }
    let res = client.get(&manage).bearer_auth(admin).send().await.unwrap();
    assert_eq!(res.status(), 200);
    let v = res.json::<Value>().await.unwrap();
    for k in ["uniques", "clicks", "impressions"] {
        assert_eq!(v["stats"][k], 1, "{k}")
    }
    assert_eq!(
        client
            .get(&own)
            .bearer_auth(user)
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    assert_eq!(
        client
            .delete(&url)
            .bearer_auth(user)
            .send()
            .await
            .unwrap()
            .status(),
        409
    );
    assert_eq!(
        client
            .patch(&manage)
            .bearer_auth(admin)
            .json(&json!({"title":"Revised","status":"in_review"}))
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    assert_eq!(
        client
            .post(&translations)
            .bearer_auth(admin)
            .json(&payload)
            .send()
            .await
            .unwrap()
            .status(),
        409
    );
    assert_eq!(
        client
            .post(&manage)
            .bearer_auth(admin)
            .json(&json!({"action":"reject","reason":"Test"}))
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    assert_eq!(
        client
            .delete(&url)
            .bearer_auth(user)
            .send()
            .await
            .unwrap()
            .status(),
        204
    );
}

async fn translation_cycle(client: &Client, admin: &str, user: &str, db: &tokio_postgres::Client) {
    db.batch_execute(r#"INSERT INTO "PinProTip"(id,"pinId",tip) VALUES(994001,994001,'Bring water') ON CONFLICT(id) DO NOTHING;
 DELETE FROM "PinTranslation" WHERE "pinId"=994001 AND locale='es';
 DELETE FROM "PinProTipTranslation" WHERE "proTipId"=994001 AND locale='es';
 DELETE FROM "CompanyProductTranslation" WHERE "productId"=994001 AND locale='es';"#).await.unwrap();
    let base = format!("{SERVER}/api/admin/");
    let get = |name: &str| client.get(format!("{base}{name}")).bearer_auth(admin);
    let save = |name: &str, body: Value| {
        client
            .post(format!("{base}{name}"))
            .bearer_auth(admin)
            .json(&body)
    };
    for path in [
        "translations",
        "content-translations",
        "translations/audit",
        "pro-tip-translations",
    ] {
        assert_eq!(
            client
                .get(format!("{base}{path}"))
                .bearer_auth(user)
                .send()
                .await
                .unwrap()
                .status(),
            403
        );
    }
    for path in [
        "translations?locale=en",
        "content-translations?table=nope",
        "translations/audit?only=nope",
        "translations/audit?sinceDays=0",
    ] {
        assert_eq!(get(path).send().await.unwrap().status(), 400, "{path}");
    }
    let audit = get("translations/audit?sinceDays=1").send().await.unwrap();
    assert_eq!(audit.status(), 200);
    assert_eq!(
        audit.json::<Value>().await.unwrap()["checks"]
            .as_object()
            .unwrap()
            .len(),
        7
    );
    let catalog = get("content-translations").send().await.unwrap();
    assert_eq!(catalog.status(), 200);
    assert_eq!(
        catalog.json::<Value>().await.unwrap()["tables"]
            .as_array()
            .unwrap()
            .len(),
        15
    );
    for (name, route, key) in [
        (
            "translations",
            "translations?locale=es&after=994000",
            "pins",
        ),
        (
            "pro-tip-translations",
            "pro-tip-translations?locale=es&after=994000",
            "tips",
        ),
        (
            "content-translations",
            "content-translations?table=company-product&locale=es&limit=500",
            "rows",
        ),
    ] {
        let res = get(route).send().await.unwrap();
        assert_eq!(res.status(), 200, "{name}");
        let data = res.json::<Value>().await.unwrap();
        let selected = data[key]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == 994001 || r["proTipId"] == 994001 || r["key"]["id"] == 994001)
            .unwrap();
        let mut payload = json!({"table":"company-product","translations":[{"pinId":994001,"proTipId":994001,"key":{"id":994001},"locale":"es","title":"Primera página","tip":"Trae agua","fields":{"name":"Ejemplo","summary":"Ejemplo"},"sourceHash":"stale"}]});
        let skipped = save(name, payload.clone())
            .send()
            .await
            .unwrap()
            .json::<Value>()
            .await
            .unwrap();
        assert_eq!(skipped["saved"], 0);
        assert_eq!(skipped["skipped"].as_array().unwrap().len(), 1);
        payload["translations"][0]["sourceHash"] = selected["sourceHash"].clone();
        let response = save(name, payload).send().await.unwrap();
        assert_eq!(response.status(), 200, "{name}");
        assert_eq!(
            response.json::<Value>().await.unwrap()["saved"],
            1,
            "{name}"
        );
    }
}

async fn operations_cycle(client: &Client, admin: &str, user: &str, db: &tokio_postgres::Client) {
    let base = format!("{SERVER}/api/admin");
    // Fill the anonymous home cache before each change, then exercise real
    // admin writes and fresh renders with both cached and uncached routes.
    for (key, enabled, disabled, attribute) in [
        (
            "slider-typing",
            json!({"enabled":true}),
            json!({"enabled":false}),
            "data-slider-typing",
        ),
        (
            "timeline-video",
            json!({"mobile":true,"desktop":false}),
            json!({"mobile":false,"desktop":true}),
            "data-video-mobile",
        ),
    ] {
        let url = format!("{base}/{key}");
        let original = client
            .get(&url)
            .bearer_auth(admin)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json::<Value>()
            .await
            .unwrap();
        for setting in [enabled, disabled, original] {
            let saved = client
                .put(&url)
                .bearer_auth(admin)
                .json(&setting)
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap();
            assert_eq!(saved.json::<Value>().await.unwrap(), setting);
            for path in ["/", "/es/map", "/search?q=Page"] {
                let html = client
                    .get(format!("{SERVER}{path}"))
                    .send()
                    .await
                    .unwrap()
                    .error_for_status()
                    .unwrap()
                    .text()
                    .await
                    .unwrap();
                let attrs = html
                    .split_once("<body")
                    .unwrap()
                    .1
                    .split_once('>')
                    .unwrap()
                    .0;
                let field = if key == "timeline-video" {
                    "mobile"
                } else {
                    "enabled"
                };
                assert_eq!(
                    attrs.contains(attribute),
                    setting[field] == true,
                    "{path} {key} {attrs}"
                );
                if key == "timeline-video" {
                    assert_eq!(
                        attrs.contains("data-video-desktop"),
                        setting["desktop"] == true
                    );
                }
            }
        }
    }
    let post = |name: &str, body: Value| {
        client
            .post(format!("{base}/{name}"))
            .bearer_auth(admin)
            .json(&body)
    };
    for path in ["source-wikis", "weekly-digest", "activity-seed"] {
        assert_eq!(
            client
                .post(format!("{base}/{path}"))
                .bearer_auth(user)
                .json(&json!({}))
                .send()
                .await
                .unwrap()
                .status(),
            403,
            "{path}"
        );
    }
    db.batch_execute(r#"INSERT INTO "Source"(id,"urlKey",url,kind) VALUES(994001,'wiki-fixture.invalid/story','https://wiki-fixture.invalid/story','web') ON CONFLICT(id) DO UPDATE SET status='pending',"wikiVersion"=0;
 INSERT INTO "PinSource"("pinId","sourceId",role) VALUES(994001,994001,'reference') ON CONFLICT DO NOTHING;
 INSERT INTO "User"(id,"userName","firstName","lastName",role) VALUES(994003,'@TravelDesk','Travel','Desk','user') ON CONFLICT DO NOTHING;"#).await.unwrap();
    let pending: Value = client
        .get(format!("{base}/source-wikis?pinId=994001"))
        .bearer_auth(admin)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(
        pending["sources"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["id"] == 994001)
    );
    assert_eq!(
        post("source-wikis", json!({"wikis":[{"wiki":{}}]}))
            .send()
            .await
            .unwrap()
            .status(),
        400
    );
    let topic = json!({"title":"Topic","summary":"Topic summary","body":"Body","tags":[" TEST ","test","other"]});
    let mut root = topic.clone();
    root["topics"] = json!([topic]);
    for (rewrite, status) in [(false, "saved"), (false, "unchanged"), (true, "saved")] {
        let body = json!({"rewrite":rewrite,"wikis":[{"url":"https://www.wiki-fixture.invalid/story#notes","wiki":root,"text":"Source text"}]});
        let output: Value = post("source-wikis", body)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(output["results"][0]["status"], status, "{output}");
    }
    let record=db.query_one(r#"SELECT "wikiVersion",tags::text[] FROM "Source" s JOIN "SourceWiki" w ON w."sourceId"=s.id WHERE s.id=994001 AND type='Topic'"#,&[]).await.unwrap();
    assert_eq!(record.get::<_, i32>(0), 2);
    assert_eq!(record.get::<_, Vec<String>>(1), ["test", "other"]);
    for index in [false, true] {
        let output: Value = post(
            "activity-seed",
            json!({"cities":["new-york"],"dryRun":true,"index":index}),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
        assert_eq!(output["dryRun"], true);
    }
    db.batch_execute(
        r#"INSERT INTO "Favorite"("userId","pinId") VALUES(994001,994001) ON CONFLICT DO NOTHING;
 UPDATE "Pin" SET "utcStartDateTime"=now()+interval '1 day' WHERE id=994001;"#,
    )
    .await
    .unwrap();
    assert_eq!(
        post("weekly-digest", json!({}))
            .send()
            .await
            .unwrap()
            .status(),
        503
    );
    assert!(
        db.query_opt(r#"SELECT FROM "DigestSend" WHERE "userId"=994001"#, &[])
            .await
            .unwrap()
            .is_none()
    );
}

async fn metrics_cycle(client: &Client, user: &str, db: &tokio_postgres::Client) {
    let base = format!("{SERVER}/api/pins");
    let submit = |path: &str| client.post(format!("{base}/{path}"));
    assert_eq!(
        submit("994001/view")
            .header("user-agent", "Fixture crawler")
            .send()
            .await
            .unwrap()
            .status(),
        204
    );
    assert_eq!(
        submit("impressions")
            .json(&json!({"ids":[0]}))
            .send()
            .await
            .unwrap()
            .status(),
        400
    );
    assert_eq!(
        submit("impressions")
            .json(&json!({"ids":vec![994001;201]}))
            .send()
            .await
            .unwrap()
            .status(),
        400
    );
    assert_eq!(
        submit("popular-queries")
            .json(&json!({"q":42}))
            .send()
            .await
            .unwrap()
            .status(),
        400
    );
    // A gallery produces several cache rows with the same pin-wide count.
    db.batch_execute(
        r#"INSERT INTO "Medium"(id,type,"originalUrl") VALUES
            (994091,'1','https://example.invalid/first.jpg'),
            (994092,'1','https://example.invalid/second.jpg') ON CONFLICT DO NOTHING;
           INSERT INTO "PinMedium"(id,"pinId","mediumId") VALUES
            (994091,994001,994091),(994092,994001,994092) ON CONFLICT DO NOTHING;"#,
    )
    .await
    .unwrap();
    let since: chrono::DateTime<chrono::Utc> =
        db.query_one("SELECT now()", &[]).await.unwrap().get(0);
    let guest = submit("994001/view?lang=fr")
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let cookie = guest.headers()["set-cookie"]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    assert!(cookie.starts_with("vid="));
    let first = guest.json::<Value>().await.unwrap();
    let repeat = submit("994001/view?lang=en")
        .header("cookie", cookie)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert!(first["viewCount"].as_i64().is_some_and(|n| n >= 1));
    assert_eq!(first, repeat);
    let snapshot = db
        .query_one(
            r#"SELECT now(), (SELECT count(*)::int FROM "PinView" WHERE "pinId"=994001),
                (SELECT count(*) FROM "PinBaseCache" WHERE id=994001)"#,
            &[],
        )
        .await
        .unwrap();
    let until: chrono::DateTime<chrono::Utc> = snapshot.get(0);
    let views: i32 = snapshot.get(1);
    assert!(snapshot.get::<_, i64>(2) >= 2);
    assert_eq!(first["viewCount"], views);
    let changes = db
        .query(include_str!("../src/extra/live.sql"), &[&since, &until])
        .await
        .unwrap();
    let event = changes
        .iter()
        .find(|row| row.get::<_, i32>("id") == 994001)
        .unwrap();
    assert_eq!(event.get::<_, &str>("action"), "view");
    assert_eq!(event.get::<_, i32>("viewCount"), views);
    for _ in 0..2 {
        submit("994001/view?lang=de")
            .bearer_auth(user)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        for (url, body) in [
            ("impressions", json!({"ids":[994001,994001,2147483647]})),
            ("popular-queries", json!({"q":"tag:Pages    travel"})),
            ("popular-queries", json!({"q":"pin:994001 OR travel"})),
            ("popular-queries", json!({"q":"plain words"})),
        ] {
            assert_eq!(
                submit(url)
                    .bearer_auth(user)
                    .json(&body)
                    .send()
                    .await
                    .unwrap()
                    .status(),
                204
            );
        }
    }
    for sql in [
        r#"SELECT count(*) FROM "PinView" WHERE "pinId"=994001 AND viewer='u:994002' AND "userId"=994002 AND locale='de'"#,
        r#"SELECT count(*) FROM "PinImpression" WHERE viewer='u:994002' AND "pinId"=994001"#,
        r#"SELECT count(*) FROM "SearchQueryLog" WHERE viewer='u:994002'"#,
        r#"SELECT count(*) FROM "SearchQueryLog" WHERE viewer='u:994002' AND query='tag:Pages travel'"#,
    ] {
        assert_eq!(
            db.query_one(sql, &[]).await.unwrap().get::<_, i64>(0),
            1,
            "{sql}"
        );
    }
}

async fn company_cycle(client: &Client, admin: &str, user: &str, db: &tokio_postgres::Client) {
    let hub = format!("{SERVER}/api/admin/company-hub");
    let conflicts = format!("{SERVER}/api/admin/conflicts");
    for url in [&hub, &conflicts] {
        assert_eq!(
            client
                .get(url)
                .bearer_auth(user)
                .send()
                .await
                .unwrap()
                .status(),
            403
        );
        assert_eq!(
            client
                .put(url)
                .bearer_auth(user)
                .json(&json!({}))
                .send()
                .await
                .unwrap()
                .status(),
            403
        );
    }
    db.batch_execute(r#"INSERT INTO "Company"(id,name) VALUES(994005,'Hub Company') ON CONFLICT DO NOTHING;
 INSERT INTO "Pin"(id,title,"userId","companyId","utcStartDateTime") VALUES(994005,'Hub Page',994001,994005,now()),(994006,'Product news',994001,994005,now()) ON CONFLICT DO NOTHING;"#).await.unwrap();
    let payload = json!({"company":"Hub Company","hubPinId":994005,"products":[{"name":"Devices","children":[{"name":"Mobile","summary":"Phone","pinIds":[994006],"milestones":[{"label":"Launch","pinId":994006}]}]}]});
    let put = |body: &Value| client.put(&hub).bearer_auth(admin).json(body);
    let saved: Value = put(&payload)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let child = &saved["tree"]["products"][0]["children"][0];
    assert_eq!(child["milestones"][0]["label"], "Launch");
    assert_eq!(child["pins"][0]["id"], 994006);
    let mut invalid = payload.clone();
    invalid["hubPinId"] = 994001.into();
    assert_eq!(put(&invalid).send().await.unwrap().status(), 400);
    invalid = payload.clone();
    invalid["products"] = json!([{"name":"A"},{"name":"a"}]);
    assert_eq!(put(&invalid).send().await.unwrap().status(), 409);
    let reread: Value = client
        .get(&hub)
        .bearer_auth(admin)
        .query(&[("company", "Hub Company")])
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(reread, saved, "Duplicate products must roll back");
    let page = client
        .get(format!("{SERVER}/pin/994005/hub-page"))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(page.contains("/company/hub-company/mobile"));
    let replace = |body: Value| client.put(&conflicts).bearer_auth(admin).json(&body);
    assert_eq!(
        replace(json!({"tickers":[{"ticker":"TEST","sector":"invalid"}]}))
            .send()
            .await
            .unwrap()
            .status(),
        400
    );
    let result:Value=replace(json!({"committees":[{"committeeId":"ZZZZ","sectors":["defense"]}],"tickers":[{"ticker":"cp-test","sector":"defense"}]})).send().await.unwrap().error_for_status().unwrap().json().await.unwrap();
    assert_eq!(result["tickers"], 1);
    assert!(result["wikis"]["companies"].as_i64().unwrap() >= 2);
    let value: Value = client
        .get(&conflicts)
        .bearer_auth(admin)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(value["tickers"].as_i64().unwrap() >= 1);
    let run = |body: Value| client.post(&conflicts).bearer_auth(admin).json(&body);
    assert_eq!(
        run(json!({"steps":["bad"]})).send().await.unwrap().status(),
        400
    );
    let result: Value = run(json!({"steps":["names","wikis"],"wikis":["committees"]}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(result["names"]["holdings"].is_number());
    assert!(result["wikis"]["committees"].is_number());
}

async fn editor_cycle(client: &Client, admin: &str, reader: &str, db: &tokio_postgres::Client) {
    db.batch_execute(r#"INSERT INTO "Pin"(id,"userId",title,"utcStartDateTime") VALUES(994081,994001,'Map fixture','2026-03-03') ON CONFLICT DO NOTHING;
        INSERT INTO "PinHotel"("pinId",rooms,cleanliness,service,value,acclaim,location,source,basis)
           VALUES(994081,4.5,3,2.5,4,4.5,5,'hand','Local score <script>') ON CONFLICT DO NOTHING;
        INSERT INTO "Notification"(id,"userId","actorId",type,"pinId") VALUES(994081,994002,994001,'pin',994081)
           ON CONFLICT(id) DO UPDATE SET "utcReadDateTime"=null,"utcDeletedDateTime"=null;"#).await.unwrap();
    let preview = format!("{SERVER}/es/notifications/preview");
    assert_eq!(client.get(&preview).send().await.unwrap().status(), 401);
    let response = client
        .get(&preview)
        .bearer_auth(reader)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    assert!(
        response.headers()["cache-control"]
            .to_str()
            .unwrap()
            .contains("no-store")
    );
    let html = response.text().await.unwrap();
    for value in ["Marcar todo como leído", "/es/pin/994081", "Map fixture"] {
        assert!(html.contains(value), "preview missing {value}");
    }
    let page = format!("{SERVER}/notifications?type=pin");
    let html = client
        .get(&page)
        .bearer_auth(reader)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(html.contains(r#"id="inbox""#));
    assert!(html.contains(r#"option value="pin" selected"#));
    // Reading or switching tabs must not acknowledge the current batch.
    let feed = |kind: &str| {
        client
            .get(format!("{SERVER}/notifications?type={kind}"))
            .bearer_auth(reader)
    };
    for kind in ["watching", "unread"] {
        let html = feed(kind)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .text()
            .await
            .unwrap();
        assert!(html.contains(&format!(
            r#"href="/notifications?type={kind}" aria-current="page""#
        )));
        assert!(html.contains("Map fixture") && html.contains("data-read-all"));
    }
    client
        .post(format!("{SERVER}/api/notifications/read"))
        .bearer_auth(reader)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let html = client
        .get(&page)
        .bearer_auth(reader)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(!html.contains("data-read-all"));
    let unread = feed("unread")
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(!unread.contains("Map fixture") && unread.contains("No notifications."));
    let url = format!("{SERVER}/api/pins/994081");
    let edit = |body: Value| client.put(&url).bearer_auth(admin).json(&body);
    let v = json!({"latitude":21.5,"longitude":179,"flightPath":{"points":[[23,179],[24,181]],"label":"Trip","estimated":true}});
    assert_eq!(
        client
            .put(&url)
            .bearer_auth(reader)
            .json(&v)
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    edit(v.clone())
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    for invalid in [
        json!({"latitude":12}),
        json!({"latitude":91,"longitude":-110}),
        json!({"latitude":0,"longitude":0,"flightPath":{"points":[[1,2]]}}),
    ] {
        assert_eq!(edit(invalid).send().await.unwrap().status(), 400);
    }
    let get = || client.get(&url).bearer_auth(admin);
    let pin = get()
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(pin["latitude"], 21.5);
    assert_eq!(pin["longitude"].as_f64(), Some(179.0));
    assert_eq!(pin["flightPath"]["points"], v["flightPath"]["points"]);
    for (path, needle) in [
        ("/update/994081", "data-points=\"[[23,179],[24,181]]\""),
        ("/pin/994081/map-fixture", "class=\"pin-map\""),
        ("/pin/994081/map-fixture", "Local score &lt;script&gt;"),
        ("/es/pin/994081/map-fixture", "4.5/5"),
    ] {
        let html = client
            .get(format!("{SERVER}{path}"))
            .bearer_auth(admin)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .text()
            .await
            .unwrap();
        assert!(html.contains(needle), "{path} missing {needle}");
    }
    edit(json!({"latitude":null,"longitude":null,"flightPath":null}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let pin = get()
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    for key in ["latitude", "longitude", "flightPath"] {
        assert!(pin[key].is_null());
    }
}

// Some alerts were sent with pre-0224 handles and later imports reused
// them. Both disclosure sets belong to the same entitlement-checked page.
async fn trader_profiles(db: &tokio_postgres::Client, client: &Client, admin: &str, reader: &str) {
    db.batch_execute(r#"
        INSERT INTO "TraderPosition" ("traderSlug","traderName",ticker,instrument,action,"tradeDate",summary,"sourceUrl","sourceTitle")
        VALUES ('shrubstack','Shrubstack','XX1','stock','buy',current_date,'duplicate fixture','https://example.org/fixture','Fixture'),
               ('le-shrub','Le Shrub','XX1','stock','buy',current_date,'canonical fixture','https://example.org/fixture','Fixture'),
               ('shrubstack','Shrubstack','XX2','stock','buy',current_date,'private fixture','https://example.org/fixture','Fixture'),
               ('hfir','HFIR','XX3','stock','sell',current_date,'private fixture','https://example.org/fixture','Fixture')
        ON CONFLICT DO NOTHING"#).await.unwrap();

    for (old, slug, count) in [("shrubstack", "le-shrub", 2), ("hfir", "hfi-research", 1)] {
        let old_url = format!("{SERVER}/fr/person/{old}?tradeOffset=25");
        let res = client.get(old_url).send().await.unwrap();
        assert_eq!(res.status(), 308);
        assert_eq!(
            res.headers()["location"],
            format!("/fr/person/{slug}?tradeOffset=25")
        );
        let page = client
            .get(format!("{SERVER}/person/{slug}"))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        assert!(page.contains(r#"id="premium-trades""#));
        assert!(page.contains(&format!(r#"data-portfolio="{slug}""#)));
        assert!(!page.contains("private fixture"));
        for identity in [old, slug] {
            let url = format!("{SERVER}/api/traders/{identity}");
            for viewer in [None, Some(reader)] {
                let mut req = client.get(&url);
                if let Some(token) = viewer {
                    req = req.bearer_auth(token);
                }
                let res = req.send().await.unwrap();
                assert_eq!(res.headers()["cache-control"], "private, no-store");
                assert_eq!(
                    res.json::<Value>().await.unwrap(),
                    json!({"locked":true,"count":count})
                );
            }
            let res = client.get(&url).bearer_auth(admin).send().await.unwrap();
            assert_eq!(res.headers()["cache-control"], "private, no-store");
            let payload: Value = res.json().await.unwrap();
            assert_eq!(payload["locked"], false);
            let positions = payload["positions"].as_array().unwrap();
            assert_eq!(positions.len(), count);
            assert!(
                positions
                    .iter()
                    .all(|r| r["traderSlug"] == slug && r["summary"] != "duplicate fixture")
            );
        }
    }
    let directory = client
        .get(format!("{SERVER}/premium"))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert_eq!(
        directory.matches("/person/le-shrub#premium-trades").count(),
        1
    );
    assert!(directory.contains("Le Shrub · 2") && directory.contains("HFI Research · 1"));
}
