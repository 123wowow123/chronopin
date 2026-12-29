// Only run with the disposable database and web server on a private network.
// The command below creates its fixtures exclusively inside cp-rust-test-db.
use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::{Client, Method};
use serde_json::{Value, json};

#[tokio::test]
#[ignore = "requires the disposable PostGIS test stack"]
async fn account_and_watch_cycle() {
    let url = std::env::var("DATABASE_URL").unwrap();
    assert_eq!(
        url::Url::parse(&url).unwrap().host_str(),
        Some("cp-rust-test-db")
    );
    let (db, connection) = tokio_postgres::connect(&url, tokio_postgres::NoTls)
        .await
        .unwrap();
    tokio::spawn(async move { connection.await.unwrap() });
    let salt = b"local-test-only!";
    let mut hash = [0; 64];
    pbkdf2::pbkdf2_hmac::<sha2::Sha512>(b"fixture-only", salt, 210000, &mut hash);
    let encoded = format!("pbkdf2$210000${}", STANDARD.encode(hash));
    db.execute(r#"INSERT INTO "User" (id,"userName","firstName","lastName",email,password,salt) VALUES
 (991001,'@fixtureone','Test','One','one@example.invalid',$1,$2),(991002,'@fixturetwo','Test','Two','two@example.invalid',$1,$2) ON CONFLICT(id) DO UPDATE SET password=$1,salt=$2"#,&[&encoded,&STANDARD.encode(salt)]).await.unwrap();
    db.batch_execute(r#"INSERT INTO "Company"(id,name) VALUES (991001,'Test fixtures') ON CONFLICT DO NOTHING;
 INSERT INTO "Pin"(id,"userId",title,"utcStartDateTime","companyId") VALUES
 (991001,991001,'Test timeline','2026-12-01',991001),(991002,991002,'Next test','2026-12-02',991001) ON CONFLICT DO NOTHING;"#).await.unwrap();
    let client = Client::new();
    let base = "http://cp-test-web:3080";
    let login = client
        .post(format!("{base}/auth/local"))
        .json(&json!({"email":"one@example.invalid","password":"fixture-only"}))
        .send()
        .await
        .unwrap();
    assert_eq!(login.status(), 200);
    let token = login.json::<Value>().await.unwrap()["token"]
        .as_str()
        .unwrap()
        .to_string();
    let response = client
        .post(format!("{base}/api/pins/991001/favorite"))
        .header("origin", "https://outside.invalid")
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 403);
    let response = client
        .post(format!("{base}/api/pins/991001/favorite"))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 401);
    let request = |method: Method, path: &str| {
        client
            .request(method, format!("{base}{path}"))
            .bearer_auth(&token)
    };
    for (method, path, expected) in [
        ("GET", "/api/users/me", 200),
        ("POST", "/api/pins/991001/favorite", 201),
        ("GET", "/api/pins/watched?ids=991001", 200),
        ("POST", "/api/pins/991001/like", 201),
        ("GET", "/api/pins/liked?ids=991001", 200),
        ("DELETE", "/api/pins/991001/like", 201),
        ("DELETE", "/api/pins/991001/favorite", 201),
        ("POST", "/api/pins/991001/thread-watch", 201),
        ("DELETE", "/api/pins/991001/thread-watch", 200),
        ("PUT", "/api/pins/991001/not-interested", 201),
        ("GET", "/api/users/me/not-interested", 200),
        ("DELETE", "/api/pins/991001/not-interested", 204),
        ("POST", "/api/users/991002/follow", 201),
        ("PUT", "/api/users/991002/block", 201),
        ("POST", "/api/users/991002/follow", 403),
        ("DELETE", "/api/users/991002/block", 204),
        ("POST", "/api/companies/991001/follow", 201),
        ("PUT", "/api/companies/991001/block", 201),
        ("POST", "/api/companies/991001/follow", 403),
        ("DELETE", "/api/companies/991001/block", 204),
        ("POST", "/api/notifications/read", 204),
    ] {
        let mut req = request(method.parse().unwrap(), path);
        if method == "POST" && path.ends_with("/like") {
            req = req.json(&json!({"reaction":"wow"}))
        }
        let res = req.send().await.unwrap();
        assert_eq!(res.status(), expected, "{method} {path}");
        if expected == 204 {
            continue;
        }
        let body = res.json::<Value>().await.unwrap();
        if path.starts_with("/api/pins/liked?") {
            assert_eq!(body["reactions"]["991001"], "wow")
        }
        if path.starts_with("/api/pins/watched?") {
            assert_eq!(body["watched"], json!([991001]))
        }
        if path == "/api/users/me" {
            assert_eq!(body["id"], 991001);
            assert!(body.get("password").is_none());
        }
    }
    db.batch_execute(
        r#"UPDATE "User" SET "emailVerifiedDateTime"=NULL WHERE id IN (991001,991002)"#,
    )
    .await
    .unwrap();
    let other_token = client
        .post(format!("{base}/auth/local"))
        .json(&json!({"email":"two@example.invalid","password":"fixture-only"}))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap()["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let other = |method: Method, path: &str| {
        client
            .request(method, format!("{base}{path}"))
            .bearer_auth(&other_token)
    };
    let thread = "/api/messages/991002";
    let saved = "/api/saved-searches";
    let name = json!({"q":"pin:991001,991002","name":"Fixture query"});
    let alerts = "/api/search-alerts";
    assert_eq!(
        request(Method::POST, thread)
            .json(&json!({"body":"pending"}))
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    assert_eq!(
        request(Method::PUT, saved)
            .json(&name)
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    db.batch_execute(
        r#"UPDATE "User" SET "emailVerifiedDateTime"=now() WHERE id IN (991001,991002)"#,
    )
    .await
    .unwrap();
    for (path, expected) in [
        ("/profile/blocked", 200),
        ("/profile/following", 200),
        ("/api/users/991002", 200),
        ("/api/users/991001/following", 200),
        ("/api/users/991002/following", 403),
        ("/api/messages/people?q=fixture", 200),
    ] {
        assert_eq!(
            request(Method::GET, path).send().await.unwrap().status(),
            expected,
            "{path}"
        );
    }
    assert_eq!(
        request(Method::PUT, saved)
            .json(&name)
            .send()
            .await
            .unwrap()
            .status(),
        204
    );
    assert_eq!(
        other(Method::PUT, saved)
            .json(&name)
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    assert_eq!(
        request(Method::GET, "/api/saved-searches?suggest=pin:991001,991002")
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    assert_eq!(
        request(Method::PUT, saved)
            .json(&json!({"q":name["q"],"name":""}))
            .send()
            .await
            .unwrap()
            .status(),
        204
    );
    let mut previous = None;
    for query in ["  Foo   Bar ", "foo bar"] {
        let res = request(Method::POST, alerts)
            .json(&json!({"query":query,"notifyBell":false}))
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), 201);
        let v = res.json::<Value>().await.unwrap();
        assert_eq!(v["notifyDigest"], true);
        if let Some(id) = previous {
            assert_eq!(v["id"], id)
        }
        previous = Some(v["id"].as_i64().unwrap());
    }
    let path = format!("{alerts}/{}", previous.unwrap());
    assert_eq!(
        other(Method::DELETE, &path).send().await.unwrap().status(),
        404
    );
    assert_eq!(
        request(Method::PATCH, &path)
            .json(&json!({"notifyDigest":false}))
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    assert_eq!(
        request(Method::DELETE, &path)
            .send()
            .await
            .unwrap()
            .status(),
        204
    );
    assert_eq!(
        request(Method::POST, thread)
            .json(&json!({"images":["message/991002-private.jpg"]}))
            .send()
            .await
            .unwrap()
            .status(),
        422
    );
    let sent = request(Method::POST, thread)
        .json(&json!({"body":" hello "}))
        .send()
        .await
        .unwrap();
    assert_eq!(sent.status(), 201);
    let msg = sent.json::<Value>().await.unwrap()["message"].clone();
    assert_eq!(msg["body"], "hello");
    let mid = msg["id"].as_i64().unwrap();
    let inbox = other(Method::GET, "/api/messages")
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(inbox["unreadCount"], 1);
    for page in [
        "/messages",
        "/messages?with=991001",
        "/messages?q=fixtureone",
    ] {
        let result = other(Method::GET, page).send().await.unwrap();
        assert_eq!(result.status(), 200);
        assert_eq!(result.headers()["cache-control"], "private, no-store");
        let body = result.text().await.unwrap();
        assert!(body.contains("@fixtureone"));
        if page.contains("with=") {
            assert!(body.contains("hello"));
        }
    }
    let reverse = "/api/messages/991001";
    let received = other(Method::GET, reverse)
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(
        received["messages"].as_array().unwrap().last().unwrap(),
        &msg
    );
    assert_eq!(
        other(Method::POST, &format!("{reverse}/read"))
            .send()
            .await
            .unwrap()
            .status(),
        204
    );
    assert_eq!(
        other(Method::DELETE, &format!("{reverse}/{mid}"))
            .send()
            .await
            .unwrap()
            .status(),
        404
    );
    assert_eq!(
        other(Method::POST, &format!("{reverse}/{mid}/report"))
            .json(&json!({"reason":"spam"}))
            .send()
            .await
            .unwrap()
            .status(),
        201
    );
    let reply = other(Method::POST, reverse)
        .json(&json!({"body":"received","replyToId":mid}))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(reply["message"]["replyTo"]["id"], mid);
    let removed = request(Method::DELETE, &format!("{thread}/{mid}"))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(removed["message"]["unsent"], true);
    assert_eq!(removed["message"]["body"], "");
    let block = "/api/users/991002/block";
    assert_eq!(
        request(Method::PUT, block).send().await.unwrap().status(),
        201
    );
    assert_eq!(
        other(Method::POST, reverse)
            .json(&json!({"body":"blocked"}))
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    let blocked = other(Method::GET, reverse)
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(blocked["messages"], json!([]));
    assert_eq!(
        request(Method::DELETE, block)
            .send()
            .await
            .unwrap()
            .status(),
        204
    );
    let prefs = "/api/users/991002/preferences";
    for (theme, expected) in [("bad", 400), ("dark", 200)] {
        let response = request(Method::PUT, prefs)
            .json(&json!({"themePreference":theme,"weeklyDigest":true,"location":{"latitude":10.126,"longitude":-1.125,"name":"Rome"}}))
            .send().await.unwrap();
        assert_eq!(response.status(), expected);
    }
    let me = request(Method::GET, "/api/users/me")
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(me["themePreference"], "dark");
    assert_eq!(me["locationName"], "Rome");
    assert_eq!(me["locationLatitude"], 10.13);
    for (page, field) in [
        ("preferences", "themePreference"),
        ("password", "oldPassword"),
        ("notifications", "weeklyDigest"),
    ] {
        let res = request(Method::GET, &format!("/profile/{page}"))
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), 200);
        assert_eq!(res.headers()["cache-control"], "private, no-store");
        assert!(res.text().await.unwrap().contains(field));
    }
    let reads = [
        ("amazon-tags", 200),
        ("company-segments?company=Test%20fixtures", 200),
        ("conflicts", 200),
        ("pro-tip-translations", 200),
        ("restaurant-content", 200),
        ("restaurant-content/1999000", 404),
        ("restaurant-specials", 200),
        ("restaurant-specials/1999000", 404),
    ];
    for (suffix, _) in reads {
        let path = format!("/api/admin/{suffix}");
        assert_eq!(
            client
                .get(format!("{base}{path}"))
                .send()
                .await
                .unwrap()
                .status(),
            401,
            "{path}"
        );
        assert_eq!(
            request(Method::GET, &path).send().await.unwrap().status(),
            403,
            "{path}"
        );
    }
    let settings = "/api/admin/timeline-confidence";
    assert_eq!(
        request(Method::GET, settings)
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    db.execute(r#"UPDATE "User" SET role='admin' WHERE id=991001"#, &[])
        .await
        .unwrap();
    for (suffix, expected) in reads {
        let path = format!("/api/admin/{suffix}");
        assert_eq!(
            request(Method::GET, &path).send().await.unwrap().status(),
            expected,
            "{path}"
        );
    }
    for (n, status) in [(101, 400), (72, 200)] {
        let res = request(Method::PUT, settings)
            .json(&json!({"threshold":n,"enabled":true}))
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), status);
    }
    assert_eq!(
        request(Method::GET, settings)
            .send()
            .await
            .unwrap()
            .json::<Value>()
            .await
            .unwrap()["threshold"],
        72
    );
    db.execute(r#"UPDATE "User" SET role='user' WHERE id=991001"#, &[])
        .await
        .unwrap();
    for (old, new, expected) in [
        ("wrong", "replacement", 403),
        ("fixture-only", "ab", 422),
        ("fixture-only", "replacement", 204),
    ] {
        let response = request(Method::PUT, "/api/users/991002/password")
            .json(&json!({"oldPassword":old,"newPassword":new}))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), expected);
        if expected == 204 {
            let cookie = response.headers()["set-cookie"]
                .to_str()
                .unwrap()
                .split(';')
                .next()
                .unwrap();
            let user = client
                .get(format!("{base}/api/users/me"))
                .header("cookie", cookie)
                .send()
                .await
                .unwrap()
                .json::<Value>()
                .await
                .unwrap();
            assert_eq!(user["id"], 991001);
        }
    }
    for (pw, code) in [("fixture-only", 401), ("replacement", 200)] {
        assert_eq!(
            client
                .post(format!("{base}/auth/local"))
                .json(&json!({"email":"one@example.invalid","password":pw}))
                .send()
                .await
                .unwrap()
                .status(),
            code
        );
    }
    assert!(
        request(Method::GET, "/api/users/me")
            .send()
            .await
            .unwrap()
            .json::<Value>()
            .await
            .unwrap()
            .is_null()
    );
}
