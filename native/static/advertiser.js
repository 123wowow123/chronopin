'use strict';
(()=>{
  const el=id=>document.getElementById(id), admin=el('campaigns').dataset.admin==='true',
    api=admin?'/api/admin/sponsored-ads':'/api/advertise/ads',filter=el('ad-filter'),
    form=el('creative'),fields=form.elements,status=el('ad-message'),list=el('ad-list');
  const submit=el('ad-save'),pay=el('ad-pay'),wechat=el('ad-wechat'),switching=new Map();
  const query=new URLSearchParams(location.search);
  const number=n=>n.toLocaleString('en-US');
  const dollars=cents=>'$'+(cents/100).toFixed(cents%100?2:0);
  let saving=false,localPhoto;
  let current=null,version=0,revision=0;
  function syncEditor(){
    // A full save includes autoTranslate. It must not race a pending switch.
    const pending=saving||switching.has(current?.id);
    if(!admin)pay.disabled=wechat.disabled=pending;
    el('ad-cancel').disabled=pending;
    fields.autoTranslate.disabled=pending;
    submit.disabled=pending;
  }
  function create(tag,parent,text){
    const node=document.createElement(tag);
    if(text!=null)node.textContent=text;
    parent.append(node);
    return node;
  }
  async function request(path,method='GET',body){
    const init={method,mode:'same-origin',redirect:'error',cache:'no-store'};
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
  // The preview shares no identifiers with delivered ads or their tracking.
  const preview=el('ad-preview');
  let uploadedImage;
  function showPreview(){
    for(const counter of form.querySelectorAll('[data-count]')){
      const field=fields.namedItem(counter.dataset.count);
      counter.textContent=field.value.length+'/'+field.maxLength;
    }
    const title=fields.namedItem('title').value.trim(), body=fields.body.value.trim(), url=fields.url.value.trim();
    const sample=!title&&!body&&(!url||url==='https://')&&!current?.imageName&&!uploadedImage;
    const image=sample?'/ads/example-bagels.png':uploadedImage||(
      preview.dataset.images&&/^adimg\/[\w.-]+$/.test(current?.imageName||'')?
        preview.dataset.images+current.imageName.slice(6):'');
    const headline=sample?'Sample Bagel Shop':title||'Your headline';
    const description=sample?'Fresh bagels baked every morning, a block from the park.':body;
    let link;
    try{
      const dest=new URL(sample?'https://example.com':url);
      if(dest.protocol==='https:'&&!dest.username&&!dest.password&&dest.hostname.includes('.'))link=dest;
    }catch{ /* Keep partial destinations inert. */ }
    preview.querySelector('[data-preview-caption]').textContent=sample?'Example ad':'Live preview';
    for(const tile of preview.querySelectorAll('a')){
      if(link)tile.href=link.href;
      else tile.removeAttribute('href');
      const thumb=tile.querySelector('img');
      if(image&&thumb.getAttribute('src')!==image){
        thumb.hidden=false;
        thumb.src=image;
      }else if(!image){
        thumb.hidden=true;
        thumb.removeAttribute('src');
      }
      tile.querySelector('b').textContent=headline;
      tile.querySelector('[data-description]').textContent=description;
      tile.querySelector('small').textContent=link?'Visit site ↗ · '+link.hostname:'Visit site ↗';
    }
  }
  const newAd=el('ad-new');
  function releasePhoto(){
    if(localPhoto)URL.revokeObjectURL(localPhoto);
    localPhoto=uploadedImage=null;
  }
  function closeEditor(){
    releasePhoto();
    current=null;
    form.hidden=true;
    newAd.hidden=false;
    newAd.focus({preventScroll:true});
  }
  el('ad-cancel').onclick=closeEditor;
  function edit(ad,focus=true){
    if(saving)return;
    releasePhoto();
    current=ad;form.reset();form.hidden=false;
    newAd.hidden=true;
    if(!admin)fields.impressions.value=10000;
    form.querySelector('h2').textContent=ad?'Edit campaign':'New campaign';
    if(!admin){
      form.querySelector('h2').textContent=ad?'Edit your ad':'Create an ad';
      submit.textContent=ad?'Save changes':'Save for later';
      fields.picture.setCustomValidity('');
    }
    for(const key of ['title','url','body'])fields.namedItem(key).value=ad?.[key]||'';
    fields.autoTranslate.checked=ad?.autoTranslate??true;
    syncEditor();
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
      pricePackage();
      showPreview();
    }
    if(focus)fields.namedItem('title').focus();
  }
  newAd.onclick=()=>edit(null);
  function pricing(){
    const pkg=fields.package.value, monthly=pkg==='monthly';
    const n=monthly?15000:pkg==='custom'?fields.impressions.valueAsNumber:Number(pkg);
    const cents=monthly?2000:pkg==='custom'?n/1000*175:n===5000?1000:500;
    return {n,cents,monthly};
  }
  function pricePackage(){
    const custom=fields.package.value==='custom';
    fields.impressions.disabled=fields.impressions.parentElement.hidden=!custom;
    const {n,cents,monthly}=pricing();
    const valid=!custom||fields.impressions.validity.valid;
    el('price-note').textContent=valid?number(n)+' views · '+dollars(cents)+(monthly?' per month. Renews until canceled.':' once.')+' Ads are reviewed before publication.':'Enter a valid number of views.';
    pay.textContent=valid?('Checkout · '+dollars(cents)+(monthly?'/month':'')):'Choose a size';
    wechat.hidden=document.documentElement.lang!=='zh'||!valid;
    if(!wechat.hidden)wechat.textContent='微信支付 ¥'+(cents*7/100).toFixed(2)+(monthly?'（一个月，不自动续订）':'');
    el('sample-report').disabled=!valid;
  }
  if(!admin){
    const dialog=el('sample-dialog');
    el('sample-report').onclick=()=>{
      const {n,cents,monthly}=pricing();
      const report=dialog.querySelector('[data-report]');
      report.replaceChildren();
      create('p',report,number(n)+' views · '+dollars(cents)+(monthly?' per month':''));
      const byDay=[3,5,6,8,9,6,5,8,10,11,9,7,7,6].map((weight,i)=>{
        const impressions=Math.round(n*.0036*weight);
        return {day:'Day '+(i+1),impressions,clicks:Math.round(impressions*(.03+i%3*.005))};
      });
      const total=key=>byDay.reduce((sum,d)=>sum+d[key],0);
      const impressions=total('impressions'),clicks=total('clicks');
      metrics(report,{impressions,clicks,uniques:Math.round(impressions*.78),byDay,cities:[]});
      dialog.showModal();
    };
    dialog.querySelector('button').onclick=()=>dialog.close();
    const formats=preview.querySelectorAll('.preview-options button');
    for(const option of formats)option.onclick=()=>{
      for(const button of formats)button.setAttribute('aria-pressed',String(button===option));
    };
    for(const tile of preview.querySelectorAll('a')){
      const img=create('img',tile);
      img.alt='';
      img.onerror=()=>{img.hidden=true;};
      const copy=create('span',tile);
      if(tile.classList.contains('ad-preview-guide'))create('em',copy,'Sponsored');
      create('b',copy);
      create('span',copy).dataset.description='';
      create('small',copy);
    }
    form.addEventListener('input',showPreview);
    form.addEventListener('input',pricePackage);
    fields.picture.onchange=()=>{
      releasePhoto();
      const pic=fields.picture.files[0];
      fields.picture.setCustomValidity(pic?.size>5*1024*1024?'Choose an image up to 5 MB.':'');
      if(pic&&fields.picture.reportValidity())localPhoto=uploadedImage=URL.createObjectURL(pic);
      showPreview();
    };
    const plan=query.get('plan');
    if(['1000','5000','monthly','custom'].includes(plan)){
      edit(null,false);
      fields.package.value=plan;
      if(plan==='custom'&&query.has('views')){
        fields.impressions.disabled=false;
        fields.impressions.value=query.get('views');
        if(!fields.impressions.validity.valid)fields.impressions.value=fields.impressions.defaultValue;
      }
      pricePackage();
    }
  }
  syncEditor();
  form.onsubmit=event=>{
    event.preventDefault();
    if(saving||submit.disabled)return;
    const purchase=!admin&&(event.submitter===pay||event.submitter===wechat);
    run(submit,async()=>{
      const v=Object.fromEntries(new FormData(form));
      v.autoTranslate=fields.autoTranslate.checked;
      if(admin){
        if(!v.userId)delete v.userId;
        if(v.status==='active'&&!confirm('Publish this campaign?'))return;
      }else{
        delete v.picture;
        const {monthly,n}=pricing();
        v.impressions=n;
        if(monthly)v.plan='monthly';
        delete v.package;
      }
      const edited=current,photo=fields.picture?.files[0];
      const toggle=edited&&list.querySelector('[data-translation-switch="'+edited.id+'"]');
      if(toggle)toggle.disabled=true;
      saving=true;
      syncEditor();
      const inputs=[...form.querySelectorAll('input:enabled,select:enabled,textarea:enabled')];
      inputs.forEach(input=>input.disabled=true);
      try{
        const saved=await request(edited?'/'+edited.id:'',edited?'PATCH':'POST',v);
        if(!Number.isSafeInteger(saved?.id))throw Error('Could not confirm the saved campaign.');
        // If upload or checkout fails, retry the saved draft instead of creating another.
        current=saved;
        if(photo){
          const data=new FormData();data.append('picture',photo);
          await request('/'+saved.id+'/image','PUT',data);
          fields.picture.value='';
        }
        if(purchase){
          await checkout('/'+saved.id+'/checkout',event.submitter===wechat?{method:'wechat'}:{});
          return;
        }
        closeEditor();
        await load();
      }finally{
        inputs.forEach(input=>input.disabled=false);
        saving=false;
        syncEditor();
        if(toggle)toggle.disabled=false;
      }
    });
  };
  async function checkout(path,method={}){
    const result=await request(path,'POST',method);
    const url=new URL(result.url);
    const origin=path.endsWith('/portal')?'https://billing.stripe.com':'https://checkout.stripe.com';
    if(url.origin!==origin||url.username||url.password)throw Error('Unable to open payment provider.');
    location.assign(url.href);
  }
  function metrics(parent,s){
    const group=create('div',parent);
    group.className='ad-metrics';
    const data=create('dl',group);
    const rate=s.impressions?(100*s.clicks/s.impressions).toFixed(2):'0.00';
    for(const [label,value] of [['Views',number(s.impressions)],['Unique people',number(s.uniques)],['Clicks',number(s.clicks)],['Click rate',rate+'%']]){
      const cell=create('div',data);
      create('dt',cell,label);create('dd',cell,value);
    }
    if(s.byDay.length){
      const chart=create('div',group);
      chart.className='ad-chart';
      const max=Math.max(1,...s.byDay.map(d=>d.impressions));
      const caption=create('p',group);
      for(const day of s.byDay){
        const detail=day.day+' · '+number(day.impressions)+' views · '+number(day.clicks)+' clicks';
        const bar=create('button',chart);
        bar.type='button';bar.setAttribute('aria-label',detail);
        create('span',bar).style.height=100*day.impressions/max+'%';
        bar.onfocus=bar.onclick=bar.onpointerenter=()=>caption.textContent=detail;
        caption.textContent=detail;
      }
    }
    if(s.cities.length)create('h3',group,'Clicks by city');
    for(const place of s.cities.slice(0,10)){
      const row=create('p',group,([place.city,place.region,place.country].filter(Boolean).join(', ')||'Unknown location'));
      create('strong',row,number(place.clicks));
    }
  }
  function card(ad){
    const box=create('section',list),path='/'+ad.id,editable=admin||ad.status==='draft';
    const act=async(method,body)=>{await request(path,method,body);await load();};
    const heading=create('header',box);
    if(!admin&&/^adimg\/[\w.-]+$/.test(ad.imageName||'')){
      const picture=create('img',heading);
      picture.alt='';picture.onerror=()=>picture.hidden=true;
      picture.src=preview.dataset.images+ad.imageName.slice(6);
    }
    create('h3',heading,ad.title);
    const badge=create('span',heading,ad.status.replaceAll('_',' '));
    badge.dataset.campaignStatus=ad.status;
    if(admin)create('p',box,'Owner '+(ad.ownerName||ad.userId)+' · campaign '+ad.id);
    create('p',box,ad.body);
    if(/^https:\/\//i.test(ad.url)){
      const a=create('a',box,ad.url);a.href=ad.url;a.target='_blank';a.rel='noreferrer sponsored';
    }
    const delivered=ad.impressionsServed.toLocaleString()+' of '+ad.impressionsBought.toLocaleString()+' views';
    create('p',box,delivered+' · $'+(ad.priceCents/100).toFixed(2)+(ad.plan==='monthly'?' monthly':''));
    if(ad.impressionsBought>0){
      const meter=create('progress',box);
      meter.max=ad.impressionsBought;
      meter.value=ad.impressionsServed;
      meter.setAttribute('aria-label',delivered);
    }
    if(ad.rejectionReason)create('p',box,'Feedback · '+ad.rejectionReason);
    if(ad.plan==='monthly'&&ad.currentPeriodEnd&&ad.status!=='draft'){
      const date=new Date(ad.currentPeriodEnd);
      if(Number.isFinite(date.valueOf()))create('p',box,(ad.cancelAtPeriodEnd?'Subscription ends ':'Views reset ')+date.toLocaleDateString(undefined,{dateStyle:'long',timeZone:'UTC'}));
    }
    if(ad.stats&&ad.status!=='draft'){
      create('h3',box,'Last 30 days');
      metrics(box,ad.stats);
    }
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
      const file=create('input',label);file.type='file';file.accept='image/jpeg,image/png,image/webp,image/heic,image/heif,.heic,.heif';
      control(bar,'Upload',async()=>{
        const pic=file.files[0];
        if(!pic||pic.size>5*1024*1024)throw Error('Choose an image up to 5 MB.');
        const data=new FormData();data.append('picture',pic);
        const uploaded=await request(path+'/image','PUT',data);
        if(preview&&current?.id===ad.id&&uploaded?.imageUrl){
          uploadedImage=uploaded.imageUrl;
          showPreview();
        }
        await load();
      });
      control(bar,'Delete',async()=>{if(confirm('Delete this campaign?'))await act('DELETE');});
    }
    if(!admin&&['active','paused'].includes(ad.status))control(bar,ad.status==='active'?'Pause':'Resume',()=>act('PATCH',{paused:ad.status==='active'}));
    if(ad.status!=='completed'){
      const label=create('label',bar,'Daily limit');
      const cap=create('input',label);cap.type='number';cap.min=1;cap.max=1000000;cap.value=ad.dailyLimit??'';
      control(bar,'Save limit',async()=>{if(cap.reportValidity())await act('PATCH',{dailyLimit:cap.value===''?null:cap.valueAsNumber});});
    }
    const translation=create('label',bar,'Automatic translations');
    const toggle=create('input',translation);
    toggle.type='checkbox';
    toggle.setAttribute('role','switch');
    toggle.checked=ad.autoTranslate===true;
    toggle.dataset.translationSwitch=ad.id;
    toggle.setAttribute('aria-label','Automatic translations for '+ad.title);
    toggle.addEventListener('change',async()=>{
      if(toggle.disabled||switching.has(ad.id))return;
      toggle.disabled=true;
      const update=request(path,'PATCH',{autoTranslate:toggle.checked});
      switching.set(ad.id,update);
      if(current?.id===ad.id)syncEditor();
      status.textContent='Saving…';
      try{
        const updated=await update;
        if(updated?.id!==ad.id||typeof updated.autoTranslate!=='boolean')throw Error('Refresh to check this setting.');
        revision++;
        ad.autoTranslate=toggle.checked=updated.autoTranslate;
        if(current?.id===ad.id)fields.autoTranslate.checked=ad.autoTranslate;
        status.textContent='Saved.';
      }catch(error){
        toggle.checked=ad.autoTranslate===true;
        status.textContent=error.message;
      }finally{
        switching.delete(ad.id);
        toggle.disabled=false;
        if(current?.id===ad.id)syncEditor();
      }
    });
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
    if(switching.size)await Promise.allSettled(switching.values());
    if(requestId!==version)return;
    const before=revision;
    const ads=await request('?'+params);
    if(requestId!==version)return;
    if(switching.size||revision!==before)return load();
    list.replaceChildren();
    if(!ads.length){
      create('p',list,admin?'No matching campaigns.':'No campaigns yet. Saved drafts and live ads will appear here.');

    }
    if(!admin&&list.getAttribute('aria-busy')==='true'){
      if(form.hidden&&!query.has('paid'))edit(null,false);
      const paid=ads.find(a=>String(a.id)===query.get('paid'));
      if(paid)status.textContent=paid.paidDateTime?'Payment received for '+paid.title+' · '+paid.status.replaceAll('_',' '):'Waiting for payment confirmation. Refresh to check again.';
      const draft=ads.find(a=>a.status==='draft'&&!a.needsRefund&&String(a.id)===query.get('edit'));
      if(draft)edit(draft,false);
    }
    list.setAttribute('aria-busy','false');
    ads.forEach(card);
  }
  if(filter)filter.onsubmit=e=>{e.preventDefault();run(filter.querySelector('button'),load);};
  async function loadCampaigns(){
    try{await load();}
    catch(e){
      list.setAttribute('aria-busy','false');
      status.textContent=e.message;
      const retry=create('button',status,'Retry');
      retry.type='button';
      retry.onclick=()=>{status.textContent='';loadCampaigns();};
    }
  }
  loadCampaigns();
})();
