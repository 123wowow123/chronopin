use super::*;

#[test]
fn local_redirects_only() {
    for path in [
        "/auth/logout",
        "/api/main",
        "/anything/..//evil.test",
        "/signup",
    ] {
        assert_eq!(landing(Some(path.into()), false), "/")
    }
    assert_eq!(landing(Some("/ja/logout".into()), false), "/ja");
    for path in [
        "//example.com",
        "/\\example.com",
        "https://example.com",
        "/\r\n",
    ] {
        assert_eq!(landing(Some(path.into()), false), "/")
    }
    assert_eq!(
        landing(Some("/me".into()), true),
        "/signup/details?redirect=%2Fme"
    );
}

#[test]
fn selected_handle_and_profile() {
    assert_eq!(
        signup_handle(Some("@Reader-123")).as_deref(),
        Some("@Reader-123")
    );
    for invalid in ["reader", "@invalid.name", "@@", "@", "@<bad>"] {
        assert!(signup_handle(Some(invalid)).is_none())
    }
    for invalid in ["ROOT", "owner", "name@example.invalid", "role:session"] {
        assert_eq!(
            public_name(&json!({"type":"user","name":invalid}), true).0,
            ""
        )
    }
    assert_eq!(
        public_name(&json!({"type":"user","name":"Lin"}), true).0,
        "Lin"
    );
    assert_eq!(
        public_name(&json!({"type":"role","name":"Lin"}), true).0,
        ""
    );
    assert!(provider_picture(&json!({"picture":"file:///tmp/a"})).is_none());
    assert_eq!(
        provider_picture(&json!({"picture":{"data":{"url":"https://img.example/photo"}}})),
        Some("https://img.example/photo")
    );
}

#[test]
fn callback_uses_post_body_or_query_and_rejects_provider_errors() {
    let uri: Uri = "/auth/apple/callback?state=query".parse().unwrap();
    assert_eq!(callback_fields(&uri, b"").unwrap()["state"], "query");
    assert_eq!(
        callback_fields(&uri, b"state=from%2Bpost").unwrap()["state"],
        "from+post"
    );
    assert_eq!(callback_fields(&uri, b"error=access_denied"), Err(INVALID));
    assert_eq!(
        callback_fields(&uri, &vec![b'x'; MAX_CALLBACK_BYTES + 1]),
        Err(INVALID)
    );
}

#[test]
fn state_must_match_the_provider_and_browser() {
    let state = challenge().unwrap();
    let nonce = challenge().unwrap();
    let fields = Params::from([("state".into(), state.clone())]);
    let apple = provider(&"/auth/apple/callback".parse().unwrap()).unwrap();
    let google = provider(&"/auth/google/callback".parse().unwrap()).unwrap();
    let binding = format!("apple:{state}:{nonce}");
    assert_eq!(apple.verify_state(&fields, &binding), Ok(nonce.as_str()));
    assert_eq!(google.verify_state(&fields, &binding), Err(INVALID));
    assert_eq!(
        apple.verify_state(&fields, &format!("apple:{state}")),
        Err(INVALID)
    );
    assert_eq!(
        apple.verify_state(&fields, &format!("apple:{state}:short")),
        Err(INVALID)
    );
    assert_eq!(
        google.verify_state(&fields, &format!("google:{state}")),
        Ok("")
    );
    assert_eq!(
        google.verify_state(&fields, &format!("google:{state}:{nonce}")),
        Err(INVALID)
    );
    assert_eq!(
        google.verify_state(&fields, &format!("google:{nonce}")),
        Err(INVALID)
    );
}
