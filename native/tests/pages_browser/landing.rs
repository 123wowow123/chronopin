use super::*;

#[tokio::test]
#[ignore = "requires the isolated browser fixture"]
async fn guides_and_landing_report() -> Result<()> {
    let fixture = fixture::layout().await?;
    let base = format!("http://127.0.0.1:{}", fixture.port);
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    for path in [
        "/travel",
        "/fr/activities",
        "/music",
        "/products",
        "/cars",
        "/restaurants",
        "/restaurants/seattle",
        "/company/tesla",
        "/notifications/trades",
        "/admin/landing",
        "/pin/994001/first-page",
    ] {
        let res = client
            .get(format!("{base}{path}/?view=trucks"))
            .send()
            .await?;
        assert_eq!(res.status(), 308, "{path}");
        assert_eq!(res.headers()["location"], format!("{path}?view=trucks"));
    }
    for (bad, target) in [
        ("/fr/restaurants/gone", "/fr/restaurants?browse=1"),
        ("/activities/gone", "/activities"),
        ("/tag", "/tags"),
        ("/company", "/companies"),
    ] {
        let res = client.get(format!("{base}{bad}")).send().await?;
        assert_eq!(res.status(), 307, "{bad}");
        assert_eq!(res.headers()["location"], target);
    }
    let mut chrome = Chrome::launch(fixture.port)?;
    for (path, key) in [
        ("/restaurants/san-diego/", "dining-cities"),
        ("/activities/new-york/", "activity-cities"),
    ] {
        chrome.call("Page.navigate", json!({"url":format!("{base}{path}")}))?;
        for width in [1440, 390, 820, 320] {
            chrome.resize(width, 844)?;
            chrome.wait(&format!(r#"(()=>{{
              const a=document.querySelector('.{key} a[aria-current]');
              if(!a||!document.fonts.check('14px sans-serif'))return false;
              const link=a.getBoundingClientRect(),bar=a.parentElement.getBoundingClientRect();
              return link.width>0 && link.left>=bar.left-1 && link.right<=bar.right+1 && document.documentElement.scrollWidth<=innerWidth+1;
            }})()"#))?;
        }
    }
    if env::var_os("CHRONOPIN_BROWSER_DB_PORT").is_none() {
        return Ok(());
    }
    let auth=client.post(format!("{base}/auth/local")).json(&json!({"email":"adminpages@example.invalid","password":env::var("CHRONOPIN_FIXTURE_PASSWORD")?})).send().await?.error_for_status()?.json::<Value>().await?;
    let admin = auth["token"].as_str().ok_or("Expected admin token")?;
    let path = format!("{base}/restaurants/seattle");
    let ua = "Mozilla/5.0 Test Browser";
    for role in ["admin", "guest", "guest"] {
        let req = client.get(&path).header("user-agent", ua).header(
            "referer",
            format!("https://{role}.example.invalid/search?test=private"),
        );
        let req = if role == "admin" {
            req.bearer_auth(admin)
        } else {
            req
        };
        assert_eq!(req.send().await?.status(), 200);
    }
    let dest = client.get(format!("{base}/pin/994001")).send().await?;
    let pin = dest.headers()["location"].to_str()?;
    for _ in 0..2 {
        assert_eq!(
            client
                .get(format!("{base}{pin}"))
                .header("user-agent", ua)
                .header("referer", &path)
                .send()
                .await?
                .status(),
            200
        );
    }
    for _ in 0..30 {
        let report = client
            .get(format!("{base}/admin/landing"))
            .bearer_auth(admin)
            .send()
            .await?
            .error_for_status()?
            .text()
            .await?;
        if report.contains("guest.example.invalid</td><td>1</td>")
            && report.contains("Restaurants opened")
            && report.contains("href=\"/pin/994001\"")
        {
            assert!(!report.contains("admin.example.invalid"));
            assert!(!report.contains("test=private"));
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Err("Expected a deduplicated guide visit and restaurant click".into())
}
