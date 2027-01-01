// Exercise the production campaign controls and client with a private,
// in-memory fixture. No server, checkout, or translation provider is used.
use super::*;

mod ui {
    include!("../../src/pages/ads/ui.rs");
}

const SETUP: &str = r##"(()=>{
  const admin=document.querySelector('#campaigns').dataset.admin==='true';
  const base=admin?'/api/admin/sponsored-ads':'/api/advertise/ads';
  window.toggles={
    rows:['draft','active','paused','in_review','completed'].map((status,index)=>({
      id:index+1,status,autoTranslate:index!==1,userId:7,title:'Fixture '+status,
      url:'https://campaign.invalid/start',body:'Example',impressionsBought:1000,
      priceCents:500,impressionsServed:0,plan:'one_time'
    })),
    errors:[], writes:[], fail:0, hold:false, release:null
  };
  window.setting=id=>document.querySelector('[data-translation-switch="'+id+'"]');
  window.creativeSwitch=document.querySelector('#creative [role=switch]');
  window.submitCampaign=document.querySelector('#creative button');
  window.message=document.getElementById('ad-message');
  window.editControl=id=>[...setting(id).closest('section').querySelectorAll('button')].find(b=>b.textContent==='Edit');
  window.fetch=async(path,init)=>{
    const state=toggles, ok=value=>new Response(JSON.stringify(value));
    if(init.method==='GET'&&path.startsWith(base+'?')){
      const filter=new URLSearchParams(path.split('?')[1]).get('status');
      return ok(state.rows.filter(row=>!filter||row.status===filter));
    }
    const row=state.rows.find(row=>path===base+'/'+row.id);
    if(!row||init.method!=='PATCH'||init.mode!=='same-origin'||init.headers['Content-Type']!=='application/json'){
      state.errors.push(path);
      throw Error('Unexpected request');
    }
    const body=JSON.parse(init.body);
    state.writes.push({id:row.id,body});
    if(typeof body.autoTranslate!=='boolean'||(!admin&&row.status!=='draft'&&Object.keys(body).length!==1)){
      state.errors.push(body);
      return new Response('{}',{status:422});
    }
    if(state.hold)await new Promise(resolve=>{state.release=()=>{state.hold=false;resolve()}});
    if(state.fail){
      const status=state.fail;state.fail=0;
      return new Response('{}',{status});
    }
    row.autoTranslate=body.autoTranslate;
    return ok(row);
  };
})()"##;

#[test]
#[ignore = "requires Chrome"]
fn translation_switches() -> Result<()> {
    for admin in [false, true] {
        let mut c = Chrome::launch(0)?;
        c.resize(if admin { 1280 } else { 390 }, 844)?;
        let markup = ui::controls(admin);
        c.eval(&format!(
            "document.body.innerHTML={}",
            json!(markup.split("<script").next().unwrap())
        ))?;
        c.eval(&format!(
            "document.head.appendChild(document.createElement('style')).textContent={}",
            json!(include_str!("../../static/chronopin.css"))
        ))?;
        c.eval(SETUP)?;
        c.eval(include_str!("../../static/advertiser.js"))?;
        c.wait("document.querySelectorAll('#ad-list input[role=switch]').length===5")?;
        assert_eq!(c.eval("!!editControl(2)")?, admin);
        if !admin {
            c.eval(&format!(
                "document.head.appendChild(document.createElement('style')).textContent={}",
                json!(include_str!("../../static/profile.css"))
            ))?;
            c.eval("document.querySelector('#ad-new').click()")?;
            c.wait("document.querySelector('#ad-preview b').textContent==='Sample Bagel Shop'")?;
            c.eval(
                r#"(()=>{
              const fields=document.querySelector('#creative').elements;
              fields.namedItem('title').value='A <test> headline';
              fields.url.value='javascript:alert(1)';
              fields.url.dispatchEvent(new Event('input',{bubbles:true}));
            })()"#,
            )?;
            c.wait("[...document.querySelectorAll('#ad-preview a')].every(a=>!a.hasAttribute('href')&&a.querySelector('b').textContent==='A <test> headline')&&toggles.writes.length===0")?;
            c.wait("document.querySelector('#ad-preview').getBoundingClientRect().bottom<=document.querySelector('#creative').getBoundingClientRect().top")?;
            c.resize(1440, 900)?;
            c.wait("document.querySelector('#ad-preview').getBoundingClientRect().left>=document.querySelector('#creative').getBoundingClientRect().right")?;
            c.resize(390, 844)?;
        }
        assert_eq!(
            c.eval(r#"['.heic','.heif','image/jpeg','image/png','image/webp'].every(type=>document.querySelector('#ad-list input[type=file]').accept.split(',').includes(type))"#)?,
            true
        );
        assert_eq!(c.eval("setting(1).checked&&!setting(2).checked")?, true);
        c.eval("editControl(1).click();toggles.hold=true;setting(1).click();setting(1).click();submitCampaign.click()")?;
        c.wait("setting(1).disabled && creativeSwitch.disabled && submitCampaign.disabled && !!toggles.release")?;
        assert_eq!(
            c.eval("toggles.writes")?,
            json!([{"id":1,"body":{"autoTranslate":false}}])
        );
        c.eval("toggles.release()")?;
        c.wait("!setting(1).disabled && !creativeSwitch.checked && !submitCampaign.disabled && message.textContent==='Saved.'")?;
        // A rejected switch rolls back to the most recently confirmed value.
        c.eval("toggles.fail=403;setting(1).click()")?;
        c.wait("!setting(1).disabled && !setting(1).checked && !creativeSwitch.checked && message.textContent.includes('permissions')")?;
        c.eval("setting(2).click()")?;
        c.wait("setting(2).checked&&!setting(2).disabled&&toggles.rows[1].autoTranslate&&!creativeSwitch.checked")?;
        c.eval("toggles.fail=503;setting(2).click()")?;
        c.wait(
            "setting(2).checked&&!setting(2).disabled&&message.textContent.includes('unavailable')",
        )?;
        for n in 3..=5 {
            c.eval(&format!("setting({n}).click()"))?;
            c.wait(&format!(
                "!setting({n}).disabled&&!setting({n}).checked&&!toggles.rows[{n}-1].autoTranslate"
            ))?;
        }
        // An ordinary draft edit must carry a JSON boolean in both interfaces.
        c.eval("creativeSwitch.click();submitCampaign.click()")?;
        c.wait("document.getElementById('creative').hidden && setting(1).checked && !submitCampaign.disabled")?;
        assert_eq!(c.eval("toggles.writes.at(-1).body.autoTranslate")?, true);
        assert_eq!(c.eval("toggles.writes.at(-1).body.title")?, "Fixture draft");
        assert_eq!(
            c.eval("toggles.writes.slice(0,-1).every(w=>Object.keys(w.body).length===1)")?,
            true
        );
        assert_eq!(
            c.eval("toggles.rows.map(row=>row.autoTranslate)")?,
            json!([true, true, false, false, false])
        );
        assert_eq!(c.eval("toggles.errors")?, json!([]));
        assert!(c.errors.is_empty(), "{:?}", c.errors);
    }
    Ok(())
}
