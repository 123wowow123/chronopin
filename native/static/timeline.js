'use strict';
const root = document.documentElement;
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
if((detailViews||timeline) && window.EventSource){
  let live;
  function connect(){
    if(document.hidden){live?.close();live=null;return;}
    if(live)return;
    live=new EventSource('/api/live');
    live.addEventListener('pin:view',event=>updateViews(JSON.parse(event.data)));
  }
  document.addEventListener('visibilitychange',connect);
  window.addEventListener('pagehide',()=>{live?.close();live=null;});
  window.addEventListener('pageshow',connect);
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
      const anchor = before && timeline.querySelector('[data-day]');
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

// Count a placement only as it enters the viewport. Failed ad requests leave
// the timeline and detail page usable.
if('IntersectionObserver' in window){
  const placements=new IntersectionObserver(entries=>{
    for(const entry of entries)if(entry.isIntersecting){
      placements.unobserve(entry.target);
      showPlacement(entry.target).catch(()=>{});
    }
  });
  document.querySelectorAll('[data-placement]').forEach(box=>placements.observe(box));
}
async function showPlacement(box){
  const slot=box.dataset.placement,pinId=Number(box.dataset.pin)||undefined;
  const q=new URLSearchParams({slot,n:2,placement:1,lang:document.documentElement.lang});
  if(pinId)q.set('pin',pinId);
  const res=await fetch('/api/ads?'+q,{mode:'same-origin'});
  if(!res.ok)return;
  const {ads,store}=await res.json();
  for(const ad of ads){
    if(!/^https:\/\//i.test(ad.url))continue;
    const link=document.createElement('a');
    link.href=ad.url;link.target='_blank';link.rel='noreferrer sponsored';link.className='ad-tile';
    const label=document.createElement('small');
    label.textContent='Sponsored';
    link.append(label);
    if(ad.imageUrl&&/^https:\/\//i.test(ad.imageUrl)){
      const img=document.createElement('img');
      img.width=64;img.height=64;img.alt='';img.referrerPolicy='no-referrer';img.src=ad.imageUrl;
      link.append(img);
    }
    const title=document.createElement('strong');title.textContent=ad.title||ad.program;link.append(title);
    if(ad.body)link.append(document.createTextNode(ad.body));
    link.onclick=()=>{
      const body=JSON.stringify({key:ad.key,slot,pinId,page:location.pathname,store});
      fetch('/api/ads/click',{mode:'same-origin',keepalive:true,method:'POST',headers:{'Content-Type':'application/json'},body}).catch(()=>{});
    };
    box.append(link);
  }
}
