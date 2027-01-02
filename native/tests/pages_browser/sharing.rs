// Run through the real HTTP routes without scripts, external services or user cookies.
use super::{Client, SERVER};
use reqwest::Url;
use scraper::{Html, Selector};
use sha2::{Digest, Sha256};

const AGENTS: &[&str] = &[
    "facebookexternalhit/1.1",
    "Twitterbot/1.0",
    "LinkedInBot/1.0",
    "Discordbot/2.0",
    "Slackbot-LinkExpanding 1.0",
];

#[derive(Debug, PartialEq)]
struct Card {
    revision: String,
    digest: [u8; 32],
}

fn metadata(body: &str, canonical: &str, title: &str, locale: &str) -> Url {
    // Some preview readers only inspect the first chunk of the response.
    let head = body.split_once("</head>").unwrap().0;
    assert!(head.find("og:image\"").unwrap() < 1024);
    let html = Html::parse_document(head);
    let meta = |key: &str| {
        let selector =
            Selector::parse(&format!(r#"meta[property="{key}"],meta[name="{key}"]"#)).unwrap();
        let mut matches = html.select(&selector);
        let value = matches
            .next()
            .unwrap_or_else(|| panic!("Missing {key}"))
            .attr("content")
            .unwrap();
        assert!(
            !value.trim().is_empty() && matches.next().is_none(),
            "{key}"
        );
        value
    };
    assert_eq!(meta("og:type"), "article");
    assert_eq!(meta("og:url"), canonical);
    assert_eq!(meta("og:locale"), locale);
    assert_eq!(meta("og:title"), title);
    assert_eq!(meta("og:image:alt"), title);
    assert_eq!(meta("og:image:type"), "image/jpeg");
    assert_eq!(meta("og:image:width"), "1200");
    assert_eq!(meta("og:image:height"), "630");
    assert_eq!(meta("twitter:card"), "summary_large_image");
    for field in ["image", "image:alt", "title", "description"] {
        assert_eq!(
            meta(&format!("og:{field}")),
            meta(&format!("twitter:{field}"))
        );
    }
    let image = Url::parse(meta("og:image")).unwrap();
    assert_eq!(image.origin(), Url::parse(SERVER).unwrap().origin());
    let pin_id = canonical
        .split_once("/pin/")
        .unwrap()
        .1
        .split('/')
        .next()
        .unwrap();
    assert_eq!(image.path(), format!("/og/pin/{pin_id}"));
    assert!(
        image
            .query_pairs()
            .any(|(k, v)| k == "lang" && v == locale[..2])
    );
    image
}

async fn card(client: &Client, agent: &str, path: &str, title: &str, locale: &str) -> Card {
    let page = format!("{SERVER}{path}");
    let response = client
        .get(&page)
        .header("user-agent", agent)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200, "{page} for {agent}");
    let image = metadata(&response.text().await.unwrap(), &page, title, locale);
    // Compare the content revision separately from the hourly countdown bucket.
    let revision = image
        .query_pairs()
        .find(|(k, _)| k == "r")
        .unwrap()
        .1
        .into_owned();
    assert!(!revision.is_empty());
    let response = client
        .get(image)
        .header("user-agent", agent)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200, "thumbnail for {agent}");
    assert_eq!(response.headers()["content-type"], "image/jpeg");
    let bytes = response.bytes().await.unwrap();
    assert!(bytes.len() < 1_000_000);
    let jpeg = image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg).unwrap();
    assert_eq!((jpeg.width(), jpeg.height()), (1200, 630));
    Card {
        revision,
        digest: Sha256::digest(&bytes).into(),
    }
}

pub(super) async fn check(client: &Client, db: &tokio_postgres::Client) {
    // The translation cycle just saved this title via the real admin endpoint.
    let english = card(
        client,
        AGENTS[0],
        "/pin/994001/first-page",
        "First page",
        "en_US",
    )
    .await;
    let spanish = card(
        client,
        AGENTS[0],
        "/es/pin/994001/first-page",
        "Primera página",
        "es_ES",
    )
    .await;
    assert_ne!(english.digest, spanish.digest);

    // No timestamp bump. Each rendering input must invalidate a warm card by itself.
    db.batch_execute(
        r#"
        INSERT INTO "Pin"(id,"userId",title,"utcStartDateTime")
        VALUES (994098,994001,'Preview fixture','2030-01-01');
    "#,
    )
    .await
    .unwrap();
    let original = card(
        client,
        AGENTS[0],
        "/pin/994098/preview-fixture",
        "Preview fixture",
        "en_US",
    )
    .await;
    for agent in &AGENTS[1..] {
        let copy = card(
            client,
            agent,
            "/pin/994098/preview-fixture",
            "Preview fixture",
            "en_US",
        )
        .await;
        assert_eq!(copy.revision, original.revision, "{agent}");
    }
    db.batch_execute(r#"UPDATE "Pin" SET title='New preview' WHERE id=994098"#)
        .await
        .unwrap();
    let latest = || {
        card(
            client,
            AGENTS[0],
            "/pin/994098/new-preview",
            "New preview",
            "en_US",
        )
    };
    let renamed = latest().await;
    assert_ne!(renamed.revision, original.revision);
    assert_ne!(renamed.digest, original.digest);
    db.batch_execute(r#"UPDATE "Pin" SET "utcStartDateTime"='2031-06-15' WHERE id=994098"#)
        .await
        .unwrap();
    let rescheduled = latest().await;
    assert_ne!(rescheduled.revision, renamed.revision);
    assert_ne!(rescheduled.digest, renamed.digest);

    // Missing media must still produce a decodable thumbnail on the isolated network.
    db.batch_execute(
        r#"
        INSERT INTO "Medium"(id,type,"thumbName","originalUrl")
            VALUES (994098,'1','missing/first.jpg','https://example.invalid/first.jpg');
        INSERT INTO "PinMedium"(id,"pinId","mediumId") VALUES (994098,994098,994098);
    "#,
    )
    .await
    .unwrap();
    let photo = latest().await;
    assert_ne!(photo.revision, rescheduled.revision);
    db.batch_execute(r#"UPDATE "Medium" SET "thumbName"='missing/second.jpg' WHERE id=994098"#)
        .await
        .unwrap();
    assert_ne!(latest().await.revision, photo.revision);
}
