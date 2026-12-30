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
