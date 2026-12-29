// Probe the actual Axum matcher without executing any application handler.
// Count path patterns only. Method, locale and behavioral parity are separate.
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
        .unwrap(),
        origin: "http://localhost".into(),
        secret: None,
        redis: None,
    };
    let app = router()
        .route_layer(middleware::from_fn(
            |path: MatchedPath, _: Request, _: Next| async move { path.as_str().to_owned() },
        ))
        .with_state(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let mut registered = [0, 0];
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
        let reply = client.get(url).send().await.unwrap();
        let ok =
            reply.status() == StatusCode::OK && canonical(&reply.text().await.unwrap()) == path;
        registered[page] += usize::from(ok);
        total[page] += 1;
        println!("{} {file}", if ok { "matched" } else { "missing" });
    }
    server.abort();
    println!(
        "Matched {}/{} route files and {}/{} pages",
        registered[0], total[0], registered[1], total[1]
    );
    assert_eq!(total, [273, 80]);
    assert!(registered[0] >= 80 && registered[1] >= 28);
}
