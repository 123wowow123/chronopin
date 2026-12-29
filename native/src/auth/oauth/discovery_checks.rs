use super::*;

#[tokio::test]
#[ignore = "connects to Apple's and Google's public OpenID endpoints"]
async fn provider_check_discovery() {
    let client = Client::builder()
        .timeout(Duration::from_secs(12))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    for (provider, issuer) in [
        (PROVIDERS[2], ISSUER),
        (PROVIDERS[0], "https://accounts.google.com"),
    ] {
        let discovery = get_json(client.get(format!("{issuer}/.well-known/openid-configuration")))
            .await
            .unwrap();
        assert_eq!(discovery["issuer"], issuer);
        assert_eq!(discovery["authorization_endpoint"], provider.authorize);
        assert_eq!(discovery["token_endpoint"], provider.token);
        if provider.name == "apple" {
            assert_eq!(discovery["jwks_uri"], provider.profile);
            assert!(
                discovery["response_modes_supported"]
                    .as_array()
                    .unwrap()
                    .contains(&json!("form_post"))
            );
            let keys: jsonwebtoken::jwk::JwkSet =
                serde_json::from_value(get_json(client.get(provider.profile)).await.unwrap())
                    .unwrap();
            assert!(
                keys.keys
                    .iter()
                    .any(|k| k.common.key_id.is_some() && DecodingKey::from_jwk(k).is_ok())
            );
        } else {
            assert_eq!(discovery["userinfo_endpoint"], provider.profile);
        }
    }
}
