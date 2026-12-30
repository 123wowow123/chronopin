//! Drive native range inputs on the disposable layout fixture. The Chrome
//! harness blocks non-loopback traffic and non-GET requests from the page.
use super::*;

const FILTER: &str = ".timeline-controls > summary";
const POSTED: &str = "[data-range=created_within] input[type=range]";
const DISTANCE: &str = "[data-range=within] input[type=range]";
const PAST: &str = "[data-range=past] input[type=range]";
const FUTURE: &str = "[data-range=future] input[type=range]";
const WATCH: &str = ".nav-account-body [data-watched]";

fn visit(c: &mut Chrome, path: &str) -> Result<()> {
    let url = format!("{}{path}", c.base);
    c.status = None;
    c.call("Page.navigate", json!({"url":url}))?;
    c.wait(&format!("location.href==={url:?} && document.readyState==='complete' && !!document.querySelector({POSTED:?})"))?;
    assert_eq!(c.status, Some(200));
    c.eval("document.fonts.ready.then(()=>true)")?;
    Ok(())
}

fn key(c: &mut Chrome, name: &str, code: u8) -> Result<()> {
    for kind in ["keyDown", "keyUp"] {
        let mut event = json!({"type":kind,"key":name,"code":if code==32 {"Space"} else {name},"windowsVirtualKeyCode":code});
        if kind == "keyDown" && matches!(code, 13 | 32) {
            event["text"] = json!(if code == 13 { "\r" } else { " " });
            event["unmodifiedText"] = event["text"].clone();
        }
        c.call("Input.dispatchKeyEvent", event)?;
    }
    Ok(())
}

fn focus(c: &mut Chrome, selector: &str) -> Result<()> {
    c.eval(&format!("document.querySelector({selector:?}).focus()"))?;
    c.wait(&format!("document.activeElement.matches({selector:?})"))
}

// Work from the painted track and thumb geometry, not a synthetic value or
// change event. A covered range is an error even if it could be focused.
fn gesture(c: &mut Chrome, selector: &str, touch: bool, drag: bool) -> Result<()> {
    let r = c.eval(&format!(
        r#"(()=>{{
        const el=document.querySelector({selector:?});
        if (!el) return null;
        el.scrollIntoView({{block:'center',behavior:'instant'}});
        const r=el.getBoundingClientRect(), y=r.y+r.height/2, x=r.x+r.width/2;
        const half=parseFloat(getComputedStyle(el).getPropertyValue('--thumb'))/2||0;
        const start={drag}?r.right-half:x;
        if (!el.contains(document.elementFromPoint(start,y))) return null;
        return [start,y,r.left+half];
    }})()"#
    ))?;
    if !r.is_array() {
        return Err(format!("Covered control: {selector}").into());
    }
    let (x, y, end) = (
        r[0].as_f64().unwrap(),
        r[1].as_f64().unwrap(),
        r[2].as_f64().unwrap(),
    );
    let step = |c: &mut Chrome, kind: usize, x: f64| -> Result<()> {
        if touch {
            let points = if kind == 2 {
                json!([])
            } else {
                json!([{"x":x,"y":y,"id":1}])
            };
            c.call(
                "Input.dispatchTouchEvent",
                json!({"type":(["touchStart","touchMove","touchEnd"][kind]),"touchPoints":points}),
            )?;
        } else {
            c.call(
                "Input.dispatchMouseEvent",
                json!({"type":(["mousePressed","mouseMoved","mouseReleased"][kind]),
                "button":"left","buttons":if kind==2 {0} else {1},"clickCount":1,"x":x,"y":y}),
            )?;
        }
        Ok(())
    };
    step(c, 0, x)?;
    if drag {
        for i in 1..=4 {
            step(c, 1, x + (end - x) * f64::from(i) / 4.)?;
        }
        c.wait(&format!("document.querySelector({selector:?}).value==='0'"))?;
    }
    step(c, 2, if drag { end } else { x })
}

fn applied(c: &mut Chrome, selector: &str, pairs: &[(&str, &str)]) -> Result<()> {
    let query = serde_json::to_string(pairs)?;
    let result=c.wait(&format!(r#"document.readyState==='complete' && {query}.every(([name,value])=>new URLSearchParams(location.search).get(name)===value) &&
            !!document.querySelector('.timeline-controls[open]') && document.activeElement.matches({selector:?})"#));
    if result.is_err() {
        eprintln!("Unexpected range state: {}",c.eval("[location.search,document.readyState,document.activeElement?.outerHTML?.slice(0,180),document.querySelector('.timeline-controls')?.open]")?);
    }
    result
}

fn filters(c: &mut Chrome, mobile: bool) -> Result<()> {
    if mobile {
        gesture(c, "[data-navbar] > .nav-menu-trigger", true, false)?;
        c.wait("document.querySelector('#site-menu').open && !document.querySelector('#site-menu').getAnimations().length")?;
    }
    gesture(c, FILTER, mobile, false)?;
    c.wait("document.querySelector('.timeline-controls').open")
}

#[tokio::test]
#[ignore = "requires Chrome and the loopback pages.rs fixture"]
async fn sliders_and_switches() -> Result<()> {
    let Ok(port) = env::var("CHRONOPIN_LAYOUT_PORT") else {
        return Ok(());
    };
    let mut c = Chrome::launch(port.parse()?)?;
    c.call("Page.bringToFront", json!({}))?;
    c.call(
        "Emulation.setFocusEmulationEnabled",
        json!({"enabled":true}),
    )?;
    c.resize(1440, 844)?;
    c.wait("document.readyState==='complete' && !!document.querySelector('[data-navbar]')")?;
    c.call(
        "Emulation.setTimezoneOverride",
        json!({"timezoneId":"America/New_York"}),
    )?;
    println!("Timeline: drag the posted slider, keyboard and custom radius");
    visit(&mut c, "?near=37.7,-122.4&within=12mi")?;
    filters(&mut c, false)?;
    c.wait(&format!("!!document.querySelector({DISTANCE:?})"))?;
    assert_eq!(c.eval("!!document.querySelector('[data-edit-range]')===document.body.hasAttribute('data-slider-typing')")?,true);
    gesture(&mut c, POSTED, false, true)?;
    applied(
        &mut c,
        POSTED,
        &[("created_within", "12h"), ("within", "12mi")],
    )?;
    focus(&mut c, DISTANCE)?;
    key(&mut c, "ArrowRight", 39)?;
    applied(
        &mut c,
        DISTANCE,
        &[("within", "25mi"), ("near", "37.7,-122.4")],
    )?;
    key(&mut c, "End", 35)?;
    c.wait("!new URLSearchParams(location.search).has('within')")?;
    applied(&mut c, DISTANCE, &[("created_within", "12h")])?;
    assert_eq!(c.eval("!new URLSearchParams(location.search).has('near') && !new URLSearchParams(location.search).has('within')")?,true);
    // Re-enabling distance after All must keep the selected centre.
    key(&mut c, "Home", 36)?;
    applied(&mut c, DISTANCE, &[("near", "37.7,-122.4")])?;
    assert_eq!(
        c.eval("!!new URLSearchParams(location.search).get('within')")?,
        true
    );

    println!("Map: defaults, keyboard, Now, All and marketplace");
    // Keep the actual Leaflet instance in this isolated test tab so we can
    // compare the viewport before and after the browser's GET navigation.
    let probe=c.call("Page.addScriptToEvaluateOnNewDocument",json!({"source": r#"
        document.addEventListener('load', event=>{
            if (event.target.tagName!=='SCRIPT' || !event.target.src || !new URL(event.target.src).pathname.endsWith('/map-tools.js'))return;
            const {create,decorate}=window.cpMaps;
            window.cpMaps.decorate=(...args)=>window.rangeMapReady=decorate(...args);
            window.cpMaps.create=host=>window.rangeMap=create(host);
        },true);
    "#}))?;
    visit(&mut c, "map?posted=1w")?;
    c.wait("!!window.rangeMap && !!document.querySelector('.map-location')")?;
    // A long selection can truncate, but must not split the Filters label.
    assert_eq!(
        c.eval(
            r#"(()=>{
      const summary=document.querySelector('.timeline-controls > summary');
      const label=summary.querySelector('b'),selection=summary.querySelector('[data-active]');
      const before=selection.textContent;
      selection.textContent='Disaster · Last week · Within 25 miles · Next year';
      const fits=label.offsetHeight<=Math.ceil(parseFloat(getComputedStyle(label).lineHeight)) &&
        selection.clientWidth>0 && selection.clientWidth<selection.scrollWidth &&
        summary.scrollWidth<=summary.clientWidth+1;
      selection.textContent=before;
      return fits;
    })()"#
        )?,
        true
    );
    c.eval("window.rangeMap.setView([38.7,-9.1],9,{animate:false}); window.rangeMapReady.then(()=>true)")?;
    filters(&mut c, false)?;
    c.wait("document.querySelector('#map-filter').elements.created_within.value==='1w' && ['past','future'].every(name=>document.querySelector('#map-filter').elements[name].value==='1y')")?;
    focus(&mut c, PAST)?;
    key(&mut c, "ArrowLeft", 37)?;
    applied(
        &mut c,
        PAST,
        &[("past", "2y"), ("future", "1y"), ("created_within", "1w")],
    )?;
    c.wait("!!window.rangeMap && !!document.querySelector('.map-location')")?;
    // Wait for the single-pin detail layer as well as the main markers.
    // If it finishes late its auto-fit must not move the restored camera.
    c.eval("window.rangeMapReady.then(()=>true)")?;
    let position = c.eval("[window.rangeMap.getZoom(),window.rangeMap.distance([38.7,-9.1],window.rangeMap.getCenter())]")?;
    assert_eq!(position[0], 9, "Map zoom changed after slider adjustment");
    assert!(
        position[1].as_f64().is_some_and(|n| n < 500.),
        "Map center shifted by {} m",
        position[1]
    );
    gesture(&mut c, "[data-span-now]", false, false)?;
    applied(&mut c, PAST, &[("past", "0d"), ("future", "1d")])?;
    gesture(&mut c, "[data-span-reset]", false, false)?;
    applied(&mut c, PAST, &[("past", "all"), ("future", "all")])?;
    c.wait("[...document.querySelectorAll('#map-dates input[type=date]')].every(el=>!el.value)")?;
    c.wait("!!document.querySelector('.map-location')")?;
    gesture(&mut c, ".map-layers a[href*='show=market']", false, false)?;
    c.wait("document.readyState==='complete' && !!document.querySelector('.map-location') && !!document.querySelector('.map-layers a[href*=\"show=market\"][aria-current]') && window.rangeMap.getZoom()===9 && window.rangeMap.distance([38.7,-9.1],window.rangeMap.getCenter())<500")?;
    c.call(
        "Page.removeScriptToEvaluateOnNewDocument",
        json!({"identifier":probe["identifier"]}),
    )?;
    filters(&mut c, false)?;
    assert_eq!(c.eval("document.querySelector('[data-event-span]').disabled && !document.querySelector('[data-event-span]').getClientRects().length")?,true);

    // Use two actual fixture markers, independent of the IDs in a particular
    // local snapshot. A minimal pages.rs fixture may have no geotagged rows.
    visit(&mut c, "map?past=all&future=all")?;
    c.wait("!!document.querySelector('.map-location')")?;
    let ids=c.eval("(document.querySelector('#map').dataset.visiblePins||'').split(',').map(Number).filter(n=>n>0)")?;
    if let (Some(a), Some(b)) = (ids[0].as_i64(), ids[1].as_i64()) {
        visit(
            &mut c,
            &format!("map?q=pin%3A{a}%3D10%2C{b}%3D2&past=all&future=all&at={b}"),
        )?;
        c.wait("document.querySelector('.map-steps output')?.value==='2 / 2' && document.querySelectorAll('.map-pin b').length===2")?;
        gesture(&mut c, ".map-steps button:last-child", false, false)?;
        c.wait("document.querySelector('.map-steps output').value==='10 / 2'")?;
        focus(&mut c, ".map-steps button:first-child")?;
        key(&mut c, "Enter", 13)?;
        c.wait("document.querySelector('.map-steps output').value==='2 / 2'")?;
        println!("Numbered map markers and stepper passed");
    }

    println!("Search: touch, custom range and keyboard");
    c.resize(390, 844)?;
    c.call(
        "Emulation.setTouchEmulationEnabled",
        json!({"enabled":true,"maxTouchPoints":1}),
    )?;
    // Enable typing only for this browser to cover both possible admin settings.
    c.call("Page.addScriptToEvaluateOnNewDocument",json!({"source":"new MutationObserver((_,m)=>{if(document.body){document.body.dataset.sliderTyping='';m.disconnect()}}).observe(document,{childList:true,subtree:true})"}))?;
    visit(&mut c, "search?q=pin%3A994001&sort=relevance&past=1w")?;
    filters(&mut c, true)?;
    gesture(&mut c, FUTURE, true, true)?;
    applied(
        &mut c,
        FUTURE,
        &[("past", "1w"), ("future", "0d"), ("q", "pin:994001")],
    )?;
    c.wait("document.querySelector('#site-menu').open && !document.querySelector('#site-menu').getAnimations().length")?;
    gesture(&mut c, "[data-range=future] [data-edit-range]", true, false)?;
    c.wait("document.activeElement.matches('.range-exact input')")?;
    c.call("Input.insertText", json!({"text":"36 hrs"}))?;
    key(&mut c, "Enter", 13)?;
    applied(&mut c, FUTURE, &[("future", "36h")])?;
    key(&mut c, "ArrowRight", 39)?;
    applied(&mut c, FUTURE, &[("future", "1w")])?;

    println!("Member: watched and predicted switches");
    let password = env::var("CHRONOPIN_FIXTURE_PASSWORD")?;
    let data = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()?
        .post(format!("{}auth/local", c.base))
        .json(&json!({"email":"readerpages@example.invalid","password":password}))
        .send()
        .await?
        .error_for_status()?
        .json::<Value>()
        .await?;
    let token = data["token"].as_str().ok_or("Missing fixture token")?;
    c.call("Network.setCookie",json!({"url":c.base,"name":"token","value":token,"httpOnly":true,"path":"/","sameSite":"Lax"}))?;
    c.call(
        "Emulation.setTouchEmulationEnabled",
        json!({"enabled":false}),
    )?;
    c.resize(1440, 844)?;
    visit(&mut c, "search?q=pin%3A994001&sort=relevance&past=1w")?;
    gesture(&mut c, ".nav-account", false, false)?;
    focus(&mut c, WATCH)?;
    key(&mut c, " ", 32)?;
    c.wait("document.readyState==='complete' && !!document.querySelector('.panel-switch[aria-checked=true]')")?;
    filters(&mut c, false)?;
    focus(&mut c, ".panel-switch")?;
    key(&mut c, " ", 32)?;
    applied(
        &mut c,
        ".panel-switch[aria-checked=false]",
        &[
            ("q", "pin:994001"),
            ("sort", "relevance"),
            ("f", "watch"),
            ("predicted", "0"),
        ],
    )?;
    gesture(&mut c, ".nav-account", false, false)?;
    gesture(&mut c, WATCH, false, false)?;
    c.wait("document.readyState==='complete' && !new URLSearchParams(location.search).has('f') && !new URLSearchParams(location.search).has('predicted') && new URLSearchParams(location.search).get('past')==='1w' && !!document.querySelector('.nav-account-body [data-watched][aria-checked=false]')")?;
    assert!(c.errors.is_empty(), "{:?}", c.errors);
    Ok(())
}
