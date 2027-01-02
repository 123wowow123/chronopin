use super::*;

// Capture navigation in the browser so no checkout can leave the test tab.
#[test]
#[ignore = "requires Chrome"]
fn billing_controls() -> Result<()> {
    let mut c = Chrome::launch(0)?;
    c.eval(r#"
      document.body.innerHTML='<section data-billing><p role="status" data-failed="Retry" data-opening="Opening"></p></section>';
      window.box=document.querySelector('[data-billing]');
      window.feedback=box.firstChild;
      window.calls=[];
      window.links=[];
      window.options=[
        ['/api/billing/heavy/checkout','month',{plan:'month'}],
        ['/api/billing/heavy/checkout','subscription-cny',{plan:'subscription',currency:'cny'}],
        ['/api/billing/heavy/checkout','month-wechat',{plan:'month',method:'wechat'}],
        ['/api/premium/checkout','usd',{}],
        ['/api/bundle/checkout','cny',{currency:'cny'}],
        ['/api/billing/checkout','wechat',{method:'wechat'}],
        ['/api/billing/portal','',{}],
        ['/api/premium/portal','',{}],
        ['/api/billing/heavy/portal','',{}]
      ];
      for(const [endpoint,option] of options){
        const b=document.createElement('button');
        b.dataset.bill=endpoint;b.dataset.option=option;box.append(b);
      }
      box.insertAdjacentHTML('beforeend','<button disabled data-bill="/api/premium/checkout">Off</button>');
      window.controls=[...box.querySelectorAll('button:enabled')];
      window.fetch=async(path,init)=>{
        calls.push([path,init.method,JSON.parse(init.body),init.credentials,init.redirect]);
        return new Promise(resolve=>{window.answer=(code,url)=>resolve(new Response(JSON.stringify({url}),{status:code}))});
      };
      void 0
    "#)?;
    let client = include_str!("../../src/pages/special/plans.js");
    c.eval(&format!(
        "((location)=>{{{client}\n}})({{pathname:'/heavy-use',assign:url=>links.push(url)}})"
    ))?;
    let result = c.eval(r#"(async()=>{
      for(const [i,b] of controls.entries()){
        const [path,option,body]=options[i];
        b.click();b.click();
        if(!controls.every(c=>c.disabled)||feedback.textContent!=='Opening'||calls.length!==1)return 'duplicate';
        if(JSON.stringify(calls.pop())!==JSON.stringify([path,'POST',body,'same-origin','error']))return option+' request';
        const target=path.endsWith('/portal')?'https://billing.stripe.com/test':'https://checkout.stripe.com/test';
        answer(200,target);await new Promise(r=>setTimeout(r,5));
        if(links.pop()!==target)return option+' redirect';
        dispatchEvent(new PageTransitionEvent('pageshow',{persisted:true}));
        if(box.lastElementChild.disabled!==true||controls.some(c=>c.disabled))return 'restoration';
      }
      for(const [status,url] of [[409,''],[502,''],[200,'https://other.invalid'],[200,'https://billing.stripe.com/mismatch']]){
        controls[0].click();answer(status,url);await new Promise(r=>setTimeout(r,5));
        if(links.length||feedback.textContent!=='Retry'||controls[0]!==document.activeElement||controls[0].disabled)return 'recovery';
      }
      controls[0].click();answer(401,'');await new Promise(r=>setTimeout(r,5));
      return links.pop();
    })()"#)?;
    assert_eq!(result, "/login?redirect=%2Fheavy-use");
    Ok(())
}

#[tokio::test]
#[ignore = "requires the isolated browser fixture"]
async fn paid_landings() -> Result<()> {
    let fixture = fixture::layout().await?;
    let base = format!("http://127.0.0.1:{}", fixture.port);
    let mut c = Chrome::launch(fixture.port)?;
    for (path, selector) in [
        ("/premium/", "#membership"),
        ("/zh/premium", "#membership"),
        ("/heavy-use", "#pass-month"),
        ("/advertise/", ".ad-quote"),
    ] {
        c.call("Page.navigate", json!({"url":format!("{base}{path}")}))?;
        c.wait(&format!("location.pathname==='{}' && document.readyState==='complete' && !!document.querySelector('{selector}')",path.trim_end_matches('/')))?;
        for width in [1440, 820, 390, 320] {
            c.resize(width, 844)?;
            c.wait("document.documentElement.scrollWidth<=innerWidth+1 && [...document.querySelectorAll('.plan-table,.plan-intro,.plan-page article,.ad-quote')].every(x=>x.scrollWidth<=x.clientWidth+1)")?;
        }
        match selector {
            "#membership" => {
                assert_eq!(c.eval("new URL(document.querySelector('.plan-table a').href).searchParams.get('redirect')")?, "/profile#ad-free");
                assert_eq!(c.eval("new URL(document.querySelector('.plan-intro .plan-login').href).searchParams.get('redirect')")?, "/premium#membership");
            }
            "#pass-month" => {
                assert_eq!(c.eval("[...document.querySelectorAll('.plan-pair a')].map(a=>new URL(a.href).searchParams.get('redirect'))")?,json!(["/heavy-use#pass-month","/heavy-use#pass-subscription"]));
            }
            _ => {
                assert_eq!(
                    c.eval("[...document.querySelectorAll('.ad-packages a')].map(a=>a.pathname+a.search)")?,
                    json!(["/profile/ads?plan=1000","/profile/ads?plan=5000","/profile/ads?plan=monthly"])
                );
                c.wait("document.querySelector('.advertise figure img').naturalWidth>0 && document.querySelectorAll('.ad-days button').length===14")?;
                c.eval("document.querySelector('.ad-days button').click()")?;
                c.wait("document.querySelector('.ad-days + [role=status]').textContent.includes('Day 1 ')")?;
                for (n, expected) in [
                    (9000, "Check view count"),
                    (11500, "Check view count"),
                    (25000, "$43.75 once"),
                ] {
                    c.eval(&format!("(()=>{{const input=document.querySelector('.ad-quote input[name=views]');input.value={n};input.dispatchEvent(new Event('input'));}})()"))?;
                    assert_eq!(
                        c.eval("document.querySelector('.ad-quote output').textContent")?,
                        expected
                    );
                }
                c.eval("document.querySelector('.ad-quote button').click()")?;
                c.wait("location.pathname==='/login' && new URL(location.href).searchParams.get('redirect')==='/profile/ads?plan=custom&views=25000'")?;
            }
        }
    }
    if env::var_os("CHRONOPIN_BROWSER_DB_PORT").is_none() {
        return Ok(());
    }
    let auth=reqwest::Client::builder().no_proxy().build()?.post(format!("{base}/auth/local"))
        .json(&json!({"email":"readerpages@example.invalid","password":env::var("CHRONOPIN_FIXTURE_PASSWORD")?}))
        .send().await?.error_for_status()?.json::<Value>().await?;
    let token = auth["token"].as_str().ok_or("Missing reader")?;
    c.call("Network.setCookie",json!({"url":c.base,"name":"token","value":token,"httpOnly":true,"path":"/","sameSite":"Lax"}))?;
    for (plan, amount) in [
        ("1000", "$5"),
        ("5000", "$10"),
        ("monthly", "$20/month"),
        ("custom&views=25000", "$43.75"),
        ("custom&views=9999", "$17.50"),
    ] {
        c.call(
            "Page.navigate",
            json!({"url":format!("{base}/profile/ads?plan={plan}")}),
        )?;
        c.wait(&format!("location.search==='?plan={plan}' && document.readyState==='complete' && !!document.querySelector('#creative:not([hidden])') && document.querySelector('#ad-pay').textContent==='Checkout · {amount}'"))?;
    }
    for (path, selector) in [
        ("/profile#ad-free", "#ad-free"),
        ("/premium#membership", "#membership"),
        ("/heavy-use#pass-month", "#pass-month"),
    ] {
        c.call("Page.navigate", json!({"url":format!("{base}{path}")}))?;
        c.wait(&format!("document.readyState==='complete' && !!document.querySelector('{selector}:target button[data-bill]')"))?;
    }
    Ok(())
}

// Keep equivalent actions consistent across the different page stylesheets.
// No navigation or backend is required to exercise the button states.
#[test]
#[ignore = "requires Chrome"]
fn action_styles() -> Result<()> {
    let mut c = Chrome::launch(0)?;
    c.call("Page.bringToFront", json!({}))?;
    c.call(
        "Emulation.setEmulatedMedia",
        json!({"features":[{"name":"prefers-reduced-motion","value":"reduce"}]}),
    )?;
    let styles = concat!(
        include_str!("../../static/theme.css"),
        include_str!("../../static/chronopin.css"),
        include_str!("../../static/cards.css"),
        include_str!("../../static/profile.css"),
        include_str!("../../static/plans.css"),
        include_str!("../../static/market.css"),
        include_str!("../../static/trades.css"),
        include_str!("../../static/pin-discussion.css")
    );
    c.eval(&format!(
        "document.head.appendChild(document.createElement('style')).textContent={};void 0",
        json!(styles)
    ))?;
    c.eval(r##"
        document.body.innerHTML=`
          <div class="entry-actions"><a class="plan-login" href="#start">Start</a><a class="plan-login" href="#see">See pricing</a></div>
          <div class="profile-page"><form data-request="alert-delete"><button>Remove alert</button></form></div>
          <div class="listing-submit"><button disabled>Publish</button></div>
          <div id="comments"><form data-request="comment"><button>Post</button></form></div>
          <div class="workspace"><form class="filters"><button>Apply</button></form></div>
          <div id="dish-reviews"><button data-close-dish aria-label="Close">×</button></div>
          <div class="trade-page"><div data-own-symbols><span>TEST<button data-remove-ticker aria-label="Remove TEST">×</button></span></div></div>
          <div class="quick-actions"><button hidden>Hidden</button></div>`;
        window.firstAction=document.querySelector('.plan-login');
        window.styleCheck=()=>{
          const [primary,secondary,danger,disabled,comment,filter,close,ticker,hidden]=document.querySelectorAll('a,button');
          const css=e=>getComputedStyle(e);
          const red=e=>{const [r,,b]=css(e).color.match(/\d+/g).map(Number);return r>b};
          if (![primary,secondary,danger,disabled,comment,filter].every(el=>
            el.offsetHeight>=(innerWidth<640?44:42) && css(el).borderRadius===css(primary).borderRadius &&
            el.scrollWidth<=el.clientWidth+1)) return 'sizing';
          if (css(secondary).backgroundColor===css(primary).backgroundColor || !red(danger) ||
            css(primary).backgroundColor!==css(comment).backgroundColor ||
            css(filter).backgroundColor!==css(primary).backgroundColor) return 'action roles';
          if (hidden.offsetHeight || Number(css(disabled).opacity)>=1) return 'disabled or hidden';
          if (!red(ticker) || ![close,ticker].every(el=>el.offsetWidth>=(innerWidth<640?44:36)
            && el.offsetWidth===el.offsetHeight && getComputedStyle(el,'::before').maskImage!=='none')) return 'icons';
          return 'pass';
        };
        void 0
    "##)?;
    for width in [1440, 390, 320] {
        c.resize(width, 900)?;
        for theme in ["dark", "light", "cream"] {
            c.eval(&format!("document.documentElement.dataset.theme={theme:?}"))?;
            assert_eq!(c.eval("styleCheck()")?, "pass", "{theme} {width}");
        }
    }
    c.call(
        "Input.dispatchKeyEvent",
        json!({"type":"keyDown","key":"Tab","code":"Tab","windowsVirtualKeyCode":9}),
    )?;
    c.call(
        "Input.dispatchKeyEvent",
        json!({"type":"keyUp","key":"Tab","code":"Tab","windowsVirtualKeyCode":9}),
    )?;
    c.wait("firstAction.matches(':focus-visible') && getComputedStyle(firstAction).outlineStyle==='solid'")?;
    let pos=c.eval("(()=>{const r=firstAction.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()")?;
    let mut previous = c.eval("getComputedStyle(firstAction).backgroundColor")?;
    for event in ["mouseMoved", "mousePressed", "mouseReleased"] {
        c.call("Input.dispatchMouseEvent",json!({"type":event,"x":pos[0],"y":pos[1],"button":if event=="mouseMoved"{"none"}else{"left"},"buttons":if event=="mousePressed"{1}else{0}}))?;
        let color = c.eval("getComputedStyle(firstAction).backgroundColor")?;
        assert_ne!(color, previous, "{event}");
        previous = color;
        assert_eq!(c.eval("(()=>{const r=firstAction.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()")?,pos);
        assert_eq!(
            c.eval("getComputedStyle(firstAction).textDecorationLine")?,
            "none"
        );
    }
    Ok(())
}
