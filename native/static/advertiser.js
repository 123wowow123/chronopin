'use strict';
(()=>{
  const el=id=>document.getElementById(id), admin=el('campaigns').dataset.admin==='true',
    api=admin?'/api/admin/sponsored-ads':'/api/advertise/ads',filter=el('ad-filter'),
    form=el('creative'),fields=form.elements,status=el('ad-message'),list=el('ad-list');
  let current=null,version=0;
  function create(tag,parent,text){
    const node=document.createElement(tag);
    if(text!=null)node.textContent=text;
    parent.append(node);
    return node;
  }
  async function request(path,method='GET',body){
    const init={method,mode:'same-origin'};
    if(body instanceof FormData)init.body=body;
    else if(body){init.body=JSON.stringify(body);init.headers={'Content-Type':'application/json'};}
    const res=await fetch(api+path,init);
    if(!res.ok)throw Error(({403:'Verify your email and account permissions.',409:'Campaign changed or this action is unavailable. Refresh and try again.',422:'Check the campaign fields and use a public HTTPS address.',503:'This service is unavailable.'})[res.status]||'Request failed ('+res.status+').');
    return res.status===204?null:res.json();
  }
  async function run(button,action){
    if(button.disabled)return;
    button.disabled=true;
    status.textContent='Working…';
    try{await action();status.textContent='';}
    catch(e){status.textContent=e.message;status.scrollIntoView({block:'nearest'});}
    finally{button.disabled=false;}
  }
  function control(parent,label,action){
    const b=create('button',parent,label);
    b.type='button';
    b.onclick=()=>run(b,action);
    return b;
  }
  function edit(ad){
    current=ad;form.reset();form.hidden=false;
    for(const key of ['title','url','body'])fields.namedItem(key).value=ad?.[key]||'';
    fields.autoTranslate.checked=ad?.autoTranslate??true;
    if(admin){
      fields.userId.disabled=!!ad;
      fields.userId.value=ad?.userId||'';
      fields.impressions.value=ad?.impressionsBought||1000;
      fields.priceCents.value=ad?.priceCents||1;
      fields.namedItem('status').value=ad?.status||'draft';
    }else{
      const n=ad?.impressionsBought||1000;
      fields.package.value=ad?.plan==='monthly'?'monthly':[1000,5000].includes(n)?String(n):'custom';
      if(n>=10000)fields.impressions.value=n;
      fields.package.onchange();
    }
    fields.namedItem('title').focus();
  }
  el('ad-new').onclick=()=>edit(null);
  if(!admin)fields.package.onchange=()=>fields.impressions.parentElement.hidden=fields.package.value!=='custom';
  form.querySelector('button').disabled=false;
  form.onsubmit=event=>{
    event.preventDefault();
    run(form.querySelector('button'),async()=>{
      const v=Object.fromEntries(new FormData(form));
      v.autoTranslate=fields.autoTranslate.checked;
      if(admin){
        if(!v.userId)delete v.userId;
        if(v.status==='active'&&!confirm('Publish this campaign?'))return;
      }else{
        if(v.package==='monthly')v.plan='monthly';
        else if(v.package!=='custom')v.impressions=Number(v.package);
        delete v.package;
      }
      await request(current?'/'+current.id:'',current?'PATCH':'POST',v);
      form.hidden=true;await load();
    });
  };
  async function checkout(path){
    const result=await request(path,'POST',{});
    const url=new URL(result.url);
    if(url.protocol!=='https:'||!['billing.stripe.com','checkout.stripe.com'].includes(url.hostname))throw Error('Unable to open payment provider.');
    location.assign(url.href);
  }
  function metrics(parent,s){
    const group=create('details',parent);
    create('summary',group,'Last 30 days · '+s.impressions+' views · '+s.uniques+' people · '+s.clicks+' clicks');
    for(const day of s.byDay)create('p',group,day.day+' · '+day.impressions+' views · '+day.uniques+' people · '+day.clicks+' clicks');
    for(const place of s.cities)create('p',group,([place.city,place.region,place.country].filter(Boolean).join(', ')||'Unknown location')+' · '+place.clicks+' clicks');
  }
  function card(ad){
    const box=create('section',list),path='/'+ad.id,editable=admin||ad.status==='draft';
    const act=async(method,body)=>{await request(path,method,body);await load();};
    create('h2',box,ad.title+' · '+ad.status);
    if(admin)create('p',box,'Owner '+(ad.ownerName||ad.userId)+' · campaign '+ad.id);
    create('p',box,ad.body);
    if(/^https:\/\//i.test(ad.url)){
      const a=create('a',box,ad.url);a.href=ad.url;a.target='_blank';a.rel='noreferrer sponsored';
    }
    create('p',box,ad.impressionsServed+' of '+ad.impressionsBought+' views · $'+(ad.priceCents/100).toFixed(2)+(ad.plan==='monthly'?' monthly':''));
    if(ad.rejectionReason)create('p',box,'Feedback · '+ad.rejectionReason);
    if(ad.stats)metrics(box,ad.stats);
    if(ad.needsRefund){
      create('p',box,'Manual refund pending.');
      if(admin){
        create('p',box,[ad.stripePaymentIntent,ad.stripeSubscriptionId].filter(Boolean).join(' · '));
        control(box,'Confirm manual refund',async()=>{if(confirm('Has the payment been refunded and any subscription canceled?'))await act('POST',{action:'refunded'});});
      }
      return;
    }
    const bar=create('div',box);bar.className='filters';
    if(admin&&ad.status==='in_review'){
      control(bar,'Approve',async()=>{if(confirm('Approve and publish this ad?'))await act('POST',{action:'approve'});});
      control(bar,'Reject',async()=>{const reason=prompt('Reason for rejection. Any refund or cancellation must be handled manually.');if(reason?.trim())await act('POST',{action:'reject',reason});});
    }
    if(!admin&&ad.status==='draft')control(bar,'Checkout',()=>checkout(path+'/checkout'));
    if(!admin&&ad.plan==='monthly'&&ad.status!=='draft')control(bar,'Billing',()=>checkout(path+'/portal'));
    if(editable){
      control(bar,'Edit',()=>edit(ad));
      const label=create('label',bar,ad.imageName?'Replace picture':'Add picture');
      const file=create('input',label);file.type='file';file.accept='image/jpeg,image/png,image/webp';
      control(bar,'Upload',async()=>{
        const pic=file.files[0];
        if(!pic||pic.size>5*1024*1024)throw Error('Choose an image up to 5 MB.');
        const data=new FormData();data.append('picture',pic);
        await request(path+'/image','PUT',data);await load();
      });
      control(bar,'Delete',async()=>{if(confirm('Delete this campaign?'))await act('DELETE');});
    }
    if(!admin&&['active','paused'].includes(ad.status))control(bar,ad.status==='active'?'Pause':'Resume',()=>act('PATCH',{paused:ad.status==='active'}));
    if(ad.status!=='completed'){
      const label=create('label',bar,'Daily limit');
      const cap=create('input',label);cap.type='number';cap.min=1;cap.max=1000000;cap.value=ad.dailyLimit??'';
      control(bar,'Save limit',async()=>{if(cap.reportValidity())await act('PATCH',{dailyLimit:cap.value===''?null:cap.valueAsNumber});});
    }
    control(bar,ad.autoTranslate?'Disable translations':'Enable translations',()=>act('PATCH',{autoTranslate:!ad.autoTranslate}));
    if(admin){
      const stats=create('div',box);
      control(bar,'Show metrics',async()=>{const data=await request(path);stats.replaceChildren();metrics(stats,data.stats);});
      control(bar,'Translations',async()=>{
        const data=await request(path+'/translations');
        const lang=prompt('Language code · '+data.locales.join(', '));
        if(!lang)return;
        const title=prompt('Headline',data.translations[lang]?.title||'');
        if(!title)return;
        const body=ad.body?prompt('Description',data.translations[lang]?.body||''):'';
        if(body==null)return;
        await request(path+'/translations','POST',{sourceHash:data.sourceHash,translations:{[lang]:{title,body}}});
        await load();
      });
    }
  }
  async function load(){
    const requestId=++version;
    const params=new URLSearchParams();
    if(filter)for(const [k,v] of new FormData(filter))if(v)params.set(k,v);
    const ads=await request('?'+params);
    if(requestId!==version)return;
    list.replaceChildren();
    if(!ads.length)create('p',list,'No matching campaigns.');
    ads.forEach(card);
  }
  if(filter)filter.onsubmit=e=>{e.preventDefault();run(filter.querySelector('button'),load);};
  load().catch(e=>status.textContent=e.message);
})();
