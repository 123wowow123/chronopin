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
                      return links.length===6 && links.filter(a=>a.ariaCurrent==='page').length===1 &&
                        links.every(a=>{ const r=a.getBoundingClientRect();
                          return r.left>=0 && r.right<=innerWidth && r.height>=40 && r.height<=48 && a.scrollWidth<=a.clientWidth+1; });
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
                    if path == "/profile/notifications" {
                        c.wait("!!document.querySelector('[data-alert-settings]') && !document.querySelector('[data-settings=preferences]')")?;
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
    assert!(errors.is_empty(), "{}", errors.join("\n"));
    assert_eq!((count, cases), (expected, expected_cases));
    Ok(())
}
