//! Drive the shipped admin controls with deterministic, in-memory save responses.
use super::*;

#[test]
#[ignore = "Requires a local Chrome binary"]
fn confidence_threshold() -> Result<()> {
    let mut c = Chrome::launch(0)?;
    c.eval(r#"document.body.innerHTML='<form data-setting="timeline-confidence" data-scores="[[20,3],[70,2],[null,4]]"><fieldset disabled><div></div><button disabled>Save</button></fieldset><p role="status">Loading…</p></form>';
    window.q=s=>document.querySelector(s);
    window.range=()=>q('input[type=range]');
    window.toggle=()=>q('[role=switch]');
    window.number=()=>q('[name=threshold]');
    window.resetButton=()=>q('button[type=button]');
    window.changes=[];
    window.fetch=async(url,init)=>{
      if(url!=='/api/admin/timeline-confidence')throw Error(url);
      if(init.method==='PUT'){
        changes.push(JSON.parse(init.body));
        if(changes.length===1)return {ok:false,status:503};
        return {ok:true,json:async()=>JSON.parse(init.body)};
      }
      return {ok:true,json:async()=>({enabled:true,threshold:70})};
    };"#)?;
    c.eval(include_str!("../../static/dashboard.js"))?;
    c.wait("range()?.value==='70' && q('button').disabled && resetButton().hidden && q('output').value.startsWith('3 of 9')")?;
    c.eval("range().focus()")?;
    for kind in ["keyDown", "keyUp"] {
        c.call(
            "Input.dispatchKeyEvent",
            json!({"type":kind,"key":"ArrowRight","code":"ArrowRight","windowsVirtualKeyCode":39}),
        )?;
    }
    c.wait("number().value==='71' && range().ariaValueText==='71%' && q('output').value.startsWith('5 of 9') && !resetButton().hidden")?;
    c.eval("toggle().click()")?;
    c.wait("range().disabled && number().disabled && !q('button').disabled && q('output').value.startsWith('0 of 9')")?;
    c.eval("resetButton().click()")?;
    c.wait(
        "toggle().checked && !range().disabled && number().value==='70' && q('button').disabled",
    )?;
    c.eval("number().value=101;number().dispatchEvent(new Event('input'))")?;
    c.wait("q('button').disabled && range().value==='70'")?;
    c.eval("number().value=82;number().dispatchEvent(new Event('input'));q('button').click()")?;
    c.wait("range().value==='82' && q('[role=status]').textContent.includes('Unable') && !q('fieldset').disabled")?;
    c.eval("q('button').click()")?;
    c.wait("q('[role=status]').textContent==='Saved.' && q('button').disabled && resetButton().hidden && document.querySelectorAll('button').length===2")?;
    c.eval("toggle().click();q('button').click()")?;
    c.wait("!toggle().checked && range().disabled && q('[role=status]').textContent==='Saved.'")?;
    assert_eq!(
        c.eval("changes")?,
        json!([
            {"enabled":true,"threshold":82},{"enabled":true,"threshold":82},{"enabled":false,"threshold":82}
        ])
    );
    assert!(c.errors.is_empty(), "{:?}", c.errors);
    Ok(())
}
