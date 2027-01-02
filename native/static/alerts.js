'use strict';
(()=>{
  const t=window.cpLabel||((s)=>s);
  const endpoint='/api/move-alerts';
  const settings=document.querySelector('[data-alert-settings]');
  const stockBox=document.querySelector('[data-stock-alerts]');
  const marketBox=document.querySelector('[data-market-pin]');
  const pinId=Number(stockBox?.dataset.stockAlerts||marketBox?.dataset.marketPin);
  if(!settings&&!pinId)return;
  async function request(path,method='GET',body){
    const res=await fetch(path,{method,mode:'same-origin',redirect:'error',cache:'no-store',...(body?{headers:{'content-type':'application/json'},body:JSON.stringify(body)}:{})});
    if(!res.ok)throw Error(res.status);
    return res.status===204?null:res.json();
  }
  function button(parent,label,action,feedback=parent){
    const b=document.createElement('button');b.type='button';b.textContent=t(label);parent.append(b);
    b.onclick=()=>perform(feedback,b,action);
    return b;
  }
  function status(parent,text){
    let feedback=parent.querySelector('[role=status]');
    if(!feedback){
      feedback=document.createElement('span');
      feedback.setAttribute('role','status');parent.append(feedback);
    }
    feedback.textContent=text;
  }
  async function perform(parent,b,operation){
    if(b.disabled)return;
    b.disabled=true;status(parent,t('Saving…'));
    try{await operation();status(parent,t('Saved.'));}
    catch(e){status(parent,e.message==='403'?t('Premium'):e.message==='409'?'Alert limit reached.':t('Try again'));}
    finally{b.disabled=false;}
  }
  async function tickerList(){
    const api='/api/own-tickers',list=settings.querySelector('[data-ticker-list]'),form=settings.querySelector('[data-ticker-form]');
    function icon(path){
      const ns='http://www.w3.org/2000/svg';
      const svg=document.createElementNS(ns,'svg'),line=document.createElementNS(ns,'path');
      svg.setAttribute('aria-hidden','true');
      svg.setAttribute('viewBox','0 0 24 24');
      svg.setAttribute('width','18');svg.setAttribute('height','18');
      svg.setAttribute('fill','none');svg.setAttribute('stroke','currentColor');
      svg.setAttribute('stroke-linecap','round');
      line.setAttribute('d',path);svg.append(line);
      return svg;
    }
    function draw({symbols}){
      list.replaceChildren();
      for(const symbol of symbols){
        const chip=document.createElement('li');
        const link=document.createElement('a');link.href=pagePath('/search?q='+encodeURIComponent('ticker:'+symbol));
        link.textContent=symbol;chip.append(link);list.append(chip);
        const remove=button(chip,'Remove',async()=>{
          const data=await request(api+'?symbol='+encodeURIComponent(symbol),'DELETE');
          draw(data);
        },form);
        remove.className='ticker-remove';
        remove.title=remove.textContent+' '+symbol;
        remove.setAttribute('aria-label',remove.title);
        remove.replaceChildren(icon('M6 6l12 12M6 18L18 6'));
      }
    }
    const submit=form.querySelector('button');
    submit.prepend(icon('M12 5v14M5 12h14'));
    form.onsubmit=e=>{
      e.preventDefault();
      perform(form,submit,async()=>{
        const symbols=form.elements.tickers.value.trim().split(/[\s,]+/).map(s=>s.toUpperCase().replace(/^\$/,''));
        if(symbols.length>20||symbols.some(s=>!/^[A-Z][A-Z0-9.-]{0,9}$/.test(s)))throw Error();
        const data=await request(api,'POST',{symbols});
        draw(data);
        if(symbols.some(s=>!data.symbols.includes(s)))throw Error('409');
        form.reset();
      });
    };
    draw(await request(api));submit.disabled=false;
  }
  async function moves(){
    const root=pinId?document:settings;
    const data=await request(endpoint+(pinId?'?pinId='+pinId:''));
    for(const host of root.querySelectorAll('[data-move-list]')){
      host.replaceChildren();
      const symbol=host.dataset.moveList;
      const kind=host.hasAttribute('data-market')?'market':'stock';
      const entries=data.alerts.filter(a=>!symbol||a.kind===kind&&a.subject===symbol);
      for(const a of entries){
        const line=document.createElement('div');
        const text=a.label+' ±'+a.threshold+(a.kind==='stock'?'%':' '+t('points'));
        if(a.pinId){
          const link=document.createElement('a');link.href=pagePath('/pin/'+a.pinId);link.textContent=text;line.append(link);
        }else line.textContent=text;
        host.append(line);
        button(line,'Turn off',async()=>{await request(endpoint+'/'+a.id,'DELETE');await moves();});
      }
      if(!data.premium){
        const link=document.createElement('a');link.href=pagePath('/premium');link.textContent=t('Premium');host.append(link);
      }else if(symbol){
        const label=document.createElement('label');
        label.textContent=t('Alert me')+' ± ';
        const amount=document.createElement('input');
        Object.assign(amount,{type:'number',min:'1',max:'100',step:'.01',value:entries[0]?.threshold||'5',required:true});
        label.append(amount,kind==='stock'?'%':' '+t('points'));host.append(label);
        button(host,'Save',async()=>{
          if(!amount.reportValidity())throw Error();
          await request(endpoint,'POST',{kind,[kind==='market'?'market':'symbol']:symbol,pinId,threshold:amount.valueAsNumber});
          await moves();
        });
      }else if(!entries.length)host.textContent=t('None');
    }
  }
  async function device(){
    const host=settings.querySelector('[data-push]');
    if(!navigator.serviceWorker||!window.PushManager||!window.Notification)return;
    const [{publicKey},reg]=await Promise.all([request('/api/push'),navigator.serviceWorker.getRegistration('/')]);
    let sub=await reg?.pushManager.getSubscription();
    if(!publicKey&&!sub)return;
    host.hidden=false;
    function draw(){
      host.replaceChildren();
      button(host,sub?'Turn off notifications':'Turn on notifications',async()=>{
        if(sub){
          await request('/api/push/subscription','DELETE',{endpoint:sub.endpoint});
          await sub.unsubscribe();
          sub=null;
        }else{
          if(!publicKey||await Notification.requestPermission()!=='granted')throw Error();
          await navigator.serviceWorker.register('/sw.js');
          const registration=await navigator.serviceWorker.ready;
          const raw=publicKey.replace(/-/g,'+').replace(/_/g,'/');
          const applicationServerKey=Uint8Array.from(atob(raw),c=>c.charCodeAt(0));
          const created=await registration.pushManager.subscribe({userVisibleOnly:true,applicationServerKey});
          try{await request('/api/push/subscription','POST',created.toJSON());}
          catch(e){await created.unsubscribe();throw e;}
          sub=created;
        }
        draw();
      });
    }
    draw();
  }
  if(settings){
    tickerList().catch(()=>status(settings.querySelector('form'),t('Try again')));
    device().catch(()=>{});
  }
  moves().catch(()=>rootError());
  function rootError(){
    for(const el of (pinId?document:settings).querySelectorAll('[data-move-list]'))status(el,t('Try again'));
  }
})();
