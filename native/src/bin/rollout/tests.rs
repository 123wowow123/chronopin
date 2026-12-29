use super::proxy::{confirm, probe_once};
use super::*;

fn target(command: &str) -> Target {
    parse(
        &format!(
            "{command} --context staging --image local/test:{} --pin 12",
            "a".repeat(40)
        )
        .split_whitespace()
        .map(str::to_owned)
        .collect::<Vec<_>>(),
    )
    .unwrap()
}
#[test]
fn safety() {
    let mut t = target("deploy:vm");
    t.proxy = Some(origin("https://example.org").unwrap());
    assert!(!t.apply);
    t.apply = true;
    assert!(require(false, true, false, &t).is_err());
    assert!(require(true, false, false, &t).is_err());
    assert!(require(true, true, true, &t).is_err());
    assert!(require(true, true, false, &t).is_ok());
    assert!(parse(&["deploy".into(), "--image".into(), "example:latest".into()]).is_err());
}
#[test]
fn rollout_order() {
    for kind in ["deploy", "deploy:image", "deploy:vm"] {
        let t = target(kind);
        let mut commands = vec![];
        deploy(&t, |a| {
            commands.push(a.join(" "));
            Ok(String::new())
        })
        .unwrap();
        assert_eq!(commands.last().unwrap(), "stop app-next");
        assert_eq!(commands[1].starts_with("build"), kind == "deploy:vm");
        let step = commands
            .iter()
            .position(|s| s.starts_with("up") && s.ends_with(" app"))
            .unwrap();
        assert!(commands[step - 1].contains("app-next") && commands[step - 1].contains("/health"));
        for stop in 0..commands.len() - 1 {
            let mut count = 0;
            assert!(
                deploy(&t, |_| {
                    count += 1;
                    if count == stop + 1 {
                        Err("interrupted".into())
                    } else {
                        Ok(String::new())
                    }
                })
                .is_err()
            );
            assert_eq!(count, stop + 1);
        }
    }
}
#[test]
fn search_index_only_when_empty() {
    let mut t = target("deploy:faiss");
    t.apply = true;
    for n in [0, 9] {
        let mut reindex = false;
        deploy(&t, |a| {
            reindex |= a.contains(&"search:index:db");
            Ok(serde_json::json!({"spaces":[{"count":n}]}).to_string())
        })
        .unwrap();
        assert_eq!(reindex, n == 0);
    }
    assert!(empty_index("{}").is_err());
}

#[test]
fn web_apply_requires_explicit_public_origin() {
    let args = format!(
        "deploy:image --context staging --image local/test:{} --pin 12 --apply",
        "a".repeat(40)
    );
    let check = |args: &str| {
        parse(
            &args
                .split_whitespace()
                .map(String::from)
                .collect::<Vec<_>>(),
        )
    };
    assert!(check(&args).is_err());
    for bad in [
        "http://example.org",
        "https://example.org/api",
        "https://example.org?x",
        "https://bob@example.org",
        "https://example.org/#other",
    ] {
        assert!(check(&format!("{args} --proxy {bad}")).is_err());
    }
    assert!(check(&format!("{args} --proxy https://example.org")).is_ok());
}
#[test]
fn incorrect_image_stops_before_migration() {
    let mut t = target("deploy");
    t.apply = true;
    t.proxy = Some(origin("https://example.org").unwrap());
    for actual in [String::new(), "b".repeat(40)] {
        let mut migration = false;
        let result = deploy_checked(
            &t,
            |cmd| {
                migration |= cmd.contains(&"create:db");
                Ok(actual.clone())
            },
            |_| panic!("no live check for the wrong image"),
        );
        assert!(result.unwrap_err().contains("revision"));
        assert!(!migration);
    }
}
#[test]
fn proxy_failure_never_stops_standby() {
    let mut t = target("deploy");
    t.proxy = Some(origin("https://example.org").unwrap());
    t.apply = true;
    let commands = std::cell::RefCell::new(Vec::new());
    let result =
        deploy_checked(
            &t,
            |a| {
                commands.borrow_mut().push(a.join(" "));
                Ok(if a.last() == Some(&"/srv/revision") {
                    "a".repeat(40)
                } else {
                    String::new()
                })
            },
            |_| {
                assert!(
                    commands.borrow().last().unwrap().contains(
                        "app wget -q -O /dev/null -T 30 http://127.0.0.1:3080/api/pins/12"
                    )
                );
                Err("test proxy failure".into())
            },
        );
    assert_eq!(result.unwrap_err(), "test proxy failure");
    assert!(!commands.borrow().iter().any(|c| c.starts_with("stop")));
}
#[tokio::test]
async fn retries_require_two_consecutive_primary_responses() {
    let mut attempts = 0;
    confirm(
        async || {
            attempts += 1;
            if attempts == 2 {
                Err("standby".into())
            } else {
                Ok(())
            }
        },
        Duration::ZERO,
    )
    .await
    .unwrap();
    assert_eq!(attempts, 4);
    attempts = 0;
    assert!(
        confirm(
            async || {
                attempts += 1;
                if attempts % 2 == 0 {
                    Ok(())
                } else {
                    Err("wrong revision".into())
                }
            },
            Duration::ZERO
        )
        .await
        .is_err()
    );
    assert_eq!(attempts, 6);
}
#[tokio::test]
async fn verifies_live_challenge_replica_release_and_pin_on_same_response() {
    use axum::{
        Router,
        extract::{Path, Query},
        routing::get,
    };
    use std::collections::HashMap;
    async fn fixture(
        Path(pin): Path<u32>,
        Query(params): Query<HashMap<String, String>>,
    ) -> impl axum::response::IntoResponse {
        let nonce = &params[release::QUERY];
        let marker = release::marker(
            &"a".repeat(40),
            if pin == 13 { "standby" } else { "primary" },
            if pin == 14 {
                "0123456789abcdef0123456789abcdef"
            } else {
                nonce
            },
        )
        .unwrap();
        let data = match pin {
            15 => r#"{"id":999}"#.to_owned(),
            16 => "<html>Sign in</html>".into(),
            _ => serde_json::json!({"id":pin}).to_string(),
        };
        ([(release::HEADER, marker)], data)
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = url::Url::parse(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
    let app = Router::new().route("/api/pins/{pin}", get(fixture));
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(3))
        .build()
        .unwrap();
    probe_once(&client, &base, 12, &"a".repeat(40))
        .await
        .unwrap();
    assert!(
        probe_once(&client, &base, 12, &"b".repeat(40))
            .await
            .is_err()
    );
    for pin in 13..=16 {
        assert!(
            probe_once(&client, &base, pin, &"a".repeat(40))
                .await
                .is_err()
        );
    }
    task.abort();
}
