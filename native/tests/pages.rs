// Run on the same disposable container network as native/tests/isolated.sh.
use base64::{Engine, engine::general_purpose::STANDARD};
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
fn path_for(file: &str) -> String {
    let path = file
        .strip_prefix("src/app/[lang]")
        .unwrap()
        .strip_suffix("/page.tsx")
        .unwrap()
        .replace("/(account)", "")
        .replace("/(timeline)", "");
    match path.as_str() {
        "" => "/".into(),
        "/activities/[city]" => "/activities/new-york".into(),
        "/restaurants/[region]" => "/restaurants/seattle".into(),
        "/company/[slug]" => "/company/page-works".into(),
        "/company/[slug]/[product]" => "/company/page-works/example".into(),
        "/pin/[id]/[slug]" => "/pin/994001/first-page".into(),
        "/tag/[slug]" => "/tag/page-guide".into(),
        "/person/[slug]" => "/person/page-person".into(),
        "/election/[year]" => "/election/2026".into(),
        "/on-this-day/[day]" => "/on-this-day/07-11".into(),
        "/forecasts/[industry]" => "/forecasts/pages".into(),
        "/update/[id]" => "/update/994001".into(),
        "/respond/[respondId]" => "/respond/994001".into(),
        _ => path,
    }
}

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
    let salt = b"test-html-pages!";
    let mut digest = [0; 64];
    pbkdf2::pbkdf2_hmac::<sha2::Sha512>(b"fixture-pages", salt, 210000, &mut digest);
    let hash = format!("pbkdf2$210000${}", STANDARD.encode(digest));
    db.execute(r#"INSERT INTO "User"(id,"userName","firstName","lastName",email,password,salt,role,birthday,about)
        VALUES(994001,'@pageadmin','Test','Admin','adminpages@example.invalid',$1,$2,'admin','1990-03-21','</textarea><script>alert(9)</script>'),
        (994002,'@pagereader','Test','Reader','readerpages@example.invalid',$1,$2,'user',NULL,NULL)
        ON CONFLICT(id) DO NOTHING"#,&[&hash,&STANDARD.encode(salt)]).await.unwrap();
    db.batch_execute(r#"INSERT INTO "Company"(id,name) VALUES(994001,'Page Works') ON CONFLICT DO NOTHING;
        INSERT INTO "Pin"(id,"userId",title,"utcStartDateTime","companyId") VALUES (994001,994001,'First page',now(),994001) ON CONFLICT DO NOTHING;
        INSERT INTO "CompanyProduct"(id,"companyId",name) VALUES(994001,994001,'Example') ON CONFLICT DO NOTHING;
        INSERT INTO "CompanyProductPin"("productId","pinId") VALUES (994001,994001) ON CONFLICT DO NOTHING;
        INSERT INTO "Person"(id,slug,name) VALUES(994001,'page-person','Page Person') ON CONFLICT DO NOTHING;
        INSERT INTO "PinTag"(id,"pinId",name,kind,source) VALUES(994001,994001,'Page Guide','topic','user') ON CONFLICT DO NOTHING;
        INSERT INTO "IndustryForecast"(id,industry,slug,title,tags) VALUES(994001,'Pages','pages','Sample report',ARRAY['Page Guide']) ON CONFLICT DO NOTHING;"#).await.unwrap();
    let client = Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .build()
        .unwrap();
    let admin = token(&client, "adminpages@example.invalid").await;
    let reader = token(&client, "readerpages@example.invalid").await;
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
        ("/es/search?q=pin%3A994001", "/es/pin/994001/first-page"),
        ("/ar/map", r#"dir="rtl""#),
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
    let res = client
        .get(format!("{SERVER}/es/profile"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.headers()["location"], "/es/login");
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
        assert_eq!(res.headers()["location"], "/login", "{path}");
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
        ("/llms.txt", 200, "## Upcoming dates"),
        ("/api/horoscope?sign=unknown", 400, ""),
        ("/api/horoscope/me", 401, ""),
    ] {
        let response = client.get(format!("{SERVER}{path}")).send().await.unwrap();
        assert_eq!(response.status(), status, "{path}");
        assert!(response.text().await.unwrap().contains(marker), "{path}");
    }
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
