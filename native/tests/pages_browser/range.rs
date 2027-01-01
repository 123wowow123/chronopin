//! Drive native range inputs on the disposable layout fixture. The Chrome
//! harness blocks non-loopback traffic and non-GET requests from the page.
use super::*;

const FILTER: &str = ".timeline-controls > summary";
const POSTED: &str = "[data-range=created_within] input[type=range]";
const REFRESH_HEADING: &str = "[data-range=created_within] .range-heading > button:first-child";
const DISTANCE: &str = "[data-range=within] input[type=range]";
const PAST: &str = "[data-range=past] input[type=range]";
const FUTURE: &str = "[data-range=future] input[type=range]";
const WATCH: &str = ".timeline-controls [data-watched]";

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
async fn map_marker_previews_and_wrapping() -> Result<()> {
    let fixture = fixture::layout().await?;
    let mut c = Chrome::launch(fixture.port)?;
    c.call("Page.bringToFront", json!({}))?;
    c.call("Page.addScriptToEvaluateOnNewDocument",json!({"source":r#"(()=>{
  document.addEventListener('load',event=>{
    if(event.target.tagName!=='SCRIPT'||!event.target.src||!new URL(event.target.src).pathname.endsWith('/map-tools.js'))return;
    const {create}=window.cpMaps;
    window.cpMaps.create=host=>window.probeMap=create(host);
  },true);
  const next=window.fetch;
  window.fetch=(input,options)=>{
    const url=new URL(input.url||input,location.href);
    const filtered=url.searchParams.has('created_within');
    if(url.pathname==='/api/pins/map'){
      if(url.searchParams.has('count'))return Promise.resolve(Response.json({count:filtered?0:2}));
      return Promise.resolve(Response.json({pins:[
        {id:70001,title:'West fixture',latitude:39.8,longitude:-104,allDay:true,utcStartDateTime:'2024-01-01T00:00:00Z',utcEndDateTime:'2024-01-04T00:00:00Z',price:123,priceCurrency:'USD'},
        {id:70002,title:'East fixture',latitude:39.8,longitude:-93,utcStartDateTime:'2050-01-01T00:00:00Z'},
      ]}));
    }
    if(url.pathname==='/api/listings/map')return Promise.resolve(Response.json({listings:[]}));
    return next.call(window,input,options);
  };
})()"#}))?;
    fn over(c: &mut Chrome, selector: &str) -> Result<()> {
        let pos = c.eval(&format!("(()=>{{const r=document.querySelector({selector:?}).getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]}})()"))?;
        c.call(
            "Input.dispatchMouseEvent",
            json!({"type":"mouseMoved","x":pos[0],"y":pos[1]}),
        )?;
        Ok(())
    }
    for mobile in [false, true] {
        c.resize(if mobile { 390 } else { 1440 }, 844)?;
        c.call(
            "Emulation.setTouchEmulationEnabled",
            json!({"enabled":mobile}),
        )?;
        visit(
            &mut c,
            if mobile {
                "map?mobile=1"
            } else {
                "map?desktop=1"
            },
        )?;
        c.wait("document.querySelectorAll('.map-pin').length===2 && document.querySelector('.map-layers a[href*=market]').hidden")?;
        c.wait("!document.querySelector('.map-layers').hidden && !document.querySelector('.map-layers a[href*=restaurants]').hidden")?;
        if !mobile {
            over(&mut c, ".map-pin.past")?;
            c.wait("!!document.querySelector('.pin-popup a')")?;
            over(&mut c, ".pin-popup a")?;
            // The preview remains clickable beyond its marker-leave grace period.
            c.eval("new Promise(resolve=>setTimeout(()=>resolve(true),300))")?;
            let popup = c.eval("document.querySelector('.pin-popup').innerText")?;
            let text = popup.as_str().unwrap_or("");
            assert!(
                text.contains("West fixture")
                    && text.contains("01/03/2024")
                    && text.contains("$123"),
                "{text}"
            );
            over(&mut c, "#map")?;
            c.wait("!document.querySelector('.pin-popup')")?;
        }
        gesture(&mut c, ".map-pin.past", mobile, false)?;
        c.wait("!!document.querySelector('.pin-popup')")?;
        if !mobile {
            over(&mut c, ".map-pin:not(.past)")?;
            c.wait("document.querySelectorAll('.pin-popup').length===2")?;
            over(&mut c, "#map")?;
            c.wait("document.querySelectorAll('.pin-popup').length===1 && document.querySelector('.pin-popup').innerText.includes('West fixture')")?;
        }
        assert_eq!(
            c.eval(
                r#"(()=>{
            for(const turn of [360,-360,0]){
                probeMap.setView([39.8,-98+turn],4,{animate:false});
                if(Math.abs(probeMap.getCenter().lng+98-turn)>1 ||
                    document.querySelectorAll('.map-pin').length!==2 ||
                    document.querySelector('#map').dataset.visiblePins!=='70001,70002')return false;
                const rect=document.querySelector('.map-pin.past').getBoundingClientRect();
                if(rect.x<=0 || rect.right>=innerWidth)return false;
            }
            return true;
        })()"#
            )?,
            true
        );
        if !mobile {
            c.eval("probeMap.setView([39.8,-98],1,{animate:false});true")?;
            c.wait("document.querySelectorAll('.map-pin').length>=6 && document.querySelector('#map').dataset.visiblePins==='70001,70002'")?;
        }
        c.eval("history.pushState(null,'','?created_within=1d');dispatchEvent(new PopStateEvent('popstate'));true")?;
        c.wait("getComputedStyle(document.querySelector('.map-layers')).display==='none'")?;
    }
    assert!(c.errors.is_empty(), "{:?}", c.errors);
    Ok(())
}

#[tokio::test]
#[ignore = "requires Chrome and the loopback pages.rs fixture"]
async fn map_filters_update_without_navigation() -> Result<()> {
    let fixture = fixture::layout().await?;
    let mut c = Chrome::launch(fixture.port)?;
    c.call("Page.bringToFront", json!({}))?;
    c.call(
        "Emulation.setFocusEmulationEnabled",
        json!({"enabled":true}),
    )?;
    // Avoid live ad requests and exercise the map-only affiliate layout.
    c.call(
        "Page.addScriptToEvaluateOnNewDocument",
        json!({"source":r#"(() => {
            const previous = window.fetch;
            window.fetch = (input, options) => {
                const url = new URL(input.url || input, location.href);
                // The disposable database may contain no restaurants in the last day.
                if (url.pathname === '/api/pins/map' && url.searchParams.has('count'))
                    return Promise.resolve(Response.json({count:1}));
                if (url.pathname !== '/api/ads' || url.searchParams.get('slot') !== 'map-strip')
                    return previous.call(window, input, options);
                return Promise.resolve(Response.json({
                    ads: [{key:'test', url:'https://example.org', title:'Test item', display:{cta:'Visit'}}],
                    labels:{label:'Sponsored', disclosures:['Affiliate test']}
                }));
            };
        })()"#}),
    )?;
    for mobile in [false, true] {
        c.resize(if mobile { 390 } else { 1440 }, 844)?;
        c.call(
            "Emulation.setTouchEmulationEnabled",
            json!({"enabled":mobile}),
        )?;
        visit(
            &mut c,
            if mobile {
                "map?posted=1d"
            } else {
                "map?posted=1w"
            },
        )?;
        c.wait("!!document.querySelector('.map-location')")?;
        c.wait("!!document.querySelector('.map-ads .ad-tile')")?;
        assert_eq!(
            c.eval(
                r#"(() => {
                    const row = document.querySelector('.map-ads');
                    const gap = innerHeight - row.getBoundingClientRect().bottom;
                    return row.querySelector('a[rel~=sponsored] small')?.innerText === 'Sponsored' &&
                        row.parentElement.childElementCount === 1 &&
                        row.getAttribute('aria-description') === 'Affiliate test' &&
                        gap === (innerWidth < 1024 ? 12 : 16);
                })()"#
            )?,
            true
        );
        // Search and layer navigation live outside the panel. Their values
        // must survive changes to the visible range controls.
        assert_eq!(
            c.eval(
                r#"(() => {
                  const form = document.getElementById('map-filter');
                  return !form.querySelector('.panel-options, [type=search], [type=date], [type=checkbox], select[name=show]') &&
                      ['q','show','from','to'].every(name => form.elements[name].type === 'hidden') &&
                      form.querySelectorAll('input[type=range]').length === 3;
                })()"#
            )?,
            true
        );
        // The count is absent visually, but keyboard users still have a list.
        c.wait("getComputedStyle(document.querySelector('.map-list')).clipPath !== 'none'")?;
        focus(&mut c, ".map-list summary")?;
        c.wait("getComputedStyle(document.querySelector('.map-list')).clipPath === 'none'")?;
        key(&mut c, "Enter", 13)?;
        c.wait("!!document.querySelector('.map-list[open]')")?;
        key(&mut c, "Escape", 27)?;
        c.wait("!document.querySelector('.map-list[open]')")?;
        filters(&mut c, mobile)?;
        c.eval(
            r#"
            window.initialMapPane = document.querySelector('#map .leaflet-map-pane');
            window.initialLocate = document.querySelector('.map-location');
            window.initialMapForm = document.querySelector('#map-filter');
            window.initialMenu = document.querySelector('#site-menu');
            true
        "#,
        )?;
        assert_eq!(
            c.eval(
                r#"(() => {
              const rect = s => initialMapForm.querySelector(s).getBoundingClientRect();
              const past = rect('[data-range=past] .range-heading');
              const future = rect('[data-range=future] .range-heading');
              const reset = rect('[data-span-reset]');
              const now = rect('[data-span-now]');
              const left = rect('[data-range=past] input[type=range]');
              const right = rect('[data-range=future] input[type=range]');
              return reset.width > 0 && past.right <= reset.left && reset.right <= future.left &&
                reset.top < past.bottom && reset.bottom > past.top && reset.bottom <= now.top &&
                Math.abs(left.right - right.left) < 1 &&
                Math.abs(reset.left + reset.width/2 - left.right) < 1 &&
                !document.querySelector('.map-screen [data-map-tools] button[aria-pressed]');
            })()"#
            )?,
            true
        );
        gesture(&mut c, REFRESH_HEADING, mobile, false)?;
        applied(&mut c, POSTED, &[("created_within", "1d")])?;
        focus(&mut c, PAST)?;
        key(&mut c, "ArrowLeft", 37)?;
        applied(&mut c, PAST, &[("past", "2y")])?;
        // Rapid successive changes must leave the last result and one set
        // of controls, without unmounting the map or the phone drawer.
        gesture(&mut c, "[data-span-now]", mobile, false)?;
        applied(&mut c, PAST, &[("past", "0d"), ("future", "1d")])?;
        gesture(&mut c, "[data-span-reset]", mobile, false)?;
        applied(&mut c, PAST, &[("past", "all"), ("future", "all")])?;
        c.wait("!document.querySelector('#map[aria-busy]')")?;
        assert_eq!(
            c.eval(
                r#"initialMapPane === document.querySelector('#map .leaflet-map-pane') &&
            initialMapForm === document.querySelector('#map-filter') &&
            initialMenu.open === (innerWidth < 1024) &&
            document.querySelectorAll('.map-location').length === 1 &&
            document.querySelectorAll('.leaflet-tile-pane').length === 1 &&
            !initialMapForm.elements.from.value && !initialMapForm.elements.to.value"#
            )?,
            true
        );
        c.eval("history.back()")?;
        c.wait(
            "location.search.includes('past=0d') && !document.querySelector('#map[aria-busy]')",
        )?;
        assert_eq!(
            c.eval(
                r#"initialMapForm.elements.future.value === '1d' &&
            initialMapForm.elements.past.value === '0d' &&
            !!initialMapForm.elements.from.value && !!initialMapForm.elements.to.value &&
            initialMapPane === document.querySelector('#map .leaflet-map-pane')"#
            )?,
            true
        );
        gesture(
            &mut c,
            ".map-layers a[href*='show=restaurants']",
            mobile,
            false,
        )?;
        c.wait("location.search.includes('show=restaurants') && !initialMenu.open")?;
        c.wait("!document.querySelector('#map[aria-busy]')")?;
        assert_eq!(
            c.eval(
                r#"initialLocate === document.querySelector('.map-location') &&
              !document.querySelector('.map-screen [data-map-tools] button[aria-pressed]')"#
            )?,
            true
        );
        // Use synthetic coordinates. Locating must never enter measurement mode.
        c.eval(
            r#"Object.defineProperty(navigator, 'geolocation', {value:{
            getCurrentPosition(ok){ok({coords:{latitude:38.714, longitude:-9.121}})}
        }});true"#,
        )?;
        gesture(&mut c, ".map-location", mobile, false)?;
        c.wait("!!document.querySelector('.map-location-dot') && !initialLocate.disabled")?;
        assert_eq!(
            c.eval("document.querySelector('#map').style.cursor !== 'crosshair'")?,
            true
        );
        c.wait("location.search.includes('past=all') && location.search.includes('future=all')")?;
        assert_eq!(c.eval("!initialMapForm.elements.from.value && !initialMapForm.elements.to.value && initialMapPane === document.querySelector('#map .leaflet-map-pane')")?, true);
        c.eval("history.back()")?;
        c.wait(
            "location.search.includes('past=0d') && initialMapForm.elements.future.value === '1d'",
        )?;
    }
    assert!(c.errors.is_empty(), "{:?}", c.errors);
    Ok(())
}

#[tokio::test]
#[ignore = "requires Chrome and the loopback pages.rs fixture"]
async fn sliders_and_switches() -> Result<()> {
    let fixture = fixture::layout().await?;
    let port = fixture.port;
    let mut c = Chrome::launch(port)?;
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
    gesture(&mut c, REFRESH_HEADING, false, false)?;
    applied(
        &mut c,
        POSTED,
        &[("created_within", "1d"), ("within", "12mi")],
    )?;
    c.wait("document.querySelector('[data-range=created_within] output').textContent==='1 day'")?;
    gesture(
        &mut c,
        "[data-range=created_within] .range-heading > button:nth-child(2)",
        false,
        false,
    )?;
    c.wait("!new URLSearchParams(location.search).get('created_within') && document.querySelector('[data-range=created_within] select')?.value===''")?;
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
    // compare the viewport before and after the in-place result update.
    let probe=c.call("Page.addScriptToEvaluateOnNewDocument",json!({"source": r#"
        const originalFetch=window.fetch;
        window.fetch=(input,options)=>{
            if(new URL(input.url||input,location.href).pathname==='/api/listings/map')
                return Promise.resolve(Response.json({listings:[{id:101,title:'Map fixture',price:10,currency:'USD',location:{latitude:38.7,longitude:-9.1}}]}));
            return originalFetch.call(window,input,options);
        };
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
    c.wait("!document.querySelector('#map[aria-busy]')")?;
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
    c.wait(
        "['from','to'].every(name=>!document.getElementById('map-filter').elements[name].value)",
    )?;
    c.wait("!!document.querySelector('.map-location')")?;
    gesture(&mut c, ".map-layers a[href*='show=market']", false, false)?;
    c.wait("document.readyState==='complete' && !!document.querySelector('.map-location') && !!document.querySelector('.map-layers a[href*=\"show=market\"][aria-current]') && window.rangeMap.getZoom()===9 && window.rangeMap.distance([38.7,-9.1],window.rangeMap.getCenter())<500")?;
    c.call(
        "Page.removeScriptToEvaluateOnNewDocument",
        json!({"identifier":probe["identifier"]}),
    )?;
    c.wait("document.querySelector('.timeline-controls').open")?;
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
        c.wait("document.querySelector('.map-steps output')?.value==='2 / 2' && [...document.querySelectorAll('.map-pin b')].some(node=>node.textContent==='2')")?;
        gesture(&mut c, ".map-steps button:last-child", false, false)?;
        c.wait("document.querySelector('.map-steps output').value==='10 / 2' && [...document.querySelectorAll('.map-pin b')].some(node=>node.textContent==='10')")?;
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

    c.wait("document.querySelector('#site-menu').open && !document.querySelector('#site-menu').getAnimations().length")?;
    gesture(&mut c, REFRESH_HEADING, true, false)?;
    applied(
        &mut c,
        POSTED,
        &[
            ("created_within", "1d"),
            ("future", "1w"),
            ("q", "pin:994001"),
        ],
    )?;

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
    filters(&mut c, false)?;
    focus(&mut c, WATCH)?;
    key(&mut c, " ", 32)?;
    c.wait("document.readyState==='complete' && !!document.querySelector('form .panel-switch[aria-checked=true]')")?;
    applied(&mut c, WATCH, &[("f", "watch")])?;
    focus(&mut c, "form .panel-switch")?;
    key(&mut c, " ", 32)?;
    applied(
        &mut c,
        "form .panel-switch[aria-checked=false]",
        &[
            ("q", "pin:994001"),
            ("sort", "relevance"),
            ("f", "watch"),
            ("predicted", "0"),
        ],
    )?;
    gesture(&mut c, WATCH, false, false)?;
    c.wait("document.readyState==='complete' && !new URLSearchParams(location.search).has('f') && !new URLSearchParams(location.search).has('predicted') && new URLSearchParams(location.search).get('past')==='1w' && !!document.querySelector('.timeline-controls [data-watched][aria-checked=false]')")?;
    c.resize(390, 844)?;
    c.call(
        "Emulation.setTouchEmulationEnabled",
        json!({"enabled":true,"maxTouchPoints":1}),
    )?;
    for path in [
        "?created_within=1d",
        "search?q=pin%3A994001&created_within=1d",
        "map?created_within=1d",
    ] {
        println!("Phone watch filter: {path}");
        visit(&mut c, path)?;
        filters(&mut c, true)?;
        c.wait("document.querySelectorAll('[data-watched]').length===1 && document.querySelector('#site-menu .timeline-controls [data-watched]').getBoundingClientRect().height>=44")?;
        for enabled in [true, false] {
            gesture(&mut c, WATCH, true, false)?;
            c.wait(&format!(r#"document.readyState==='complete' &&
                !!document.querySelector('#site-menu[open] .timeline-controls[open] [data-watched][aria-checked="{enabled}"]') &&
                !document.querySelector('#site-menu').getAnimations().length &&
                new URLSearchParams(location.search).get('created_within')==='1d' &&
                new URLSearchParams(location.search).has('f')==={enabled}"#))?;
            if path.starts_with("map") {
                c.wait("location.pathname==='/map' && !!document.querySelector('#map-filter[data-live]')")?;
            } else if path.starts_with("search") {
                c.wait("new URLSearchParams(location.search).get('q')==='pin:994001'")?;
            }
        }
    }
    assert!(c.errors.is_empty(), "{:?}", c.errors);
    Ok(())
}
