//! Real pointer and keyboard interactions against the disposable pages.rs
//! fixture. The Chrome harness blocks writes and non-loopback requests.
//! Inspect external share destinations without following any of them.
use super::*;

const MENU: &str = ".pin-story .card-menu[data-menu-pin='994001']";
const LIKE: &str = ".pin-story [data-like-picker]";
const SHARE: &str = "#pin-actions [data-action=share]";
const FILTERS: &str = ".timeline-controls > summary";
const CLOUD: &str = ".timeline-controls [data-cloud=tags]";
const SEARCH: &str = "#site-search";

fn key(c: &mut Chrome, name: &str, code: u8) -> Result<()> {
    for kind in ["keyDown", "keyUp"] {
        let mut event = json!({"type":kind,"key":name,"code":name,"windowsVirtualKeyCode":code});
        // Native button activation needs Enter's keypress, as in menus.rs.
        if name == "Enter" && kind == "keyDown" {
            event["text"] = json!("\r");
            event["unmodifiedText"] = json!("\r");
        }
        c.call("Input.dispatchKeyEvent", event)?;
    }
    Ok(())
}

fn load(c: &mut Chrome, path: &str, selector: &str) -> Result<()> {
    let url = format!("{}{path}", c.base);
    c.status = None;
    c.call("Page.navigate", json!({"url":url}))?;
    c.wait(&format!("location.href==={url:?} && document.readyState==='complete' && !!document.querySelector({selector:?})"))?;
    assert_eq!(c.status, Some(200), "Unexpected status at {path}");
    c.call("Page.bringToFront", json!({}))?;
    c.call(
        "Emulation.setFocusEmulationEnabled",
        json!({"enabled":true}),
    )?;
    c.eval("document.fonts.ready.then(()=>true)")?;
    Ok(())
}

fn visible(c: &mut Chrome, selector: &str) -> Result<()> {
    c.wait(&format!(
        r#"(()=>{{
        const e=document.querySelector({selector:?});
        if(!e)return false;
        const r=e.getBoundingClientRect();
        return r.width>0 && r.height>0 && r.x>=-1 && r.y>=-1 && r.right<=innerWidth+1 &&
          r.bottom<=innerHeight+1 && document.documentElement.scrollWidth<=innerWidth+1;
    }})()"#
    ))
}

// A Mac without a display link can leave transitions on ::before running
// indefinitely. Sample the actual end styles without changing the stylesheet.
fn finish_transitions(c: &mut Chrome, selector: &str) -> Result<()> {
    c.eval(&format!(
        r#"(()=>{{
        const el=document.querySelector({selector:?});
        for (const animation of el.getAnimations({{subtree:true}})) {{
            if (animation instanceof CSSTransition) animation.finish();
        }}
        return true;
    }})()"#
    ))?;
    Ok(())
}

// Check hit testing before synthesizing input. A covered button should fail
// even if clicking it through a DOM method would work.
fn hover(c: &mut Chrome, selector: &str) -> Result<Value> {
    let coords=c.eval(&format!(r#"(async()=>{{
        const node=document.querySelector({selector:?});
        if (!node) return null;
        if (node.closest('.pin-story,dialog,.panel-body,#photos')) node.scrollIntoView({{block:'center',inline:'nearest',behavior:'instant'}});
        // Chrome updates pointer hit-testing on paint after a scroll.
        await new Promise(requestAnimationFrame);
        const r=node.getBoundingClientRect(), x=r.left+r.width/2, y=r.top+r.height/2;
        const hit=document.elementFromPoint(x,y);
        return node.contains(hit)?[x,y]:{{x,y,hit:hit?.tagName,cls:hit?.className}};
    }})()"#))?;
    if !coords.is_array() {
        return Err(format!("Target {selector} missing or covered: {coords}").into());
    }
    c.call(
        "Input.dispatchMouseEvent",
        json!({"type":"mouseMoved","x":coords[0],"y":coords[1]}),
    )?;
    if let Err(e) = c.wait(&format!(
        "document.querySelector({selector:?}).matches(':hover')"
    )) {
        let actual = c.eval(&format!(r#"(()=>{{
            const button=document.querySelector({selector:?}), [x,y]={coords};
            const top=document.elementFromPoint(x,y);
            return {{target:button?.getBoundingClientRect().toJSON(),x,y,scrollY,
                hit:top?.tagName,cls:top?.className,hover:Array.from(document.querySelectorAll(':hover'),e=>e.className)}};
        }})()"#))?;
        return Err(format!("{e}, pointer inspection {actual}").into());
    }
    finish_transitions(c, selector)?;
    Ok(coords)
}

fn press(c: &mut Chrome, selector: &str) -> Result<Value> {
    let coords = hover(c, selector)?;
    c.call("Input.dispatchMouseEvent",json!({"type":"mousePressed","button":"left","buttons":1,"clickCount":1,"x":coords[0],"y":coords[1]}))?;
    c.wait(&format!(
        "document.querySelector({selector:?}).matches(':active')"
    ))?;
    finish_transitions(c, selector)?;
    Ok(coords)
}

fn release(c: &mut Chrome, coords: &Value) -> Result<()> {
    c.call("Input.dispatchMouseEvent",json!({"type":"mouseReleased","button":"left","buttons":0,"clickCount":1,"x":coords[0],"y":coords[1]}))?;
    Ok(())
}

fn click(c: &mut Chrome, selector: &str) -> Result<()> {
    let coords = press(c, selector)?;
    release(c, &coords)
}

// The filter header paints the inset pseudo-element, while pin menu rows
// paint themselves. Verify their actual highlighted and pressed colors.
fn painted_click(c: &mut Chrome, selector: &str, inset: bool) -> Result<()> {
    let style = format!(
        "getComputedStyle(document.querySelector({selector:?}),{}).backgroundColor",
        if inset { "'::before'" } else { "null" }
    );
    hover(c, selector)?;
    c.wait(&format!("{style}!=='rgba(0, 0, 0, 0)'"))?;
    let normal = c.eval(&style)?;
    let coords = press(c, selector)?;
    let pressed = c.eval(&style)?;
    assert_ne!(normal, pressed, "No color change on press for {selector}");
    release(c, &coords)
}

fn dismiss_pin(c: &mut Chrome, trigger: &str) -> Result<()> {
    key(c, "Escape", 27)?;
    c.wait(&format!(
        r#"!document.querySelector('#pin-actions') &&
        document.activeElement===document.querySelector({trigger:?}) &&
        document.activeElement.ariaExpanded==='false' &&
        !document.activeElement.hasAttribute('aria-controls')"#
    ))
}

fn pin_menu(c: &mut Chrome, member: bool) -> Result<()> {
    load(c, "pin/994001/first-page", MENU)?;
    if member {
        c.wait("!!document.querySelector('#inbox')")?;
    } else {
        assert_eq!(c.eval("!!document.querySelector('#inbox')")?, false);
    }
    painted_click(c, MENU, false)?;
    visible(c, "#pin-actions[role=menu]")?;
    super::visual::panel(c, "pin-menu", "#pin-actions")?;
    c.wait("document.querySelector('.pin-story .card-menu').ariaExpanded==='true' && document.activeElement.matches('#pin-actions [data-action=share]')")?;
    if member {
        c.wait("!!document.querySelector('#pin-actions [data-action=interest]')")?;
        key(c, "ArrowDown", 40)?;
        c.wait("document.activeElement.matches('[data-action=interest]:focus-visible') && getComputedStyle(document.activeElement).backgroundColor!=='rgba(0, 0, 0, 0)'")?;
        key(c, "Home", 36)?;
        c.wait("document.activeElement.matches('[data-action=share]')")?;
    } else {
        assert_eq!(
            c.eval("document.querySelectorAll('#pin-actions [role=menuitem]').length")?,
            1
        );
    }
    painted_click(c, SHARE, false)?;
    visible(c, "#pin-actions .share-buttons")?;
    super::visual::panel(c, "share", "#pin-actions")?;
    c.wait(r#"(()=>{
        const items=[...document.querySelectorAll('#pin-actions [data-share]')];
        if (items.map(x=>x.dataset.share).join(',')!=='sms,whatsapp,facebook,x,reddit,linkedin,email,copy') return false;
        const url=location.origin+'/pin/994001/first-page';
        if (items[0].protocol!=='sms:' || new URL(items[0].href).searchParams.get('body')!==url) return false;
        return items.every(x=>x.getAttribute('role')==='menuitem' && x.querySelector('svg') &&
          (x.tagName==='BUTTON' ? x.dataset.share==='copy' :
           decodeURIComponent(x.href).includes(url) &&
           (x.protocol!=='https:' || (x.target==='_blank' && x.relList.contains('noopener')))));
    })()"#)?;
    key(c, "ArrowDown", 40)?;
    c.wait("document.activeElement.matches('[data-share=reddit]:focus-visible')")?;
    key(c, "End", 35)?;
    c.wait("document.activeElement.matches('[data-share=copy]')")?;
    hover(c, "#pin-actions [data-share=whatsapp]")?;
    c.wait("getComputedStyle(document.querySelector('#pin-actions [data-share=whatsapp]')).backgroundColor!=='rgba(0, 0, 0, 0)'")?;
    dismiss_pin(c, MENU)?;

    // The reader can inspect a block confirmation and cancel. Never commit
    // it, even on the throwaway server.
    if member {
        key(c, "Enter", 13)?;
        c.wait("!!document.querySelector('#pin-actions [data-action=user]')")?;
        click(c, "#pin-actions [data-action=user]")?;
        c.wait("document.activeElement.matches('#pin-actions [data-action=confirm].danger')")?;
        click(c, "#pin-actions [data-action=cancel]")?;
        c.wait("!document.querySelector('#pin-actions') && document.activeElement.matches('.pin-story .card-menu')")?;
    }
    Ok(())
}

fn reactions(c: &mut Chrome, member: bool) -> Result<()> {
    let before = c.eval(&format!(
        r#"(()=>{{
       const b=document.querySelector({LIKE:?});
       b.scrollIntoView({{block:'center',behavior:'instant'}});
       b.focus({{preventScroll:true}});
       return b.getAttribute('aria-pressed');
    }})()"#
    ))?;
    key(c, "ArrowUp", 38)?;
    if !member {
        assert_eq!(c.eval("!document.querySelector('#pin-actions') && document.querySelector('.pin-story [data-like-picker]').ariaExpanded==='false'")?,true,"Signed-out reaction picker must stay closed");
        return Ok(());
    }
    visible(c, "#pin-actions.reaction-options[role=group]")?;
    // Verify the real symbols, then mark their positions for the snapshot.
    // Host emoji fonts vary between monochrome and full-color glyphs.
    let symbols = c.eval(r#"[...document.querySelectorAll('#pin-actions button[data-reaction] span')].map(s=>s.checkVisibility({visibilityProperty:true,opacityProperty:true}) && s.offsetWidth>0 && s.textContent)"#)?;
    assert_eq!(symbols, json!(["❤️", "😆", "😮", "😢", "😡", "👍"]));
    c.eval("[...document.querySelectorAll('#pin-actions button[data-reaction] span')].forEach(s=>{s.textContent='';s.style.cssText='width:.75em;height:.75em;background:currentColor;border-radius:50%'})")?;
    super::visual::panel(c, "reactions", "#pin-actions")?;
    c.eval(&format!("[...document.querySelectorAll('#pin-actions button[data-reaction] span')].forEach((s,i)=>{{s.removeAttribute('style');s.textContent={symbols}[i]}})"))?;
    c.wait(r#"[...document.querySelectorAll('#pin-actions button[data-reaction]')].map(b=>b.dataset.reaction).join(',')==='love,haha,wow,sad,angry,like'"#)?;
    key(c, "Home", 36)?;
    key(c, "ArrowLeft", 37)?;
    c.wait("document.activeElement.matches('[data-reaction=like]:focus-visible')")?;
    hover(c, "#pin-actions [data-reaction=wow]")?;
    c.wait(
        r#"(()=>{
        const b=document.querySelector('#pin-actions [data-reaction=wow]');
        const tip=getComputedStyle(b,'::before').content;
        const transform=getComputedStyle(b.querySelector('span')).transform;
        return tip.includes(b.getAttribute('aria-label')) &&
          transform!=='none' && new DOMMatrixReadOnly(transform).a>1;
    })()"#,
    )?;
    dismiss_pin(c, LIKE)?;
    // Exercise the 400ms long press with a held physical button. Release
    // over the trigger so no particular reaction can be selected.
    let point = press(c, LIKE)?;
    visible(c, "#pin-actions.reaction-options")?;
    release(c, &point)?;
    dismiss_pin(c, LIKE)?;
    assert_eq!(
        c.eval(&format!(
            "document.querySelector({LIKE:?}).getAttribute('aria-pressed')"
        ))?,
        before
    );
    Ok(())
}

fn suggestions(c: &mut Chrome, member: bool) -> Result<()> {
    load(c, "?panel-test=suggestions", "[data-navbar] #site-search")?;
    if member {
        visible(c, "[data-saved-toggle]")?;
        click(c, "[data-saved-toggle]")?;
        visible(c, ".saved-search-menu[role=dialog]")?;
        c.wait(
            "!!document.querySelector('.saved-search-menu a[href$=\"/profile/search-alerts\"]')",
        )?;
        key(c, "Escape", 27)?;
        c.wait("document.querySelector('.saved-search-menu').hidden && document.activeElement.matches('[data-saved-toggle]')")?;
    } else {
        assert_eq!(
            c.eval("!!document.querySelector('[data-saved-toggle]')")?,
            false
        );
    }
    click(c, SEARCH)?;
    c.call("Input.insertText", json!({"text":"Page Works"}))?;
    visible(c, "#search-suggestions:not([hidden])")?;
    super::visual::panel(c, "suggestions", "#search-suggestions")?;
    c.wait(
        r#"(()=>{
       const option=document.querySelector('#search-suggestions [data-kind=company]');
       return option?.textContent.includes('Page Works') &&
         option.getAttribute('role')==='option' && !!option.querySelector('.suggestion-icon') &&
         !!document.querySelector('#search-suggestions [role=presentation]') &&
         document.querySelector('#site-search').ariaExpanded==='true';
    })()"#,
    )?;
    key(c, "ArrowDown", 40)?;
    c.wait(r#"(()=>{
        const target=document.getElementById(document.querySelector('#site-search').getAttribute('aria-activedescendant'));
        return target?.matches('#search-suggestions [role=option][aria-selected=true]') &&
          getComputedStyle(target).backgroundColor!=='rgba(0, 0, 0, 0)';
    })()"#)?;
    hover(c, "#search-suggestions [data-kind=company]")?;
    c.wait(
        "document.querySelector('#search-suggestions [data-kind=company]').ariaSelected==='true'",
    )?;
    key(c, "Escape", 27)?;
    c.wait("document.querySelector('#search-suggestions').hidden && document.activeElement.matches('#site-search[aria-expanded=false]') && !document.activeElement.hasAttribute('aria-activedescendant')")?;
    Ok(())
}

fn open_filters(c: &mut Chrome, mobile: bool) -> Result<()> {
    if mobile {
        c.wait("!!document.querySelector('#site-menu .timeline-controls')")?;
        click(c, "[data-navbar] > .nav-menu-trigger")?;
        c.wait("document.querySelector('#site-menu').matches(':modal') && !document.querySelector('#site-menu').getAnimations().length")?;
    }
    painted_click(c, FILTERS, true)?;
    c.wait("document.querySelector('.timeline-controls').open")?;
    Ok(())
}

fn close_filters(c: &mut Chrome, mobile: bool) -> Result<()> {
    click(c, FILTERS)?;
    c.wait("!document.querySelector('.timeline-controls').open")?;
    if mobile {
        key(c, "Escape", 27)?;
        c.wait("!document.querySelector('#site-menu').open")?;
    }
    Ok(())
}

fn cloud(c: &mut Chrome, mobile: bool) -> Result<()> {
    // Fail only the initial tag read. Typing must preserve the retry action,
    // and retry must reapply the search against the real response.
    c.eval(
        r#"(()=>{
        const fetchTerms=window.fetch;
        window.fetch=(url,options)=>{
            if (!String(url).startsWith('/api/pins/tag-counts?')) return fetchTerms(url,options);
            window.fetch=fetchTerms;
            return Promise.resolve(new Response(null,{status:503}));
        };
    })()"#,
    )?;
    painted_click(c, CLOUD, true)?;
    visible(c, "dialog.panel-cloud[open]")?;
    let recovery = ".panel-cloud .results-feedback button";
    visible(c, recovery)?;
    super::visual::panel(c, "retry", ".panel-cloud")?;
    click(c, ".cloud-heading input")?;
    c.call(
        "Input.insertText",
        json!({"text":"no-tag-with-this-name-994001"}),
    )?;
    click(c, recovery)?;
    c.wait(r#"document.querySelector('.cloud-heading input').value==='no-tag-with-this-name-994001' &&
        document.querySelector('.panel-cloud [data-cloud-main] a[data-name="Page Guide"]')?.hidden &&
        !!document.querySelector('.panel-cloud .results-feedback button')"#)?;
    click(c, recovery)?;
    c.wait(
        "document.activeElement.matches('.cloud-heading input') && !document.activeElement.value",
    )?;
    c.wait(
        r#"document.querySelector('.panel-cloud').matches(':modal') &&
        document.querySelector('.panel-cloud #site-search')?.getBoundingClientRect().bottom <= 52 &&
        document.querySelector('.cloud-heading input').getBoundingClientRect().top >= 52 &&
        document.querySelector('.panel-cloud').scrollWidth <= document.querySelector('.panel-cloud').clientWidth+1 &&
        !document.querySelector('.panel-more,.panel-options') &&
        !!document.querySelector('.panel-cloud [data-cloud-main] a[data-name="Page Guide"]')"#,
    )?;
    let term = ".panel-cloud [data-cloud-main] a[data-name='Page Guide']";
    super::visual::panel(c, "tags", ".panel-cloud")?;
    hover(c, term)?;
    c.wait(
        r#"(()=>{
        const link=document.querySelector('.panel-cloud a[data-name="Page Guide"]');
        const url=new URL(link.href);
        return url.origin===location.origin && url.pathname==='/search' &&
          url.searchParams.get('q')==='pin:994001 tag:"Page Guide"' &&
          document.querySelector('.cloud-caption').textContent.includes('Page Guide') &&
          getComputedStyle(link).backgroundColor!=='rgba(0, 0, 0, 0)';
    })()"#,
    )?;
    for _ in 0..2 {
        click(c, ".panel-cloud nav [data-kind=categories]")?;
        c.wait(r#"document.querySelectorAll('.panel-cloud nav [aria-pressed=true]').length===1 &&
            document.querySelector('.panel-cloud nav [data-kind=categories]').ariaPressed==='true' &&
            document.querySelector('[data-cloud-main] a[data-name="Page Guide"]').hidden"#)?;
    }
    click(c, ".panel-cloud nav [data-kind=tags]")?;
    c.wait(
        r#"document.querySelectorAll('.panel-cloud nav [aria-pressed=true]').length===1 &&
        !document.querySelector('[data-cloud-main] a[data-name="Page Guide"]').hidden"#,
    )?;
    click(c, ".cloud-heading input")?;
    c.call(
        "Input.insertText",
        json!({"text":"no-tag-with-this-name-994001"}),
    )?;
    c.wait("document.querySelector('[data-cloud-count]').textContent==='0' && !!document.querySelector('.cloud-scroll [role=status]').textContent")?;
    c.wait(r#"Array.from(document.querySelectorAll('.panel-cloud nav button'))
        .filter(b=>b.getClientRects().length).map(b=>b.dataset.kind).join(',')==='tags,categories'"#)?;
    click(c, ".panel-cloud form[method=dialog] button")?;
    c.wait("!document.querySelector('.panel-cloud').open")?;
    painted_click(c, ".timeline-controls [data-cloud=country]", true)?;
    c.wait(
        r#"document.querySelector('.panel-cloud nav [data-kind=country]').ariaPressed==='true' &&
        Array.from(document.querySelectorAll('.panel-cloud nav button'))
        .filter(b=>b.getClientRects().length).map(b=>b.dataset.kind).join(',')==='country,city'"#,
    )?;
    click(c, ".panel-cloud nav [data-kind=city]")?;
    c.wait("document.querySelector('.panel-cloud nav [data-kind=city]').ariaPressed==='true' && !!document.querySelector('.cloud-world > svg path[d]')")?;
    super::visual::panel(c, "cities", ".panel-cloud")?;
    key(c, "Escape", 27)?;
    c.wait("!document.querySelector('.panel-cloud').open && !!document.querySelector('[data-navbar] #site-search')")?;
    assert_eq!(
        c.eval("document.querySelector('#site-menu').open")?,
        mobile,
        "Nested modal closed the drawer"
    );
    Ok(())
}

// A folded watched card must be promoted in place, even while the
// initial timeline alignment is still active. No real watches are changed.
fn calendar_buttons(c: &mut Chrome, mobile: bool) -> Result<()> {
    let script = c.call(
        "Page.addScriptToEvaluateOnNewDocument",
        json!({"source":r#"(() => {
            const original = window.fetch;
            window.fetch = (input,options) => {
                if(new URL(input.url || input,location.href).pathname==='/api/pins/week-ahead'){
                    return Promise.resolve(Response.json({pins:[{id:999777,allDay:true,utcStartDateTime:'2099-08-12T00:00:00Z'}]}));
                }
                return original(input,options);
            };
        })()"#}),
    )?;
    load(c, "?panel-test=calendar", "#timeline.enhanced .day.today")?;
    c.call(
        "Page.removeScriptToEvaluateOnNewDocument",
        json!({"identifier":script["identifier"]}),
    )?;
    visible(c, "[data-week-ahead]")?;
    c.eval(r#"(()=>{
        const today=document.querySelector('#timeline .day.today');
        today.style.marginTop='150px';
        const tags=today.querySelector('.day-tags');
        tags.innerHTML='<span class="day-chip date">01/01/2027</span><span class="day-chip countdown">1 day</span>'+
          ['Kwanzaa','Scotland’s Hogmanay','Japan’s New Year'].map(day=>'<span class="day-chip holiday"><span>'+day+'</span></span>').join('');
        const later=document.createElement('section');
        later.className='day future';
        later.dataset.day='2099-08-12';
        later.style.marginTop='1100px';
        later.innerHTML='<div class="rail"></div><div class="day-content"><div class="cards"><div hidden id="pin-999777" data-start="2099-08-12" data-priority="0,0,0"><article style="height:240px">Watched card</article></div></div><div class="day-more"><a href="/"><span></span></a></div></div>';
        document.querySelector('#timeline').append(later);
    })()"#)?;
    if mobile {
        c.wait(r#"(()=>{
            const tags=document.querySelector('.day.today .day-tags');
            return tags.scrollWidth>tags.clientWidth && [...tags.querySelectorAll('.holiday span')].every(span=>span.clientWidth>=span.scrollWidth-1);
        })()"#)?;
    }
    click(c, "[data-week-ahead]")?;
    c.wait(r#"(()=>{
        const card=document.querySelector('#pin-999777.week-target:not([hidden])');
        return card && card.getBoundingClientRect().top >= 52 && card.getBoundingClientRect().bottom <= innerHeight && location.search==='?panel-test=calendar';
    })()"#)?;
    click(c, "[data-go-today]")?;
    c.wait("Math.abs(document.querySelector('#timeline .day.today').getBoundingClientRect().top-60)<3 && !document.querySelector('.week-target,.panel-more,.panel-options')")?;
    Ok(())
}

fn search_alert(c: &mut Chrome) -> Result<()> {
    visible(c, "[data-saved-toggle]")?;
    click(c, "[data-saved-toggle]")?;
    visible(c, ".saved-search-menu[role=dialog]")?;
    c.wait("document.activeElement.matches('.saved-search-menu input[type=text]') && document.querySelectorAll('.saved-search-menu input[type=checkbox]').length===2")?;
    key(c, "Tab", 9)?;
    c.wait("document.activeElement.matches('.saved-search-menu input[type=checkbox]:focus-visible') && getComputedStyle(document.activeElement).outlineStyle!=='none'")?;
    // Isolate busy-state styling without issuing a save or delete.
    let disabled = c.eval(
        r#"(()=>{
        const save=document.querySelector('.saved-search-menu button:last-child');
        save.disabled=true;
        const css=getComputedStyle(save);
        const busy=save.matches(':disabled') && Number(css.opacity)<1 && css.cursor==='wait';
        save.disabled=false;
        return busy;
    })()"#,
    )?;
    assert_eq!(
        disabled, true,
        "Disabled save is indistinguishable from active save"
    );
    key(c, "Escape", 27)?;
    c.wait("document.querySelector('.saved-search-menu').hidden && document.activeElement.matches('[data-saved-toggle]')")?;
    Ok(())
}

fn search(c: &mut Chrome, mobile: bool, member: bool) -> Result<()> {
    load(c, "search?q=pin%3A994001&sort=relevance", ".search-sort")?;
    visible(c, ".search-sort a[aria-current=page]")?;
    c.wait(r#"document.querySelector('.search-sort [aria-current=page]').href.includes('sort=relevance') &&
      !!document.querySelector('[data-search-results=relevance] .pin-card[data-pin-id="994001"]')"#)?;
    if member {
        search_alert(c)?;
    }
    open_filters(c, mobile)?;
    c.wait(r#"(()=>{
       const ranges=[...document.querySelectorAll('.timeline-controls .panel-range input[type=range]')];
       return ranges.length===3 && ranges.every(r=>r.getAttribute('aria-label') && r.getAttribute('aria-valuetext') && r.getClientRects().length);
    })()"#)?;
    if c.eval("document.body.hasAttribute('data-slider-typing')")? == true {
        click(c, "[data-range=created_within] [data-edit-range]")?;
        c.wait("document.activeElement.matches('[data-range=created_within] .range-exact input')")?;
        c.call("Input.insertText", json!({"text":"9cats"}))?;
        key(c, "Enter", 13)?;
        c.wait("document.activeElement.matches('.range-exact input[aria-invalid=true]') && document.querySelector('[data-search-filters] select[name=created_within]').value===''")?;
        key(c, "Escape", 27)?;
        c.wait("document.activeElement.matches('[data-edit-range][aria-expanded=false]') && document.querySelector('.timeline-controls').open")?;
    }
    super::visual::panel(c, "filters", ".timeline-controls")?;
    cloud(c, mobile)?;
    close_filters(c, mobile)?;
    let date = ".search-sort a[href*='sort=date']";
    hover(c, date)?;
    c.wait(
        r#"(()=>{
        const links=document.querySelectorAll('.search-sort a');
        const [active,hover]=Array.from(links,a=>getComputedStyle(a).backgroundColor);
        return hover!=='rgba(0, 0, 0, 0)' && active!==hover;
    })()"#,
    )?;
    click(c, date)?;
    c.wait(r#"new URL(location.href).searchParams.get('sort')==='date' &&
        document.readyState==='complete' &&
        !!document.querySelector('.search-sort [aria-current=page][href*="sort=date"]') &&
        !document.querySelector('[data-event-span]') && !!document.querySelector('[data-search-results=date]')"#)?;
    visible(c, ".search-sort")?;
    visible(c, "[data-go-today]")?;
    let separated = c.eval(
        r#"(()=>{
       const sort=document.querySelector('.search-sort').getBoundingClientRect();
       const today=document.querySelector('[data-go-today]').getBoundingClientRect();
       return sort.right<=today.left || sort.bottom<=today.top;
    })()"#,
    )?;
    assert_eq!(separated, true, "Sort capsule obscured Today");
    Ok(())
}

// The Predictions switch narrows this GET query only. A reload should
// reopen the desktop filters, reflect the selection and preserve the term.
fn watched(c: &mut Chrome) -> Result<()> {
    load(
        c,
        "search?q=pin%3A994001&sort=relevance&f=watch",
        "form .panel-switch",
    )?;
    open_filters(c, false)?;
    c.wait("document.querySelector('form .panel-switch[role=switch]').ariaChecked==='true'")?;
    painted_click(c, "form .panel-switch", true)?;
    c.wait(
        r#"(()=>{
        const p=new URLSearchParams(location.search);
        return document.readyState==='complete' && p.get('predicted')==='0' &&
            p.get('q')==='pin:994001' && p.get('f')==='watch' && p.get('sort')==='relevance' &&
            !!document.querySelector('.timeline-controls[open] form .panel-switch[aria-checked=false]');
    })()"#,
    )?;
    close_filters(c, false)
}

fn subscriptions(c: &mut Chrome, mobile: bool) -> Result<()> {
    for topic in ["company/page-works", "person/page-person", "tag/page-guide"] {
        load(c, topic, ".calendar-subscribe")?;
        let trigger = ".calendar-subscribe > summary";
        let first = ".calendar-subscribe [role=menuitem]";
        click(c, trigger)?;
        visible(c, ".calendar-subscribe [role=menu]")?;
        let feed = c.eval("document.querySelector('[data-calendar-copy]').dataset.calendarCopy")?;
        assert!(
            feed.as_str()
                .is_some_and(|v| v.ends_with(&format!("/api/calendar/{topic}.ics")))
        );
        assert_eq!(
            c.eval("document.querySelector('.calendar-subscribe [role=menuitem]').hostname")?,
            "calendar.google.com"
        );
        hover(c, first)?;
        key(c, "ArrowDown", 40)?;
        c.wait(
            "document.activeElement.matches('.calendar-subscribe [role=menuitem]:focus-visible')",
        )?;
        key(c, "ArrowDown", 40)?;
        c.wait("document.activeElement.matches('[data-calendar-copy]')")?;
        key(c, "Escape", 27)?;
        c.wait("!document.querySelector('.calendar-subscribe').open && document.activeElement.matches('.calendar-subscribe summary')")?;
        if !mobile {
            key(c, "Enter", 13)?;
            visible(c, ".calendar-subscribe [role=menu]")?;
            click(c, "#site-search")?;
            c.wait("!document.querySelector('.calendar-subscribe').open")?;
        }
    }
    Ok(())
}

fn listing_choices(c: &mut Chrome) -> Result<()> {
    load(c, "create?type=listing", ".listing-kinds")?;
    assert_eq!(
        c.eval("document.querySelectorAll('.listing-kinds a').length")?,
        4
    );
    hover(c, ".listing-kinds a")?;
    load(
        c,
        "create?type=listing&kind=item",
        "[data-listing-place] [role=combobox]",
    )?;
    c.wait(
        "document.querySelector('[data-listing-place] [role=combobox]').ariaExpanded==='false'",
    )?;
    c.eval("document.querySelector('[data-location-manual] summary').scrollIntoView({block:'center',behavior:'instant'})")?;
    click(c, "[data-location-manual] summary")?;
    c.wait("document.querySelector('[data-location-manual]').open")?;
    click(c, "[data-location-manual] summary")?;
    c.wait("!document.querySelector('[data-location-manual]').open")?;
    assert_eq!(
        c.eval("document.documentElement.scrollWidth<=innerWidth+1")?,
        true
    );
    Ok(())
}

fn user_options(c: &mut Chrome, mobile: bool) -> Result<()> {
    load(c, "search?q=user%3Apageadmin", ".search-profile .user-menu")?;
    if mobile {
        click(c, "[data-navbar] > .nav-menu-trigger")?;
        c.wait("document.querySelector('#site-menu').matches(':modal') && !document.querySelector('#site-menu').getAnimations().length")?;
    }
    // Check the real profile header plus narrow product cards with or
    // without a photo. The sparkline must never steal the title's column.
    let fits = c.eval(
        r#"(() => {
        const profile=document.querySelector('.search-context .search-profile');
        const trigger=profile.querySelector('.user-menu');
        const icon=trigger.querySelector('svg');
        const size=innerWidth<1024 ? 44 : 32;
        const center=el=>el.getBoundingClientRect().x + el.getBoundingClientRect().width/2;
        if(trigger.offsetHeight<size || trigger.offsetWidth<size ||
           Math.abs(center(trigger)-center(icon))>1 || profile.scrollWidth>profile.clientWidth+1)
          return 'profile controls';
        const product=document.createElement('section');
        product.className='company-panel company-products';
        product.innerHTML='<details class="company-product"><summary>'+
          '<span class="product-picture"><img alt=""></span><strong>Extended Product Name</strong>'+
          '<b>+0.22</b><small>28 pins</small><svg viewBox="0 0 104 22"></svg></summary></details>';
        profile.after(product);
        try {
          const row=product.querySelector('summary');
          const title=row.querySelector('strong');
          const picture=row.querySelector('.product-picture');
          const before=title.offsetWidth;
          if(picture.offsetWidth!==48 || before<row.clientWidth-85 ||
             row.scrollWidth>row.clientWidth+1) return 'product with photo';
          picture.replaceChildren();
          if(picture.offsetWidth || title.offsetWidth<before+48 ||
             row.scrollWidth>row.clientWidth+1) return 'product without photo';
          product.className='company-stock';
          product.innerHTML='<svg viewBox="-144 -32 800 248"><text x="30" y="24" text-anchor="end">123.45</text></svg>'+
            '<div><button>1M</button><button>6M</button><button>1Y</button></div>';
          const tick=product.querySelector('text');
          const pixels=parseFloat(getComputedStyle(tick).fontSize)*tick.getScreenCTM().a;
          if(pixels<10 || tick.getBoundingClientRect().left<product.getBoundingClientRect().left ||
             product.querySelector('button').offsetHeight<size) return 'stock axis or range';
          return true;
        } finally { product.remove() }
    })()"#,
    )?;
    assert_eq!(fits, true, "Sidebar geometry: {fits}");
    let trigger = ".search-profile .user-menu";
    click(c, trigger)?;
    visible(c, "#pin-actions [data-action=user]")?;
    click(c, "#pin-actions [data-action=user]")?;
    visible(c, "#pin-actions [data-action=cancel]")?;
    // Leave without submitting a block.
    key(c, "Escape", 27)?;
    c.wait("!document.querySelector('#pin-actions')")?;
    if mobile {
        c.wait("document.querySelector('#site-menu').open")?;
        key(c, "Escape", 27)?;
    }
    Ok(())
}

// Empty related results must not reserve space or move the photo controls
// when the viewport observer finishes loading them.
fn empty_related(c: &mut Chrome) -> Result<()> {
    let occupied = c.eval(r#"(() => {
        const section=document.querySelector('[data-related]');
        if (!section || section.querySelector('.pin-card')) return null;
        const style=getComputedStyle(section);
        return section.getBoundingClientRect().height+parseFloat(style.marginTop)+parseFloat(style.marginBottom);
    })()"#)?;
    assert_eq!(
        occupied.as_f64(),
        Some(0.0),
        "Empty related section takes up space"
    );
    Ok(())
}

// Manually supplied layout servers may lack venue data. Our disposable
// browser fixture always includes two menus and a reportable reader photo.
fn pin_extras(c: &mut Chrome) -> Result<()> {
    load(c, "pin/994001/first-page", ".pin-story")?;
    let required = env::var_os("CHRONOPIN_BROWSER_DB_PORT").is_some();
    if required {
        empty_related(c)?;
    }
    if required
        || c.eval("!!document.querySelector('#restaurant-menu .dish-tabs [role=tab]')")? == true
    {
        c.wait("document.querySelectorAll('#restaurant-menu .dish-tabs [role=tab]').length>=2")?;
        c.eval("document.querySelector('#restaurant-menu .dish-tabs [role=tab]').focus()")?;
        key(c, "End", 35)?;
        c.wait("document.activeElement.matches('.dish-tabs [role=tab][aria-selected=true]:last-child')")?;
        key(c, "Home", 36)?;
        c.wait("document.activeElement.matches('.dish-tabs [role=tab][aria-selected=true]:first-child')")?;
        println!("Restaurant menu tab navigation passed");
    }
    if required || c.eval("!!document.querySelector('#photos .reader-grid button')")? == true {
        if required {
            c.wait("!!document.querySelector('#photos .reader-grid .reader-show')")?;
            let position = c.eval(
                r#"(() => {
                const button=document.querySelector('#photos .reader-show');
                button.scrollIntoView({block:'center',behavior:'instant'});
                // On narrow screens the article references now follow the
                // photos. Reach the actual observer and compare document
                // coordinates so our own scroll cannot mask a layout shift.
                const top=button.getBoundingClientRect().top+scrollY;
                const related=document.querySelector('[data-related]');
                if (related.ariaBusy==='true') related.scrollIntoView({block:'nearest',behavior:'instant'});
                return top;
            })()"#,
            )?;
            c.wait("!!document.querySelector('[data-related][aria-busy=false][hidden] h2:not([hidden])')")?;
            empty_related(c)?;
            c.wait(&format!("Math.abs(document.querySelector('#photos .reader-show').getBoundingClientRect().top+scrollY-{position})<1"))?;
        }
        click(c, "#photos .reader-show")?;
        c.wait("document.querySelector('.reader-library').open")?;
        super::visual::panel(c, "library", ".reader-library")?;
        // The viewer keeps every photo mounted. A person cannot flag their own
        // upload, so open the first reportable photo when one is available.
        let index=c.eval("Math.max(0,[...document.querySelectorAll('.reader-viewer article')].findIndex(a=>a.querySelector('.photo-flag')))+1")?;
        click(
            c,
            &format!(".reader-library-grid button:nth-child({index})"),
        )?;
        c.wait("document.querySelector('.reader-viewer').open")?;
        super::visual::panel(c, "photo", ".reader-viewer")?;
        if required
            || c.eval(
                "!!document.querySelector('.reader-viewer article:not([hidden]) .photo-flag')",
            )? == true
        {
            click(c, ".reader-viewer article:not([hidden]) .photo-flag")?;
            visible(c, ".reader-viewer article:not([hidden]) [data-reason]")?;
            key(c, "Escape", 27)?;
            c.wait(
                "document.activeElement.matches('.reader-viewer article:not([hidden]) .photo-flag[aria-expanded=false]')",
            )?;
            println!("Reader photo report choices and dismissal passed");
        }
        key(c, "Escape", 27)?;
        c.wait("!document.querySelector('.reader-viewer').open")?;
        key(c, "Escape", 27)?;
        c.wait("!document.querySelector('.reader-library').open")?;
    }
    Ok(())
}

#[tokio::test]
#[ignore = "requires Chrome and the loopback pages.rs fixture"]
async fn interaction_states() -> Result<()> {
    let fixture = fixture::layout().await?;
    let port = fixture.port;
    let password = env::var("CHRONOPIN_FIXTURE_PASSWORD")?;
    let mut c = Chrome::launch(port)?;
    c.call("Page.bringToFront", json!({}))?;
    c.wait("document.readyState==='complete' && !!document.querySelector('[data-navbar]')")?;
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    for member in [false, true] {
        if member {
            let data = client
                .post(format!("{}auth/local", c.base))
                .json(&json!({"email":"readerpages@example.invalid","password":password}))
                .send()
                .await?
                .error_for_status()?
                .json::<Value>()
                .await?;
            let token = data["token"].as_str().ok_or("Fixture login failed")?;
            c.call("Network.clearBrowserCookies", json!({}))?;
            c.call("Network.setCookie",json!({"url":c.base,"name":"token","value":token,"httpOnly":true,"path":"/","sameSite":"Lax"}))?;
        }
        for width in [1440, 390] {
            let mobile = width < 1024;
            let theme = if mobile == member { "dark" } else { "light" };
            println!("Panel interactions at {width}px, {theme}, member={member}");
            c.resize(width, 844)?;
            c.eval(&format!(
                "localStorage.setItem('chronopin-theme',{theme:?})"
            ))?;
            suggestions(&mut c, member)?;
            assert_eq!(c.eval("document.documentElement.dataset.theme")?, theme);
            pin_menu(&mut c, member)?;
            reactions(&mut c, member)?;
            search(&mut c, mobile, member)?;
            if member {
                calendar_buttons(&mut c, mobile)?;
                listing_choices(&mut c)?;
                user_options(&mut c, mobile)?;
                pin_extras(&mut c)?;
            } else {
                subscriptions(&mut c, mobile)?;
            }
            if member && !mobile {
                watched(&mut c)?;
            }
            assert!(
                c.errors.is_empty(),
                "Unhandled JavaScript errors: {:?}",
                c.errors
            );
        }
    }
    Ok(())
}
