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
 (991001,'@fixtureone','Test','One','one@example.invalid',$1,$2),(991002,'@fixturetwo','Test','Two','two@example.invalid',$1,$2) ON CONFLICT(id) DO UPDATE SET role='user',password=$1,salt=$2"#,&[&encoded,&STANDARD.encode(salt)]).await.unwrap();
    db.batch_execute(r#"INSERT INTO "Company"(id,name) VALUES (991001,'Test fixtures') ON CONFLICT DO NOTHING;
 INSERT INTO "Pin"(id,"userId",title,"utcStartDateTime","companyId") VALUES
 (991001,991001,'Test timeline','2026-12-01',991001),(991002,991002,'Next test','2026-12-02',991001) ON CONFLICT DO NOTHING;"#).await.unwrap();
    let client = Client::new();
    let base = "http://cp-test-web:3080";
    let web = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    for (path, ttl) in [
        ("og/site", "max-age=300"),
        ("og/pin/991001", "max-age=3600"),
    ] {
        let response = web.get(format!("{base}/{path}")).send().await.unwrap();
        assert_eq!(response.status(), 200);
        assert_eq!(response.headers()["content-type"], "image/jpeg");
        assert!(
            response.headers()["cache-control"]
                .to_str()
                .unwrap()
                .contains(ttl)
        );
        let bytes = response.bytes().await.unwrap();
        let image = image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg).unwrap();
        assert_eq!((image.width(), image.height()), (1200, 630));
    }
    for bad in ["not-an-id", "2147483647"] {
        assert_eq!(
            web.get(format!("{base}/og/pin/{bad}"))
                .send()
                .await
                .unwrap()
                .status(),
            404
        );
    }
    let sign_in = web
        .get(format!("{base}/login"))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(sign_in.contains("Continue with Apple"));
    // A web Services ID alone must never switch on the native endpoint.
    let ios = format!("{base}/api/auth/apple/ios");
    let status = web.get(&ios).send().await.unwrap();
    assert_eq!(status.status(), 200);
    assert_eq!(status.headers()["cache-control"], "private, no-store");
    assert_eq!(
        status.json::<Value>().await.unwrap(),
        json!({"enabled":false})
    );
    let proof = json!({"code":"fixture", "nonce":"a".repeat(43)});
    for method in [Method::POST, Method::DELETE] {
        let response = web.request(method, &ios).json(&proof).send().await.unwrap();
        assert_eq!(response.status(), 503);
    }
    let authorize = web.get(format!("{base}/auth/apple")).send().await.unwrap();
    assert_eq!(authorize.status(), 303);
    let dest = url::Url::parse(authorize.headers()["location"].to_str().unwrap()).unwrap();
    assert_eq!(dest.host_str(), Some("appleid.apple.com"));
    let params: std::collections::HashMap<_, _> = dest.query_pairs().into_owned().collect();
    assert_eq!(params["response_mode"], "form_post");
    assert_eq!(params["nonce"].len(), 43);
    assert_ne!(params["nonce"], params["state"]);
    assert_eq!(
        params["redirect_uri"],
        format!("{base}/auth/apple/callback")
    );
    assert_eq!(params["client_id"], "test.chronopin.web");
    let state = authorize.headers()["set-cookie"].to_str().unwrap();
    assert!(state.contains("HttpOnly") && state.contains("SameSite=None; Secure"));
    let fail = web
        .post(format!("{base}/auth/apple/callback"))
        .header("cookie", state.split(';').next().unwrap())
        .form(&[("code", "invalid"), ("state", "wrong")])
        .send()
        .await
        .unwrap();
    assert_eq!(fail.status(), 303);
    let cleared: Vec<_> = fail
        .headers()
        .get_all("set-cookie")
        .iter()
        .map(|v| v.to_str().unwrap())
        .collect();
    for name in ["oauth_state=", "after_login=", "handle="] {
        assert!(cleared.iter().any(|v| v.starts_with(name)
            && v.contains("Max-Age=0")
            && v.contains("SameSite=None; Secure")));
    }
    assert_eq!(fail.headers()["location"], "/login?oauth=failed");
    assert!(
        fail.headers()
            .get_all("set-cookie")
            .iter()
            .all(|v| !v.to_str().unwrap().starts_with("token="))
    );

    // A denied form-post must not issue a session even for matching state.
    let denied = web
        .post(format!("{base}/auth/apple/callback"))
        .header(
            "cookie",
            format!(
                "{}; handle=%40picked; after_login=%2Fprofile",
                state.split(';').next().unwrap()
            ),
        )
        .form(&[
            ("error", "access_denied"),
            ("state", params["state"].as_str()),
        ])
        .send()
        .await
        .unwrap();
    assert_eq!(denied.status(), 303);
    assert_eq!(denied.headers()["location"], "/login?oauth=failed");
    assert!(
        denied
            .headers()
            .get_all("set-cookie")
            .iter()
            .all(|v| !v.to_str().unwrap().starts_with("token="))
    );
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
    // Hold a real private event stream open while the recipient opens the
    // inbox. A blocked account must lose presence along with its messages.
    let mut live = request(Method::GET, "/api/live")
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        let mut events = String::new();
        while !events.contains("event: messages") {
            let chunk = live.chunk().await.unwrap().expect("live events");
            events.push_str(&String::from_utf8_lossy(&chunk));
        }
    })
    .await
    .expect("initial message count");
    let inbox = other(Method::GET, "/api/messages")
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(inbox["unreadCount"], 1);
    assert_eq!(inbox["conversations"][0]["online"], true);
    for page in [
        "/messages",
        "/messages?with=991001",
        "/messages?q=fixtureone",
    ] {
        let result = other(Method::GET, page).send().await.unwrap();
        assert_eq!(result.status(), 200);
        assert_eq!(result.headers()["cache-control"], "private, no-store");
        let body = result.text().await.unwrap();
        assert_eq!(body.matches("src=\"/assets/chat.js").count(), 1);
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
    assert_eq!(received["online"], true);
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
    assert_eq!(blocked["online"], false);
    drop(live);
    assert_eq!(
        request(Method::DELETE, block)
            .send()
            .await
            .unwrap()
            .status(),
        204
    );
    let seed = chrono::Utc::now().timestamp_millis();
    let handle = format!("@fixture{seed}");
    let email = format!("fixture{seed}@example.invalid");
    let user = json!({"role":"admin","emailVerified":true,"id":991002,"firstName":"A","lastName":"B","userName":handle,"email":email,"password":"fixture-only","birthday":"2004-02-29","phone":"+1 456 789 0123"});
    let signup = client
        .post(format!("{base}/api/users"))
        .json(&user)
        .send()
        .await
        .unwrap();
    assert_eq!(signup.status(), 200);
    let new_token = signup.json::<Value>().await.unwrap()["token"]
        .as_str()
        .unwrap()
        .to_string();
    let profile = |method: Method, path: &str| {
        client
            .request(method, format!("{base}{path}"))
            .bearer_auth(&new_token)
    };
    let current = profile(Method::GET, "/api/users/me")
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(current["role"], "user");
    assert!(current["emailVerifiedDateTime"].is_null());
    assert_ne!(current["id"], 991002);
    assert_eq!(
        profile(Method::GET, "/api/users")
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    assert_eq!(
        profile(Method::POST, "/api/admin/users")
            .json(&user)
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    let handle_free = client
        .post(format!("{base}/api/users/handle/check"))
        .json(&json!({"handle":handle}))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(handle_free["available"], false);
    let modified = format!("changed{seed}@example.invalid");
    let updated = profile(Method::PATCH, "/api/users/me")
        .json(&json!({"email":modified,"role":"admin","about":"  Hello ","phone":null}))
        .send()
        .await
        .unwrap();
    assert_eq!(updated.status(), 200);
    let secret = std::env::var("SESSION_SECRET").unwrap();
    let now = chrono::Utc::now().timestamp();
    let browser = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    for (address, purpose, expiry, result) in [
        (&email, "verify-email", now + 180, "invalid"),
        (&modified, "wrong", now + 180, "invalid"),
        (&modified, "verify-email", now - 100, "expired"),
        (&modified, "verify-email", now + 180, "ok"),
    ] {
        let payload = json!({"purpose":purpose,"iat":now-200,"exp":expiry,"id":current["id"],"email":address});
        let signed = jsonwebtoken::encode(
            &jsonwebtoken::Header::default(),
            &payload,
            &jsonwebtoken::EncodingKey::from_secret(secret.as_bytes()).unwrap(),
        )
        .unwrap();
        let res = browser
            .get(format!("{base}/auth/verify-email?token={signed}"))
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), 302);
        assert_eq!(
            res.headers()["location"],
            format!("{base}/verify-email?status={result}")
        );
    }
    let current = profile(Method::GET, "/api/users/me")
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(current["role"], "user");
    assert!(!current["emailVerifiedDateTime"].is_null());
    assert_eq!(current["about"], "Hello");
    assert!(current["phone"].is_null());
    let birth = "/api/users/me/birth";
    for (t, status) in [("27:35", 422), ("08:15", 200)] {
        assert_eq!(
            profile(Method::PUT, birth)
                .json(
                    &json!({"time":t,"place":{"latitude":35.67,"longitude":139.65,"name":"Tokyo"}})
                )
                .send()
                .await
                .unwrap()
                .status(),
            status
        );
    }
    assert_eq!(
        profile(Method::GET, birth)
            .send()
            .await
            .unwrap()
            .json::<Value>()
            .await
            .unwrap()["timeZone"],
        "Asia/Tokyo"
    );
    assert!(
        request(Method::GET, birth)
            .send()
            .await
            .unwrap()
            .json::<Value>()
            .await
            .unwrap()["time"]
            .is_null()
    );
    assert_eq!(
        profile(Method::PUT, birth)
            .json(&json!({}))
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    let inbox = current["id"].as_i64().unwrap() as i32;
    db.execute(r#"INSERT INTO "Notification" ("userId","actorId",type) SELECT $1,991001,'follow' FROM generate_series(1,105)"#,&[&inbox]).await.unwrap();
    let third = profile(
        Method::GET,
        "/api/notifications?type=follow&offset=100&limit=50",
    )
    .send()
    .await
    .unwrap()
    .json::<Value>()
    .await
    .unwrap();
    assert_eq!(third["notifications"].as_array().unwrap().len(), 5);
    let rendered = profile(Method::GET, "/notifications?offset=100")
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(rendered.contains("offset=50") && !rendered.contains("offset=150"));
    assert_eq!(rendered.matches("class=\"notice\"").count(), 5);
    db.execute(
        r#"DELETE FROM "Notification" WHERE "userId"=$1 AND "actorId"=991001 AND type='follow'"#,
        &[&inbox],
    )
    .await
    .unwrap();
    for path in [
        "/api/notifications",
        "/api/notifications?type=trade",
        "/notifications",
        "/profile",
        "/signup",
    ] {
        let res = profile(Method::GET, path).send().await.unwrap();
        assert_eq!(res.status(), 200, "{path}");
    }
    let source = format!("https://example.invalid/fixture-{seed}");
    let new_pin = json!({"id":991001,"userId":991001,"title":"New release","company":"Launch Studio","companyWikiUrl":"https://en.wikipedia.org/wiki/Launch","flightPath":{"points":[[28,-80],[30,-81]],"estimated":true},"sourceUrl":source,"utcStartDateTime":"2027-01-12T10:00:00Z","description":"Original","tags":["AI","Example"],"ratings":[{"score":4,"scoreMax":5,"source":"example","url":"https://example.invalid/score"}]});
    let res = profile(Method::POST, "/api/pins")
        .json(&new_pin)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 201, "post");
    let pin = res.json::<Value>().await.unwrap();
    let pid = pin["id"].as_i64().unwrap();
    assert_ne!(pid, 991001);
    let path = format!("/api/pins/{pid}");
    let flight=db.query_one(r#"SELECT c.name::text, f.points FROM "Pin" p JOIN "Company" c ON c.id=p."companyId" JOIN "PinFlightPath" f ON f."pinId"=p.id WHERE p.id=$1"#,&[&(pid as i32)]).await.unwrap();
    assert_eq!(flight.get::<_, String>(0), "Launch Studio");
    assert_eq!(flight.get::<_, Value>(1), json!([[28, -80], [30, -81]]));
    assert_eq!(
        request(Method::POST, "/api/pins")
            .json(&new_pin)
            .send()
            .await
            .unwrap()
            .status(),
        409
    );
    for m in [Method::DELETE, Method::PUT] {
        assert_eq!(
            request(m, &path)
                .json(&json!({"title":"intruder"}))
                .send()
                .await
                .unwrap()
                .status(),
            403
        );
    }
    assert_eq!(
        profile(Method::PATCH, &path)
            .json(
                &json!({"title":"Rollback","references":[{"url":"javascript:bad","confidence":3}]})
            )
            .send()
            .await
            .unwrap()
            .status(),
        400
    );
    let get_pin = || request(Method::GET, &path);
    assert_eq!(
        get_pin()
            .send()
            .await
            .unwrap()
            .json::<Value>()
            .await
            .unwrap()["title"],
        "New release"
    );
    let edited = profile(Method::PUT, &path)
        .json(&json!({"title":"Edited release","userId":991001}))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(edited["description"], "Original");
    let refs = json!({"references":[{"url":"https://example.invalid/news","confidence":80,"addedByUserId":991002}]});
    for status in [201, 200] {
        assert_eq!(
            request(Method::POST, &format!("{path}/references"))
                .json(&refs)
                .send()
                .await
                .unwrap()
                .status(),
            status
        );
    }
    let attribution = db
        .query_one(
            r#"SELECT "addedByUserId" FROM "PinReference" WHERE "pinId"=$1"#,
            &[&(pid as i32)],
        )
        .await
        .unwrap();
    assert_eq!(attribution.get::<_, i32>(0), 991001);
    assert_eq!(
        profile(Method::DELETE, &path)
            .send()
            .await
            .unwrap()
            .status(),
        204
    );
    assert_eq!(get_pin().send().await.unwrap().status(), 404);
    db.execute(r#"INSERT INTO "Person" (id,name,slug) VALUES (991001,'Test Person','test-person') ON CONFLICT DO NOTHING"#,&[]).await.unwrap();
    for endpoint in ["/api/people/991001/trade-watch", "/api/people/trade-watch"] {
        for (method, expected) in [
            (Method::POST, 201),
            (Method::POST, 200),
            (Method::GET, 200),
            (Method::DELETE, 200),
        ] {
            assert_eq!(
                profile(method, endpoint).send().await.unwrap().status(),
                expected,
                "{endpoint}"
            );
        }
    }
    let marketplace = "/api/listings";
    let mut job = json!({"kind":"job","title":"Test job","description":"Test description","price":50,"location":{"latitude":33.222,"longitude":-117.23,"name":"Testville"},"details":{"jobCategory":"it","jobType":"partTime","payType":"hourly","locationType":"remote","ignoreMe":"x"}});
    let owner = current["id"].as_i64().unwrap();
    let posted = profile(Method::POST, marketplace)
        .json(&job)
        .send()
        .await
        .unwrap();
    assert_eq!(posted.status(), 201, "marketplace");
    let listing = posted.json::<Value>().await.unwrap()["listing"].clone();
    let listing_id = listing["id"].as_i64().unwrap();
    assert_eq!(listing["seller"]["id"], owner);
    assert_eq!(listing["location"]["latitude"], 33.22);
    assert!(listing["details"].get("ignoreMe").is_none());
    let path = format!("{marketplace}/{listing_id}");
    for verb in [Method::PUT, Method::PATCH, Method::DELETE] {
        assert_eq!(
            request(verb, &path)
                .json(&json!({"status":"sold"}))
                .send()
                .await
                .unwrap()
                .status(),
            404
        );
    }
    job["price"] = json!(60);
    assert_eq!(
        profile(Method::PUT, &path)
            .json(&job)
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    let map = profile(Method::GET, "/api/listings/map")
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert!(
        map["listings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["id"] == listing_id)
    );
    let rating = json!({"userId":owner,"stars":4,"tags":["communication"],"body":"Good"});
    assert_eq!(
        request(Method::POST, &format!("{path}/ratings"))
            .json(&rating)
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    for n in 0..7 {
        let req = if n % 2 == 0 {
            request(Method::POST, &format!("/api/messages/{owner}"))
        } else {
            profile(Method::POST, "/api/messages/991001")
        };
        let body = if n == 0 {
            json!({"listingId":listing_id,"body":"Available?"})
        } else {
            json!({"body":"turn"})
        };
        assert_eq!(req.json(&body).send().await.unwrap().status(), 201);
    }
    assert_eq!(
        request(Method::POST, &format!("{path}/ratings"))
            .json(&rating)
            .send()
            .await
            .unwrap()
            .status(),
        201
    );
    let my_list = profile(Method::GET, marketplace)
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(my_list["ratings"][0]["stars"], 4);
    assert_eq!(
        profile(Method::PATCH, &path)
            .json(&json!({"status":"sold"}))
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    assert_eq!(
        profile(Method::DELETE, &path)
            .send()
            .await
            .unwrap()
            .status(),
        204
    );
    assert_eq!(
        request(Method::GET, &path).send().await.unwrap().status(),
        404
    );
    for (name, mut input) in [
        (
            "aircraft-performance",
            json!({"range": 3.5, "capacity": 3.5, "efficiency": 3.5, "speed": 3.5, "runway": 3.5, "comfort": 3.5}),
        ),
        (
            "car-performance",
            json!({"range": 3.5, "charging": 3.5, "acceleration": 3.5, "assistance": 3.5, "space": 3.5, "value": 3.5, "kidsFriendly": 3.5}),
        ),
        (
            "gas-car-performance",
            json!({"power": 3.5, "acceleration": 3.5, "economy": 3.5, "handling": 3.5, "space": 3.5, "value": 3.5, "kidsFriendly": 3.5}),
        ),
        (
            "game-performance",
            json!({"gameplay": 3.5, "story": 3.5, "visuals": 3.5, "audio": 3.5, "content": 3.5, "polish": 3.5, "acclaim": 3.5}),
        ),
        (
            "video-performance",
            json!({"resolution": 3.5, "duration": 3.5, "audio": 3.5, "control": 3.5, "speed": 3.5, "realism": 3.5}),
        ),
        (
            "llm-performance",
            json!({"reasoning": 3.5, "coding": 3.5, "context": 3.5, "price": 3.5, "speed": 3.5, "modalities": 3.5}),
        ),
        (
            "dining",
            json!({"food": 3.5, "service": 3.5, "ambience": 3.5, "value": 3.5, "acclaim": 3.5}),
        ),
        (
            "hotel",
            json!({"rooms": 3.5, "service": 3.5, "location": 3.5, "cleanliness": 3.5, "value": 3.5, "acclaim": 3.5}),
        ),
        (
            "taste",
            json!({"aroma": 3.5, "bitterness": 3.5, "sweetness": 3.5, "astringency": 3.5, "umami": 3.5, "pungent": 3.5, "coolness": 3.5}),
        ),
        (
            "critic-reviews",
            json!({"reviews": [{"url": "https://example.org/review"}]}),
        ),
    ] {
        let endpoint = format!("/api/pins/991001/{name}");
        input["source"] = json!("hand");
        assert_eq!(
            other(Method::PUT, &endpoint)
                .json(&input)
                .send()
                .await
                .unwrap()
                .status(),
            403,
            "{name}"
        );
        let res = request(Method::PUT, &endpoint)
            .json(&input)
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), 200, "{name}");
        assert_eq!(
            res.json::<Value>().await.unwrap()["source"],
            "hand",
            "{name}"
        );
        input["source"] = json!("session");
        assert_eq!(
            request(Method::PUT, &endpoint)
                .json(&input)
                .send()
                .await
                .unwrap()
                .status(),
            409,
            "{name}"
        );
        assert_eq!(
            request(Method::DELETE, &endpoint)
                .send()
                .await
                .unwrap()
                .status(),
            204,
            "{name}"
        );
        assert_eq!(
            request(Method::GET, &endpoint)
                .send()
                .await
                .unwrap()
                .status(),
            204,
            "{name}"
        );
    }
    for (kind, input) in [
        ("project", json!({"units":100,"affordableUnits":40})),
        ("power", json!({"megawatts":5,"kind":"generation"})),
        ("dam", json!({"state":"ca","damType":"gravity"})),
        ("energy", json!({"gwh":10.5})),
        (
            "model-training",
            json!({"hardwarePinId":991002,"trainingDays":23}),
        ),
        ("datacenter", json!({"chips":1000})),
        ("purpose", json!({"problem":"Test"})),
    ] {
        let endpoint = format!("/api/pins/991001/{kind}");
        assert_eq!(
            request(Method::PUT, &endpoint)
                .json(&input)
                .send()
                .await
                .unwrap()
                .status(),
            200,
            "{kind}"
        );
        assert_eq!(
            request(Method::GET, &endpoint)
                .send()
                .await
                .unwrap()
                .status(),
            200,
            "{kind}"
        );
        assert_eq!(
            request(Method::DELETE, &endpoint)
                .send()
                .await
                .unwrap()
                .status(),
            204,
            "{kind}"
        );
    }
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgba8(8, 8)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let form = |name: &'static str| {
        reqwest::multipart::Form::new().part(
            name,
            reqwest::multipart::Part::bytes(png.get_ref().clone())
                .file_name("test.png")
                .mime_str("image/png")
                .unwrap(),
        )
    };
    let reviews = "/api/pins/991001/reviews";
    assert!(matches!(
        request(Method::DELETE, reviews)
            .send()
            .await
            .unwrap()
            .status()
            .as_u16(),
        204 | 404
    ));
    let upload = request(Method::PUT, reviews)
        .multipart(
            form("photos")
                .text("stars", "5")
                .text("comment", "Test photo"),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(upload.status(), 200);
    let first = upload.json::<Value>().await.unwrap();
    let photo = first["review"]["photos"][0]["id"].as_i64().unwrap();
    assert!(first["review"]["mine"].as_bool().unwrap());
    assert_eq!(
        other(Method::PUT, reviews)
            .json(&json!({"stars":1,"removePhotoIds":[photo]}))
            .send()
            .await
            .unwrap()
            .status(),
        400
    );
    let check = request(Method::GET, reviews)
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(check["summary"], first["summary"]);
    assert_eq!(check["reviews"][0]["photos"][0]["id"], photo);
    let edit = request(Method::PUT, reviews)
        .json(&json!({"stars":4,"removePhotoIds":[photo]}))
        .send()
        .await
        .unwrap();
    assert_eq!(edit.status(), 200);
    assert_eq!(
        edit.json::<Value>().await.unwrap()["review"]["photos"],
        json!([])
    );
    assert_eq!(
        request(Method::DELETE, reviews)
            .send()
            .await
            .unwrap()
            .status(),
        204
    );
    assert_eq!(
        request(Method::DELETE, reviews)
            .send()
            .await
            .unwrap()
            .status(),
        404
    );
    let mut axes = json!({});
    for axis in [
        "scale",
        "automation",
        "technical",
        "efficiency",
        "supplyChain",
        "workforce",
    ] {
        axes[axis] = json!({"basis":"unknown","score":null,"reasoning":"No verified measurements","sources":[]});
    }
    for (kind, body) in [
        (
            "factory",
            json!({"source":"hand","sector":"Manufacturing","status":"announced","rubricYear":2026,"assessmentDate":"2026-01-01","axes":axes,"metrics":[]}),
        ),
        (
            "event-info",
            json!({"source":"hand","performers":[{"name":"Singer","type":"Person"}],"priceCurrency":"USD","lowPrice":25}),
        ),
        (
            "performance",
            json!({"charts":[{"title":"Battery","unit":"hours","bars":[{"label":"A","value":4},{"label":"B","value":8}]}]}),
        ),
        (
            "sales",
            json!({"figures":[{"metric":"units","value":20,"sourceUrl":"https://example.org/sales"}]}),
        ),
        ("pro-tips", json!({"tips":[{"tip":"Sample tip"}]})),
        (
            "candidates",
            json!([{"name":"Track","rank":1,"category":"song"}]),
        ),
        ("competitors", json!([{"name":"Rival","rank":1}])),
        ("players", json!({"apps":[{"kind":"game","appId":123}]})),
        (
            "game-info",
            json!({"platforms":["ps5"],"maturityBoard":"ESRB","maturityRating":"E"}),
        ),
    ] {
        let endpoint = format!("/api/pins/991001/{kind}");
        let response = request(Method::PUT, &endpoint)
            .json(&body)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200, "{kind}");
        assert_eq!(
            request(Method::DELETE, &endpoint)
                .send()
                .await
                .unwrap()
                .status(),
            204,
            "{kind}"
        );
    }
    let upload = request(Method::POST, "/upload/uploadFile")
        .multipart(form("image"))
        .send()
        .await
        .unwrap();
    assert_eq!(upload.status(), 200);
    assert_eq!(upload.json::<Value>().await.unwrap()["success"], 1);
    assert_eq!(
        request(Method::POST, "/upload/fetchUrl")
            .json(&json!({"url":"http://127.0.0.1/"}))
            .send()
            .await
            .unwrap()
            .status(),
        400
    );
    let denied=request(Method::PUT,"/api/products/pictures").json(&json!([{"companyId":991001,"product":"Test","pictureUrl":"https://example.org/photo.jpg"}])).send().await.unwrap();
    assert_eq!(denied.status(), 200);
    assert_eq!(denied.json::<Value>().await.unwrap()["saved"], 0);
    let picture = "/api/users/me/picture";
    let avatar = request(Method::PUT, picture)
        .multipart(form("picture"))
        .send()
        .await
        .unwrap();
    assert_eq!(avatar.status(), 200);
    assert!(
        avatar.json::<Value>().await.unwrap()["pictureUrl"]
            .as_str()
            .unwrap()
            .starts_with("avatar/")
    );
    assert_eq!(
        request(Method::DELETE, picture)
            .send()
            .await
            .unwrap()
            .status(),
        204
    );
    for endpoint in ["/api/messages/media", "/api/listings/media"] {
        assert_eq!(
            request(Method::POST, endpoint)
                .multipart(form("file"))
                .send()
                .await
                .unwrap()
                .status(),
            201,
            "{endpoint}"
        );
    }
    let photos = "/api/pins/991001/photos";
    let outside = json!([{"item":"Soup","x":0.88,"y":0.5,"w":0.2,"h":0.4}]);
    assert_eq!(
        request(Method::POST, photos)
            .multipart(form("file").text("tags", outside.to_string()))
            .send()
            .await
            .unwrap()
            .status(),
        400
    );
    let tags = json!([
        {"item":"Soup & salad","x":0.02,"y":0.3,"w":0.25,"h":0.4},
        {"item":"Crème brûlée","x":0.4,"y":0.15,"w":0.6,"h":0.85}
    ]);
    let photo = request(Method::POST, photos)
        .multipart(
            form("file")
                .text("stars", "5")
                .text("tags", tags.to_string()),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(photo.status(), 201);
    let saved_id = photo.json::<Value>().await.unwrap()["id"].as_i64().unwrap();
    let gallery = other(Method::GET, photos)
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let saved = gallery
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == saved_id)
        .unwrap();
    assert_eq!(saved["tags"], tags);
    assert_eq!(saved["stars"], 5);
    let path = format!("{photos}/{saved_id}");
    assert_eq!(
        other(Method::PUT, &format!("{path}/reaction"))
            .json(&json!({"reaction":"like"}))
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    assert_eq!(
        other(Method::POST, &format!("{path}/flag"))
            .json(&json!({"reason":"spam"}))
            .send()
            .await
            .unwrap()
            .status(),
        201
    );
    assert_eq!(
        other(Method::DELETE, &path).send().await.unwrap().status(),
        404
    );
    assert_eq!(
        request(Method::DELETE, &path)
            .send()
            .await
            .unwrap()
            .status(),
        204
    );
    let post = "/api/pins/991001/comment";
    let create = other(Method::POST, post)
        .json(&json!({"text":"Comments test"}))
        .send()
        .await
        .unwrap();
    assert_eq!(create.status(), 201);
    let cid = create.json::<Value>().await.unwrap()["id"]
        .as_i64()
        .unwrap();
    let root = format!("{post}/{cid}");
    let mut parent = cid;
    for code in [201, 201, 400] {
        let reply = request(Method::POST, post)
            .json(&json!({"text":"Reply","parentCommentId":parent}))
            .send()
            .await
            .unwrap();
        assert_eq!(reply.status(), code);
        if code == 201 {
            parent = reply.json::<Value>().await.unwrap()["id"].as_i64().unwrap()
        }
    }
    let reaction = request(Method::PUT, &format!("{root}/reaction"))
        .json(&json!({"reaction":"wow"}))
        .send()
        .await
        .unwrap();
    assert_eq!(reaction.status(), 200);
    assert_eq!(
        reaction.json::<Value>().await.unwrap()["reactions"]["wow"],
        1
    );
    assert_eq!(
        request(Method::DELETE, &root)
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    assert_eq!(
        request(Method::POST, &format!("{root}/report"))
            .json(&json!({"reason":"spam"}))
            .send()
            .await
            .unwrap()
            .status(),
        201
    );
    let dismiss = format!("/api/admin/comment-reports/{cid}");
    assert_eq!(
        request(Method::DELETE, &dismiss)
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    assert_eq!(
        request(Method::GET, "/api/admin/db")
            .send()
            .await
            .unwrap()
            .status(),
        403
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
        ("notifications", "data-alert-settings"),
    ] {
        let res = request(Method::GET, &format!("/profile/{page}"))
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), 200);
        assert_eq!(res.headers()["cache-control"], "private, no-store");
        let html = res.text().await.unwrap();
        assert!(html.contains(field), "{page} should contain {field}");
        if page == "notifications" {
            assert!(html.contains(r#"name="weeklyDigest" checked"#));
            assert!(html.contains(r#"name="remindBeforeStart""#));
        } else if page == "preferences" {
            assert!(html.contains(r#"data-request="birth""#));
            assert!(!html.contains(r#"name="weeklyDigest""#));
        }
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
    let result = request(Method::DELETE, &dismiss).send().await.unwrap();
    assert_eq!(result.status(), 200);
    assert_eq!(result.json::<Value>().await.unwrap()["dismissed"], 1);
    assert_eq!(
        request(Method::DELETE, &root)
            .send()
            .await
            .unwrap()
            .status(),
        204
    );
    let jobs = request(Method::GET, "/api/admin/daily-jobs")
        .send()
        .await
        .unwrap();
    assert_eq!(jobs.status(), 200);
    let setting = jobs.json::<Value>().await.unwrap()["setting"].clone();
    assert!(!setting["jobs"].as_array().unwrap().is_empty());
    assert_eq!(
        request(Method::PUT, "/api/admin/daily-jobs")
            .json(&setting)
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    assert_eq!(
        request(Method::POST, "/api/admin/daily-jobs/run")
            .json(&json!({"jobId":"invalid-job"}))
            .send()
            .await
            .unwrap()
            .status(),
        400
    );
    for (kind, body) in [
        (
            "forecast",
            json!({"outcome":"Event","reasoning":"Test","probability":50}),
        ),
        ("market-impact", json!({"reason":"Test","weight":6})),
    ] {
        let path = format!("/api/pins/991001/{kind}");
        assert_eq!(
            request(Method::PUT, &path)
                .json(&body)
                .send()
                .await
                .unwrap()
                .status(),
            200,
            "{kind}"
        );
        assert_eq!(
            request(Method::DELETE, &path)
                .send()
                .await
                .unwrap()
                .status(),
            204
        );
    }
    let res=request(Method::PUT,"/api/products/pictures").json(&json!([{"companyId":991001,"product":"Test","pictureUrl":"https://example.org/photo.jpg"}])).send().await.unwrap();
    assert_eq!(res.status(), 200);
    assert_eq!(res.json::<Value>().await.unwrap()["saved"], 1);
    assert_eq!(
        request(Method::GET, "/api/products/pictures?companyId=991001")
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    for (path, body, status) in [
        (
            "/api/companies/991001/parent",
            json!({"parent":"Test fixtures"}),
            409,
        ),
        (
            "/api/companies/991001/parent",
            json!({"parent":"Fixture parent"}),
            200,
        ),
        ("/api/companies/991001/parent", json!({"parent":null}), 200),
        (
            "/api/companies/991001/executives",
            json!([{"name":"Test Person","title":"CEO","salary":50000,"currency":"USD","fiscalYear":2025}]),
            200,
        ),
        (
            "/api/admin/company-segments",
            json!({"company":"Test fixtures","rows":[{"pinId":991001,"period":"Q1","periodEnd":"2025-03-31","amountBillions":4,"segment":"Products"}]}),
            200,
        ),
    ] {
        assert_eq!(
            request(Method::PUT, path)
                .json(&body)
                .send()
                .await
                .unwrap()
                .status(),
            status,
            "{path}"
        );
    }
    db.execute(
        r#"UPDATE "Person" SET "bioguideId"='X000001' WHERE id=991001"#,
        &[],
    )
    .await
    .unwrap();
    let trade = json!({"filings":[{"chamber":"house","personId":991001,"filingId":"F123","sourceUrl":"https://example.org/test","trades":[{"txDate":"2026-01-01","txType":"sale","asset":"Example Share"}]}]});
    for (method, path, body, status) in [
        (
            Method::PUT,
            "/api/pins/991001/product-name",
            json!({"productName":"Example  product"}),
            200,
        ),
        (
            Method::PUT,
            "/api/pins/991001/subthread",
            json!({"subthread":false}),
            200,
        ),
        (
            Method::POST,
            "/api/pins/991001/merchants",
            json!({"merchants":[{"label":"Shop","price":5,"url":"https://example.org/shop"}]}),
            200,
        ),
        (
            Method::POST,
            "/api/pins/991001/merchants",
            json!({"merchants":[{"label":"Shop","price":-1,"url":"https://example.org/shop"}]}),
            400,
        ),
        (
            Method::PUT,
            "/api/pins/991001/outcome-photos",
            json!({"photos":[{"label":"A","person":"Person","authorName":"Agency","authorUrl":"https://example.org","imageUrl":"https://img.chronopin.com/thumb/outcome-photos/demo.jpg"}]}),
            200,
        ),
        (
            Method::POST,
            "/api/admin/stock-search-interest",
            json!({"series":{"TEST":[10,35,70]}}),
            201,
        ),
        (
            Method::POST,
            "/api/admin/stock-week-forecast",
            json!({"forecasts":[{"symbol":"TEST","weekOf":"2026-01-05","predictedPct":5,"reason":"Expected sales exceed the previous quarter"}]}),
            201,
        ),
        (
            Method::POST,
            "/api/admin/stock-outlook",
            json!({"picks":[{"symbol":"TEST","weekOf":"2026-01-05","side":"bullish","rationale":"Recent reported results show a higher demand for this product","evidence":[{"pinId":991001}]}]}),
            201,
        ),
        (
            Method::POST,
            "/api/admin/person-campaigns",
            json!({"people":[{"bioguideId":"X000001","cycles":[{"cycle":2026,"office":"H","state":"TX","fecCandidateId":"H12345678","sourceUrl":"https://www.fec.gov/fixture","rivals":[],"pacs":[]}]}]}),
            200,
        ),
        (
            Method::POST,
            "/api/admin/traders",
            json!({"push":false,"positions":[{"traderSlug":"sample","ticker":"TEST","tradeDate":"2026-01-02","action":"hold","instrument":"stock","summary":"Fixture","sourceUrl":"https://example.org/"}]}),
            201,
        ),
        (Method::PUT, "/api/admin/traders", json!({}), 200),
        (Method::POST, "/api/admin/ticker-alerts", json!({}), 200),
    ] {
        let response = request(method, path).json(&body).send().await.unwrap();
        assert_eq!(response.status(), status, "{path}");
    }
    for n in [1, 0] {
        let response = request(Method::POST, "/api/admin/person-trades")
            .json(&trade)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        assert_eq!(response.json::<Value>().await.unwrap()["added"], n);
    }
    let tables = "/api/admin/db";
    let catalog = request(Method::GET, tables).send().await.unwrap();
    assert_eq!(catalog.status(), 200);
    let body = catalog.json::<Value>().await.unwrap();
    let all = body["tables"].as_array().unwrap();
    for hidden in ["Session", "PaymentReceipt", "AuthWindow"] {
        assert!(!all.iter().any(|t| t["name"] == hidden));
    }
    assert!(
        all.iter().find(|t| t["name"] == "User").unwrap()["columns"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["name"] != "password" && c["name"] != "salt")
    );
    let users = request(Method::GET, "/api/admin/db/User?id=991001")
        .send()
        .await
        .unwrap();
    assert_eq!(users.status(), 200);
    let page = users.json::<Value>().await.unwrap();
    assert_eq!(page["total"], 1);
    assert!(page["rows"][0].get("password").is_none());
    let table = "/api/admin/db/Company";
    assert_eq!(
        request(Method::DELETE, table)
            .send()
            .await
            .unwrap()
            .status(),
        400
    );
    let create = request(Method::POST, table)
        .json(&json!({"name":format!("Temporary {seed}")}))
        .send()
        .await
        .unwrap();
    assert_eq!(create.status(), 201);
    let company = create.json::<Value>().await.unwrap()["rows"][0]["id"]
        .as_i64()
        .unwrap();
    let path = format!("{table}/{company}");
    let edit = request(Method::PATCH, &path)
        .json(&json!({"name":format!("Edited {seed}")}))
        .send()
        .await
        .unwrap();
    assert_eq!(edit.status(), 200);
    assert_eq!(
        edit.json::<Value>().await.unwrap()["name"],
        format!("Edited {seed}")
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
        request(Method::GET, &path).send().await.unwrap().status(),
        404
    );
    assert_eq!(
        db.query_one(
            r#"SELECT count(*) FROM "AdminAudit" WHERE "table"='Company' AND "key"->>'id'=$1"#,
            &[&company.to_string()]
        )
        .await
        .unwrap()
        .get::<_, i64>(0),
        3
    );
    let admin_users = json!({"users":[{"userName":format!("@second{seed}"),"email":format!("second{seed}@example.invalid"),"firstName":"One","lastName":"Two"},{}]});
    let res = request(Method::POST, "/api/admin/users")
        .json(&admin_users)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 207);
    let rows = res.json::<Value>().await.unwrap();
    let created = &rows["results"][0];
    assert_eq!(created["password"].as_str().unwrap().len(), 20);
    assert!(rows["results"][1]["error"].is_string());
    let users = request(Method::GET, "/api/users")
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert!(
        users
            .as_array()
            .unwrap()
            .iter()
            .all(|u| u.get("password").is_none() && u.get("salt").is_none())
    );
    assert_eq!(
        request(Method::DELETE, &format!("/api/users/{}", created["id"]))
            .send()
            .await
            .unwrap()
            .status(),
        204
    );
    for name in [
        "users",
        "pins",
        "search",
        "views",
        "bots",
        "landing",
        "clicks",
        "ads",
        "sponsored",
        "comments",
        "listings",
        "digest",
        "jobs",
        "jobs/lint",
        "settings/translations",
        "settings",
    ] {
        let path = format!("/admin/{name}");
        assert_eq!(
            profile(Method::GET, &path)
                .send()
                .await
                .unwrap()
                .status()
                .as_u16()
                / 100,
            4,
            "{name} private"
        );
        assert_eq!(
            request(Method::GET, &path).send().await.unwrap().status(),
            200,
            "{name}"
        );
    }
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
