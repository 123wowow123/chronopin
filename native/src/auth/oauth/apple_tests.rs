use super::*;
use rsa::{
    RsaPrivateKey,
    pkcs8::{EncodePrivateKey, EncodePublicKey, LineEnding},
    traits::PublicKeyParts,
};
#[test]
fn apple_signs_client_assertion_with_services_id() {
    let key = p256::SecretKey::random(&mut rand::rngs::OsRng);
    let pem = key.to_pkcs8_pem(LineEnding::LF).unwrap();
    let public = key.public_key().to_public_key_pem(LineEnding::LF).unwrap();
    let token = apple_secret("TEAM", "KEY", "test.web", &pem.replace('\n', "\\n")).unwrap();
    let mut v = Validation::new(Algorithm::ES256);
    v.set_issuer(&["TEAM"]);
    v.set_audience(&[ISSUER]);
    let proof = decode::<Value>(
        &token,
        &DecodingKey::from_ec_pem(public.as_bytes()).unwrap(),
        &v,
    )
    .unwrap();
    assert_eq!(proof.header.kid.as_deref(), Some("KEY"));
    assert_eq!(proof.claims["sub"], "test.web");
    assert_eq!(
        proof.claims["exp"].as_i64().unwrap() - proof.claims["iat"].as_i64().unwrap(),
        300
    );
}
#[test]
fn apple_checks_provider_signature_and_identity() {
    let key = RsaPrivateKey::new(&mut rand::rngs::OsRng, 2048).unwrap();
    let keys=serde_json::from_value(json!({"keys":[{"kid":"test-key","kty":"RSA","alg":"RS256","use":"sig","n":URL_SAFE_NO_PAD.encode(key.n().to_bytes_be()),"e":URL_SAFE_NO_PAD.encode(key.e().to_bytes_be())}]})).unwrap();
    let pem = key.to_pkcs8_pem(LineEnding::LF).unwrap();
    let signer = EncodingKey::from_rsa_pem(pem.as_bytes()).unwrap();
    let mut h = Header::new(Algorithm::RS256);
    h.kid = Some("test-key".into());
    let now = chrono::Utc::now().timestamp();
    let good =
        json!({"iss":ISSUER,"sub":"person","aud":"test.web","exp":now+300,"nonce":"test-nonce"});
    let jwt = encode(&h, &good, &signer).unwrap();
    assert_eq!(
        apple_claims(&jwt, &keys, "test.web", "test-nonce").unwrap()["sub"],
        "person"
    );
    for (k, x) in [
        ("iss", json!("https://example.invalid")),
        ("aud", json!("other")),
        ("exp", json!(now - 5)),
        ("sub", json!("")),
        ("nonce", json!("other-browser")),
        ("nonce", Value::Null),
    ] {
        let mut claims = good.clone();
        claims[k] = x;
        assert!(
            apple_claims(
                &encode(&h, &claims, &signer).unwrap(),
                &keys,
                "test.web",
                "test-nonce"
            )
            .is_err()
        );
    }
    assert!(apple_claims(&format!("{jwt}x"), &keys, "test.web", "test-nonce").is_err());
}
#[tokio::test]
#[ignore = "requires private PostGIS test network"]
async fn apple_account_cycle() {
    let url = std::env::var("DATABASE_URL").unwrap();
    assert_eq!(
        Url::parse(&url).unwrap().host_str(),
        Some("cp-rust-test-db")
    );
    let app = App {
        pool: deadpool_postgres::Pool::builder(deadpool_postgres::Manager::new(
            url.parse().unwrap(),
            tokio_postgres::NoTls,
        ))
        .build()
        .unwrap()
        .into(),
        origin: "https://example.invalid".into(),
        redis: None,
        secret: None,
    };
    let p = PROVIDERS[2];
    let seed = URL_SAFE_NO_PAD.encode(crate::random::bytes::<12>().unwrap());
    let mut claims = json!({"sub":seed,"email":format!("{seed}@privaterelay.appleid.example"),"email_verified":false,"given_name":"Test"});
    assert_eq!(
        link(&app, p, claims.clone(), None).await.unwrap_err(),
        INVALID
    );
    claims["email_verified"] = json!("true");
    let (id, role, _, created) = link(&app, p, claims.clone(), Some(&format!("@person{seed}")))
        .await
        .unwrap();
    assert!(created);
    assert_eq!(role, "user");
    let (same, _, _, created) = link(
        &app,
        p,
        json!({"sub":seed,"given_name":"Changed","family_name":"Reader"}),
        Some("@different"),
    )
    .await
    .unwrap();
    assert_eq!(id, same);
    assert!(!created);
    let r = app
        .pool
        .get()
        .await
        .unwrap()
        .query_one(
            r#"SELECT "firstName","lastName","userName"::text FROM "User" WHERE id=$1"#,
            &[&id],
        )
        .await
        .unwrap();
    assert_eq!(r.get::<_, &str>(0), "Test");
    assert_eq!(r.get::<_, &str>(1), "Reader");
    assert_eq!(r.get::<_, &str>(2), format!("@person{seed}"));
    claims["sub"] = json!(format!("other{seed}"));
    assert_eq!(link(&app, p, claims, None).await.unwrap_err(), INVALID);
}
