//! Exercise native details, focus, press and modal state with real Chrome input.
//! Only the generated pages.rs accounts and a disposable loopback server are used.
use super::*;

const ACCOUNT: &str = ".nav-account";
const WEATHER: &str = ".nav-weather > summary";
const TRIGGER: &str = "[data-navbar] > .nav-menu-trigger";
const BELL: &str = "#inbox > summary";
const MESSAGES: &str = "#messages-menu > .nav-messages";

fn key(c: &mut Chrome, key: &str, code: u8) -> Result<()> {
    for kind in ["keyDown", "keyUp"] {
        // Chrome activates a native summary on Enter's keypress. CDP only
        // dispatches that event when keyDown includes the carriage return.
        let mut input = json!({"type":kind,"key":key,"code":key,"windowsVirtualKeyCode":code});
        if key == "Enter" && kind == "keyDown" {
            input["text"] = json!("\r");
            input["unmodifiedText"] = json!("\r");
        }
        c.call("Input.dispatchKeyEvent", input)?;
    }
    Ok(())
}

fn pointer(c: &mut Chrome, selector: &str, test_press: bool) -> Result<()> {
    let coords = c.eval(&format!(
        r#"(async()=>{{
          const node=document.querySelector({selector:?});
          if (!node || !node.getClientRects().length) return null;
          // Center long menu rows without scrolling the page behind a modal.
          if (node.closest('dialog,.nav-weather-scroll,.nav-account-body,.inbox-panel')) node.scrollIntoView({{block:'center',behavior:'instant'}});
          await new Promise(requestAnimationFrame);
          const rect=node.getBoundingClientRect();
          const x=rect.left+rect.width/2,y=rect.top+rect.height/2;
          return node.contains(document.elementFromPoint(x,y))?[x,y]:null;
        }})()"#
    ))?;
    if !coords.is_array() {
        return Err(format!("Menu target hidden or covered: {selector}").into());
    }
    let (x, y) = (&coords[0], &coords[1]);
    c.call(
        "Input.dispatchMouseEvent",
        json!({"type":"mouseMoved","x":x,"y":y}),
    )?;
    if test_press {
        c.wait(&format!(r#"(()=>{{
          const e=document.querySelector({selector:?});
          const s=getComputedStyle(e);
          if(e.matches('.notice-subject'))return e.matches(':hover') && s.textDecorationLine==='underline' &&
             getComputedStyle(e.closest('.notice')).backgroundColor!=='rgba(0, 0, 0, 0)';
          return e.matches(':hover') && s.backgroundColor!=='rgba(0, 0, 0, 0)' && s.textDecorationLine==='none';
        }})()"#))?;
    }
    c.call(
        "Input.dispatchMouseEvent",
        json!({"type":"mousePressed","button":"left","buttons":1,"clickCount":1,"x":x,"y":y}),
    )?;
    if test_press {
        c.wait(&format!(
            r#"(()=>{{
          const e=document.querySelector({selector:?});
          const scale=getComputedStyle(e).scale;
          return e.matches(':active') && (Number.parseFloat(scale)<1);
        }})()"#
        ))?;
    }
    c.call(
        "Input.dispatchMouseEvent",
        json!({"type":"mouseReleased","button":"left","clickCount":1,"x":x,"y":y}),
    )?;
    Ok(())
}

fn visible(c: &mut Chrome, selector: &str) -> Result<()> {
    c.wait(&format!(
        r#"(()=>{{
      const e=document.querySelector({selector:?});
      if (!e) return false;
      const r=e.getBoundingClientRect();
      return r.height>0 && r.width>0 && r.x>=-1 && r.y>=0 && r.right<=innerWidth+1 &&
        r.bottom<=innerHeight+1 && e.scrollWidth<=e.clientWidth+1;
    }})()"#
    ))
}

fn escape(c: &mut Chrome, trigger: &str) -> Result<()> {
    key(c, "Escape", 27)?;
    c.wait(&format!(r#"!document.querySelector('[data-navbar] > details[open],[data-navbar] > nav > details[open],#site-menu[open]') &&
        document.activeElement===document.querySelector({trigger:?})"#))
}

// Exercise each rendered row with actual pointer and keyboard modality. Cancel
// activation in capture so this cannot follow a link or submit a form.
fn rows(c: &mut Chrome, scope: &str, minimum: u64) -> Result<()> {
    key(c, "Shift", 16)?;
    let audit = c.eval(&format!(r#"(()=>{{
        const root=document.querySelector({scope:?});
        const selectors='.nav-profile, .nav-row, .nav-action, [data-view-switch] a, #theme,'+
          '#inbox :is(.nav-forecast:enabled, .nav-horoscope, .notice-premium, .inbox-heading, .notice-subject)';
        const items=[...root.querySelectorAll(selectors)].filter(e=>e.getClientRects().length);
        const faults=[];
        for(const [i,e] of items.entries()){{
            e.dataset.probe=i;
            e.focus({{preventScroll:true}});
            const style=getComputedStyle(e);
            if(!e.matches(':focus-visible') || style.outlineStyle==='none' ||
               parseFloat(style.outlineWidth)<1 || e.tabIndex<0 || e.scrollWidth>e.clientWidth+1)
                faults.push([e.outerHTML.slice(0,130),e.matches(':focus-visible'),style.outlineStyle,e.clientWidth,e.scrollWidth]);
        }}
        window.preventMenuNavigation=event=>{{event.preventDefault();event.stopImmediatePropagation();}};
        document.addEventListener('click',window.preventMenuNavigation,true);
        return [items.length,faults];
    }})()"#))?;
    let total = audit[0].as_u64().ok_or("Invalid row count")?;
    assert!(total >= minimum, "Too few rows in {scope}: {audit}");
    assert_eq!(audit[1], json!([]), "Keyboard focus or overflow in {scope}");
    for i in 0..total {
        let selector = format!(r#"[data-probe="{i}"]"#);
        if let Err(error) = pointer(c, &selector, true) {
            let link = c.eval(&format!(
                "(()=>{{const e=document.querySelector({selector:?});const b=e.getBoundingClientRect(),s=getComputedStyle(e);return [e.textContent.slice(0,36),b.x,b.y,e.matches(':hover'),s.backgroundColor,s.textDecorationLine,s.scale,document.elementFromPoint(b.x+b.width/2,b.y+b.height/2)?.className]}})()"
            ))?;
            return Err(format!("Menu row {scope} {link}: {error}").into());
        }
    }
    c.eval("document.removeEventListener('click',window.preventMenuNavigation,true);document.querySelectorAll('[data-probe]').forEach(e=>delete e.dataset.probe)")?;
    println!("Checked {total} focus, hover and press targets in {scope}");
    Ok(())
}

// The forecast starts on a timer or when the menu opens, whichever comes
// first. Hold its response from document creation to exercise the real
// disabled state, then wait for the rendered forecast before counting rows.
fn defer_forecast(c: &mut Chrome) -> Result<()> {
    c.call(
        "Page.addScriptToEvaluateOnNewDocument",
        json!({"source":r#"(()=>{
            if (!location.search.startsWith('?menus=guest-') && location.search!=='?menus=reader-dark') return;
            const fetch=window.fetch;
            window.fetch=(url,opts)=>{
                const path=new URL(url,location.href).pathname;
                if(path==='/api/users/me' && location.search==='?menus=reader-dark'){
                    return fetch(url,opts).then(response=>{
                        window.bellRight=document.querySelector('#inbox > summary').getBoundingClientRect().right;
                        return response;
                    });
                }
                if(path!=='/api/weather')return fetch(url,opts);
                return new Promise(resolve=>window.finishWeather=()=>resolve(new Response(
                    '{"current":{"weatherCode":0,"isDay":true,"temperature":18},"place":"Fixture Bay"}')));
            };
        })()"#}),
    )?;
    Ok(())
}

fn finish_forecast(c: &mut Chrome, scope: &str) -> Result<()> {
    c.wait(&format!(
        r#"(()=>{{
        const b=document.querySelector({scope:?}).querySelector('[data-locate-weather]');
        return typeof window.finishWeather==='function' && b.matches(':disabled') &&
            Number(getComputedStyle(b).opacity)<1 && getComputedStyle(b).cursor==='wait';
    }})()"#
    ))?;
    c.eval("finishWeather()")?;
    c.wait(&format!(
        r#"document.querySelector({scope:?}).querySelector(
        '[data-locate-weather][data-ready]:enabled output')?.textContent.includes('Fixture Bay')"#
    ))
}

// Delay the HTTP replies in the page so the real navigation, native details,
// dismissal, error and retry paths run without marking any fixture data read.
fn notification_preview(c: &mut Chrome) -> Result<()> {
    c.eval(r#"(()=>{
        const fetch=window.fetch;
        window.notifyTest={reads:0,requests:0,fetch};
        window.fetch=(url,opts)=>{
            const path=new URL(url,location.href).pathname;
            if(path==='/api/traders/recent')return Promise.resolve(new Response('{"locked":true}'));
            if(path==='/api/horoscope/me')return Promise.resolve(new Response('{}'));
            if(path==='/notifications/preview'){
                notifyTest.requests++;
                return new Promise(resolve=>notifyTest.reply=(code,body='')=>resolve(new Response(body,{status:code})));
            }
            if(path==='/api/notifications/read'){
                notifyTest.reads++;
                return new Promise(resolve=>notifyTest.save=code=>resolve(new Response(null,{status:code})));
            }
            return fetch(url,opts);
        };
    })()"#)?;
    pointer(c, BELL, true)?;
    c.wait("notifyTest.requests===1 && document.querySelector('#inbox-items').ariaBusy==='true' && !!document.querySelector('#inbox-items .notice-empty')")?;
    c.eval("notifyTest.reply(503)")?;
    c.wait("!!document.querySelector('#inbox-items .notice-empty button') && !!document.querySelector('#inbox .notice-premium') && !!document.querySelector('#inbox .nav-horoscope')")?;
    finish_forecast(c, "#inbox")?;
    rows(c, "#inbox .inbox-panel", 4)?;
    pointer(c, "#inbox-items .notice-empty button", true)?;
    c.wait("notifyTest.requests===2 && document.activeElement.matches('#inbox > summary')")?;
    c.eval("notifyTest.reply(401)")?;
    c.wait("!!document.querySelector('#inbox-items a[href^=\"/login?\"]') && !document.querySelector('#inbox').hidden")?;
    escape(c, BELL)?;
    pointer(c, BELL, true)?;
    c.wait("notifyTest.requests===3")?;
    escape(c, BELL)?;
    c.eval(r#"notifyTest.reply(200,
        '<div class="notices" data-unread="14"><div class="notice-controls"><button data-read-all aria-label="Mark all as read"><svg class="nav-icon"></svg></button><span role="status"></span></div>'+
        '<section class="notice-section"><h3>Following<span>2</span></h3><div class="notice-rows">'+
        '<div class="notice"><strong data-new class="sr">New</strong><div class="notice-body"><a href="/person/page" class="notice-subject">Reader</a> has posted a pin.</div></div>'+
        '<a class="notice-yesterday" href="/notifications/trades?day=2026-12-30#trades-2026-12-30">Yesterday · 1 Buy · ABC</a></div></section></div>')"#)?;
    c.wait("notifyTest.reads===0 && document.querySelector('#inbox [data-unread-badge]').textContent==='9+' && document.querySelector('[data-drawer-inbox]').ariaLabel.includes('14')")?;
    c.resize(390, 844)?;
    pointer(c, TRIGGER, true)?;
    c.wait("!document.querySelector('#site-menu').getAnimations().length")?;
    c.eval("document.querySelector('[data-drawer-inbox]').scrollIntoView({block:'center',behavior:'instant'})")?;
    visible(c, "[data-drawer-inbox] [data-unread-badge]")?;
    escape(c, TRIGGER)?;
    c.resize(1440, 844)?;
    pointer(c, BELL, true)?;
    c.wait(
        "notifyTest.reads===1 && document.querySelector('#inbox-items [data-read-all]').disabled",
    )?;
    c.eval("notifyTest.save(503)")?;
    c.wait("!!document.querySelector('#inbox-items [data-read-all]:enabled')")?;
    rows(c, "#inbox-items", 1)?;
    visible(c, "#inbox-items .notice-yesterday")?;
    super::visual::panel(c, "inbox", "#inbox .inbox-panel")?;
    key(c, "Shift", 16)?;
    assert_eq!(
        c.eval(
            r#"(()=>{
        const link=document.querySelector('#inbox-items .notice-subject');
        link.focus();
        return link.matches(':focus-visible') && getComputedStyle(link).outlineStyle!=='none' &&
          getComputedStyle(link.closest('.notice')).backgroundColor!=='rgba(0, 0, 0, 0)';
    })()"#
        )?,
        true
    );
    pointer(c, "#inbox-items [data-read-all]", true)?;
    c.wait(
        "notifyTest.reads===2 && document.querySelector('#inbox-items [data-read-all]').disabled",
    )?;
    c.eval("notifyTest.save(204)")?;
    c.wait("document.querySelector('[data-drawer-inbox] [data-unread-badge]').hidden && !document.querySelector('#inbox-items [data-new],#inbox-items [data-read-all]')")?;
    c.eval("window.fetch=notifyTest.fetch;delete window.notifyTest")?;
    escape(c, BELL)?;
    println!(
        "Notification preview loading, retry, sign-in, late delivery, drawer counts, disclosure and read recovery passed"
    );
    Ok(())
}

fn desktop(c: &mut Chrome, role: &str) -> Result<()> {
    c.resize(1440, 844)?;
    c.wait(
        r#"!!document.querySelector('[data-navbar] [data-view="timeline"][aria-current="page"]') &&
        !document.querySelector('[data-navbar] > .nav-menu-trigger').getClientRects().length"#,
    )?;
    if role == "guest" {
        pointer(c, WEATHER, true)?;
        visible(c, ".nav-weather-body")?;
        c.wait(r#"document.querySelectorAll('.nav-weather-links a.nav-row').length===9 && !!document.querySelector('.nav-weather-scroll [data-guest-trades] > *')"#)?;
        finish_forecast(c, ".nav-weather-body")?;
        if role == "guest" {
            super::visual::panel(c, "weather", ".nav-weather-body")?;
        }
        rows(c, ".nav-weather-links", 9)?;
        escape(c, WEATHER)?;
    } else {
        c.wait("!!document.querySelector('.nav-account [data-username]') && document.querySelector('.nav-account [data-username]').textContent!=='Account'")?;
        // A slow profile response must not move the bell out from under a press.
        assert_eq!(
            c.eval(
                r#"(() => {
                    const name = document.querySelector('.nav-account [data-username]');
                    const bell = document.querySelector('#inbox > summary');
                    const original = name.textContent;
                    const x = bell.getBoundingClientRect().x;
                    try {
                        return ['Account', '@x', '@a_very_long_display_name'].every(value => {
                            name.textContent = value;
                            return bell.getBoundingClientRect().x === x;
                        });
                    } finally { name.textContent = original; }
                })()"#
            )?,
            true
        );
        pointer(c, MESSAGES, true)?;
        visible(c, "#messages-menu .inbox-panel")?;
        if role == "reader" {
            // Delivery tests can leave messages in People. Marketplace is empty
            // in both the shared CI database and standalone local runs.
            pointer(c, "#chats-marketplace", true)?;
            c.wait("document.querySelector('#chats-marketplace').ariaSelected==='true' && !!document.querySelector('#chat-preview-results .chat-placeholder')")?;
            super::visual::panel(c, "chat", "#messages-menu .inbox-panel")?;
        }
        pointer(c, BELL, true)?;
        visible(c, "#inbox .inbox-panel")?;
        c.wait("!document.querySelector('#messages-menu').open")?;
        escape(c, BELL)?;
        pointer(c, ACCOUNT, true)?;
        visible(c, ".nav-account-body")?;
        if role == "reader" {
            super::visual::panel(c, "account", ".nav-account-body")?;
        }
        c.wait(r#"!document.querySelector('.nav-account-body [data-watched]') &&
            document.querySelector('.timeline-controls [data-watched]').ariaChecked==='false' &&
            document.querySelector('[data-navbar] .nav-create').getAttribute('href')==='/create?type=listing'"#)?;
        let admins = c.eval(
            "document.querySelector('.nav-account-body [data-admin]').getClientRects().length>0",
        )?;
        assert_eq!(
            admins,
            role == "admin",
            "Unexpected admin visibility for {role}"
        );
        key(c, "Tab", 9)?;
        c.wait(
            r#"document.activeElement.matches('.nav-account-body .nav-profile:focus-visible') &&
             getComputedStyle(document.activeElement).outlineStyle!=='none'"#,
        )?;
        rows(c, ".nav-account-body", 12)?;
        key(c, "Tab", 9)?;
        c.wait("!document.querySelector('.nav-member').open")?;
        pointer(c, ACCOUNT, true)?;
        visible(c, ".nav-account-body")?;
        escape(c, ACCOUNT)?;
    }
    // Opening via keyboard and pressing outside must work independently of the
    // mouse toggle. Escape above put focus back on this menu's own summary.
    key(c, "Enter", 13)?;
    let popover = if role == "guest" {
        ".nav-weather"
    } else {
        ".nav-member"
    };
    c.wait(&format!("document.querySelector({popover:?}).open"))?;
    pointer(c, "#site-search", false)?;
    c.wait(&format!("!document.querySelector({popover:?}).open"))?;
    key(c, "Escape", 27)?;
    Ok(())
}

fn drawer(c: &mut Chrome, role: &str) -> Result<()> {
    c.resize(390, 844)?;
    c.wait("!!document.querySelector('#site-menu .timeline-controls')")?;
    pointer(c, TRIGGER, true)?;
    c.wait(
        r#"document.querySelector('#site-menu').matches(':modal') &&
        document.activeElement.matches('[data-close-menu]') &&
        document.querySelector('[data-open-menu]').ariaExpanded==='true' &&
        !document.querySelector('#site-menu').getAnimations().length"#,
    )?;
    visible(c, "#site-menu")?;
    if role == "reader" {
        super::visual::panel(c, "drawer", "#site-menu")?;
    }
    c.wait(
        r#"(() => {
            const links = document.querySelectorAll('#site-menu :is([data-view-switch],.nav-topics,.nav-curated) a');
            return links.length >= 5 && [...links].every(link =>
                link.ariaLabel && link.ariaLabel === link.textContent.trim());
        })()"#,
    )?;
    c.wait(
        r#"!!document.querySelector('#site-menu [data-view="timeline"][aria-current="page"]') &&
        !document.querySelector('[data-navbar] [data-view="timeline"]').getClientRects().length &&
        [...document.querySelectorAll('#site-menu .nav-row, #site-menu [data-view-switch] a, [data-close-menu]')]
          .filter(e=>e.offsetHeight).every(e=>e.offsetHeight>=44)"#,
    )?;
    pointer(c, "#site-menu .timeline-controls > summary", false)?;
    c.wait("document.querySelector('#site-menu .timeline-controls').open")?;
    if role == "guest" {
        c.wait("!document.querySelector('[data-watched]')")?;
    } else {
        visible(c, "#site-menu .timeline-controls [data-watched]")?;
        c.wait("document.querySelectorAll('[data-watched]').length===1")?;
    }
    pointer(c, "#site-menu .timeline-controls > summary", false)?;
    if role == "guest" {
        pointer(c, ".nav-drawer-weather > summary", true)?;
        c.wait("document.querySelector('.nav-drawer-weather').open")?;
    } else {
        c.wait(
            r#"!!document.querySelector('#site-menu [data-watched]') &&
            !!document.querySelector('#site-menu a[href="/messages"]') &&
            !!document.querySelector('#site-menu a[href="/notifications"]')"#,
        )?;
    }
    pointer(c, ".nav-more > summary", true)?;
    c.wait("document.querySelector('.nav-more').open && document.querySelector('#locale').value==='en'")?;
    rows(c, "#site-menu", 18)?;
    if c.eval("matchMedia('(prefers-reduced-motion:reduce)').matches")? == true {
        let animations=c.eval(r#"document.querySelector('#site-menu').getAnimations({subtree:true}).map(a=>a.animationName||a.transitionProperty)"#)?;
        assert_eq!(
            animations,
            json!([]),
            "Unexpected motion in the open drawer"
        );
    }
    let old = c.eval("document.documentElement.dataset.theme")?;
    pointer(c, "#theme", false)?;
    c.wait(&format!("document.documentElement.dataset.theme!=={old} && localStorage.getItem('chronopin-theme')===document.documentElement.dataset.theme"))?;
    escape(c, TRIGGER)?;
    c.wait("document.querySelector('[data-open-menu]').ariaExpanded==='false'")?;
    Ok(())
}

#[tokio::test]
#[ignore = "requires Chrome and the loopback pages.rs fixture"]
async fn interaction_states() -> Result<()> {
    let fixture = fixture::layout().await?;
    let port = fixture.port;
    let password = env::var("CHRONOPIN_FIXTURE_PASSWORD")?;
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let mut c = Chrome::launch(port)?;
    c.call("Page.bringToFront", json!({}))?;
    c.call(
        "Emulation.setFocusEmulationEnabled",
        json!({"enabled":true}),
    )?;
    c.wait("document.readyState==='complete' && !!document.querySelector('[data-navbar]')")?;
    // Exercise nested clicks on links inserted after the page loaded. Cancel
    // navigation at the link itself so the test never leaves the local site.
    assert_eq!(
        c.eval(r##"(() => {
          function destination(href, download = false) {
            const link = document.createElement('a');
            link.href = href;
            link.rel = 'sponsored nofollow Opener';
            if (download) link.download = 'photo';
            const icon = link.appendChild(document.createElement('span'));
            link.addEventListener('click', event => event.preventDefault());
            document.body.append(link);
            icon.click();
            link.remove();
            return [link.target, link.rel];
          }
          const outside = ['https://example.invalid/', '//chronopin.com.example.invalid/', 'http://example.invalid/'];
          const inside = ['/pin/1', '#sources', location.origin + '/map', 'https://www.chronopin.com/', 'https://chronopin.com/', 'mailto:a@example.invalid'];
          return outside.every(url => {
            const [target, rel] = destination(url);
            return target === '_blank' && rel === 'sponsored nofollow noopener noreferrer';
          }) && inside.every(url => !destination(url)[0]) && !destination(outside[0], true)[0];
        })()"##)?,
        true
    );
    // No stored preference follows the OS, including changes after initial paint.
    for scheme in ["light", "dark", "light"] {
        c.call(
            "Emulation.setEmulatedMedia",
            json!({"features":[{"name":"prefers-color-scheme","value":scheme}]}),
        )?;
        c.wait(&format!(
            "document.documentElement.dataset.theme==={scheme:?}"
        ))?;
    }
    c.eval("window.cpTheme('cream')")?;
    c.call(
        "Emulation.setEmulatedMedia",
        json!({"features":[{"name":"prefers-color-scheme","value":"dark"}]}),
    )?;
    c.wait("document.documentElement.dataset.theme==='cream' && localStorage.getItem('chronopin-theme')==='cream'")?;
    defer_forecast(&mut c)?;
    for role in ["guest", "reader", "admin"] {
        if role != "guest" {
            let data = client
                .post(format!("{}auth/local", c.base))
                .json(&json!({"email":format!("{role}pages@example.invalid"),"password":password}))
                .send()
                .await?
                .error_for_status()?
                .json::<Value>()
                .await?;
            let token = data["token"].as_str().ok_or("Fixture login failed")?;
            c.call("Network.clearBrowserCookies", json!({}))?;
            c.call("Network.setCookie",json!({"url":c.base,"name":"token","value":token,"httpOnly":true,"path":"/","sameSite":"Lax"}))?;
        }
        for theme in ["dark", "light", "cream"] {
            c.call("Emulation.setEmulatedMedia",json!({"features":[{"name":"prefers-reduced-motion","value":if theme=="cream" {"reduce"} else {"no-preference"}}]}))?;
            c.resize(1440, 844)?;
            c.eval(&format!(
                "localStorage.setItem('chronopin-theme',{theme:?})"
            ))?;
            let query = format!("?menus={role}-{theme}");
            c.call("Page.navigate", json!({"url":format!("{}{query}",c.base)}))?;
            c.wait(&format!("location.search==={query:?} && document.readyState==='complete' && document.documentElement.dataset.theme==={theme:?}"))?;
            c.eval("document.fonts.ready.then(()=>true)")?;
            if role == "reader" && theme == "dark" {
                notification_preview(&mut c)?;
                c.wait("document.querySelector('.nav-account [data-username]').textContent!=='Account'&&Number.isFinite(window.bellRight)")?;
                // The weather reading can grow to the left. The edge beside the
                // account control must stay put as profile data replaces Account.
                assert_eq!(c.eval("document.querySelector('#inbox > summary').getBoundingClientRect().right===window.bellRight")?,true);
            }
            desktop(&mut c, role)?;
            c.resize(1100, 844)?;
            pointer(&mut c, "[data-today-bar] [aria-controls]", false)?;
            c.wait("document.querySelector('[data-today-bar] [aria-controls]').ariaExpanded==='true' && document.querySelector('.timeline-controls').open")?;
            key(&mut c, "Escape", 27)?;
            c.wait("!document.querySelector('.timeline-controls').open")?;
            drawer(&mut c, role)?;
            assert!(
                c.errors.is_empty(),
                "Script exceptions for {role} {theme}: {:?}",
                c.errors
            );
            println!("Menu interactions passed for {role} {theme} at 1440, 1100 and 390px");
        }
    }
    Ok(())
}

// An empty classic scrollbar gutter used to leave a strip past the map.
// The fixed controls must also stay behind a long, open panel on both edges.
#[tokio::test]
#[ignore = "requires Chrome and the loopback pages.rs fixture"]
async fn mobile_view_shortcut() -> Result<()> {
    let fixture = fixture::layout().await?;
    let mut c = Chrome::launch(fixture.port)?;
    c.resize(320, 720)?;
    c.call(
        "Page.navigate",
        json!({"url":format!("{}search?q=Page",c.base)}),
    )?;
    for (path, view) in [("/search", "map"), ("/map", "timeline")] {
        let selector = format!(r#"[data-navbar] [data-view="{view}"]"#);
        c.wait(&format!(
            r#"location.pathname==={path:?} && document.readyState==='complete' &&
              document.querySelector({selector:?})?.offsetWidth===44"#
        ))?;
        visible(&mut c, &selector)?;
        c.wait(
            r#"(()=>{
              const bar=document.querySelector('[data-navbar]');
              const visible=[...bar.querySelectorAll('nav a')].filter(e=>e.offsetHeight);
              const link=visible[0];
              const search=bar.querySelector('#site-search');
              return visible.length===1 && link.ariaLabel && link.offsetHeight===44 &&
                new URL(link.href).searchParams.get('q')==='Page' &&
                search.clientWidth>=64 && bar.scrollWidth<=bar.clientWidth+1 &&
                bar.querySelector('[data-open-menu]').offsetHeight===44;
            })()"#,
        )?;
        if view == "map" {
            pointer(&mut c, &selector, true)?;
        } else {
            c.eval(&format!("document.querySelector({selector:?}).focus()"))?;
            key(&mut c, "Enter", 13)?;
        }
    }
    c.wait("location.pathname==='/search' && new URLSearchParams(location.search).get('q')==='Page' && document.readyState==='complete'")?;
    Ok(())
}

#[test]
#[ignore = "requires Chrome"]
fn viewport_edges() -> Result<()> {
    let mut c = Chrome::launch(0)?;
    let style = concat!(
        include_str!("../../static/chronopin.css"),
        include_str!("../../static/timeline.css"),
        include_str!("../../static/navigation.css"),
        include_str!("../../static/notices.css"),
        include_str!("../../static/panels.css"),
        include_str!("../../static/map.css"),
    );
    c.eval(&format!(
        "document.head.appendChild(document.createElement('style')).textContent={}",
        json!(style)
    ))?;
    c.eval(r#"document.body.innerHTML='<header data-navbar></header><main><div class="map-screen"><div id="map"></div></div></main>';
        window.bounds=s=>document.querySelector(s).getBoundingClientRect()"#)?;
    for width in [390, 1634] {
        c.resize(width, 1289)?;
        c.wait("bounds('#map').right===innerWidth && bounds('[data-navbar]').right===innerWidth && bounds('#map').bottom===innerHeight")?;
    }
    c.eval(r#"document.body.innerHTML=`
        <header data-navbar><nav style="margin-inline-start:auto"><div data-view-switch>Timeline</div></nav>
          <details id="inbox"><summary>Bell</summary><div class="inbox-panel"><div style="height:200vh"></div></div></details>
          <details><summary class="nav-account">Account</summary></details>
        </header><main><div id="timeline" style="height:200vh"></div>
        <aside class="timeline-side"><div data-today-bar>Today</div></aside></main>`;
        document.querySelector('#inbox').open=true"#)?;
    for dir in ["ltr", "rtl"] {
        c.eval(&format!("document.documentElement.dir={dir:?}"))?;
        c.wait(r#"(()=>{
          const panel=bounds('.inbox-panel'), edge=document.documentElement.dir==='rtl'?'left':'right';
          return ['.timeline-side','[data-today-bar]','.nav-account'].every(s=>panel[edge]===bounds(s)[edge]) &&
            panel.bottom===bounds('[data-today-bar]').bottom && document.documentElement.scrollHeight>innerHeight;
        })()"#)?;
    }
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Chrome and a disposable reader fixture"]
async fn notification_history() -> Result<()> {
    let server = fixture::layout().await?;
    let mut c = Chrome::launch(server.port)?;
    c.call("Page.bringToFront", json!({}))?;
    let user=reqwest::Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).build()?
        .post(format!("{}auth/local",c.base))
        .json(&json!({"email":"readerpages@example.invalid","password":env::var("CHRONOPIN_FIXTURE_PASSWORD")?}))
        .send().await?.error_for_status()?.json::<Value>().await?;
    let token = user["token"].as_str().ok_or("Missing reader")?;
    c.call("Network.setCookie",json!({"url":c.base,"name":"token","value":token,"httpOnly":true,"path":"/","sameSite":"Lax"}))?;
    for (width, touch) in [(1440, false), (390, true)] {
        c.resize(width, 960)?;
        c.call(
            "Emulation.setTouchEmulationEnabled",
            json!({"enabled":touch}),
        )?;
        c.call(
            "Page.navigate",
            json!({"url":format!("{}notifications",c.base)}),
        )?;
        c.wait("location.pathname==='/notifications' && document.readyState==='complete' && !!document.querySelector('.notice-feed .notice')")?;
        c.eval("document.fonts.ready.then(()=>true)")?;
        let day=c.eval(r#"(()=>{
            const rows=[...document.querySelectorAll('.notice-overview .notice-day')];
            if(rows.length!==4 || document.querySelector('.notice-trades details') ||
               document.documentElement.scrollWidth>innerWidth ||
               !rows.every(row=>row.tagName==='A' && row.innerText.includes('TEST') &&
                 [...row.querySelectorAll('small')].every(el=>el.offsetHeight && el.scrollWidth<=el.clientWidth)))return null;
            const target=rows[1];
            if(!target.innerText.includes('City Bond'))return null;
            const date=target.querySelector('time').dateTime;
            return target.getAttribute('href')==='/notifications/trades?day='+date+'#trades-'+date ? date : null;
        })()"#)?;
        let day = day
            .as_str()
            .ok_or("Missing dated trade links or hidden assets")?;
        if touch {
            c.wait("document.querySelector('.notice-feed .notice').getBoundingClientRect().bottom<600 && [...document.querySelectorAll('.notice-day')].every(a=>a.offsetHeight>=44)")?;
        }
        super::chat::screenshot(&mut c, &format!("notifications-{width}"))?;
        super::chat::press(
            &mut c,
            &format!(r#".notice-day[href$="trades-{day}"]"#),
            touch,
        )?;
        c.wait(&format!(r#"(()=>{{
            if(location.pathname!=='/notifications/trades' || location.search!=='?day={day}' ||
               location.hash!=='#trades-{day}' || document.readyState!=='complete' || scrollY<=0)return false;
            const target=document.querySelector('.trade-day:target');
            if(!target || !target.innerText.includes('City Bond'))return false;
            const y=target.getBoundingClientRect().top;
            return y>=50 && y<=100;
        }})()"#))?;
        assert!(c.errors.is_empty(), "{:?}", c.errors);
    }
    Ok(())
}

#[test]
#[ignore = "requires Chrome"]
fn notification_trade_links() -> Result<()> {
    let mut c = Chrome::launch(0)?;
    c.call("Page.bringToFront", json!({}))?;
    let style = concat!(
        include_str!("../../static/chronopin.css"),
        include_str!("../../static/notices.css"),
    );
    c.eval(&format!(
        "document.head.appendChild(document.createElement('style')).textContent={}",
        json!(style)
    ))?;
    c.eval(r##"document.body.innerHTML='<main id="content"><section class="workspace notice-page"><div class="notices"><div class="notice-columns"><aside class="notice-overview"><section class="notice-trades">'+
        '<a class="notice-day" href="#trades-2026-12-30"><time>Dec 30</time><span class="notice-totals">'+
        '<span class="notice-Buys"><span><b>1</b> Buy</span><small>ABC</small></span><span class="notice-Sells"><span><b>1</b> Sell</span><small>San Diego Municipal Bond</small></span>'+
        '</span></a></section></aside><div class="notice-feed">Today</div></div></div></section></main>'+
        '<div class="inbox-panel"><a class="notice-yesterday" href="#trades-2026-12-31">Yesterday</a></div>';"##)?;
    for (width, touch) in [(1440, false), (390, true)] {
        c.resize(width, 844)?;
        c.call(
            "Emulation.setTouchEmulationEnabled",
            json!({"enabled":touch}),
        )?;
        c.wait("document.documentElement.scrollWidth<=innerWidth && [...document.querySelectorAll('.notice-day small')].every(el=>el.offsetHeight>0 && el.scrollWidth<=el.clientWidth && el.scrollHeight<=el.clientHeight)")?;
        for (selector, expected) in [
            (".notice-day", "location.hash==='#trades-2026-12-30'"),
            (".notice-yesterday", "location.hash==='#trades-2026-12-31'"),
        ] {
            let point = c.eval(&format!(
                r#"(()=>{{
                const e=document.querySelector({selector:?}), r=e.getBoundingClientRect();
                // Date links must also work near the right edge.
                const x=r.right-parseFloat(getComputedStyle(e).paddingRight), y=r.top+r.height/2;
                return e.contains(document.elementFromPoint(x,y))?[x,y]:null;
            }})()"#
            ))?;
            assert!(point.is_array(), "Covered {selector} at {width}px");
            if touch {
                c.call(
                    "Input.dispatchTouchEvent",
                    json!({"type":"touchStart","touchPoints":[{"x":point[0],"y":point[1],"id":1}]}),
                )?;
                c.call(
                    "Input.dispatchTouchEvent",
                    json!({"type":"touchEnd","touchPoints":[]}),
                )?;
            } else {
                for kind in ["mousePressed", "mouseReleased"] {
                    c.call("Input.dispatchMouseEvent",json!({"type":kind,"x":point[0],"y":point[1],"button":"left","buttons":if kind=="mousePressed"{1}else{0},"clickCount":1}))?;
                }
            }
            c.wait(expected)?;
        }
        c.eval("location.hash=''")?;
    }
    Ok(())
}

#[test]
#[ignore = "requires Chrome"]
fn notification_arrival() -> Result<()> {
    for filter in ["unread", ""] {
        let mut c = Chrome::launch(0)?;
        c.call("Page.bringToFront", json!({}))?;
        c.resize(390, 844)?;
        c.eval(&format!(r#"(()=>{{
          document.body.innerHTML='<details id="inbox"><summary aria-label="Notifications"><span data-unread-badge></span></summary><div id="inbox-items"></div></details>'+
           '<main><div data-premium-preview></div><div class="notices" data-unread="3"><div class="notice-feed" data-filter="{filter}"><section class="notice-section">Alerts</section></div>'+
           '<div class="notice-controls"><button data-read-all>Read</button><span role="status"></span></div></div></main>';
          Object.defineProperty(document,'prerendering',{{configurable:true,value:true}});
          window.cpLabel=key=>key;
          window.pagePath=path=>path;
          window.acknowledgements=0;
          window.fetch=async(url,opts)=>{{
              if(url==='/api/notifications/read' && opts.method==='POST')acknowledgements++;
              return new Response('{{"locked":true}}');
          }};
        }})()"#))?;
        c.eval(include_str!("../../static/notices.js"))?;
        assert_eq!(
            c.eval("acknowledgements")?,
            0,
            "A prerender cannot clear alerts"
        );
        c.eval(
            "delete document.prerendering;document.dispatchEvent(new Event('prerenderingchange'))",
        )?;
        c.wait("!!document.querySelector('main a.notice-premium')")?;
        c.eval("document.dispatchEvent(new Event('visibilitychange'))")?;
        assert_eq!(c.eval("acknowledgements")?, 0);
        pointer(&mut c, "main [data-read-all]", false)?;
        c.wait("acknowledgements===1 && document.querySelector('[data-unread-badge]').hidden && !document.querySelector('main [data-read-all]')")?;
        assert_eq!(
            c.eval("!!document.querySelector('.notice-section')")?,
            filter.is_empty()
        );
        assert!(c.errors.is_empty(), "{:?}", c.errors);
    }
    Ok(())
}

#[test]
#[ignore = "requires Chrome"]
fn mobile_highlights_without_timeline() -> Result<()> {
    let mut c = Chrome::launch(0)?;
    c.resize(390, 844)?;
    c.eval(r##"(()=>{
      document.documentElement.lang='en';
      document.body.innerHTML='<dialog id="site-menu"><div data-drawer-panels></div></dialog>';
      window.q=s=>document.querySelector(s);
      window.menu=q('#site-menu');
      window.cpLabel=k=>k;
      window.pagePath=p=>'/es'+p;
      window.calls=0;
      window.fetch=async url=>{
        if(url!=='/es/timeline-highlights')throw Error(url);
        const version=++calls;
        const list=name=>'<section><h2 id="'+name+'-heading">'+name+'</h2><ol>'+
          ('<li>Pin v'+version+'</li>').repeat(10)+'</ol></section>';
        return new Response('<div class="panel-highlights">'+list('trending')+list('new-pins')+'</div>');
      };
    })()"##)?;
    c.eval(include_str!("../../static/panels.js"))?;
    assert_eq!(c.eval("calls")?, 0);
    c.eval("menu.showModal();menu.dispatchEvent(new Event('cp-menu-open'))")?;
    c.wait("!!q('#new-pins-heading button')")?;
    c.eval("q('#trending-heading button').click();q('#new-pins-heading button').click()")?;
    c.wait("q('#trending-heading + ol').hidden && q('#new-pins-heading button').ariaExpanded==='true' && q('#new-pins-heading + ol').querySelectorAll('li:not([hidden])').length===8")?;
    c.eval("document.dispatchEvent(new Event('cp-live-reconnect'))")?;
    c.wait("q('#new-pins-heading button').ariaExpanded==='true' && q('#new-pins-heading + ol li').textContent==='Pin v2'")?;
    assert!(c.errors.is_empty(), "{:?}", c.errors);
    Ok(())
}

#[test]
#[ignore = "requires Chrome"]
fn people_menu() -> Result<()> {
    let mut c = Chrome::launch(0)?;
    c.resize(390, 844)?;
    c.eval(r##"(()=>{
      document.documentElement.lang='en';
      document.body.innerHTML='<div id="inbox"></div><main class="people-page"><div class="people-main">'+
       '<form class="people-controls"><input><select><option value="complete">Complete</option></select><button></button></form>'+
       '<div class="people-tabs"><button data-key="all">All</button><button data-key="science">Science</button></div>'+
       '<div class="people-facets"></div><div id="people-panel"><p></p><ul></ul></div><button class="people-more"></button>'+
       '<button class="people-watch"><span></span></button><div class="people-alert"></div></div>'+
       '<aside hidden></aside><script id="people-index" type="application/json"></script></main>';
      document.querySelector('#people-index').textContent=JSON.stringify(['science','business'].map((tab,i)=>({
         id:i+1,name:'Person '+i,tab,role:tab,slug:tab,line:'Test',radar:[],trades:0,axes:0,pins:0})));
      window.calls=[];
      window.fetch=async(path,opts)=>{
        calls.push(opts.method+' '+path);
        return {ok:true,status:200,json:async()=>path.endsWith('sidebar')?{
          watchingAll:false,watchedTrades:[],recentTrades:[{personId:1,personName:'Test A',tradeCount:1,tradeBuyTickers:['ABC']}],
          traderMoves:{locked:false,positions:[{traderSlug:'science',traderName:'Test A',action:'buy',ticker:'ABC'}],
            people:{science:{id:1,watching:false}}}
        }:{watching:opts.method==='POST'}};
      };
    })()"##)?;
    c.eval(&format!(
        "document.head.appendChild(document.createElement('style')).textContent={}",
        json!(include_str!("../../static/people.css"))
    ))?;
    c.eval(include_str!("../../static/people.js"))?;
    c.wait("document.querySelectorAll('[data-person-menu]').length===2")?;
    c.eval("document.querySelector('.people-facets button:nth-child(2)').click()")?;
    c.wait("document.querySelectorAll('#people-panel li').length===1")?;
    c.eval("document.querySelector('.people-tabs button').focus()")?;
    key(&mut c, "ArrowRight", 39)?;
    c.wait("document.activeElement.dataset.key==='science' && document.activeElement.ariaSelected==='true'")?;
    for (row, action) in [
        (".people-trade", "POST"),
        ("aside section:first-child", "DELETE"),
    ] {
        c.eval(&format!(
            "document.querySelector('{row} [data-person-menu]').scrollIntoView({{block:'center'}})"
        ))?;
        pointer(&mut c, &format!("{row} [data-person-menu]"), false)?;
        visible(&mut c, "#people-watch-menu")?;
        c.wait("document.activeElement.matches('[role=menuitem]')")?;
        key(&mut c, "Escape", 27)?;
        c.wait("document.activeElement.matches('[data-person-menu][aria-expanded=false]')")?;
        key(&mut c, "Enter", 13)?;
        c.wait("document.activeElement.matches('[role=menuitem]')")?;
        assert_eq!(
            c.eval("document.activeElement.classList.contains('danger')")?,
            action == "DELETE"
        );
        key(&mut c, "Enter", 13)?;
        c.wait(&format!("calls.at(-1)==='{action} /api/people/1/trade-watch' && document.querySelector('#people-watch-menu').hidden"))?;
    }
    assert!(c.errors.is_empty(), "{:?}", c.errors);
    Ok(())
}
