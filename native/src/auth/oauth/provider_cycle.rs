//! Only disposable credentials and a private PostGIS database. The browser
//! never follows an authorization redirect. Both back-channel URLs are local.
use super::*;
use axum::Form;
use rsa::{
    RsaPrivateKey,
    pkcs8::{DecodePrivateKey, EncodePrivateKey, EncodePublicKey, LineEnding},
    traits::PublicKeyParts,
};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use tokio::net::TcpListener;

const ID: &str = "test.chronopin.web";
const RETURN: &str = "https://app.example.invalid/auth/apple/callback";
const KID: &str = "local-signing-key";

struct Stub {
    client_key: DecodingKey,
    id_key: EncodingKey,
    keys: Value,
    codes: Mutex<HashMap<String, Value>>,
    exchanges: AtomicUsize,
    discoveries: AtomicUsize,
}

async fn token(State(stub): State<Arc<Stub>>, Form(fields): Form<Params>) -> Result<Json<Value>> {
    stub.exchanges.fetch_add(1, Ordering::Relaxed);
    for (name, value) in [
        ("client_id", ID),
        ("redirect_uri", RETURN),
        ("grant_type", "authorization_code"),
    ] {
        if fields.get(name).map(String::as_str) != Some(value) {
            return Err(INVALID);
        }
    }
    let mut check = Validation::new(Algorithm::ES256);
    check.set_issuer(&["fixture"]);
    check.set_audience(&[ISSUER]);
    let proof = decode::<Value>(
        fields.get("client_secret").ok_or(INVALID)?,
        &stub.client_key,
        &check,
    )
    .map_err(|_| INVALID)?;
    if proof.header.kid.as_deref() != Some("fixture") || proof.claims["sub"] != ID {
        return Err(INVALID);
    }
    let claims = stub
        .codes
        .lock()
        .unwrap()
        .remove(fields.get("code").ok_or(INVALID)?)
        .ok_or(INVALID)?;
    let mut header = Header::new(Algorithm::RS256);
    header.kid = Some(KID.into());
    let jwt = encode(&header, &claims, &stub.id_key).unwrap();
    Ok(Json(json!({"id_token":jwt,"token_type":"Bearer"})))
}

async fn keys(State(stub): State<Arc<Stub>>) -> Json<Value> {
    stub.discoveries.fetch_add(1, Ordering::Relaxed);
    Json(stub.keys.clone())
}

fn cookies(response: &reqwest::Response) -> Vec<&str> {
    response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|h| h.to_str().unwrap())
        .collect()
}

#[tokio::test]
#[ignore = "requires ephemeral Apple fixture key and private PostGIS test network"]
async fn apple_provider_cycle() {
    let url = std::env::var("DATABASE_URL").unwrap();
    assert!(Url::parse(&url).unwrap().host_str() == Some("cp-rust-test-db"));
    let apple = PROVIDERS
        .iter()
        .find(|p| p.name == "apple")
        .copied()
        .unwrap();
    assert!(
        apple.var("ID").unwrap() == ID
            && apple.var("TEAM_ID").unwrap() == "fixture"
            && apple.var("KEY_ID").unwrap() == "fixture"
    );
    assert!(std::env::var("CHRONOPIN_OFFLINE").as_deref() != Ok("1"));
    let app = App {
        pool: deadpool_postgres::Pool::builder(deadpool_postgres::Manager::new(
            url.parse().unwrap(),
            tokio_postgres::NoTls,
        ))
        .build()
        .unwrap()
        .into(),
        origin: "https://app.example.invalid".into(),
        redis: None,
        secret: Some(
            URL_SAFE_NO_PAD
                .encode(crate::random::bytes::<32>().unwrap())
                .into(),
        ),
    };

    let pem = apple.var("KEY").unwrap().replace("\\n", "\n");
    let public = p256::SecretKey::from_pkcs8_pem(&pem)
        .unwrap()
        .public_key()
        .to_public_key_pem(LineEnding::LF)
        .unwrap();
    let rsa = RsaPrivateKey::new(&mut rand::rngs::OsRng, 2048).unwrap();
    let stub = Arc::new(Stub {
        client_key: DecodingKey::from_ec_pem(public.as_bytes()).unwrap(),
        id_key: EncodingKey::from_rsa_pem(rsa.to_pkcs8_pem(LineEnding::LF).unwrap().as_bytes())
            .unwrap(),
        keys: json!({"keys":[{"kid":KID,"alg":"RS256","use":"sig","kty":"RSA","n":URL_SAFE_NO_PAD.encode(rsa.n().to_bytes_be()),"e":URL_SAFE_NO_PAD.encode(rsa.e().to_bytes_be())}]}),
        codes: Mutex::new(HashMap::new()),
        exchanges: AtomicUsize::new(0),
        discoveries: AtomicUsize::new(0),
    });
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let provider = Provider {
        token: format!("{base}/token").leak(),
        profile: format!("{base}/keys").leak(),
        ..apple
    };
    let service = Router::new()
        .route("/token", post(token))
        .route("/keys", get(keys))
        .with_state(stub.clone())
        .merge(
            Router::new()
                .route("/auth/apple", get(start))
                .route(
                    "/auth/apple/callback",
                    post(
                        move |State(app): State<App>, uri: Uri, h: HeaderMap, body: Bytes| {
                            callback_for(
                                provider,
                                app,
                                uri,
                                h,
                                body,
                                "127.0.0.1:8080".parse().unwrap(),
                            )
                        },
                    ),
                )
                .with_state(app.clone()),
        );
    let server = tokio::spawn(async move { axum::serve(listener, service).await.unwrap() });
    let client = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(10))
        .build()
        .unwrap();

    let seed = URL_SAFE_NO_PAD.encode(crate::random::bytes::<12>().unwrap());
    let email = format!("{seed}@example.invalid");
    let db = app.pool.get().await.unwrap();
    let existing:i32=db.query_one(r#"INSERT INTO "User"("userName",email,"firstName","lastName") VALUES ($1::text::citext,$2::text::citext,'Original','Name') RETURNING id"#,&[&format!("@local{seed}"),&email]).await.unwrap().get(0);
    let mut signup = None;
    for case in [
        "state",
        "nonce",
        "audience",
        "link",
        "conflict",
        "returning",
        "signup",
    ] {
        let auth = client
            .get(format!("{base}/auth/apple"))
            .send()
            .await
            .unwrap();
        assert_eq!(auth.status(), StatusCode::SEE_OTHER);
        let target = Url::parse(auth.headers()[header::LOCATION].to_str().unwrap()).unwrap();
        assert_eq!(target.origin().ascii_serialization(), ISSUER);
        assert_eq!(target.path(), "/auth/authorize");
        let q: Params = target.query_pairs().into_owned().collect();
        assert_eq!(q["client_id"], ID);
        assert_eq!(q["response_mode"], "form_post");
        assert_eq!(q["redirect_uri"], RETURN);
        assert_eq!(q["response_type"], "code");
        let binding = cookies(&auth)[0];
        assert!(binding.contains("HttpOnly; Path=/auth; Max-Age=600; SameSite=None; Secure"));
        let state_cookie = binding.split(';').next().unwrap();
        assert!(state_cookie == format!("oauth_state=apple:{}:{}", q["state"], q["nonce"]));
        let mut claims = json!({"iss":ISSUER,"sub":seed,"aud":ID,"exp":chrono::Utc::now().timestamp()+300,"nonce":q["nonce"],"email_verified":"true","email":email});
        match case {
            "nonce" => claims["nonce"] = json!("wrong nonce"),
            "audience" => claims["aud"] = json!("another-client"),
            "conflict" => claims["sub"] = json!(format!("other-{seed}")),
            "returning" => {
                claims["email"] = Value::Null;
                claims["email_verified"] = Value::Null;
            }
            "signup" => {
                claims["sub"] = json!(format!("new-{seed}"));
                claims["email"] = json!(format!("new-{seed}@example.invalid"));
            }
            _ => (),
        }
        let code = format!("code+{case}=");
        stub.codes.lock().unwrap().insert(code.clone(), claims);
        let state = if case == "state" {
            "x".repeat(43)
        } else {
            q["state"].clone()
        };
        let user = json!({"name":{"firstName":"Taylor","lastName":"Example"},"email":"ignored@example.invalid"});
        let mut form = vec![("state", state), ("code", code)];
        if case != "returning" {
            form.push(("user", user.to_string()));
        }
        let result = client
            .post(format!("{base}/auth/apple/callback"))
            .header(header::ORIGIN, ISSUER)
            .header(
                header::COOKIE,
                format!(
                    "{state_cookie}; after_login=%2Fes%2Fmap%3Fshow%3Dmarket; handle=%40apple{seed}"
                ),
            )
            .form(&form)
            .send()
            .await
            .unwrap();
        assert_eq!(result.status(), StatusCode::SEE_OTHER);
        assert_eq!(result.headers()[header::CACHE_CONTROL], "private, no-store");
        let location = &result.headers()[header::LOCATION];
        let set = cookies(&result);
        for name in ["oauth_state=", "after_login=", "handle="] {
            assert!(
                set.iter()
                    .any(|s| s.starts_with(name) && s.contains("Max-Age=0; SameSite=None; Secure"))
            );
        }
        if matches!(case, "state" | "nonce" | "audience" | "conflict") {
            assert_eq!(location, "/login?oauth=failed", "{case}");
            assert_eq!(set.len(), 3);
            if case == "state" {
                assert_eq!(stub.exchanges.load(Ordering::Relaxed), 0);
            }
            if case != "conflict" {
                let linked: bool = db
                    .query_one(
                        r#"SELECT "appleId" IS NOT NULL FROM "User" WHERE id=$1"#,
                        &[&existing],
                    )
                    .await
                    .unwrap()
                    .get(0);
                assert!(!linked);
            }
            continue;
        }
        let session = set
            .iter()
            .find(|s| s.starts_with("token="))
            .expect("Expected an authenticated session");
        assert!(session.contains("HttpOnly; SameSite=Lax; Max-Age=18000; Secure"));
        let mut headers = HeaderMap::new();
        headers.insert(
            header::COOKIE,
            session.split(';').next().unwrap().parse().unwrap(),
        );
        let id = viewer(&app, &headers).await.unwrap();
        assert!(id > 0);
        let row=db.query_one(r#"SELECT "appleId","firstName","lastName",email::text,"userName"::text,"emailVerifiedDateTime" IS NOT NULL FROM "User" WHERE id=$1"#,&[&id]).await.unwrap();
        assert!(row.get::<_, bool>(5));
        if case == "signup" {
            assert_ne!(id, existing);
            assert_eq!(
                location,
                "/signup/details?redirect=%2Fes%2Fmap%3Fshow%3Dmarket"
            );
            assert_eq!(row.get::<_, &str>(0), format!("new-{seed}"));
            assert_eq!(row.get::<_, &str>(1), "Taylor");
            assert_eq!(row.get::<_, &str>(2), "Example");
            assert_eq!(row.get::<_, &str>(3), format!("new-{seed}@example.invalid"));
            assert_eq!(row.get::<_, &str>(4), format!("@apple{seed}"));
            signup = Some(id);
        } else {
            assert_eq!(location, "/es/map?show=market");
            assert_eq!(id, existing);
            assert_eq!(row.get::<_, &str>(0), seed);
            assert_eq!(row.get::<_, &str>(1), "Original");
            assert_eq!(row.get::<_, &str>(2), "Name");
        }
    }
    assert_eq!(stub.exchanges.load(Ordering::Relaxed), 6);
    assert_eq!(stub.discoveries.load(Ordering::Relaxed), 1);
    server.abort();
    db.execute(
        r#"DELETE FROM "User" WHERE id IN ($1,$2)"#,
        &[&existing, &signup.unwrap()],
    )
    .await
    .unwrap();
}
