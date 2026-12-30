use super::*;

#[test]
#[ignore = "requires Chrome"]
fn portfolio_access_sorting_and_session_changes() -> Result<()> {
    let mut c = Chrome::launch(0)?;
    let labels: Value =
        serde_json::from_str(include_str!("../../src/pages/data/person_premium.json"))?;
    let css = include_str!("../../static/catalog.css");
    c.eval(&format!("document.head.appendChild(document.createElement('style')).textContent={};window.copy={};void 0",json!(css),labels["en"]))?;
    c.eval(include_str!("person_premium.js"))?;
    c.eval(include_str!("../../static/person-premium.js"))?;
    c.eval("reply({locked:true,count:7,positions:[{summary:'private text'}]})")?;
    c.wait("!!box.querySelector('.portfolio-locked a[href=\"/premium\"]')")?;
    assert_eq!(c.eval("box.textContent.includes('private text')")?, false);
    c.eval("restore();reply({},503)")?;
    c.wait("!!box.querySelector('button')")?;
    c.eval("box.querySelector('button').click();reply(moves)")?;
    c.wait("!!box.querySelector('select')")?;
    for width in [390, 1440] {
        c.resize(width, 844)?;
        let result = c.eval("checkMoves()")?;
        assert_eq!(result, "ok", "{width} {result}");
    }
    c.eval("restore();reply({locked:true,count:7})")?;
    c.wait("!!box.querySelector('.portfolio-locked')")?;
    assert_eq!(
        c.eval("requests.every(okRequest) && !box.textContent.includes('private text')")?,
        true
    );
    c.eval("restore();reply({...moves,locked:undefined})")?;
    c.wait("!!box.querySelector('button')")?;
    assert_eq!(
        c.eval("box.querySelector('.portfolio-groups')===null")?,
        true
    );
    Ok(())
}
