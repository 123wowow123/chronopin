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
          if (node.closest('dialog,.nav-weather-scroll,.nav-account-body')) node.scrollIntoView({{block:'center',behavior:'instant'}});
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
          return e.matches(':active') && Number.parseFloat(getComputedStyle(e).scale)<1;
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

fn desktop(c: &mut Chrome, role: &str) -> Result<()> {
    c.resize(1440, 844)?;
    c.wait(
        r#"!!document.querySelector('[data-navbar] [data-view="timeline"][aria-current="page"]') &&
        !document.querySelector('[data-navbar] > .nav-menu-trigger').getClientRects().length"#,
    )?;
    if role == "guest" {
        pointer(c, WEATHER, true)?;
        visible(c, ".nav-weather-body")?;
        c.wait(r#"document.querySelectorAll('.nav-weather-links a.nav-row').length===9"#)?;
        // Disable the permission action during the check. Never request location.
        let disabled = c.eval(
            r#"(()=>{
          const b=document.querySelector('.nav-weather-body [data-locate-weather]');
          const was=b.disabled;
          b.disabled=true;
          const style=getComputedStyle(b);
          const ok=b.matches(':disabled') && Number(style.opacity)<1 && style.cursor==='wait';
          b.disabled=was;
          return ok;
        })()"#,
        )?;
        assert_eq!(disabled, true, "Forecast loading state");
        escape(c, WEATHER)?;
    } else {
        c.wait("!!document.querySelector('.nav-account [data-username]') && document.querySelector('.nav-account [data-username]').textContent!=='Account'")?;
        pointer(c, MESSAGES, true)?;
        visible(c, "#messages-menu .inbox-panel")?;
        pointer(c, BELL, true)?;
        visible(c, "#inbox .inbox-panel")?;
        c.wait("!document.querySelector('#messages-menu').open")?;
        escape(c, BELL)?;
        pointer(c, ACCOUNT, true)?;
        visible(c, ".nav-account-body")?;
        c.wait(r#"document.querySelector('.nav-account-body [data-watched]').ariaChecked==='false' &&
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
        escape(c, ACCOUNT)?;
    }
    // Opening via keyboard and pressing outside must work independently of the
    // mouse toggle. Escape above put focus back on this menu's own summary.
    key(c, "Enter", 13)?;
    c.wait("!!document.querySelector('[data-navbar] details[open]')")?;
    pointer(c, "#site-search", false)?;
    c.wait("!document.querySelector('[data-navbar] details[open]')")?;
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
    c.wait(
        r#"!!document.querySelector('#site-menu [data-view="timeline"][aria-current="page"]') &&
        !document.querySelector('[data-navbar] nav').getClientRects().length"#,
    )?;
    pointer(c, "#site-menu .timeline-controls > summary", false)?;
    c.wait("document.querySelector('#site-menu .timeline-controls').open")?;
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
    let Ok(port) = env::var("CHRONOPIN_LAYOUT_PORT") else {
        return Ok(());
    };
    let port: u16 = port.parse()?;
    let password = env::var("CHRONOPIN_FIXTURE_PASSWORD")?;
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let mut c = Chrome::launch(port)?;
    c.wait("document.readyState==='complete' && !!document.querySelector('[data-navbar]')")?;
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
        for theme in ["dark", "light"] {
            c.resize(1440, 844)?;
            c.eval(&format!(
                "localStorage.setItem('chronopin-theme',{theme:?})"
            ))?;
            let query = format!("?menus={role}-{theme}");
            c.call("Page.navigate", json!({"url":format!("{}{query}",c.base)}))?;
            c.wait(&format!("location.search==={query:?} && document.readyState==='complete' && document.documentElement.dataset.theme==={theme:?}"))?;
            c.eval("document.fonts.ready.then(()=>true)")?;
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
