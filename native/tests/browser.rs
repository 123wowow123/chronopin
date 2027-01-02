// Run only against disposable localhost servers. Chrome uses a temporary
// profile and a private pipe. Never connect to an existing browser session.
#![cfg(unix)]
#[path = "pages_browser/ad_switch.rs"]
mod ad_switch;
#[path = "pages_browser/card_toggles.rs"]
mod card_toggles;
#[path = "pages_browser/chat.rs"]
mod chat;
#[path = "pages_browser/chat_delivery.rs"]
mod chat_delivery;
#[path = "pages_browser/fixture.rs"]
mod fixture;
#[path = "pages_browser/landing.rs"]
mod landing;
#[path = "pages_browser/layout.rs"]
mod layout;
#[path = "pages_browser/media_controls.rs"]
mod media_controls;
#[path = "pages_browser/menus.rs"]
mod menus;
#[path = "pages_browser/panel_states.rs"]
mod panel_states;
#[path = "pages_browser/person_premium.rs"]
mod person_premium;
#[path = "pages_browser/photo_tags.rs"]
mod photo_tags;
#[path = "pages_browser/plans.rs"]
mod plans;
#[path = "pages_browser/range.rs"]
mod range;
#[path = "pages_browser/related.rs"]
mod related;
#[path = "pages_browser/settings.rs"]
mod settings;
#[path = "pages_browser/visual.rs"]
mod visual;
#[path = "pages_browser/volume.rs"]
mod volume;

use serde_json::{Value, json};
use std::{
    env, fs,
    io::{BufRead, BufReader, Write},
    os::{fd::OwnedFd, unix::net::UnixStream},
    path::PathBuf,
    process::{Child, Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

// Chrome may include binary multipart bytes as unpaired UTF-16 surrogates
// in postData. Only the request URL and method are needed to enforce the
// loopback allowlist. Ignore that body without weakening response parsing.
fn browser_message(bytes: &[u8]) -> serde_json::Result<Value> {
    #[derive(serde::Deserialize)]
    struct RequestEvent {
        method: String,
        params: RequestParams,
    }
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct RequestParams {
        request_id: String,
        resource_type: Option<String>,
        request: RequestLine,
    }
    #[derive(serde::Deserialize)]
    struct RequestLine {
        method: String,
        url: String,
    }
    serde_json::from_slice(bytes).or_else(|error| {
        let Ok(event) = serde_json::from_slice::<RequestEvent>(bytes) else {return Err(error)};
        if !matches!(event.method.as_str(),"Fetch.requestPaused"|"Network.requestWillBeSent"){
            return Err(error);
        }
        let p=event.params;
        Ok(json!({"method":event.method,"params":{"requestId":p.request_id,"resourceType":p.resource_type,
            "request":{"url":p.request.url,"method":p.request.method}}}))
    })
}

#[test]
fn browser_upload_events_keep_the_request_guard() {
    let event = browser_message(br#"{"method":"Fetch.requestPaused","params":{"requestId":"id","resourceType":"Fetch","request":{"url":"http://127.0.0.1:1111/api/messages/media","method":"POST","postData":"\ud856"}}}"#).unwrap();
    assert_eq!(event["params"]["request"]["method"], "POST");
    assert_eq!(
        event["params"]["request"]["url"],
        "http://127.0.0.1:1111/api/messages/media"
    );
    assert!(browser_message(br#"{"id":1,"result":{"value":"\ud856"}}"#).is_err());
}

struct Chrome {
    child: Child,
    io: BufReader<UnixStream>,
    dir: PathBuf,
    id: u64,
    session: Option<String>,
    base: String,
    // Opt-in disposable fixture only. Ordinary pages cannot write or load media.
    media_port: Option<u16>,
    errors: Vec<Value>,
    status: Option<u64>,
}
impl Drop for Chrome {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.dir);
    }
}
impl Chrome {
    fn launch(port: u16) -> Result<Self> {
        let path = env::var_os("CHROME").unwrap_or_else(|| {
            if cfg!(target_os = "macos") {
                "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
            } else {
                "chromium"
            }
            .into()
        });
        let (parent, child) = UnixStream::pair()?;
        parent.set_read_timeout(Some(Duration::from_secs(20)))?;
        parent.set_write_timeout(Some(Duration::from_secs(10)))?;
        let dir = env::temp_dir().join(format!(
            "chronopin-browser-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        fs::create_dir(&dir)?;
        // Pass Chrome descriptors 3 and 4 using standard shell redirection.
        let child = Command::new("sh")
            .args([
                "-c",
                r#"exec "$@" 3<&0 4>&1 </dev/null >/dev/null"#,
                "chrome",
            ])
            .arg(path)
            .args([
                "--headless",
                // Ephemeral profiles must not request the owner's macOS login keychain.
                #[cfg(target_os = "macos")]
                "--use-mock-keychain",
                "--remote-debugging-pipe",
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-sync",
                "--disable-background-networking",
                "--disable-component-update",
                "--disable-extensions",
                "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1",
            ])
            .arg(format!("--user-data-dir={}", dir.display()))
            .arg("about:blank")
            .stdin(Stdio::from(OwnedFd::from(child.try_clone()?)))
            .stdout(Stdio::from(OwnedFd::from(child)))
            .spawn()?;
        let mut c = Self {
            child,
            dir,
            io: BufReader::new(parent),
            id: 0,
            base: format!("http://127.0.0.1:{port}/"),
            media_port: None,
            errors: vec![],
            session: None,
            status: None,
        };
        let target = c.call("Target.createTarget", json!({"url":"about:blank"}))?;
        let attached = c.call(
            "Target.attachToTarget",
            json!({"targetId":target["targetId"],"flatten":true}),
        )?;
        c.session = Some(
            attached["sessionId"]
                .as_str()
                .ok_or("Missing CDP session")?
                .into(),
        );
        for m in [
            "Runtime.enable",
            "Network.enable",
            "Fetch.enable",
            "Page.enable",
        ] {
            c.call(m, json!({}))?;
        }
        c.call("Emulation.setTimezoneOverride", json!({"timezoneId":"UTC"}))?;
        c.resize(1280, 800)?;
        // Port zero keeps the page on about:blank for fully offline DOM fixtures.
        if port != 0 {
            c.call("Page.navigate", json!({"url":c.base}))?;
        }
        Ok(c)
    }
    fn send(&mut self, method: &str, params: Value) -> Result<u64> {
        self.id += 1;
        let mut req = json!({"id":self.id,"method":method,"params":params});
        if let Some(s) = &self.session {
            req["sessionId"] = json!(s);
        }
        let out = self.io.get_mut();
        serde_json::to_writer(&mut *out, &req)?;
        out.write_all(&[0])?;
        Ok(self.id)
    }
    fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        let id = self.send(method, params)?;
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(30) {
            let mut buf = vec![];
            if self.io.read_until(0, &mut buf)? == 0 {
                return Err("Chrome exited".into());
            }
            buf.pop();
            let mut msg = browser_message(&buf)?;
            if msg["id"] == id {
                if let Some(e) = msg.get("error") {
                    return Err(format!("{method}: {e}").into());
                }
                return Ok(msg["result"].take());
            }
            let p = &msg["params"];
            match msg["method"].as_str() {
                Some("Fetch.requestPaused") => {
                    let r = &p["request"];
                    let url = r["url"].as_str().unwrap_or_default();
                    let allowed = url.starts_with(&self.base)
                        && r["method"] == "GET"
                        && (!matches!(p["resourceType"].as_str(), Some("Image" | "Media"))
                            || url.strip_prefix(&self.base) == Some("ads/example-bagels.png"))
                        || self.fixture_media(url, r["method"].as_str().unwrap_or_default());
                    if allowed {
                        self.send("Fetch.continueRequest", json!({"requestId":p["requestId"]}))?;
                    } else {
                        self.send(
                            "Fetch.failRequest",
                            json!({"requestId":p["requestId"],"errorReason":"BlockedByClient"}),
                        )?;
                    }
                }
                Some("Runtime.exceptionThrown") => {
                    self.errors.push(p["exceptionDetails"]["text"].clone())
                }
                Some("Network.responseReceived") if p["type"] == "Document" => {
                    self.status = p["response"]["status"].as_f64().map(|s| s as u64)
                }
                _ => {}
            }
        }
        Err(format!("Timeout in {method}").into())
    }
    fn fixture_media(&self, url: &str, method: &str) -> bool {
        let Some(port) = self.media_port else {
            return false;
        };
        if method == "GET" {
            return url.starts_with(&format!("http://127.0.0.1:{port}/thumb/"));
        }
        let Some(path) = url.strip_prefix(&self.base) else {
            return false;
        };
        let mut parts = path.split('?').next().unwrap_or_default().split('/');
        let positive = |s: &str| s.parse::<i32>().is_ok_and(|id| id > 0);
        match (parts.next(), parts.next(), parts.next(), parts.next()) {
            (Some("api"), Some("media"), Some("photo-preview"), None) => method == "POST",
            (Some("api"), Some("messages"), Some("media"), None) => method == "POST",
            (Some("api"), Some("messages"), Some(id), _) => {
                positive(id) && matches!(method, "POST" | "DELETE")
            }
            (Some("api"), Some("pins"), Some(id), Some("photos" | "reviews")) => {
                positive(id) && matches!(method, "POST" | "PUT" | "DELETE")
            }
            _ => false,
        }
    }
    fn eval(&mut self, js: &str) -> Result<Value> {
        let mut result = self.call(
            "Runtime.evaluate",
            json!({"expression":js,"awaitPromise":true,"returnByValue":true}),
        )?;
        if let Some(e) = result.get("exceptionDetails") {
            return Err(format!("Browser evaluation failed: {}", e["text"]).into());
        }
        Ok(result["result"]["value"].take())
    }
    fn wait(&mut self, condition: &str) -> Result<()> {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(10) {
            if self.eval(condition)? == true {
                return Ok(());
            }
            sleep(Duration::from_millis(50));
        }
        Err(format!("Timed out waiting for {condition}").into())
    }
    fn resize(&mut self, width: i32, height: i32) -> Result<()> {
        self.call(
            "Emulation.setDeviceMetricsOverride",
            json!({"width":width,"height":height,"deviceScaleFactor":1,"mobile":false}),
        )?;
        Ok(())
    }
    fn snapshot(&mut self) -> Result<Value> {
        self.eval(r#"({anchors:document.querySelectorAll('[id^="pin-"][data-start]').length,articles:document.querySelectorAll('[data-day] article').length,nodes:document.getElementsByTagName('*').length,end:[...document.querySelectorAll('[data-day]')].at(-1)?.dataset.day})"#)
    }
}
// The image fixture includes a dense date separate from the ordinary
// benchmark. Keep that requirement out of comparisons against other servers.
fn same_day_prepend(c: &mut Chrome, width: i32, height: i32) -> Result<()> {
    c.resize(width, height)?;
    // Hold the first earlier page while the reader scrolls. This still uses
    // the real endpoint, HTML, intersection observers and pagination code.
    let gate = c.call(
        "Page.addScriptToEvaluateOnNewDocument",
        json!({"source":r#"
        const realFetch = window.fetch.bind(window);
        window.fetch = async (...args) => {
          const url = new URL(args[0],location.href);
          const response = await realFetch(...args);
          if (url.pathname === '/timeline-fragment' &&
              url.searchParams.get('from_date_time')?.startsWith('-') &&
              !window.releaseEarlier) {
            await new Promise(resolve => { window.releaseEarlier = resolve; });
          }
          return response;
        };
    "#}),
    )?;
    c.call(
        "Page.navigate",
        json!({"url":format!("{}?from_date_time=2040-06-01T12:00:00Z",c.base)}),
    )?;
    c.wait("typeof window.releaseEarlier === 'function' && !!document.querySelector('#day-2040-06-01 article')")?;
    c.call(
        "Page.removeScriptToEvaluateOnNewDocument",
        json!({"identifier":gate["identifier"]}),
    )?;
    let before = c.eval(
        r#"(async()=>{
        await document.fonts.ready;
        const day=document.querySelector('#day-2040-06-01');
        const slots=[...day.querySelectorAll('[data-start]')];
        // Keep a tail of the previous card visible in an adjacent track.
        // Font metrics alone don't reliably produce this case on every OS.
        if(innerWidth===1600) {
          slots[1].querySelector('article').style.minHeight =
            (slots[0].getBoundingClientRect().height + 120) + 'px';
          for (let i=0;i<3;i++) await new Promise(requestAnimationFrame);
        }
        const first=slots[0].getBoundingClientRect();
        const nextRow=slots.find(s=>s.getBoundingClientRect().top>first.top+1);
        // Leave the second row partially visible below the sticky toolbar.
        scrollBy(0,nextRow.getBoundingClientRect().top-40);
        await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
        const snapshot={id:nextRow.id,top:nextRow.getBoundingClientRect().top,
          count:slots.length,first:slots[0].id,width:innerWidth,scroll:scrollY};
        window.releaseEarlier();
        window.releaseEarlier = true;
        return snapshot;
    })()"#,
    )?;
    assert_eq!(before["width"], width);
    assert!(before["scroll"].as_f64().unwrap() > 0.0, "{before}");
    let id = &before["id"];
    let count = before["count"].as_u64().ok_or("Missing dense day")?;
    c.wait(&format!(
        "document.querySelectorAll('#day-2040-06-01 [data-start]').length >= {}",
        count + 25
    ))?;
    let after = c.eval(&format!(r#"(async()=>{{
        for(let i=0;i<5;i++)await new Promise(requestAnimationFrame);
        const slots=[...document.querySelectorAll('#day-2040-06-01 [data-start]')];
        const pin=document.getElementById({id});
        return {{index:slots.findIndex(s=>s.id==={first}),top:pin.getBoundingClientRect().top,
          mounted:!!pin.querySelector('article'),unique:new Set(slots.map(s=>s.id)).size===slots.length}};
    }})()"#, first = before["first"]))?;
    assert_eq!(
        after["index"], 25,
        "Expected one full same-day prepend: {after}"
    );
    assert_eq!(after["mounted"], true);
    assert_eq!(after["unique"], true);
    let drift = (after["top"].as_f64().unwrap() - before["top"].as_f64().unwrap()).abs();
    assert!(
        drift <= 2.0,
        "Same-day prepend jumped {drift}px: {before} -> {after}"
    );
    println!("Same-day prepend at {width}px: pin {id} moved {drift}px");
    Ok(())
}
// Exercise the actual timeline, including its initial jump, the two-row
// daily sample, and the transition to a full-day search.
fn responsive_timeline(c: &mut Chrome) -> Result<()> {
    const DAY: &str = "2040-06-01";
    c.call(
        "Page.navigate",
        json!({"url":format!("{}?around={DAY}", c.base)}),
    )?;
    c.wait("location.search==='?around=2040-06-01' && !!document.querySelector('#timeline.enhanced #day-2040-06-01 .day-content.has-more')")?;
    for (width, columns) in [
        (1440, 2),
        (390, 1),
        (768, 2),
        (1024, 2),
        (1280, 2),
        (1500, 3),
        (2064, 4),
        (2464, 5),
        (2848, 6),
    ] {
        c.resize(width, 844)?;
        let layout=c.eval(r#"(async()=>{
          await document.fonts.ready;
          for(let i=0;i<5;i++)await new Promise(requestAnimationFrame);
          const box = selector => document.querySelector(selector).getBoundingClientRect();
          const day = document.querySelector('#day-2040-06-01');
          const cards = [...day.querySelectorAll('[data-start]:not([hidden])')].map(el=>el.getBoundingClientRect());
          const tracks = new Set(cards.map(r=>Math.round(r.x)));
          const gaps = [...tracks].map(x=>{
            const col=cards.filter(r=>Math.round(r.x)===x).sort((a,b)=>a.top-b.top);
            return col.length===2 && Math.abs(col[1].top-col[0].bottom-10)<1.1;
          });
          return {
            width:innerWidth, columns:tracks.size, count:cards.length, gaps:gaps.every(Boolean),
            day:day.getBoundingClientRect().top, overflow:document.documentElement.scrollWidth>innerWidth,
            header:box('[data-navbar]').height, sidebar:box('.timeline-controls').width,
            rail:box('#day-2040-06-01 .rail').width,
            card:cards[0].width, left:Math.min(...cards.map(r=>r.left)),
            hidden:day.querySelectorAll('[data-start][hidden] article').length
          };
        })()"#)?;
        assert_eq!(layout["width"], width, "{layout}");
        assert_eq!(layout["columns"], columns, "{layout}");
        assert_eq!(layout["count"], columns * 2, "{layout}");
        assert_eq!(layout["gaps"], true, "{layout}");
        assert_eq!(layout["overflow"], false, "{layout}");
        assert_eq!(layout["header"], 52, "{layout}");
        assert!(
            layout["day"]
                .as_f64()
                .is_some_and(|y| (y - 60.).abs() <= 1.),
            "Requested day moved away from the header at {width}px: {layout}"
        );
        assert_eq!(layout["hidden"], 0, "{layout}");
        assert_eq!(
            layout["left"],
            if width >= 1024 { 186 } else { 6 },
            "{layout}"
        );
        if width >= 1024 {
            assert_eq!(layout["rail"], 170, "{layout}");
        }
        assert_eq!(
            layout["sidebar"],
            if width >= 1280 { 256 } else { 0 },
            "{layout}"
        );
        assert!(
            layout["card"].as_f64().is_some_and(|n| n <= 448.),
            "{layout}"
        );
    }
    // Rotate after the initial 3.5 s date lock has expired. A second set
    // of changes comes from cards remounted by the intersection observer.
    sleep(Duration::from_millis(3600));
    c.resize(390, 844)?;
    let after = c.eval(
        r#"(async()=>{
      for(let i=0;i<10;i++)await new Promise(requestAnimationFrame);
      return document.querySelector('#day-2040-06-01').getBoundingClientRect().top;
    })()"#,
    )?;
    assert!(
        after.as_f64().is_some_and(|y| (y - 60.).abs() <= 1.),
        "Date drifted after rotation: {after}"
    );
    c.eval("document.querySelector('#day-2040-06-01 .day-more a').click()")?;
    c.wait("location.pathname==='/search' && !!document.querySelector('#timeline[data-whole] #day-2040-06-01')")?;
    let count =
        c.eval("document.querySelectorAll('#timeline [data-start]:not([hidden])').length")?;
    assert!(
        count.as_u64().is_some_and(|n| n > 12),
        "Only {count} cards on full-day search"
    );
    drag_search_pill(c)?;
    search_scroll(c)?;
    video_poster(c)?;
    Ok(())
}

fn search_scroll(c: &mut Chrome) -> Result<()> {
    // Both searches have exactly 121 seeded results across five responses.
    for (path, selector, key) in [
        (
            "search?q=date%3A2040-06-01",
            "#timeline[data-whole] [data-start]",
            "e.id",
        ),
        (
            "es/search?q=Dense+fixture&sort=relevance",
            "[data-search-results=relevance] > .pin-card",
            "e.dataset.pinId",
        ),
    ] {
        c.call("Page.navigate", json!({"url":format!("{}{path}",c.base)}))?;
        let count = format!("document.querySelectorAll('{selector}').length");
        c.wait(&format!(
            "{count}>=25 && !!document.querySelector('.search-paging a[rel=next]')"
        ))?;
        for n in [50, 75, 100, 121] {
            c.eval("window.scrollTo(0,document.documentElement.scrollHeight)")?;
            c.wait(&format!("{count}>={n}"))?;
        }
        let info=c.eval(&format!(r#"(()=>{{
            const ids=[...document.querySelectorAll('{selector}')].map(e=>{key});
            return [ids.length,new Set(ids).size,!!document.querySelector('.search-paging a[rel=next]'),location.pathname,document.documentElement.scrollWidth<=innerWidth];
        }})()"#))?;
        assert_eq!(
            info,
            json!([
                121,
                121,
                false,
                if path.starts_with("es/") {
                    "/es/search"
                } else {
                    "/search"
                },
                true
            ])
        );
    }
    Ok(())
}

fn video_poster(c: &mut Chrome) -> Result<()> {
    // Test the player without contacting a media provider. The network
    // interceptor rejects the iframe request. The fallback must still work.
    let state = c.eval(r#"(()=>{
      const card=document.querySelector('[data-search-results=relevance] .pin-card');
      const frame=document.createElement('div');
      frame.className='card-media';
      frame.innerHTML='<a class="card-photo" data-video="Vimeo" data-video-id="12345678" aria-label="Play video" href="https://vimeo.com/12345678"></a>';
      card.prepend(frame);
      frame.scrollIntoView();
      const poster=frame.firstElementChild;
      const untouched=!frame.shadowRoot && !frame.querySelector('iframe');
      poster.click();
      const shadow=frame.shadowRoot;
      const player=shadow?.querySelector('iframe');
      const fallback=shadow?.querySelector('a');
      const valid=player?.src.startsWith('https://player.vimeo.com/video/12345678?');
      shadow?.querySelector('button')?.click();
      const closed=!player?.isConnected && document.activeElement===poster;
      frame.remove();
      return [untouched,valid,fallback?.href===poster.href,closed];
    })()"#)?;
    assert_eq!(state, json!([true, true, true, true]));
    Ok(())
}
// Exercise a real press and drag on the token's edit button. Dispatching a
// synthetic drop directly would miss browsers that treated this as a click.
fn drag_search_pill(c: &mut Chrome) -> Result<()> {
    c.resize(1440, 844)?;
    c.call(
        "Page.navigate",
        json!({"url":format!("{}search?q=company%3ASpaceX+tag%3ASpace", c.base)}),
    )?;
    c.wait("document.querySelectorAll('.search-tokens [data-pill]').length === 2 && document.querySelector('#site-search').value === 'company:SpaceX tag:Space'")?;
    let coords = c.eval(r#"(async()=>{
      await document.fonts.ready;
      const [first,second] = [...document.querySelectorAll('.search-tokens [data-pill] button:first-child')].map(el=>el.getBoundingClientRect());
      return [second.left+second.width/2,first.left+2,second.top+second.height/2];
    })()"#)?;
    let start = coords[0].as_f64().ok_or("No drag source")?;
    let end = coords[1].as_f64().ok_or("No drop point")?;
    let y = coords[2].as_f64().ok_or("No search pill")?;
    c.call(
        "Input.dispatchMouseEvent",
        json!({"type":"mousePressed","button":"left","buttons":1,"clickCount":1,"x":start,"y":y}),
    )?;
    for step in 1..=8 {
        let x = start + (end - start) * f64::from(step) / 8.;
        c.call(
            "Input.dispatchMouseEvent",
            json!({"type":"mouseMoved","button":"left","buttons":1,"x":x,"y":y}),
        )?;
    }
    c.call(
        "Input.dispatchMouseEvent",
        json!({"type":"mouseReleased","button":"left","clickCount":1,"x":end,"y":y}),
    )?;
    c.wait("new URLSearchParams(location.search).get('q') === 'tag:Space company:SpaceX' && document.querySelector('.search-tokens [data-pill] small')?.textContent === 'tag' && document.querySelector('#site-search').value === 'tag:Space company:SpaceX'")?;
    Ok(())
}

#[test]
#[ignore = "requires CHRONOPIN_BENCH_PORTS, Chrome and populated local servers"]
fn timeline_browser() -> Result<()> {
    let mut reference = None;
    for port in env::var("CHRONOPIN_BENCH_PORTS")?.split(',') {
        let port = port.parse::<u16>()?;
        let mut c = Chrome::launch(port)?;
        c.wait("!!document.querySelector('[data-day] article')")?;
        assert_eq!(c.status, Some(200));
        sleep(Duration::from_millis(1800));
        let initial = c.snapshot()?;
        // Ranking can fold the first chronological pin behind “Show more”.
        // Exercise restoration with a card that was actually on screen.
        // Initial positioning can still be moving the viewport while the
        // timeline is remounting cards. Read visibility and ID in one sample.
        let started = Instant::now();
        let first = loop {
            let id = c.eval(
                r#"[...document.querySelectorAll('[id^="pin-"][data-start]')].find(slot=>{
                    const r=slot.getBoundingClientRect();
                    return r.width && r.bottom>0 && r.top<innerHeight && slot.querySelector('article');
                })?.id"#,
            )?;
            if id.is_string() {
                break id;
            }
            if started.elapsed() >= Duration::from_secs(10) {
                return Err(
                    format!("No visible timeline card after positioning: {initial}").into(),
                );
            }
            sleep(Duration::from_millis(50));
        };
        for _ in 0..8 {
            let before = c.snapshot()?;
            c.eval("scrollTo(0,document.documentElement.scrollHeight)")?;
            c.wait(&format!(
                "[...document.querySelectorAll('[data-day]')].at(-1)?.dataset.day !== {}",
                before["end"]
            ))?;
            sleep(Duration::from_millis(350));
        }
        sleep(Duration::from_millis(600));
        let mut deep = c.snapshot()?;
        let ids=c.eval(r#"[...document.querySelectorAll('[id^="pin-"][data-start]')].filter(el=>el.getClientRects().length>0).map(el=>el.id)"#)?;
        deep["inLayout"] = json!(ids.as_array().unwrap().len());
        assert_eq!(
            reference.get_or_insert_with(|| ids.clone()),
            &ids,
            "Different card membership or order"
        );
        let frames=c.eval(r#"(async()=>{const next=()=>new Promise(resolve=>requestAnimationFrame(resolve));const times=[];let last=await next();for(let step=0;step<120;step++){scrollBy(0,-120);const now=await next();times.push(now-last);last=now;}times.sort((a,b)=>a-b);return {p95:+times[113].toFixed(1),over33ms:times.filter(t=>t>33.34).length};})()"#)?;
        c.call("HeapProfiler.collectGarbage", json!({}))?;
        let heap = c.call("Runtime.getHeapUsage", json!({}))?["usedSize"]
            .as_f64()
            .unwrap()
            / 1048576.;
        c.eval(&format!(
            "document.getElementById({first}).scrollIntoView({{block:'center'}})"
        ))?;
        c.wait(&format!(
            "!!document.getElementById({first})?.querySelector('article')?.getClientRects().length"
        ))?;
        c.resize(1600, 900)?;
        sleep(Duration::from_millis(500));
        let wide = c.snapshot()?;
        c.resize(390, 844)?;
        sleep(Duration::from_millis(500));
        c.wait("[...document.querySelectorAll('[data-day] article')].some(el=>{const r=el.getBoundingClientRect();return r.width && r.top<innerHeight && r.bottom>0})")?;
        println!(
            "{}",
            json!({"port":port,"initial":initial,"deep":deep,"frames":frames,"heapMiB":(heap*10.).round()/10.,"wide":wide,"errors":c.errors})
        );
        if env::var("CHRONOPIN_DENSE_DAY").as_deref() == Ok("1") {
            same_day_prepend(&mut c, 390, 844)?;
            same_day_prepend(&mut c, 1600, 900)?;
            responsive_timeline(&mut c)?;
        }
        assert!(c.errors.is_empty(), "{:?}", c.errors);
    }
    Ok(())
}
