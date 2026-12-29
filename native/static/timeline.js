'use strict';
const root = document.documentElement;
const clientLabels=JSON.parse(document.head.querySelector('meta[name="client-labels"]')?.content||'{}');
window.cpLabel=key=>Object.hasOwn(clientLabels,key)?clientLabels[key]:key;
const localeSelect=document.querySelector('#locale');
const pagePrefix=location.pathname.split('/')[1]===root.lang?'/'+root.lang:'';
const pagePath=path=>pagePrefix+path;
localeSelect?.addEventListener('change',()=>{
  const url=new URL(location.href);
  const page=url.pathname.slice(pagePrefix.length)||'/';
  url.pathname=(localeSelect.value==='en'?'':'/'+localeSelect.value)+page;
  url.searchParams.delete('lang');
  location.assign(url);
});
const resolveTheme=theme=>theme==='system'?(matchMedia('(prefers-color-scheme: light)').matches?'light':'dark'):theme;
try { root.dataset.theme = resolveTheme(localStorage.getItem('chronopin-theme') || 'dark'); } catch {}
document.querySelector('#theme')?.addEventListener('click', () => {
  root.dataset.theme = ({dark:'light', light:'cream', cream:'dark'})[root.dataset.theme] || 'dark';
  try { localStorage.setItem('chronopin-theme',root.dataset.theme); } catch {}
});
document.addEventListener('click', async e => {
  const button = e.target.closest('[data-copy]');
  if (!button) return;
  const url = new URL(button.dataset.copy, location.origin).href;
  try {
    await navigator.clipboard.writeText(url);
    button.textContent = 'Copied';
    setTimeout(() => {button.textContent = 'Share';}, 1800);
  } catch { window.prompt('Copy link', url); }
});
const zone = Intl.DateTimeFormat().resolvedOptions().timeZone;
if (zone) document.cookie = 'tz=' + encodeURIComponent(zone) + '; path=/; SameSite=Lax; max-age=31536000';
const timeline = document.querySelector('#timeline');
// Count cards only after a full second in the visible tab. Observing the
// measured slot keeps this working when card markup is temporarily detached.
function metrics(path, data) {
  const options={method:'POST',keepalive:true};
  if(data){options.headers={'Content-Type':'application/json'};options.body=JSON.stringify(data);}
  return fetch('/api/pins/'+path,options).then(r=>r.status===200?r.json():null).catch(()=>null);
}
const detailViews=document.querySelector('.detail [data-views]');
function updateViews({id,viewCount}){
  if(!Number.isInteger(id)||!Number.isInteger(viewCount))return;
  for(const el of document.querySelectorAll('[data-views="'+id+'"]')) {
    el.textContent=el.textContent.replace(/^\d+/,String(viewCount));
  }
}
if(detailViews){
  const id=Number(detailViews.dataset.views);
  metrics(id+'/view?lang='+encodeURIComponent(root.lang)).then(data=>data&&updateViews({id,...data}));
}
if(location.pathname===pagePath('/search')){
  const q=new URLSearchParams(location.search).get('q');
  if(q && q.length<=300 && /\s/.test(q)) metrics('popular-queries',{q});
}
const marketPin=document.querySelector('[data-market-pin]');
const stockPin=document.querySelector('[data-stock-alerts]');
if((detailViews||timeline||marketPin||stockPin)&&window.EventSource){
  let live,channel,timer,lastStocks='';
  const num=new Intl.NumberFormat(root.lang||'en',{maximumFractionDigits:4});
  function quote(q){
    if(!Number.isFinite(q.price)||typeof q.symbol!=='string')return;
    const change=Number.isFinite(q.changePercent)?' ('+(q.changePercent>0?'+':'')+num.format(q.changePercent)+'%)':'';
    for(const slot of document.querySelectorAll('[data-quote]')){
      if(slot.dataset.quote!==q.symbol)continue;
      slot.textContent=(slot.hasAttribute('data-quote-pin')?q.symbol+' ':'')+num.format(q.price)+change;
      slot.title=[q.marketStatus,q.asOf].filter(Boolean).join(' · ');
    }
  }
  function odds({pinId,markets}){
    if(!marketPin||Number(marketPin.dataset.marketPin)!==pinId||!Array.isArray(markets))return;
    for(const host of marketPin.querySelectorAll('[data-odds-url]')){
      const market=markets.find(m=>m.url===host.dataset.oddsUrl);
      if(!market){host.textContent=window.cpLabel('Data unavailable.');continue;}
      const title=document.createElement('h3');
      title.textContent=market.title;
      const stamp=document.createElement('small');
      stamp.textContent=[market.closed?'Closed':null,market.fetchedAt?new Date(market.fetchedAt).toLocaleString():null].filter(Boolean).join(' · ');
      host.replaceChildren(title,stamp);
      for(const row of market.outcomes){
        const line=document.createElement('div');
        line.className='pin-bar';
        const score=document.createElement('b');
        const track=document.createElement('div');
        const fraction=document.createElement('i');
        const p=row.probability;
        const valid=Number.isFinite(p)&&p>=0&&p<=1;
        score.textContent=valid?num.format(p*100)+'%':'—';
        fraction.style.width=(valid?100*p:0)+'%';
        track.append(fraction);line.append(String(row.label),score,track);host.append(line);
      }
    }
  }
  function subscribe(kind,pins){
    const key=channel;
    fetch('/api/live/'+key+'/'+kind,{method:'PUT',mode:'same-origin',headers:{'content-type':'application/json'},body:JSON.stringify({pins})})
      .then(res=>{if(res.status===404&&key===channel){disconnect();setTimeout(connect,5000);}})
      .catch(()=>{});
  }
  function sync(){
    if(!channel||document.hidden)return;
    const ids=new Set();
    if(stockPin)ids.add(Number(stockPin.dataset.stockAlerts));
    if(timeline&&!timeline.hasAttribute('data-hide-quotes')){
      for(const slot of timeline.querySelectorAll('[data-quote-pin]')){
        const rect=slot.getBoundingClientRect();
        if(rect.bottom>=0&&rect.top<=innerHeight&&rect.height)ids.add(Number(slot.dataset.quotePin));
        if(ids.size>=40)break;
      }
    }
    const key=Array.from(ids).join(',');
    if(lastStocks!==key){lastStocks=key;subscribe('stocks',Array.from(ids));}
  }
  function schedule(){clearTimeout(timer);timer=setTimeout(sync,400);}
  if(timeline){window.addEventListener('scroll',schedule,{passive:true});window.addEventListener('resize',schedule);}
  function disconnect(){
    live?.close();live=null;channel=null;lastStocks='';clearTimeout(timer);
  }
  function connect(){
    if(document.hidden){disconnect();return;}
    if(live)return;
    live=new EventSource('/api/live');
    live.addEventListener('hello',event=>{
      const key=JSON.parse(event.data).id;
      if(!/^[\da-f-]{36}$/i.test(key))return;
      channel=key;lastStocks='';
      if(marketPin)subscribe('odds',[Number(marketPin.dataset.marketPin)]);
      sync();
    });
    live.addEventListener('stock',event=>quote(JSON.parse(event.data)));
    live.addEventListener('odds',event=>odds(JSON.parse(event.data)));
    live.addEventListener('notifications',event=>document.dispatchEvent(new CustomEvent('cp-inbox',{detail:JSON.parse(event.data)})));
    live.addEventListener('pin:view',event=>updateViews(JSON.parse(event.data)));
  }
  document.addEventListener('visibilitychange',connect);
  window.addEventListener('pagehide',disconnect);
  window.addEventListener('pageshow',connect);
  connect();
}
if (timeline && 'IntersectionObserver' in window) {
  const dwell=new Map(), visible=new Set(), seen=new Set(), batch=[];
  let delivery;
  function flush(){
    clearTimeout(delivery);
    delivery=null;
    if(batch.length)metrics('impressions',{ids:batch.splice(0)});
  }
  function monitor(slot){
    if(!visible.has(slot)||document.hidden){
      clearTimeout(dwell.get(slot));
      dwell.delete(slot);
      return;
    }
    if(dwell.has(slot))return;
    dwell.set(slot,setTimeout(()=>{
      dwell.delete(slot);
      const rect=slot.getBoundingClientRect();
      if(document.hidden||!slot.isConnected||
        Math.min(rect.bottom,innerHeight)-Math.max(0,rect.top)<Math.min(rect.height,innerHeight)/2)return;
      visible.delete(slot);
      impressions.unobserve(slot);
      const id=Number(slot.id.slice(4));
      if(!Number.isInteger(id)||id<=0||seen.has(id))return;
      seen.add(id);
      batch.push(id);
      if(batch.length>=200)flush();
      else delivery??=setTimeout(flush,5000);
    },1000));
  }
  const impressions=new IntersectionObserver(entries=>{
    for(const e of entries){
      if(e.isIntersecting&&e.intersectionRect.height>=Math.min(e.boundingClientRect.height,innerHeight)/2)visible.add(e.target);
      else visible.delete(e.target);
      monitor(e.target);
    }
  },{threshold:[0,.05,.1,.15,.2,.25,.3,.35,.4,.45,.5]});
  document.addEventListener('visibilitychange',()=>{
    for(const slot of visible)monitor(slot);
    if(document.hidden)flush();
  });
  window.addEventListener('pagehide',flush);
  timeline.querySelectorAll('[data-start]').forEach(slot=>impressions.observe(slot));

  const initial = new URLSearchParams(location.search);
  const date=initial.get('around')?.slice(0,10);
  const days=Array.from(timeline.querySelectorAll('[data-day]'));
  const nearest=date&&(days.find(day=>day.dataset.day>=date)||days.at(-1));
  const target = (initial.get('pin')&&document.getElementById('pin-'+initial.get('pin'))) || nearest || timeline.querySelector('.today');
  if (!location.hash && !initial.has('from_date_time') && !scrollY) target?.scrollIntoView();
  // Keep measured anchor slots for restoration. Detached contents are held
  // as markup so offscreen media and layout objects can be reclaimed.
  const snippets = new WeakMap();
  function mount(slot) {
    if (!snippets.has(slot)) return;
    slot.innerHTML = snippets.get(slot);
    snippets.delete(slot);
    slot.style.height = '';
  }
  const windowing = new IntersectionObserver(entries => {
    for (const entry of entries) {
      const slot = entry.target;
      if (entry.isIntersecting) { mount(slot); continue; }
      if (snippets.has(slot) || !entry.boundingClientRect.height ||
          slot.matches(':focus-within') || slot.querySelector('details[open], video, audio')) continue;
      snippets.set(slot, slot.innerHTML);
      slot.style.height = entry.boundingClientRect.height + 'px';
      slot.replaceChildren();
    }
  }, {rootMargin:'1600px 0px'});
  window.addEventListener('beforeprint',()=>timeline.querySelectorAll('[data-start]').forEach(mount));
  timeline.querySelectorAll('[data-start]').forEach(slot => windowing.observe(slot));
  const busy = new Set();
  const observer = new IntersectionObserver(entries => {
    for (const entry of entries) if (entry.isIntersecting) load(entry.target);
  }, {rootMargin:'1250px 0px'});
  // Earlier pins can be inserted *inside* the first day, leaving its header
  // stationary. Measure a visible card after the fetch in case the reader
  // moved while waiting. Slots keep their IDs even while unmounted.
  function visibleAnchor() {
    let edge = document.querySelector('[data-navbar]')?.getBoundingClientRect().bottom || 0;
    const controls = document.querySelector('.timeline-controls');
    if (controls && getComputedStyle(controls).position === 'sticky') {
      edge = Math.max(edge, controls.getBoundingClientRect().bottom);
    }
    for (const slot of timeline.querySelectorAll('[data-start]')) {
      const rect = slot.getBoundingClientRect();
      if (rect.top >= innerHeight) break;
      if (rect.bottom > edge && rect.height) return slot;
    }
    return timeline.querySelector('[data-start]');
  }
  async function load(link) {
    if (!link.isConnected || busy.has(link)) return;
    busy.add(link);
    const before = link.rel === 'prev';
    const oldHref = link.href;
    try {
      const url = new URL(oldHref);
      url.pathname = pagePath('/timeline-fragment');
      const response = await fetch(url);
      if (!response.ok) throw Error(response.status);
      const fragment = document.createElement('template');
      fragment.innerHTML = await response.text();
      const next = fragment.content.querySelector('a[rel="'+link.rel+'"]');
      const anchor = before && visibleAnchor();
      const top = anchor && anchor.getBoundingClientRect().top;
      const insertion = document.createDocumentFragment();
      let count = 0;
      for(const day of fragment.content.querySelectorAll('[data-day]')) {
        const prior = document.getElementById(day.id);
        const cards = document.createDocumentFragment();
        for (const slot of day.querySelectorAll('[data-start]')) {
          if (document.getElementById(slot.id)) {slot.remove(); continue;}
          count++;
          windowing.observe(slot);
          impressions.observe(slot);
          if (prior) cards.append(slot);
        }
        if(prior) {
          const grid = prior.querySelector('.cards');
          if(before) grid.prepend(cards); else grid.append(cards);
          for(const marker of day.querySelectorAll('[data-marker]')) {
            if(!prior.querySelector('[data-marker="'+marker.dataset.marker+'"]')) prior.querySelector('.rail').append(marker);
          }
        } else insertion.append(day);
      }
      observer.unobserve(link);
      if (before) link.after(insertion); else link.before(insertion);
      if (next && next.href !== oldHref && count) {
        link.href = next.href;
        observer.observe(link);
      } else link.remove();
      if (anchor) scrollBy(0, anchor.getBoundingClientRect().top - top);
    } catch {
      // The ordinary link remains usable after a transient failure.
      observer.unobserve(link);
    } finally {busy.delete(link);}
  }
  timeline.querySelectorAll('a.pager').forEach(link=>observer.observe(link));
}
function promptLogin(){
  const path=location.pathname.slice(pagePrefix.length)||'/';
  const query=new URLSearchParams({redirect:path+location.search+location.hash});
  location.assign(pagePath('/login?'+query));
}
const accountNext=document.querySelector('section.account[data-landing]')?.dataset.landing||pagePath('/');
const skipDetails=document.querySelector('[data-skip-details]');
if(skipDetails)skipDetails.href=accountNext;
for(const provider of document.querySelectorAll('a.oauth')){
  provider.addEventListener('click',()=>{
    const secure=location.protocol==='https:';
    const sameSite=secure&&provider.pathname==='/auth/apple'?'None':'Lax';
    const input=document.querySelector('form[data-request="signup"] input[name="userName"]');
    const handle=input?.value.trim().replace(/^@/,'')||'';
    const picked=/^[a-zA-Z0-9_-]{1,254}$/.test(handle);
    document.cookie='handle='+(picked?encodeURIComponent('@'+handle):'')+'; Path=/; Max-Age='+(picked?600:0)+'; SameSite='+sameSite+(secure?'; Secure':'');
    document.cookie='after_login='+encodeURIComponent(accountNext)+'; Path=/; Max-Age=600; SameSite='+sameSite+(secure?'; Secure':'');
  });
}
const loginForm=document.getElementById('login');
if(loginForm)loginForm.querySelector('button').disabled=false;
loginForm?.addEventListener('submit',async ev=>{
  ev.preventDefault();
  const form=ev.target;
  const error=form.querySelector('[role=alert]');
  form.querySelector('button').disabled=true;
  error.textContent='';
  try {
    const res=await fetch('/auth/local',{method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify(Object.fromEntries(new FormData(form)))});
    if(res.ok) location.replace(accountNext);
    else error.textContent=res.status===429?'Try again later.':'Unable to sign in. Check the email and password.';
  } catch {error.textContent='Unable to connect. Please try again.';}
  finally {form.querySelector('button').disabled=false;}
});
document.addEventListener('click', async e=>{
  const button=e.target.closest('button[data-toggle]');
  if(!button) return;
  const wasOn=button.getAttribute('aria-pressed')==='true';
  button.disabled=true;
  const label=button.textContent;
  try {
    const res=await fetch(button.dataset.toggle,{
      method:wasOn?'DELETE':'POST',
      headers:{'content-type':'application/json'},body:'{}'
    });
    if(res.status===401){ promptLogin(); return; }
    if(!res.ok) throw Error(res.status);
    button.setAttribute('aria-pressed',String(!wasOn));
    if(button.dataset.toggle.endsWith('/thread-watch')){
      const current=document.querySelector('.thread [aria-current=page]')?.closest('li')?.dataset.stop;
      const pin=button.dataset.toggle.split('/')[3];
      if(!current||current===pin)document.querySelector('button[data-toggle="/api/pins/'+pin+'/favorite"]')?.setAttribute('aria-pressed',String(!wasOn));
    }
    if(button.dataset.toggle.endsWith('/like')){
      const count=button.previousElementSibling;
      const next=Math.max(0,parseInt(count.textContent,10)+(wasOn?-1:1));
      count.textContent=next+' likes';
    }
  } catch {button.textContent='Please retry';setTimeout(()=>{button.textContent=label},2000);}
  finally {button.disabled=false;}
});

for(const form of document.querySelectorAll('form[data-settings]')){
  const button=form.querySelector('button'),status=form.querySelector('[role=status]');
  button.disabled=false;
  form.addEventListener('submit',async event=>{
    event.preventDefault();
    if(button.disabled)return;
    const mode=form.dataset.settings,data=new FormData(form),body={};
    if(mode==='password'){
      if(data.get('newPassword')!==data.get('confirm')){
        status.textContent='New passwords must match.';
        return;
      }
      body.oldPassword=data.get('oldPassword');
      body.newPassword=data.get('newPassword');
    }else if(mode==='location'){
      const name=data.get('name').trim(),lat=data.get('latitude'),lon=data.get('longitude');
      if((name||lat||lon)&&(!lat||!lon)){
        status.textContent='Enter both latitude and longitude.';
        return;
      }
      body.location=lat?{name,latitude:Number(lat),longitude:Number(lon)}:null;
      body.locationFromDevice=data.has('locationFromDevice');
    }else{
      for(const k of ['themePreference','localePreference','defaultFilterSpanPreference'])body[k]=data.get(k).trim()||null;
      for(const k of ['showCardStockPrices','remindBeforeStart','weeklyDigest'])body[k]=data.has(k);
    }
    button.disabled=true;
    status.textContent='Saving…';
    try{
      const res=await fetch(form.action,{method:'PUT',mode:'same-origin',headers:{'content-type':'application/json'},body:JSON.stringify(body)});
      if(res.status===401){promptLogin();return;}
      if(!res.ok){
        const error=await res.json().catch(()=>({}));
        status.textContent=error.message||(res.status===429?'Please wait before trying again.':mode==='password'&&res.status===403?'Check your current password.':'Unable to save changes.');
        return;
      }
      if(mode==='preferences'){
        const theme=body.themePreference||'dark';
        root.dataset.theme=resolveTheme(theme);
        try{localStorage.setItem('chronopin-theme',theme);}catch{}
      }else if(mode==='password')form.reset();
      else{
        const saved=await res.json();
        for(const key of ['latitude','longitude','name'])form.elements.namedItem(key).value=saved.location?.[key]??'';
        form.elements.namedItem('locationFromDevice').checked=saved.locationFromDevice;
      }
      status.textContent=mode==='password'?'Password changed.':'Changes saved.';
    }catch{status.textContent='Could not confirm your changes. Please reload and check.';}
    finally{button.disabled=false;}
  });
}

document.addEventListener('click',async event=>{
  const action=event.target.closest('button[data-relation]');
  if(!action)return;
  const row=action.closest('.relation');
  const status=row.querySelector('[role=status]');
  const method=action.dataset.method;
  if(method==='PUT'&&!confirm('Block '+row.querySelector('a').textContent+'? This also ends existing follows.'))return;
  for(const b of row.querySelectorAll('button'))b.disabled=true;
  status.textContent='Saving…';
  try{
    const response=await fetch(action.dataset.relation,{method,mode:'same-origin'});
    if(response.status===401){promptLogin();return;}
    if(!response.ok){
      const body=await response.json().catch(()=>({}));
      status.textContent=body.message||'Could not update this account.';
      return;
    }
    location.reload();
  }catch{status.textContent='Could not confirm this change. Please refresh.';}
  finally{for(const b of row.querySelectorAll('button'))b.disabled=false;}
});

// Begin loading each ad group only when the reader reaches it. Serialize
// related slots so that subsequent picks can avoid earlier products.
if ('IntersectionObserver' in window) {
  const seen = new Map();
  const queues = new Map();
  const add = (parent,slot,pin) => {
    const el = document.createElement('div');
    el.dataset.placement = slot;
    if (pin) el.dataset.pin = pin;
    parent.append(el);
    return el;
  };
  function googleUnit(box, unit) {
    if (unit.client !== 'ca-pub-4845333369058390' || !/^\d{6,20}$/.test(unit.slot)) return;
    if (navigator.globalPrivacyControl || navigator.doNotTrack === '1') return;
    if (!document.getElementById('cp-google-units')) {
      const script = document.createElement('script');
      script.id = 'cp-google-units';
      script.async = true;
      script.crossOrigin = 'anonymous';
      script.src = 'https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js?client=' + unit.client;
      document.head.append(script);
    }
    const ins = document.createElement('ins');
    ins.className = 'adsbygoogle';
    Object.assign(ins.dataset,{adClient:unit.client,adSlot:unit.slot,adFormat:'auto',fullWidthResponsive:'true'});
    const observer = new MutationObserver(()=>{
      if (ins.dataset.adStatus === 'unfilled') {
        observer.disconnect();
        box.replaceChildren();
      }
    });
    observer.observe(ins,{attributes:true,attributeFilter:['data-ad-status']});
    box.append(ins);
    (window.adsbygoogle ??= []).push({});
  }
  async function show(box,scope) {
    if (!box.isConnected || !box.getClientRects().length) return;
    const slot = box.dataset.placement, pinId = Number(box.dataset.pin)||undefined;
    const q = new URLSearchParams({slot,placement:1,lang:document.documentElement.lang});
    if (pinId) q.set('pin',pinId);
    if (slot==='map-strip') q.set('pins',document.getElementById('map')?.dataset.visiblePins || '');
    if (box.dataset.count) q.set('n',box.dataset.count);
    const previous = seen.get(scope)||[];
    if (previous.length) q.set('not',previous.join(','));
    const res = await fetch('/api/ads?'+q,{mode:'same-origin',cache:'no-store'});
    if (!res.ok) return;
    const {ads,store,labels,unit} = await res.json();
    if (unit) return googleUnit(box,unit);
    seen.set(scope,[...previous,...ads.map(a=>a.key)].slice(-100));
    const group = document.createDocumentFragment();
    for (const ad of ads) {
      if (!/^https:\/\//i.test(ad.url)) continue;
      const link = document.createElement('a');
      link.href=ad.url;link.target='_blank';link.rel='noreferrer sponsored';link.className='ad-tile';
      const display = ad.display||{};
      function line(tag,value) {
        if (!value) return;
        const el = document.createElement(tag); el.textContent=value; link.append(el);
      }
      line('small',labels?.label || 'Sponsored');
      if (display.image && /^(https:\/\/|\/(?![/\\]))/i.test(display.image)) {
        const img=document.createElement('img');
        img.width=64;img.height=64;img.alt='';img.referrerPolicy='no-referrer';img.src=display.image;
        link.append(img);
      }
      line('strong',display.title||ad.title||ad.program);
      if (ad.price!=null && ad.currency==='USD')
        line('b',new Intl.NumberFormat(document.documentElement.lang,{style:'currency',currency:'USD'}).format(ad.price));
      line('span',display.description||ad.body);
      line('em',display.cta);
      function report() {
        const body=JSON.stringify({key:ad.key,slot,pinId,page:location.pathname,store});
        fetch('/api/ads/click',{mode:'same-origin',keepalive:true,method:'POST',headers:{'Content-Type':'application/json'},body}).catch(()=>{});
      }
      link.onclick=report;
      link.onauxclick=e=>{if(e.button===1) report();};
      group.append(link);
    }
    if(group.childElementCount && labels?.disclosures?.length) {
      const text=document.createElement('small');text.textContent=labels.disclosures.join(' ');group.append(text);
    }
    box.replaceChildren(group);
  }
  function request(box) {
    const slot=box.dataset.placement;
    const scope=box.dataset.pin||(slot.startsWith('timeline-')?'timeline':slot);
    const prior=queues.get(scope)||Promise.resolve();
    queues.set(scope,prior.then(()=>show(box,scope)).catch(()=>{}));
  }
  const observer = new IntersectionObserver(entries=>{
    for(const entry of entries)if(entry.isIntersecting) {
      observer.unobserve(entry.target);
      request(entry.target);
    }
  });
  const menu=document.querySelector('.menu nav');
  if(menu) add(menu,'drawer');
  const strip=document.querySelector('[data-placement="pin-strip"]');
  if(strip) {
    const host=strip.closest('.detail');
    const side=add(host,'pin-side',strip.dataset.pin);
    add(host,'pin-bottom',strip.dataset.pin);
    host.classList.add('ad-detail');
    side.className='ad-rail';
  }
  const map=document.getElementById('map');
  if(map){
    const strip=add(map.parentElement,'map-strip');
    map.after(strip);
    setInterval(()=>{
      if(document.hidden) return;
      const rect=strip.getBoundingClientRect();
      if(rect.bottom>=0 && rect.top<innerHeight) request(strip);
    },150000);
  }
  const grid=document.querySelector('.workspace .results-grid');
  if(grid?.children.length && /^\/(restaurants|activities|travel|cars|products)\//.test(location.pathname.slice(pagePrefix.length))) {
    const row=add(grid,'card-grid');
    row.dataset.count=String(Math.min(8,Math.ceil((grid.children.length-1)/6)));
    if(grid.children.length>6) grid.children[5].after(row);
  }
  const feed=document.getElementById('timeline');
  if (feed) {
    let count=0;
    const insert=day=>{
      if (++count%7) return;
      const row=document.createElement('div');
      row.dataset.placement='timeline-row';
      day.after(row);
      observer.observe(row);
    };
    feed.querySelectorAll('[data-day]').forEach(insert);
    new MutationObserver(records=>{
      for(const change of records)for(const day of change.addedNodes)if(day.matches?.('[data-day]')) insert(day);
    }).observe(feed,{childList:true});
  }
  document.querySelectorAll('[data-placement]').forEach(box=>observer.observe(box));
}

// Notification contents stay out of shared page responses. The preview is
// same-origin, authenticated and independently rendered by the page server.
(()=>{
  const inbox=document.querySelector('#inbox');
  if(!inbox)return;
  const menu=document.querySelector('.menu');
  const preview=inbox.querySelector('#inbox-items');
  const badge=inbox.querySelector('summary span');
  const t=window.cpLabel||((s)=>s);
  let loading=false,updated=0,generation=0;
  function count(n){
    badge.textContent=n>99?'99+':String(n);
    badge.hidden=!(n>0);
  }
  async function update(){
    if(loading||document.hidden||Date.now()-updated<30000)return;
    const revision=++generation;
    loading=true;preview.setAttribute('aria-busy','true');
    try{
      const response=await fetch(pagePath('/notifications/preview'),{mode:'same-origin',redirect:'error',cache:'no-store'});
      if(response.status===401){inbox.hidden=true;return;}
      if(!response.ok)throw Error();
      const html=await response.text();
      if(generation!==revision)return;
      const template=document.createElement('template');
      template.innerHTML=html;
      const list=template.content.querySelector('.notices');
      if(!list)throw Error();
      count(Number(list.dataset.unread));
      preview.replaceChildren(list);
      updated=Date.now();
    }catch{
      if(!preview.firstChild)preview.textContent=t('Notifications unavailable.');
    }finally{loading=false;preview.removeAttribute('aria-busy');}
  }
  document.addEventListener('cp-inbox',event=>{
    const unread=event.detail?.unreadCount;
    if(!Number.isInteger(unread))return;
    if(String(unread)!==badge.textContent)updated=0;
    count(unread);
    if(inbox.open)update();
  });
  const existing=document.querySelector('main .notices');
  if(existing)count(Number(existing.dataset.unread));
  else setTimeout(update,800);
  inbox.addEventListener('toggle',()=>{if(inbox.open){if(menu)menu.open=false;update();}});
  menu?.addEventListener('toggle',()=>{if(menu.open)inbox.open=false;});
  document.addEventListener('visibilitychange',update);
  document.addEventListener('keydown',e=>{
    if(e.key==='Escape'&&inbox.open){inbox.open=false;inbox.querySelector('summary').focus();}
  });
  document.addEventListener('click',async e=>{
    if(!inbox.contains(e.target))inbox.open=false;
    const button=e.target.closest('[data-read-all]');
    if(!button||button.disabled)return;
    const status=button.nextElementSibling;
    button.disabled=true;status.textContent=t('Saving…');
    try{
      const response=await fetch('/api/notifications/read',{method:'POST',mode:'same-origin',redirect:'error'});
      if(!response.ok)throw Error();
      generation++;
      count(0);
      document.querySelectorAll('.notices [data-new],.notices [data-read-all]').forEach(el=>el.remove());
      document.querySelectorAll('.notices').forEach(el=>el.dataset.unread='0');
      status.textContent=t('Saved.');
    }catch{button.disabled=false;status.textContent=t('Unable to save changes.');}
  });
})();
