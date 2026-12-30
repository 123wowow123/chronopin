'use strict';
const root = document.documentElement;
// Standalone previews may omit lang. Intl rejects an empty language tag.
if (!root.lang) root.lang = 'en';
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
try { root.dataset.theme = resolveTheme(localStorage.getItem('chronopin-theme') || localStorage.getItem('theme') || 'dark'); } catch {}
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
const compactViews = new Intl.NumberFormat(root.lang, {notation:'compact',maximumFractionDigits:1});
const detailViews=document.querySelector('.detail [data-views]');
function updateViews({id,viewCount}){
  if(!Number.isInteger(id)||!Number.isInteger(viewCount))return;
  for(const el of document.querySelectorAll('[data-views="'+id+'"]')) {
    el.textContent=el.closest('.pin-card')?compactViews.format(viewCount):el.textContent.replace(/^\d+/,String(viewCount));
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
const marketPin=document.querySelector('.insight[data-market-pin]');
const rankedResults=document.querySelector('[data-search-results="relevance"]');
const hasMarketCards=timeline||rankedResults||document.querySelector('.card-markets');
const stockPin=document.querySelector('[data-stock-alerts]');
if((detailViews||hasMarketCards||marketPin||stockPin)&&window.EventSource){
  let live,channel,timer,lastStocks='',lastOdds='';
  const num=new Intl.NumberFormat(root.lang,{maximumFractionDigits:4});
  function quote(q){
    if(!Number.isFinite(q.price)||typeof q.symbol!=='string')return;
    const change=Number.isFinite(q.changePercent)?' ('+(q.changePercent>0?'+':'')+num.format(q.changePercent)+'%)':'';
    for(const slot of document.querySelectorAll('[data-quote]')){
      if(slot.dataset.quote!==q.symbol)continue;
      slot.textContent=(slot.hasAttribute('data-quote-pin')?q.symbol+' ':'')+num.format(q.price)+change;
      slot.title=[q.marketStatus,q.asOf].filter(Boolean).join(' · ');
    }
  }
  const percent=new Intl.NumberFormat(root.lang,{style:'percent',maximumFractionDigits:1});
  function cardOdds(host,market){
    const title=host.querySelector('.market-label span');
    const leaders=host.querySelector('.leaders');
    const rows=market?.outcomes?.slice(0,2)||[];
    // A cited exchange still has a usable link if live figures are unavailable.
    title.textContent=market?.title||(window.cpLabel('Source')+' ↗');
    host.title=[title.textContent,market?.closed?'Closed':'',
      market?.fetchedAt?new Date(market.fetchedAt).toLocaleString():''].filter(Boolean).join(' · ');
    host.classList.toggle('closed',!!market?.closed);
    leaders.hidden=!rows.length;
    leaders.replaceChildren();
    for(const row of rows){
      const label=document.createElement('span'),score=document.createElement('b');
      const p=row.probability;
      label.textContent=row.label;
      if(Number.isFinite(p)&&p>=0&&p<=1){
        label.style.setProperty('--probability',100*p+'%');
        score.textContent=percent.format(p);
      }else score.textContent='—';
      leaders.append(label,score);
    }
  }
  function odds({pinId,markets}){
    if(!Number.isInteger(pinId)||!Array.isArray(markets))return;
    for(const host of document.querySelectorAll('[data-market-pin="'+pinId+'"] [data-odds-url]')){
      const market=markets.find(m=>m.url===host.dataset.oddsUrl);
      if(host.classList.contains('card-market')){cardOdds(host,market);continue;}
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
    const results = timeline || rankedResults;
    if(results&&!results.hasAttribute('data-hide-quotes')){
      for(const slot of results.querySelectorAll('[data-quote-pin]')){
        const rect=slot.getBoundingClientRect();
        if(rect.bottom>=0&&rect.top<=innerHeight&&rect.height)ids.add(Number(slot.dataset.quotePin));
        if(ids.size>=40)break;
      }
    }
    const key=Array.from(ids).join(',');
    if(lastStocks!==key){lastStocks=key;subscribe('stocks',Array.from(ids));}
    // Include only the cards near the viewport, even on a long search page.
    const markets=new Set();
    if(marketPin)markets.add(Number(marketPin.dataset.marketPin));
    if(hasMarketCards){
      for(const slot of document.querySelectorAll('.card-markets')){
        const rect=slot.getBoundingClientRect();
        if(rect.height&&rect.bottom>=-300&&rect.top<=innerHeight+300)markets.add(Number(slot.dataset.marketPin));
        if(markets.size>=40)break;
      }
    }
    const nextOdds=Array.from(markets).join(',');
    if(lastOdds!==nextOdds){lastOdds=nextOdds;subscribe('odds',Array.from(markets));}
  }
  function schedule(){clearTimeout(timer);timer=setTimeout(sync,400);}
  if(hasMarketCards){window.addEventListener('scroll',schedule,{passive:true});window.addEventListener('resize',schedule);document.addEventListener('cp-results',schedule);}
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
      channel=key;lastStocks='';lastOdds='';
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
// The navigation links are the source of truth, including the locale,
// filters, cutoff and cursor. Keep them usable on failure or keyboard focus.
function observePages(host, insert) {
  const search = host.dataset.searchResults;
  const scope = search ? host.parentElement : host;
  const selector = search ? '.search-paging > a.pager' : 'a.pager';
  const busy = new Set();
  const observer = new IntersectionObserver(entries => {
    for (const entry of entries) if (entry.isIntersecting) load(entry.target);
  }, {rootMargin:search?'2500px 0px':'1250px 0px'});
  async function load(link) {
    if (!link.isConnected || busy.has(link) || link.matches(':focus,.retry')) return;
    const before = link.rel !== 'next';
    const oldHref = link.href;
    busy.add(link);
    host.setAttribute('aria-busy','true');
    try {
      const url = new URL(oldHref);
      if (search) url.searchParams.set('fragment','results');
      else url.pathname = pagePath('/timeline-fragment');
      const response = await fetch(url,{mode:'same-origin',redirect:'error'});
      if (!response.ok) throw Error(response.status);
      const template = document.createElement('template');
      template.innerHTML = await response.text();
      if (!link.isConnected || link.matches(':focus') || oldHref !== link.href) return;
      const fragment = template.content;
      const items = search ? fragment.querySelector('[data-search-results]') : fragment;
      const next = fragment.querySelector(selector+'[rel="'+link.rel+'"]');
      const nextUrl = next && new URL(next.getAttribute('href'),location.href);
      if (nextUrl && (nextUrl.origin !== location.origin || nextUrl.pathname !== link.pathname)) throw Error();
      if (search && items?.dataset.searchResults !== search) {
        if (!fragment.querySelector('.search-empty')) throw Error();
      }
      const count = items ? insert(items, before, link) : 0;
      observer.unobserve(link);
      if (nextUrl && nextUrl.href !== oldHref && count) {
        link.href = nextUrl.href;
        observer.observe(link);
      } else if (search) link.parentElement.remove();
      else link.remove();
      if (count) document.dispatchEvent(new Event('cp-results'));
    } catch {
      link.classList.add('retry');
      observer.unobserve(link);
    } finally {
      busy.delete(link);
      if (!busy.size) host.removeAttribute('aria-busy');
    }
  }
  for (const link of scope.querySelectorAll(selector)) {
    // Ranking grows down only. An explicitly bookmarked offset keeps its
    // normal link to earlier results above the grid.
    if (search === 'relevance' && link.rel !== 'next') continue;
    if (search) link.parentElement.classList.add('enhanced');
    observer.observe(link);
  }
  if (search) {
    // A long footer can place the sentinel above the observer margin when
    // the reader jumps directly to the bottom of the document.
    const end = scope.querySelector(selector+'[rel="next"]');
    if (end) window.addEventListener('scroll', () => {
      if (end.isConnected && scrollY+innerHeight >= document.documentElement.scrollHeight-100) load(end);
    }, {passive:true});
  }
}
if (rankedResults && 'IntersectionObserver' in window) {
  const seen = new Set(Array.from(rankedResults.children,card=>card.dataset.pinId));
  observePages(rankedResults, items => {
    const cards = document.createDocumentFragment();
    for (const card of items.querySelectorAll(':scope > .pin-card[data-pin-id]')) {
      const id = card.dataset.pinId;
      if (seen.has(id)) continue;
      seen.add(id);
      cards.append(card);
    }
    const count = cards.childElementCount;
    rankedResults.append(cards);
    return count;
  });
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
  const whole = timeline.hasAttribute('data-whole') || initial.has('from_date_time');
  const focusId = initial.get('pin') ? 'pin-'+initial.get('pin') : location.hash.slice(1);
  const columns = () => Number(getComputedStyle(timeline).getPropertyValue('--cols')) || 1;
  let tracks = columns();
  const dates = new Intl.DateTimeFormat(root.lang==='en'?'en-US':root.lang, {
    day:'2-digit',month:'2-digit',year:'numeric',timeZone:'UTC'
  });
  let lunar;
  try {
    lunar = new Intl.DateTimeFormat('zh-CN-u-ca-chinese',{timeZone:'UTC',year:'numeric',month:'long',day:'numeric'});
    if(lunar.resolvedOptions().calendar!=='chinese')lunar=null;
  } catch {}
  function localizeDay(day) {
    const time=day.querySelector('.date time');
    if(!time)return;
    const date=new Date(day.dataset.day+'T12:00:00Z');
    if(!Number.isFinite(date.getTime()))return;
    time.textContent=dates.format(date);
    day.setAttribute('aria-label',time.textContent);
    const span=day.querySelector('[data-days]');
    const delta=Number(span.dataset.days);
    if(delta && root.lang!=='en'){
      const years=Math.abs(delta)>=365;
      span.textContent=new Intl.NumberFormat(root.lang,{style:'unit',unit:years?'year':'day',unitDisplay:'long',maximumFractionDigits:1}).format(years?delta/365.2425:delta);
    }
    if(!lunar || date.getUTCFullYear() < -103)return;
    const parts=Object.fromEntries(lunar.formatToParts(date).map(p=>[p.type,p.value]));
    const n=Number(parts.day);
    if(!n || !parts.month)return;
    const label=parts.month+({10:'初十',20:'二十',30:'三十'}[n]||'初十廿'[Math.floor(n/10)]+'〇一二三四五六七八九'[n%10]);
    const link=document.createElement('a');
    link.className='day-chip lunar';
    link.lang='zh-CN';
    link.textContent=label;
    link.title='农历 '+(parts.yearName||'')+'年'+label;
    link.href='https://www.google.com/search?q='+encodeURIComponent(link.title)+'&hl='+root.lang;
    link.target='_blank';
    link.rel='noopener nofollow';
    span.after(link);
  }

  // Measure cards independently. Empty, detached slots keep their last height.
  function spanRows(slot,height){
    if(height>0)slot.style.setProperty('--rows',String(Math.ceil(height)+10));
  }
  const measures=new ResizeObserver(entries=>{
    for(const entry of entries)spanRows(entry.target,entry.contentRect.height);
  });
  // Keep measured anchor slots for restoration. Detached contents are held
  // as markup so offscreen media and layout objects can be reclaimed.
  const snippets = new WeakMap();
  function mount(slot) {
    if (!snippets.has(slot)) return;
    slot.innerHTML = snippets.get(slot);
    snippets.delete(slot);
    slot.style.height = '';
  }
  function stash(slot,height) {
    if(snippets.has(slot))return;
    snippets.set(slot,slot.innerHTML);
    if(height)slot.style.height=height+'px';
    slot.replaceChildren();
  }
  function arrange(day) {
    const grid=day.querySelector('.cards');
    const slots=Array.from(grid.querySelectorAll('[data-start]'));
    if(!slots.length)return;
    const ranked=slots.map((slot,index)=>{
      const [sure,lift,key]=slot.dataset.priority.split(',').map(Number);
      return {slot,index,rank:slot.id===focusId?2:sure,lift,key};
    });
    if(!whole){
      ranked.sort((a,b)=>b.rank-a.rank||b.key-a.key);
      const best=ranked.splice(0,12).sort((a,b)=>(b.rank===2)-(a.rank===2)||b.lift-a.lift);
      // The first two stacks are always the same four pins. Keep phone order chronological.
      const first=best.splice(0,Math.min(4,tracks*2)).sort((a,b)=>(tracks===1?0:b.lift-a.lift)||a.index-b.index);
      ranked.unshift(...first,...best);
    }
    const limit=whole?slots.length:tracks*2;
    ranked.forEach(({slot},i)=>{
      const wasHidden=slot.hidden;
      slot.hidden=i>=limit;
      if(slot.hidden){
        measures.unobserve(slot);
        stash(slot);
        return;
      }
      if(wasHidden)mount(slot);
      const track=whole || i<4 ? i%(whole?tracks:Math.min(2,tracks))+1 : Math.floor(i/2)+1;
      slot.style.setProperty('--track',String(track));
      slot.style.order=String(i);
      measures.observe(slot);
    });
    grid.classList.toggle('packed',tracks>1);
    grid.parentElement.classList.toggle('has-more',slots.length>limit);
    const more=day.querySelector('.day-more a');
    more.querySelector('span').textContent='('+slots.length+')';
    // A template fragment has an inert owner document until insertion.
    const url=new URL(more.getAttribute('href'),location.href);
    for(const key of ['created_within','created_since','near','within','f']){
      if(initial.get(key))url.searchParams.set(key,initial.get(key));
    }
    if(initial.get('hasFavorite'))url.searchParams.set('f','watch');
    more.href=url.href;
  }
  function measureDays(days){
    const heights=[];
    for(const day of days)for(const slot of day.querySelectorAll('[data-start]:not([hidden])')){
      heights.push([slot,slot.getBoundingClientRect().height]);
    }
    for(const [slot,height] of heights)spanRows(slot,height);
  }
  function prepareDay(day) {
    localizeDay(day);
    arrange(day);
  }
  const days=Array.from(timeline.querySelectorAll('[data-day]'));
  for(const day of days)prepareDay(day);
  measureDays(days);
  timeline.classList.add('enhanced');
  // Remember the visible date before the viewport changes. Reading the first
  // visible slot during resize would already see the new, unmeasured columns.
  let reading, width=innerWidth, frame, alignStart;
  function rememberDate(){
    frame=0;
    if(width!==innerWidth)return;
    const day=visibleDay();
    if(day)reading={day,top:day.getBoundingClientRect().top};
  }
  // Offscreen cards regain their natural heights when mounted. Keep the
  // date in place through those extra layout passes, until the reader scrolls.
  function followAnchor(position){
    let top, timeout;
    alignStart=()=>{
      position();
      top=scrollY;
      rememberDate();
    };
    function release(){
      clearTimeout(timeout);
      alignStart=null;
      observer.disconnect();
      window.removeEventListener('scroll',check);
    }
    function check(){
      if(width===innerWidth && Math.abs(scrollY-top)>2)release();
    }
    const observer=new ResizeObserver(()=>{check();alignStart?.();});
    alignStart();
    window.addEventListener('scroll',check,{passive:true});
    observer.observe(timeline);
    timeout=setTimeout(release,3500);
  }
  window.addEventListener('scroll',()=>{
    if(!frame)frame=requestAnimationFrame(rememberDate);
  },{passive:true});
  window.addEventListener('resize',()=>{
    if(width===innerWidth)return;
    width=innerWidth;
    const anchor=reading;
    const next=columns();
    const days=timeline.querySelectorAll('[data-day]');
    if(next!==tracks){
      tracks=next;
      for(const day of days)arrange(day);
    }
    measureDays(days);
    if(alignStart)alignStart();
    else if(anchor)followAnchor(()=>scrollBy(0,anchor.day.getBoundingClientRect().top-anchor.top));
    rememberDate();
  });
  let openMarker;
  function closeMarker(){
    openMarker?.setAttribute('aria-expanded','false');
    openMarker=null;
  }
  document.addEventListener('click',event=>{
    const marker=event.target.closest('.rail-marker');
    const toggle=marker && marker!==openMarker;
    closeMarker();
    if(toggle){openMarker=marker;marker.setAttribute('aria-expanded','true');}
  });
  document.addEventListener('keydown',event=>{if(event.key==='Escape')closeMarker();});
  window.addEventListener('scroll',closeMarker,{passive:true});

  const date=initial.get('around')?.slice(0,10);
  const nearest=date&&(days.find(day=>day.dataset.day>=date)||days.at(-1));
  const target = (initial.get('pin')&&document.getElementById('pin-'+initial.get('pin'))) || nearest || timeline.querySelector('.today');
  const startSearch = timeline.dataset.searchResults && !initial.has('from_date_time') && !initial.has('offset');
  if (!location.hash && (!whole || startSearch) && !scrollY && target){
    target.closest('.day').classList.add('requested-day');
    followAnchor(()=>target.scrollIntoView());
  }
  rememberDate();
  const windowing = new IntersectionObserver(entries => {
    for (const entry of entries) {
      const slot = entry.target;
      if (entry.isIntersecting) { mount(slot); continue; }
      if (snippets.has(slot) || !entry.boundingClientRect.height ||
          slot.matches(':focus-within') || slot.querySelector('details[open], video, audio')) continue;
      stash(slot,entry.boundingClientRect.height);
    }
  }, {rootMargin:'1600px 0px'});
  window.addEventListener('beforeprint',()=>timeline.querySelectorAll('[data-start]').forEach(mount));
  timeline.querySelectorAll('[data-start]').forEach(slot => windowing.observe(slot));
  // Earlier pins can be inserted *inside* the first day, leaving its header
  // stationary. Measure a visible card after the fetch in case the reader
  // moved while waiting. Slots keep their IDs even while unmounted.
  // The ordered collection stays live as pages are inserted. Avoid scanning
  // every pin (including offscreen slots) in each scroll frame.
  function visibleDay(){
    const days=timeline.getElementsByClassName('day');
    let lo=0, hi=days.length;
    while(lo<hi){
      const mid=(lo+hi)>>1;
      if(days[mid].getBoundingClientRect().bottom<=60)lo=mid+1;
      else hi=mid;
    }
    return days[lo];
  }
  function visibleAnchor() {
    const day=visibleDay();
    if(!day)return;
    const edge=day.querySelector('.rail').getBoundingClientRect();
    const y=tracks===1 || innerWidth<1024 ? edge.bottom : 52;
    // Uneven columns can leave the tail of an earlier card visible in
    // another track. Keep the card at the reading edge of the first track
    // steady when inserting a page that redistributes the columns.
    let fallback;
    for (const slot of day.querySelectorAll('[data-start]:not([hidden])')) {
      const rect=slot.getBoundingClientRect();
      if(rect.bottom<=y || rect.top>=innerHeight)continue;
      fallback ??= slot;
      if(tracks===1 || slot.style.getPropertyValue('--track')==='1')return slot;
    }
    return fallback || day;
  }
  observePages(timeline, (items,before,link) => {
    const anchor = before && visibleAnchor();
    const top = anchor && anchor.getBoundingClientRect().top;
    const anchorDay = anchor && anchor.closest('[data-day]');
    const dayTop = anchorDay && anchorDay.getBoundingClientRect().top;
    const insertion = document.createDocumentFragment();
    let count = 0;
    const changed=[];
    for(const day of items.querySelectorAll('[data-day]')) {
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
          if(!prior.querySelector('[data-marker="'+marker.dataset.marker+'"]')) prior.querySelector('.day-tags').append(marker);
        }
        arrange(prior);
        changed.push(prior);
      } else {
        prepareDay(day);
        insertion.append(day);
        changed.push(day);
      }
    }
    if (timeline.dataset.searchResults) {
      if (before) timeline.prepend(insertion); else timeline.append(insertion);
    } else if (before) link.after(insertion);
    else link.before(insertion);
    measureDays(changed);
    if(alignStart)alignStart();
    else if(anchor?.hidden)scrollBy(0,anchorDay.getBoundingClientRect().top-dayTop);
    else if(anchor) {
      const restore = () => scrollBy(0,anchor.getBoundingClientRect().top-top);
      if (whole) followAnchor(restore);
      else restore();
    }
    return count;
  });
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
    const metric=button.querySelector('[data-count]');
    if(metric){
      const count=Number(metric.dataset.count || metric.textContent || 0);
      const next=Math.max(0,count+(wasOn?-1:1));
      metric.dataset.count=String(next);
      metric.textContent=compactViews.format(next);
    }else if(button.dataset.toggle.endsWith('/like')){
      const count=button.previousElementSibling;
      if(!count || !/^\d+ likes?$/.test(count.textContent.trim()))return;
      const next=Math.max(0,parseInt(count.textContent,10)+(wasOn?-1:1));
      count.textContent=next+' likes';
    }
  } catch {
    const message=document.createElement('span');
    message.setAttribute('role','alert');
    message.textContent=cpLabel('Please retry');
    button.after(message);
    setTimeout(()=>message.remove(),2000);
  }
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
    const strip=slot==='map-strip';
    if (strip) {
      q.set('pins',document.getElementById('map')?.dataset.visiblePins || '');
      const room=innerWidth-(innerWidth>=1280?524:88);
      q.set('n',String(Math.max(1,Math.floor((room+8)/232))));
    }
    if (box.dataset.count) q.set('n',box.dataset.count);
    const previous = seen.get(scope)||[];
    if (previous.length) q.set('not',previous.join(','));
    const res = await fetch('/api/ads?'+q,{mode:'same-origin',cache:'no-store'});
    if (!res.ok) return;
    const {ads,store,labels,unit} = await res.json();
    if (unit) return googleUnit(box,unit);
    seen.set(scope,[...previous,...ads.map(a=>a.key)].slice(-100));
    const group = document.createDocumentFragment();
    const row=strip?document.createElement('div'):group;
    if(strip)row.className='map-ads';
    for (const ad of ads) {
      if (!/^https:\/\//i.test(ad.url)) continue;
      const link = document.createElement('a');
      link.href=ad.url;link.target='_blank';link.rel='noreferrer sponsored';link.className='ad-tile';
      const display = ad.display||{};
      function line(tag,value) {
        if (!value) return;
        const el = document.createElement(tag); el.textContent=value; link.append(el);
      }
      if(!strip)line('small',labels?.label || 'Sponsored');
      if (display.image && /^(https:\/\/|\/(?![/\\]))/i.test(display.image)) {
        const img=document.createElement('img');
        img.width=64;img.height=64;img.alt='';img.referrerPolicy='no-referrer';img.src=display.image;
        link.append(img);
      }
      if(strip)line('small',labels?.label || 'Sponsored');
      line('strong',display.title||ad.title||ad.program);
      if (ad.price!=null && ad.currency==='USD')
        line('b',new Intl.NumberFormat(document.documentElement.lang,{style:'currency',currency:'USD'}).format(ad.price));
      if(strip){
        link.title=display.description||ad.body||display.cta||'';
        if(ad.price==null||ad.currency!=='USD')line('span',display.cta||link.title);
      }else{
        line('span',display.description||ad.body);
        line('em',display.cta);
      }
      function report() {
        const body=JSON.stringify({key:ad.key,slot,pinId,page:location.pathname,store});
        fetch('/api/ads/click',{mode:'same-origin',keepalive:true,method:'POST',headers:{'Content-Type':'application/json'},body}).catch(()=>{});
      }
      link.onclick=report;
      link.onauxclick=e=>{if(e.button===1) report();};
      row.append(link);
    }
    if(strip && row.childElementCount)group.append(row);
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
    const column=host.querySelector('[data-pin-side]');
    const side=add(column || host,'pin-side',strip.dataset.pin);
    add(host,'pin-bottom',strip.dataset.pin);
    host.classList.add('ad-detail');
    if(!column)side.className='ad-rail';
  }
  const map=document.getElementById('map');
  if(map && !new URLSearchParams(location.search).get('show')){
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
  inbox.addEventListener('toggle',()=>{if(inbox.open){if(menu?.open)menu.close();update();}});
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
