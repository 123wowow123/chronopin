//! Check real rendered pages on the disposable local pages.rs fixture. This
//! opt-in test uses only generated fixture credentials. No external requests
//! or mutating browser requests are permitted by the Chrome harness.
use super::*;

#[path = "routes.rs"]
mod routes;

#[tokio::test]
#[ignore = "requires a loopback server seeded with the pages.rs fixture"]
async fn responsive_pages() -> Result<()> {
    let fixture = fixture::layout().await?;
    let port = fixture.port;
    let password = env::var("CHRONOPIN_FIXTURE_PASSWORD")?;
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let mut c = Chrome::launch(port)?;
    for tab in [
        "profile",
        "profile/password",
        "profile/notifications",
        "profile/blocked",
        "profile/preferences",
        "profile/ads",
        "profile/following",
        "profile/search-alerts",
        "fr/profile/ads",
    ] {
        let res = client
            .get(format!("{}{tab}/?plan=monthly", c.base))
            .send()
            .await?;
        assert_eq!(res.status(), 308, "{tab}");
        assert_eq!(res.headers()["location"], format!("/{tab}?plan=monthly"));
    }
    for (path, target) in [
        ("profile/removed?plan=monthly", "/profile"),
        ("profile/ads/expired/", "/profile"),
        ("fr/profile/unknown", "/fr/profile"),
        ("profile", "/login?redirect=%2Fprofile"),
        ("profile/password", "/login?redirect=%2Fprofile%2Fpassword"),
        (
            "profile/ads?plan=monthly",
            "/login?redirect=%2Fprofile%2Fads%3Fplan%3Dmonthly",
        ),
    ] {
        let res = client.get(format!("{}{path}", c.base)).send().await?;
        assert_eq!(res.status(), 307, "{path}");
        assert_eq!(res.headers()["location"], target, "{path}");
    }
    let mut sessions = vec![String::new()];
    for role in ["reader", "admin"] {
        let data = client
            .post(format!("{}auth/local", c.base))
            .json(&json!({"email":format!("{role}pages@example.invalid"),"password":password}))
            .send()
            .await?
            .error_for_status()?
            .json::<Value>()
            .await?;
        sessions.push(
            data["token"]
                .as_str()
                .ok_or("Fixture login failed")?
                .to_owned(),
        );
    }
    c.call("Emulation.setEmulatedMedia",json!({"features":[{"name":"prefers-color-scheme","value":"light"},{"name":"prefers-reduced-motion","value":"reduce"}]}))?;
    let mut overview = super::visual::Overview::default();
    let mut previous = 0;
    let mut errors = vec![];
    let mut count = 0;
    let mut cases = 0;
    let mut pages: Vec<_> = include_str!("../legacy-paths.txt")
        .lines()
        .filter(|f| f.ends_with("/page.tsx"))
        .map(|file| {
            let path = routes::path_for(file);
            let role = if path.starts_with("/admin/") || path.starts_with("/update/") {
                2
            } else if file.contains("(account)")
                && !matches!(path.as_str(), "/login" | "/signup" | "/verify-email")
            {
                1
            } else {
                0
            };
            (path, role)
        })
        .collect();
    assert_eq!(pages.len(), 80, "The legacy route inventory changed");
    // Widget and error responses have standalone documents. The two newer
    // authenticated pages don't have a page.tsx entry in the legacy inventory.
    pages.extend([
        ("/admin/restaurants".into(), 2),
        ("/profile/search-alerts".into(), 1),
        ("/embed/pin/994001".into(), 0),
        ("/embed/pin/994001?view=thread".into(), 0),
        ("/pin-not-found".into(), 0),
        ("/pin-not-found?lang=ar&page".into(), 0),
    ]);
    let expected = pages.len();
    let workspace = |path: &str| path.starts_with("/profile") || path.starts_with("/admin/");
    let expected_cases =
        expected * 2 + pages.iter().filter(|(path, _)| workspace(path)).count() * 2;
    for (path, role) in pages {
        let widget = path.starts_with("/embed/pin/");
        let missing = path.starts_with("/pin-not-found");
        if role != previous {
            c.call("Network.clearBrowserCookies", json!({}))?;
            if role > 0 {
                c.call("Network.setCookie",json!({"url":c.base,"name":"token","value":sessions[role],"httpOnly":true,"path":"/","sameSite":"Lax"}))?;
            }
            previous = role;
        }
        let url = format!("{}{}", c.base, &path[1..]);
        c.status = None;
        c.errors.clear();
        c.call("Page.navigate", json!({"url":url}))?;
        let layout = (|| -> Result<()> {
            c.wait("document.readyState==='complete' && !!document.body")?;
            if c.status != Some(if missing { 404 } else { 200 }) {
                return Err(format!("Page returned {:?}", c.status).into());
            }
            if role > 0 && c.eval("location.pathname.endsWith('/login')")? == true {
                return Err("Fixture redirected to sign in".into());
            }
            if matches!(
                path.as_str(),
                "/" | "/advertise"
                    | "/premium"
                    | "/heavy-use"
                    | "/companies"
                    | "/people"
                    | "/tags"
                    | "/restaurants"
                    | "/restaurants/seattle"
                    | "/travel"
                    | "/music"
                    | "/activities"
                    | "/products"
                    | "/cars"
                    | "/forecasts"
                    | "/map"
                    | "/construction"
                    | "/dams"
                    | "/predictions"
                    | "/trades"
                    | "/about"
                    | "/contact"
                    | "/privacy"
                    | "/terms"
                    | "/search-guide"
                    | "/embed"
                    | "/company/page-works"
                    | "/company/page-works/example"
            ) {
                let valid=c.eval(r#"(()=>{
                    const content=k=>document.querySelector('head meta[property="'+k+'"],head meta[name="'+k+'"]')?.content;
                    const canonical=document.querySelector('link[rel=canonical]')?.href;
                    const graph=[...document.querySelectorAll('script[type="application/ld+json"]')].map(s=>JSON.parse(s.textContent));
                    return canonical===location.origin+location.pathname && content('og:url')===canonical &&
                        document.querySelectorAll('link[rel=canonical]').length===1 && !!content('description') &&
                        content('og:description')===content('description') && content('og:image')?.startsWith(location.origin+'/og/') &&
                        graph.some(n=>n.url===canonical && n.description===content('description'));
                })()"#)?;
                if valid != true {
                    return Err(format!("Invalid public metadata at {path}").into());
                }
            }
            let component = match path.as_str() {
                "/admin/restaurants" => "#catalog select[name=kind]",
                "/profile/search-alerts" => "form[data-request=alert] input[name=query]",
                "/embed/pin/994001" => "body > a[target=_blank]",
                "/embed/pin/994001?view=thread" => "body > time",
                _ if missing => "main.prose a",
                "/products" | "/music" => ".catalog .catalog-wordmark",
                "/cars" | "/travel" => ".catalog #selections",
                "/construction" => ".projects.builds",
                "/dams" => ".projects.dams",
                "/predictions" => ".prediction-report .forecast-intro",
                "/election/2026" => ".chambers .seat-bar",
                "/trades" | "/trades/outlook" => ".trade-page .trade-heading",
                "/activities" | "/activities/new-york" => ".catalog.activities .catalog-hero",
                value if value.starts_with("/restaurants") => ".catalog.dining .dining-tabs",
                "/people" => ".people-page .people-controls",
                "/forecasts" => ".forecast-desk .desk-stats",
                "/forecasts/pages" => ".forecast-desk .desk-detail",
                "/companies" | "/tags" => ".directory [data-directory-results]",
                "/profile"
                | "/profile/ads"
                | "/profile/following"
                | "/profile/blocked"
                | "/profile/preferences"
                | "/profile/notifications"
                | "/profile/password" => ".profile-tabs",
                "/login" => ".auth-entry",
                _ => "main",
            };
            if widget {
                assert_eq!(
                    c.eval("!!document.querySelector('body > strong[data-countdown]')")?,
                    !path.contains("view=thread"),
                    "{path}"
                );
                assert_eq!(c.eval("!!document.querySelector('footer a[href=\"/\"]') && [...document.links].every(a=>a.relList.contains('noopener'))")?, true, "{path}");
            }
            if missing {
                let rtl = path.contains("lang=ar");
                assert_eq!(c.eval("document.documentElement.dir==='rtl'")?, rtl);
                assert_eq!(
                    c.eval("document.querySelector('main a').pathname")?,
                    if rtl { "/ar/" } else { "/" }
                );
            }
            if matches!(path.as_str(), "/login" | "/signup") {
                c.resize(320, 568)?;
                // A wrapped inline link can have a bounding box whose center misses the link.
                let tappable = c.eval(
                    r#"(async () => {
                    await document.fonts.ready;
                    const link = document.querySelector('.auth-switch a');
                    if (!link) return false;
                    link.scrollIntoView({block:'center', behavior:'instant'});
                    const {x,y,width,height} = link.getBoundingClientRect();
                    return width >= 24 && height >= 24 &&
                        link.contains(document.elementFromPoint(x + width / 2, y + height / 2));
                })()"#,
                )?;
                if tappable != true {
                    errors.push(format!(
                        "{path} 320px account switch link is too small or misses center taps"
                    ));
                }
            }
            let widths: &[i32] = if workspace(&path) {
                &[1440, 820, 390, 320]
            } else {
                &[1440, 390]
            };
            for &width in widths {
                c.resize(width, 844)?;
                if c.eval(&format!(
                    "!!document.querySelector('{component}')?.getClientRects().length"
                ))? != true
                {
                    errors.push(format!("{path} {width}px missing {component}"));
                }
                let v=c.eval(r#"(async()=>{
                  await document.fonts.ready;
                  for(let i=0;i<3;i++)await new Promise(requestAnimationFrame);
                  const bar=document.querySelector('[data-navbar]'),main=document.querySelector('main')||document.body;
                  const exceeds=document.documentElement.scrollWidth>innerWidth+1;
                  const label=e=>e?.nodeName+'.'+e?.className;
                  return {w:innerWidth,bar:bar?.getBoundingClientRect().height,
                    main:!!main?.children.length,overflow:exceeds,
                    title:document.title.length>0,
                    offenders:exceeds?[...document.querySelectorAll('main *')].filter(e=>e.getBoundingClientRect().right>innerWidth+1).slice(0,4).map(label):[]};
                })()"#)?;
                if path.starts_with("/admin/") {
                    let tabs = c.eval(r#"(() => {
                      const nav = document.querySelector('.admin-nav');
                      const button = nav.querySelector('[aria-controls=admin-sections]');
                      const compact = innerWidth<1024;
                      if (compact) {
                        if (!button.getClientRects().length || button.ariaExpanded!=='false') return false;
                        button.click();
                      }
                      const active = nav?.querySelectorAll('a[aria-current="page"]');
                      const links=nav.querySelectorAll('a[href*="/admin/"]');
                      const usable=links.length===17 && active?.length===1 &&
                        active[0].pathname===location.pathname && [...links].every(link=>{
                          const r=link.getBoundingClientRect();
                          return r.left>=0 && r.right<=innerWidth && r.height>=(compact?44:32);
                        });
                      if(compact)button.click();
                      return usable;
                    })()"#)?;
                    if tabs != true {
                        errors.push(format!("{path} {width}px admin navigation"));
                    }
                    if path == "/admin/settings" {
                        c.wait("document.querySelectorAll('.site-settings [data-setting] fieldset:enabled').length===11")?;
                        assert_eq!(c.eval("document.querySelectorAll('.site-settings [data-setting=multilingual] [role=switch]').length")?,15);
                    }
                }
                if path.starts_with("/profile") {
                    let usable = c.eval(r#"(()=>{
                      const links=[...document.querySelectorAll('.profile-sections a')];
                      const back=document.querySelector('.profile-tabs [data-open-menu]').getBoundingClientRect();
                      if(innerWidth<1024 && Math.abs(links[0].getBoundingClientRect().top-back.top)>4)return false;
                      return links.length===6 && links.filter(a=>a.ariaCurrent==='page').length===1 &&
                        links.every(a=>{ const r=a.getBoundingClientRect();
                          const track=a.parentElement.getBoundingClientRect();
                          return (!a.ariaCurrent || (r.left>=track.left-1 && r.right<=track.right+1)) &&
                            r.height>=44 && r.height<=50 && a.scrollWidth<=a.clientWidth+1; });
                    })()"#)?;
                    if usable != true {
                        errors.push(format!("{path} {width}px profile navigation"));
                    }
                    if path == "/profile/ads" {
                        c.wait("!!document.querySelector('#creative:not([hidden])') && document.querySelector('#preview-row img').naturalWidth>0")?;
                        if width < 1024 {
                            c.eval(
                                "document.querySelector('[aria-controls=preview-guide]').click()",
                            )?;
                            c.wait("!document.querySelector('#preview-row').offsetHeight && !!document.querySelector('#preview-guide').offsetHeight")?;
                            c.eval(
                                "document.querySelector('[aria-controls=preview-row]').click()",
                            )?;
                            c.wait("!!document.querySelector('#preview-row').offsetHeight && !document.querySelector('#preview-guide').offsetHeight")?;
                        }
                    }
                    if path == "/profile/password" {
                        c.eval(
                            r#"(()=>{
                           const f=document.querySelector('[data-settings=password]');
                           f.elements.newPassword.value='Example 1234!';
                           f.elements.confirm.value='different';
                           f.elements.confirm.dispatchEvent(new Event('input',{bubbles:true}));
                        })()"#,
                        )?;
                        c.wait("!!document.querySelector('[data-strength=Strong]:not([hidden])') && !document.querySelector('[name=confirm]').validity.valid")?;
                        c.eval("document.querySelector('[data-settings=password]').reset()")?;
                        c.wait("document.querySelector('[data-strength]').hidden && !document.querySelector('[name=confirm]').validity.customError")?;
                    }
                    if path == "/profile/preferences" {
                        c.wait("document.querySelector('select[name=defaultFilterSpanPreference]').options.length>=10 && document.querySelectorAll('.clear-place').length===2 && !document.querySelector('[name=weeklyDigest]') && !document.querySelector('[data-settings=location] button:not([type=button])').disabled")?;
                    }
                    if path == "/profile/ads" {
                        c.eval("document.querySelector('[name=package][value=monthly]').click();document.querySelector('#sample-report').click()")?;
                        c.wait("document.querySelector('#sample-dialog').open && document.querySelector('[data-report]').textContent.includes('15,000') && document.querySelectorAll('#sample-dialog .ad-chart button').length===14 && document.querySelector('#ad-pay').textContent.includes('$20/month')")?;
                        super::chat::screenshot(&mut c, &format!("report-{width}"))?;
                        c.eval("document.querySelector('#sample-dialog header button').click();document.querySelector('[name=package][value=custom]').click()")?;
                        c.wait("!document.querySelector('#creative [name=impressions]').disabled && document.querySelector('#ad-pay').textContent.includes('$17.50')")?;
                        c.eval(
                            r#"document.querySelector('[name=package][value="1000"]').click()"#,
                        )?;
                    }
                    if path == "/profile/ads" {
                        c.eval("document.querySelector('#ad-pay').scrollIntoView({block:'center',behavior:'instant'})")?;
                        super::chat::screenshot(&mut c, &format!("packages-{width}"))?;
                        c.eval("window.scrollTo({top:0,behavior:'instant'})")?;
                    }
                    if path == "/profile/notifications" {
                        if env::var_os("CHRONOPIN_BROWSER_DB_PORT").is_some() {
                            c.wait(r#"['pins/994001/favorite','pins/994029/thread-watch','people/994001/trade-watch'].every(path=>document.querySelector('.watch-settings form[action="/api/'+path+'"]')) && !document.querySelector('.watch-settings form[action="/api/pins/994029/favorite"]')"#)?;
                        }
                        c.wait("!!document.querySelector('.watch-settings') && !!document.querySelector('[data-alert-settings] [name=weeklyDigest]') && !!document.querySelector('[name=remindBeforeStart]') && !document.querySelector('[data-settings=preferences]')")?;
                    }
                }
                if workspace(&path) {
                    super::chat::screenshot(
                        &mut c,
                        &format!("{}-{width}", path.replace('/', "-")),
                    )?;
                }
                if path == "/create" {
                    assert_eq!(c.eval("!!document.querySelector('[data-quick-pin]') && !document.querySelector('[data-manual]')")?,true);
                }
                if path == "/listings" {
                    assert_eq!(c.eval("!!document.querySelector('.my-listings header a[href*=listing]') && !document.querySelector('.my-listings details .listing-picker')")?,true);
                }
                cases += 1;
                if v["w"] != width
                    || if widget || missing {
                        !v["bar"].is_null()
                    } else {
                        v["bar"] != 52
                    }
                    || v["main"] != true
                    || v["title"] != true
                    || v["overflow"] != false
                {
                    errors.push(format!("{path} {v}"));
                }
                if matches!(width, 1440 | 390) {
                    overview.page(&mut c, &path, width)?;
                }
                if path == "/admin/views"
                    && c.eval("!!document.querySelector('[data-traffic-map]')")? == true
                {
                    c.wait("!!document.querySelector('[data-traffic-map].leaflet-container')")?;
                    c.eval("document.querySelector('[data-locate-place]').click()")?;
                    c.wait("!!document.querySelector('[data-traffic-map] .leaflet-tooltip')")?;
                    c.eval("document.querySelector('[data-map-overview]').click()")?;
                    c.wait("!document.querySelector('[data-traffic-map] .leaflet-tooltip')")?;
                }
                if path == "/products"
                    && c.eval("document.querySelectorAll('[data-shelf-link]').length > 1")? == true
                {
                    let switched = c.eval(r#"(() => {
                      const tabs = document.querySelectorAll('[data-shelf-link]');
                      const key = tabs[1].dataset.shelfLink;
                      tabs[1].click();
                      const visible = document.querySelectorAll('.product-browser > [data-shelf]:not([hidden])');
                      return visible.length === 1 && visible[0].dataset.shelf === key &&
                        visible[0].getBoundingClientRect().height > 0 &&
                        tabs[1].ariaCurrent === 'location' &&
                        new URLSearchParams(location.search).get('shelf') === key;
                    })()"#)?;
                    assert_eq!(switched, true, "Shelf selection at {width}px");
                    c.eval("history.back()")?;
                    c.wait(r#"!location.search.includes('shelf=') &&
                      document.querySelector('[data-shelf-link]').ariaCurrent === 'location' &&
                      document.querySelectorAll('.product-browser > [data-shelf]:not([hidden])').length === 1"#)?;
                    println!("Product shelf selection and Back passed at {width}px");
                }
            }
            if path == "/companies" {
                c.eval(
                    r#"(() => {
                    const search = document.querySelector('.directory input');
                    search.value = 'Page Works';
                    search.dispatchEvent(new Event('input'));
                })()"#,
                )?;
                c.wait(r#"new URLSearchParams(location.search).get('q') === 'Page Works' &&
                    document.querySelector('[data-directory-results] a[href="/company/page-works"]') !== null"#)?;
            }
            if path == "/create" {
                // No public request or real pin is needed to exercise import failure and retry.
                c.eval(r#"(()=>{
                    const original=window.fetch;
                    const quick=document.querySelector('[data-quick-pin]');
                    let attempts=0;
                    window.fetch=(url,...args)=>url!=='/api/scrape'?original(url,...args):
                        Promise.resolve(++attempts===1?new Response('',{status:502}):Response.json({title:'A draft',description:'Read this'}));
                    quick.querySelector('#quick-url').value='https://example.invalid/story';
                    quick.querySelector('#quick-note').value='Keep my note';
                    quick.requestSubmit();
                })()"#)?;
                c.wait("document.querySelector('[data-quick-pin] [role=status]').textContent.includes('Unable')")?;
                assert_eq!(c.eval("document.querySelector('.pin-review').hidden && document.querySelector('#quick-note').value==='Keep my note'")?,true);
                c.eval("document.querySelector('[data-quick-pin]').requestSubmit()")?;
                c.wait("!document.querySelector('.pin-review').hidden && document.querySelector('.pin-review [name=title]').value==='A draft'")?;
            }
            if !c.errors.is_empty() {
                errors.push(format!("{path} {:?}", c.errors));
            }
            Ok(())
        })();
        if let Err(e) = layout {
            errors.push(format!("{path}: {e}"))
        }
        count += 1;
        println!("layout {count}/{expected} {path}");
    }
    println!("Checked {count} routes in {cases} viewports");
    if errors.is_empty() {
        overview.verify()?;
    }
    assert!(errors.is_empty(), "{}", errors.join("\n"));
    assert_eq!((count, cases), (expected, expected_cases));
    Ok(())
}

#[tokio::test]
#[ignore = "requires the disposable browser fixture"]
async fn shared_listing_preview() -> Result<()> {
    let fixture = fixture::media().await?;
    let base = format!("http://127.0.0.1:{}", fixture.port);
    let client = reqwest::Client::builder().no_proxy().build()?;
    let mut buf = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(32, 32, image::Rgb([224u8, 32, 32]))
        .write_to(&mut buf, image::ImageFormat::Jpeg)?;
    client
        .put(format!(
            "http://127.0.0.1:{}/thumb/listing/fixture.jpg",
            fixture.blob
        ))
        .header("authorization", "fixture")
        .header("content-type", "image/jpeg")
        .body(buf.into_inner())
        .send()
        .await?
        .error_for_status()?;
    let direct = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    for (pin, listing, redirect) in [
        (994001, 994501, true),
        (994001, 994502, false),
        (994001, 994503, false),
        (994029, 994501, false),
    ] {
        let response = direct
            .get(format!("{base}/pin/{pin}?listing={listing}"))
            .send()
            .await?;
        let location = response
            .headers()
            .get("location")
            .and_then(|s| s.to_str().ok())
            .unwrap_or("");
        assert_eq!(
            location == "/map?show=market&listing=994501",
            redirect,
            "{pin} {listing} {location}"
        );
    }
    for n in [994501, 994502, 994503] {
        let html = client
            .get(format!("{base}/map?show=market&listing={n}"))
            .send()
            .await?
            .error_for_status()?
            .text()
            .await?;
        let response = client.get(format!("{base}/og/listing/{n}")).send().await?;
        if n == 994501 {
            for marker in [
                r#"og:title" content="Camera &amp; lens""#,
                r#"og:description" content="Camera kit""#,
                "/og/listing/994501?",
                "/map?show=market&amp;listing=994501",
            ] {
                assert!(
                    html.contains(marker),
                    "{marker} {}",
                    html.split("</head>").next().unwrap_or_default()
                );
            }
            let photo =
                image::load_from_memory(&response.error_for_status()?.bytes().await?)?.to_rgb8();
            assert_eq!(photo.dimensions(), (1200, 630));
            assert!(photo.get_pixel(600, 315)[0] > 210);
        } else {
            assert!(!html.contains("/og/listing/"));
            assert_eq!(response.status(), 404);
        }
    }
    Ok(())
}
