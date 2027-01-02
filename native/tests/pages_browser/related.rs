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
