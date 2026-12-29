// Probe the actual Axum matcher without executing any application handler.
// Count path patterns and explicit methods. Locale and behavioral parity are separate.
use super::*;
use axum::{
    extract::{MatchedPath, Request},
    middleware::{self, Next},
};

fn canonical(path: &str) -> String {
    let parts = path
        .split('/')
        .filter(|part| !part.is_empty() && !part.starts_with('(') && *part != "[lang]")
        .map(|part| {
            if part.starts_with(['[', '{']) {
                "{}"
            } else {
                part
            }
        })
        .collect::<Vec<_>>();
    format!("/{}", parts.join("/"))
}

#[tokio::test]
async fn inventory() {
    let state = App {
        pool: Pool::builder(Manager::new(
            tokio_postgres::Config::new(),
            tokio_postgres::NoTls,
        ))
        .build()
        .unwrap()
        .into(),
        origin: "http://localhost".into(),
        secret: None,
        redis: None,
    };
    let app = router()
        .route_layer(middleware::from_fn(
            |path: MatchedPath, _: Request, _: Next| async move { path.as_str().to_owned() },
        ))
        // Replace the default method fallback after wrapping the handlers.
        // This keeps the probe independent of auth, payload and database state.
        .method_not_allowed_fallback(|| async { StatusCode::METHOD_NOT_ALLOWED })
        .with_state(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let mut registered = [0, 0];
    let (mut attempts, mut handled) = (0, 0);
    let mut total = [0, 0];
    for file in include_str!("../tests/legacy-paths.txt").lines() {
        let page = usize::from(file.ends_with("/page.tsx"));
        let path = canonical(
            file.strip_prefix("src/app/")
                .unwrap()
                .rsplit_once('/')
                .unwrap()
                .0,
        );
        let url = format!("http://{address}{}", path.replace("{}", "12345"));
        let mut ok = false;
        let verbs = if page == 1 {
            vec!["GET"]
        } else {
            include_str!("../tests/legacy-methods.txt")
                .lines()
                .filter_map(|line| {
                    let (verb, source) = line.split_once(' ')?;
                    (file == source).then_some(verb)
                })
                .collect()
        };
        assert!(!verbs.is_empty(), "{file}");
        for verb in verbs {
            let reply = client
                .request(verb.parse().unwrap(), &url)
                .send()
                .await
                .unwrap();
            let matched =
                reply.status() == StatusCode::OK && canonical(&reply.text().await.unwrap()) == path;
            if page == 0 {
                attempts += 1;
                handled += usize::from(matched);
                println!(
                    "method {} {verb} {file}",
                    if matched { "matched" } else { "missing" }
                );
            }
            ok |= matched;
        }
        registered[page] += usize::from(ok);
        total[page] += 1;
        println!("{} {file}", if ok { "matched" } else { "missing" });
    }
    let unsupported = client
        .post(format!("http://{address}/health"))
        .send()
        .await
        .unwrap();
    assert_eq!(unsupported.status(), StatusCode::METHOD_NOT_ALLOWED);
    server.abort();
    println!("Matched {handled}/{attempts} exported methods");
    assert_eq!(attempts, 441);
    println!(
        "Matched {}/{} route files and {}/{} pages",
        registered[0], total[0], registered[1], total[1]
    );
    assert_eq!(total, [273, 80]);
    assert_eq!(registered, total);
    assert_eq!(handled, attempts);
}
