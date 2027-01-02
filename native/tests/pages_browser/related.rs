//! Render the real page and lazy fragment. Keep writes inside the browser.
use super::*;

#[tokio::test]
#[ignore = "requires a loopback server seeded with the pages.rs fixture"]
async fn related_watch_after_login() -> Result<()> {
    let fixture = fixture::layout().await?;
    let mut c = Chrome::launch(fixture.port)?;
    let page = format!("{}pin/980101/spacing-sample-980101", c.base);
    // Exercise a real guest redirect and the same authenticated return signal
    // as the navbar. The browser harness allows only local GET requests.
    c.call(
        "Page.addScriptToEvaluateOnNewDocument",
        json!({"source": r#"
        const originalFetch=window.fetch;
        window.fetch=async(path,options={})=>{
          if(String(path).endsWith('/980101/related/cards') && !sessionStorage.failedRelated){
            sessionStorage.failedRelated='1';
            return new Response(null,{status:503});
          }
          if(path!=='/api/pins/980104/favorite' || options.method!=='POST')
            return originalFetch(path,options);
          if(!sessionStorage.mockLogin)return new Response(null,{status:401});
          sessionStorage.mockWrites=String(Number(sessionStorage.mockWrites||0)+1);
          return Response.json({hasFavorite:true,favoriteCount:1},{status:201});
        };
        document.addEventListener('DOMContentLoaded',()=>{
          if(sessionStorage.mockLogin)window.cpChatAccount=Promise.resolve(994002);
        });
        "#}),
    )?;
    for width in [1440, 390] {
        c.resize(width, 844)?;
        c.eval("sessionStorage.clear()")?;
        c.call("Page.navigate", json!({"url":page}))?;
        c.wait("document.readyState==='complete' && !!document.querySelector('[data-related]')")?;
        assert_eq!(
            c.eval("document.querySelector('[data-related]').getBoundingClientRect().top>innerHeight+400 && !document.querySelector('[data-related] article')")?,
            true
        );
        c.eval("document.querySelector('[data-related]').scrollIntoView()")?;
        c.wait(
            "!!document.querySelector('[data-related][aria-busy=false] .results-feedback button')",
        )?;
        c.eval("document.querySelector('[data-related] .results-feedback button').click()")?;
        c.wait("document.querySelectorAll('[data-related] article').length===5 && !document.querySelector('[data-related] .results-feedback')")?;
        c.eval(r#"document.querySelector('[data-toggle="/api/pins/980104/favorite"]').click()"#)?;
        c.wait("location.pathname==='/login' && !!document.querySelector('#login')")?;
        c.eval("sessionStorage.mockLogin='1'")?;
        c.call("Page.navigate", json!({"url":page}))?;
        // No manual scroll or click after returning from login.
        c.wait(r#"(()=>{
          const button=document.querySelector('[data-related] [data-toggle="/api/pins/980104/favorite"][aria-pressed="true"]');
          if(!button)return false;
          const rect=button.getBoundingClientRect();
          return rect.top>=0 && rect.bottom<=innerHeight;
        })()"#)?;
        assert_eq!(
            c.eval(
                "sessionStorage.mockWrites==='1' && !sessionStorage.getItem('chronopin.pin-action')"
            )?,
            true
        );
    }
    Ok(())
}

#[tokio::test]
#[ignore = "requires Chrome and the signed-in loopback timeline"]
async fn week_scroll_work() -> Result<()> {
    let server = fixture::layout().await?;
    let mut c = Chrome::launch(server.port)?;
    let reader = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()?
        .post(format!("{}auth/local", c.base))
        .json(&json!({"email":"readerpages@example.invalid","password":env::var("CHRONOPIN_FIXTURE_PASSWORD")?}))
        .send().await?.error_for_status()?.json::<Value>().await?;
    let token = reader["token"].as_str().ok_or("missing test reader")?;
    c.call("Network.setCookie",json!({"url":c.base,"name":"token","value":token,"httpOnly":true,"path":"/","sameSite":"Lax"}))?;
    c.call("Page.bringToFront", json!({}))?;
    c.call("Page.addScriptToEvaluateOnNewDocument",json!({"source":r#"(()=>{
      const original=window.fetch;
      window.weekCalls=0;
      window.fetch=async(input,options)=>{
        if(input==='/api/pins/999777/favorite')return Response.json({hasFavorite:true});
        if(new URL(input.url || input,location.href).pathname==='/api/pins/week-ahead'){
          window.weekCalls++;
          return Response.json({pins:weekCalls===1?[{id:999777,allDay:true,utcStartDateTime:'2099-08-12'}]:[]});
        }
        return original(input,options);
      };
    })()"#}))?;
    for width in [1440, 390] {
        c.resize(width, 844)?;
        c.call(
            "Page.navigate",
            json!({"url":format!("{}?week-work={width}",c.base)}),
        )?;
        c.wait(&format!("location.search==='?week-work={width}' && document.readyState==='complete' && !!document.querySelector('[data-week-ahead]:not([hidden])')"))?;
        // A watched pin can lie outside the loaded window. Reading the last
        // date of a long feed should need only a logarithmic number of rects.
        let reads = c.eval(
            r#"(()=>{
          const feed=document.createElement('main');
          let reads=0;
          for(let i=0;i<1024;i++){
            const day=document.createElement('section');
            day.className='day';
            day.getBoundingClientRect=()=>{reads++;return {bottom:56+i-1022};};
            feed.append(day);
          }
          return visibleDay(feed,56)===feed.lastElementChild ? reads : -1;
        })()"#,
        )?;
        assert!(
            (1..=11).contains(&reads.as_i64().unwrap()),
            "{width}: {reads}"
        );
        // A steady counter should not mutate while scrolling, nor should
        // remounting a card with an existing watch trigger another request.
        let changes = c.eval(
            r#"(async()=>{
          const week=document.querySelector('[data-week-ahead]');
          const marker=document.createElement('button');
          marker.dataset.toggle='/api/pins/999777/favorite';
          marker.id='mock-watch';
          document.querySelector('#timeline').append(marker);
          marker.setAttribute('aria-pressed','false');
          const frame=()=>new Promise(resolve=>requestAnimationFrame(resolve));
          await frame();
          let writes=0;
          const observer=new MutationObserver(records=>writes+=records.length);
          observer.observe(week,{attributes:true,childList:true,subtree:true});
          for(let i=0;i<3;i++){
            window.dispatchEvent(new Event('scroll'));
            await frame();
          }
          observer.disconnect();
          return [writes,weekCalls];
        })()"#,
        )?;
        assert_eq!(changes, json!([0, 1]), "counter work at {width}");
        c.eval("document.getElementById('mock-watch').click()")?;
        c.wait("weekCalls===2 && document.querySelector('[data-week-ahead]').hidden")?;
    }
    Ok(())
}
