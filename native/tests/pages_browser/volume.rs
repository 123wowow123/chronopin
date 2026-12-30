//! Exercise the shipped high-volume script with deterministic price and
//! interest responses. No local server, login, or live data is needed.
use super::*;

#[test]
#[ignore = "requires Chrome"]
fn high_volume_panels() -> Result<()> {
    let mut c = Chrome::launch(0)?;
    c.resize(390, 844)?;
    c.eval(include_str!("volume.js"))?;
    c.eval(&format!(
        "document.head.appendChild(document.createElement('style')).textContent={}",
        json!(include_str!("../../static/trades.css"))
    ))?;
    c.eval(include_str!("../../static/trades.js"))?;
    let retry = "!!document.querySelector('.volume-progress button')";
    c.wait(retry)?;
    c.wait(
        "document.querySelectorAll('.trade-rank section:first-child li:not([hidden])').length===25",
    )?;
    c.eval("document.querySelector('.rank-more').click()")?;
    c.wait("document.querySelector('.rank-more').ariaExpanded==='true' && !document.querySelector('.trade-rank li[hidden]')")?;
    c.eval("document.querySelector('.rank-more').click()")?;
    let first = c.eval("volumeFixture.prices[0].flat()")?;
    assert_eq!(
        first.as_array().unwrap().len(),
        26,
        "25 mobile rankings plus one own ticker"
    );
    assert_eq!(first[0], "BRK.B");
    assert_eq!(first[25], "T24");
    assert_eq!(
        c.eval("document.querySelectorAll('[data-volume-list] p').length")?,
        2
    );
    // An invalid mixed submission must not be silently shortened to valid names.
    c.eval("document.querySelector('.own-symbols input').value='ABC ABCDEFGHIJK';document.querySelector('.own-symbols').requestSubmit()")?;
    assert_eq!(
        c.eval("document.querySelector('.own-symbols [role=status]').textContent")?,
        "Enter a new ticker symbol."
    );

    c.eval("volumeFixture.phase=1;document.querySelector('.volume-progress button').click()")?;
    c.wait(retry)?;
    c.wait("document.querySelectorAll('td[data-interest] polyline').length===2")?;
    let data = c.eval(
        r#"(()=>{
      const rows=document.querySelectorAll('#volume-buy-list tbody tr');
      const row=rows[0],cells=row.cells;
      return {
        rows:rows.length,columns:cells.length,both:row.classList.contains('trade-both'),
        own:!!row.querySelector('.trade-own'),conflict:row.querySelector('.trade-warning').title,
        count:row.querySelector('small').textContent,
        values:Array.from(cells,c=>c.textContent).slice(2,9),
        note:row.querySelector('.volume-forecast').title,
        search:row.querySelector('.volume-interest').title,
        fallback:rows[1].cells[9].textContent,
        safe:!row.querySelector('strong'),fits:document.documentElement.scrollWidth<=innerWidth
      };
    })()"#,
    )?;
    assert_eq!(
        data,
        json!({
            "rows":8,"columns":10,"both":true,"own":true,"conflict":"Possible conflict of interest · Energy",
            "count":"2 days","values":["+4.2%","2.5×","-3%","▲2 ▼3","+25%","+4% / -2%","▲4"],
            "note":"Updated prediction (Apr 20) +5%\nNew output <strong>up</strong>",
            "search":"BRK.B search interest now 80 of 100","fallback":"—","safe":true,"fits":true
        })
    );
    // The same ticker in both panels shares one interest request and one hover.
    let point = c.eval(
        r#"(()=>{
        const a=document.querySelector('#volume-buy-list .trade-own');
        a.scrollIntoView({block:'center'});
        const r=a.getBoundingClientRect();
        return [r.left+r.width/2,r.top+r.height/2];
    })()"#,
    )?;
    c.call(
        "Input.dispatchMouseEvent",
        json!({"type":"mouseMoved","x":point[0],"y":point[1]}),
    )?;
    c.wait("document.querySelectorAll('.volume-panels .trade-lit').length===2")?;
    c.eval("document.querySelector('.volume-panels .volume-more').click()")?;
    c.wait("document.querySelectorAll('#volume-buy-list tbody tr').length===12")?;

    // Keep all 12 successful symbols while retrying only missing histories.
    c.eval("volumeFixture.phase=2;document.querySelector('.volume-progress button').click()")?;
    c.wait("document.querySelector('.volume-progress:empty')!==null && document.querySelectorAll('#volume-buy-list tbody tr').length===26")?;
    let retried = c.eval("volumeFixture.prices[2].flat()")?;
    assert_eq!(retried.as_array().unwrap().len(), 14);
    assert_eq!(retried[0], "T11");
    assert_eq!(retried[13], "T24");
    c.resize(1440, 844)?;
    c.wait(
        "document.querySelectorAll('.trade-rank section:first-child li:not([hidden])').length===18",
    )?;
    c.wait("document.querySelectorAll('#volume-buy-list tbody tr').length===51 && !document.querySelector('[data-interest]:empty')")?;
    assert_eq!(c.eval("volumeFixture.prices[2].flat().length")?, 39);
    assert_eq!(
        c.eval("volumeFixture.searches.flat().filter(s=>s==='BRK.B').length")?,
        1
    );
    assert_eq!(c.eval("volumeFixture.unexpected")?, json!([]));
    c.resize(390, 844)?;
    c.wait("document.querySelectorAll('#volume-buy-list tbody tr').length===26")?;
    c.eval("document.querySelector('.volume-panels .volume-more').click()")?;
    c.wait("document.querySelectorAll('#volume-buy-list tbody tr').length===8")?;
    assert!(c.errors.is_empty(), "Script exceptions: {:?}", c.errors);
    Ok(())
}
