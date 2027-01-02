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
document.querySelector('#theme')?.addEventListener('click', () => {
  window.cpTheme(({dark:'light', light:'cream', cream:'dark'})[root.dataset.theme]);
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
    if(el.closest('.panel-time')){
      el.title=(el.title||el.textContent).replace(/^\d+/,String(viewCount));
      el.textContent=el.title.replace(/^\d+/,compactViews.format(viewCount));
    }else{
      el.textContent=el.closest('.pin-card')?compactViews.format(viewCount):el.textContent.replace(/^\d+/,String(viewCount));
    }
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
// The stored guide ratings remain visible if the live provider has no data.
const placePanel=document.querySelector('.pin-story [data-place-id]');
if(placePanel) loadPinPlace(placePanel).catch(()=>{});
async function loadPinPlace(panel){
  const id=Number(panel.dataset.placeId);
  if(!Number.isSafeInteger(id)||id<1)return;
  const response=await fetch('/api/pins/'+id+'/place',{referrerPolicy:'no-referrer'});
  if(!response.ok||response.status===204)return;
  const place=await response.json();
  if(!panel.isConnected||!place)return;
  const facts=panel.querySelector('.place-facts');
  const scores=facts.querySelector('.place-scores');
  function add(parent,tag,cls,text){
    const el=document.createElement(tag);
    if(cls)el.className=cls;
    if(text!=null)el.textContent=text;
    parent.append(el);
    return el;
  }
  function external(parent,cls,url,text){
    if(typeof url!=='string'||!URL.canParse(url)||!['https:','http:'].includes(new URL(url).protocol))return;
    const a=add(parent,'a',cls,text);
    a.href=url;
    a.target='_blank';
    a.rel='noopener noreferrer nofollow';
    return a;
  }
  const num=new Intl.NumberFormat(root.lang);
  const plurals=new Intl.PluralRules(root.lang);
  for(const score of place.scores||[]){
    if(!Number.isFinite(score.rating)||!score.source)continue;
    const value=score.rating.toFixed(1);
    const item=external(scores,'place-rating',score.url)||add(scores,'span','place-rating');
    item.title=cpLabel('{source} rating: {rating} out of {max}').replace('{source}',()=>score.source).replace('{rating}',value).replace('{max}','5');
    add(item,'b','',value);
    add(item,'span','',score.source);
    if(Number.isSafeInteger(score.count)&&score.count>=0){
      const form=plurals.select(score.count);
      const key='{count} reviews ['+form+']';
      const text=form==='one'?cpLabel('{count} review'):clientLabels[key]||cpLabel('{count} reviews');
      add(item,'small','',text.replace('{count}',num.format(score.count)));
    }
    scores.hidden=false;
  }
  const open=place.hours?.openNow;
  if(typeof open==='boolean'){
    const hours=add(facts,'span','place-hours',cpLabel(open?'Open now':'Closed'));
    hours.classList.toggle('open',open);
    if(open&&place.hours.closing)add(hours,'span','',place.hours.closing);
  }
  const booking=place.reservation;
  if(booking?.url){
    external(facts,'place-book',booking.url,booking.provider?
      cpLabel('Book on {provider}').replace('{provider}',()=>booking.provider):cpLabel('Book a table'));
  }
  const busy=place.busy;
  if(busy){
    const trends={'much-less':'Not busy',less:'Less busy than usual',usual:'As busy as usual',
      more:'Busier than usual','much-more':'As busy as it gets'};
    const level=busy.live??busy.typical;
    const trend=Object.hasOwn(trends,busy.trend)?cpLabel(trends[busy.trend]):null;
    if(trend||Number.isFinite(level)||Number.isFinite(busy.waitMinutes)){
      const row=add(panel,'div','place-busy');
      if(trend)add(row,'b','',trend);
      else if(Number.isFinite(busy.live))add(row,'b','',cpLabel('{percent}% as busy as its peak').replace('{percent}',num.format(busy.live)));
      if(Number.isFinite(level)){
        const bar=add(row,'progress');
        bar.max=100;
        bar.value=Math.min(100,Math.max(0,level));
        bar.setAttribute('aria-label',cpLabel('{percent}% as busy as its busiest hour').replace('{percent}',num.format(bar.value)));
      }
      if(Number.isFinite(busy.waitMinutes))add(row,'span','',cpLabel('about {minutes} min wait').replace('{minutes}',num.format(busy.waitMinutes)));
    }
  }
  facts.hidden=scores.hidden&&facts.childElementCount===1;
  panel.hidden=facts.hidden&&panel.childElementCount===1;
}

const marketPin=document.querySelector('.insight[data-market-pin]');
const articleBadges=document.querySelector('.pin-story .article-badges');
function tradedVolume(value){
  if(!articleBadges||!Number.isFinite(value)||value<=0)return;
  let chip=articleBadges.querySelector('.story-volume');
  if(!chip){
    chip=document.createElement('span');
    chip.className='story-volume';
    chip.title=cpLabel('Money traded on the prediction markets this pin cites. Polymarket reports dollars; Kalshi counts contracts, priced here at their last trade.');
    chip.innerHTML='<svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m3 18 7-7 4 4 7-9m-7 0h7v7"/></svg><b></b>';
    articleBadges.append(chip);
  }
  const amount=new Intl.NumberFormat(root.lang,{style:'currency',currency:'USD',notation:'compact',maximumFractionDigits:1}).format(value);
  chip.querySelector('b').textContent=cpLabel('{amount} traded').replace('{amount}',()=>amount);
}
if(articleBadges)tradedVolume(Number(articleBadges.querySelector('[data-stored-volume]')?.dataset.storedVolume));
const rankedResults=document.querySelector('[data-search-results="relevance"]');
const hasMarketCards=timeline||rankedResults||document.querySelector('.card-markets');
const stockPin=document.querySelector('[data-stock-alerts]');
const liveMenu=document.getElementById('site-menu');
const livePage=detailViews||hasMarketCards||marketPin||stockPin||document.getElementById('inbox');
if((livePage||liveMenu)&&window.EventSource){
  let live,channel,timer,opened=false,lastStocks='',lastOdds='';
  const num=new Intl.NumberFormat(root.lang,{maximumFractionDigits:4});
  const tickerPrice=new Intl.NumberFormat(root.lang,{style:'currency',currency:'USD',currencyDisplay:'narrowSymbol'});
  const tickerChange=new Intl.NumberFormat(root.lang,{maximumFractionDigits:2,signDisplay:'exceptZero'});
  function quote(q){
    if(!Number.isFinite(q.price)||typeof q.symbol!=='string')return;
    const change=Number.isFinite(q.changePercent)?' ('+(q.changePercent>0?'+':'')+num.format(q.changePercent)+'%)':'';
    for(const slot of document.querySelectorAll('[data-quote]')){
      if(slot.dataset.quote!==q.symbol)continue;
      if(slot.closest('.stock-group')){
        slot.textContent=tickerPrice.format(q.price);
        if(Number.isFinite(q.changePercent)){
          const delta=document.createElement('small');
          delta.textContent=tickerChange.format(q.changePercent)+'%';
          slot.dataset.direction=q.changePercent>0?'up':q.changePercent<0?'down':'flat';
          slot.append(delta);
        }
      }else slot.textContent=(slot.hasAttribute('data-quote-pin')?q.symbol+' ':'')+num.format(q.price)+change;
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
    if(marketPin&&Number(marketPin.dataset.marketPin)===pinId){
      tradedVolume(markets.reduce((sum,m)=>Number.isFinite(m?.volume)&&m.volume>0?sum+m.volume:sum,0));
    }
    for(const host of document.querySelectorAll('[data-market-pin="'+pinId+'"] [data-odds-url]')){
      const market=markets.find(m=>m.url===host.dataset.oddsUrl);
      if(host.classList.contains('card-market')){cardOdds(host,market);continue;}
      const card=host.closest('.market-row');
      if(!card)continue;
      card.classList.toggle('is-closed',!!market?.closed);
      card.classList.toggle('has-odds',!!market);
      if(!market){host.textContent=window.cpLabel('Data unavailable.');continue;}
      const title=document.createElement('h3');
      title.textContent=market.title;
      const stamp=document.createElement('small');
      stamp.className='market-stamp';
      if(market.closed)stamp.textContent=window.cpLabel('Closed');
      const updated=new Date(market.fetchedAt);
      if(market.fetchedAt&&Number.isFinite(updated.getTime())){
        const time=document.createElement('time');
        time.dateTime=updated.toISOString();
        time.title=window.cpLabel('Updated')+' · '+updated.toLocaleString(root.lang);
        time.textContent=updated.toLocaleString(root.lang,{month:'short',day:'numeric',hour:'numeric',minute:'2-digit'});
        stamp.append(time);
      }
      host.replaceChildren(stamp,title);
      const rows=Array.isArray(market.outcomes)?market.outcomes:[];
      if(!rows.length){host.append(window.cpLabel('Data unavailable.'));continue;}
      const list=document.createElement('ul');
      list.className='market-outcomes';
      const normalize=text=>String(text||'').trim().toLowerCase().replace(/[?.]+$/,'');
      for(const row of rows){
        const line=document.createElement('li');
        const label=document.createElement('span');
        const duplicate=rows.length===1&&normalize(row.label)===normalize(market.title);
        label.textContent=duplicate?window.cpLabel('Probability'):row.label;
        const score=document.createElement('b');
        const p=row.probability;
        const valid=Number.isFinite(p)&&p>=0&&p<=1;
        score.textContent=valid?num.format(p*100)+'%':'—';
        line.append(label,score);
        if(valid&&!market.closed)line.style.setProperty('--chance',(p*100)+'%');
        list.append(line);
      }
      host.append(list);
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
    if(document.hidden||(!livePage&&!liveMenu?.open)){disconnect();return;}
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
    live.addEventListener('messages',event=>document.dispatchEvent(new CustomEvent('cp-messages',{detail:JSON.parse(event.data)})));
    live.addEventListener('dm',event=>document.dispatchEvent(new CustomEvent('cp-dm',{detail:JSON.parse(event.data)})));
    live.addEventListener('open',()=>{
      document.dispatchEvent(new CustomEvent('cp-live-open'));
      if(opened)document.dispatchEvent(new Event('cp-live-reconnect'));
      opened=true;
    });
    for(const type of ['pin:save','pin:update','pin:remove']){
      live.addEventListener(type,event=>{
        const pin=JSON.parse(event.data);
        if(Number.isSafeInteger(pin?.id)&&pin.id>0)
          document.dispatchEvent(new CustomEvent('cp-pin-change',{detail:{type,pin}}));
      });
    }
    live.addEventListener('notifications',event=>document.dispatchEvent(new CustomEvent('cp-inbox',{detail:JSON.parse(event.data)})));
    live.addEventListener('pin:view',event=>updateViews(JSON.parse(event.data)));
  }
  if(!livePage){
    liveMenu.addEventListener('cp-menu-open',connect);
    // Reopening the drawer already fetches its highlights. Only a dropped
    // connection while the menu stays open needs a reconnect refresh.
    liveMenu.addEventListener('close',()=>{opened=false;disconnect();});
  }
  document.addEventListener('visibilitychange',connect);
  window.addEventListener('pagehide',disconnect);
  window.addEventListener('pageshow',connect);
  connect();
}
// Keep the status and its recovery action together so an unsuccessful
// read never strands the reader or forces a full page refresh.
function resultsFeedback(box, message, action, label='Try again') {
  box.classList.add('results-feedback');
  const text=document.createElement('span');
  text.textContent=cpLabel(message);
  if (!box.matches('[role=status]')) text.setAttribute('role','status');
  box.replaceChildren(text);
  if (action) {
    const button=document.createElement('button');
    button.type='button';
    button.textContent=cpLabel(label);
    button.onclick=action;
    box.append(button);
  }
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
  async function load(link, retry=false) {
    if (!link.isConnected || busy.has(link) || (!retry && link.matches(':focus,.retry'))) return;
    if (retry) link.querySelector('.pager-state').textContent=cpLabel('Loading…');
    const before = link.rel !== 'next';
    const oldHref = link.href;
    busy.add(link);
    host.setAttribute('aria-busy','true');
    try {
      const url = new URL(oldHref);
      if (search) url.searchParams.set('fragment','results');
      else url.pathname = pagePath('/timeline-fragment');
      const response = await fetch(url,{mode:'same-origin',redirect:'error',signal:AbortSignal.timeout(15000)});
      if (!response.ok) throw Error(response.status);
      const template = document.createElement('template');
      template.innerHTML = await response.text();
      if (!link.isConnected || (!retry && link.matches(':focus')) || oldHref !== link.href) return;
      const fragment = template.content;
      const items = search ? fragment.querySelector('[data-search-results]') : fragment;
      const next = fragment.querySelector(selector+'[rel="'+link.rel+'"]');
      const nextUrl = next && new URL(next.getAttribute('href'),location.href);
      if (nextUrl && (nextUrl.origin !== location.origin || nextUrl.pathname !== link.pathname)) throw Error();
      if (search && items?.dataset.searchResults !== search) {
        if (!fragment.querySelector('.search-empty')) throw Error();
      }
      if (retry) {
        link.querySelector('.pager-state').remove();
        link.classList.remove('retry');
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
      observer.unobserve(link);
      let state=link.querySelector('.pager-state');
      if (!state) {
        state=document.createElement('span');
        state.className='pager-state';
        state.setAttribute('role','status');
        link.prepend(state);
      }
      state.textContent=cpLabel('Try again');
      link.classList.add('retry');
    } finally {
      busy.delete(link);
      if (!busy.size) host.removeAttribute('aria-busy');
    }
  }
  for (const link of scope.querySelectorAll(selector)) {
    // Ranking grows down only. An explicitly bookmarked offset keeps its
    // normal link to earlier results above the grid.
    if (search === 'relevance' && link.rel !== 'next') continue;
    // Plain Retry keeps the current feed intact. Modified clicks and the
    // original link still allow opening that page separately.
    link.addEventListener('click',event=>{
      if (!link.matches('.retry') || event.button || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
      event.preventDefault();
      load(link,true);
    });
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
// The ordered collection stays live as pages are inserted. Avoid scanning
// every pin (including offscreen slots) in each scroll frame.
function visibleDay(feed,edge=60){
  const days=feed.getElementsByClassName('day');
  let lo=0, hi=days.length;
  while(lo<hi){
    const mid=(lo+hi)>>1;
    if(days[mid].getBoundingClientRect().bottom<=edge)lo=mid+1;
    else hi=mid;
  }
  return days[lo];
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
  let focusId = initial.get('pin') ? 'pin-'+initial.get('pin') : location.hash.slice(1);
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
    const day=visibleDay(timeline);
    if(day)reading={day,top:day.getBoundingClientRect().top};
  }
  // Offscreen cards regain their natural heights when mounted. Keep the
  // date in place through those extra layout passes, until the reader scrolls.
  let stopHold;
  function followAnchor(position){
    stopHold?.();
    let top, timeout;
    alignStart=()=>{
      position();
      top=scrollY;
      rememberDate();
    };
    function release(){
      stopHold=null;
      clearTimeout(timeout);
      alignStart=null;
      observer.disconnect();
      window.removeEventListener('scroll',check);
    }
    function check(){
      if(width===innerWidth && Math.abs(scrollY-top)>2)release();
    }
    stopHold=release;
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

  // A watched card can be folded below a day's display limit. Promote it
  // before scrolling, and retain its position while nearby cards remount.
  let cancelMove;
  timeline.revealItem = item => {
    cancelMove?.();
    stopHold?.();
    const day=item.closest('.day');
    const card=item.hasAttribute('data-start');
    timeline.querySelector('.week-target')?.classList.remove('week-target');
    day.classList.add('requested-day');
    if(card){
      focusId=item.id;
      if(item.hidden)arrange(day);
      mount(item);
      measureDays([day]);
      item.classList.add('week-target');
    }
    const start=scrollY;
    const offset=()=>{
      const {top,height}=item.getBoundingClientRect();
      const edge=parseFloat(getComputedStyle(item).scrollMarginTop)||60;
      return top-(card && height < innerHeight*.8 ? Math.max(edge,(innerHeight-height)/2) : edge);
    };
    let frame;
    const controller=new AbortController();
    cancelMove=()=>{
      controller.abort();
      cancelAnimationFrame(frame);
      cancelMove=null;
    };
    for(const type of ['wheel','touchstart','pointerdown','keydown']){
      window.addEventListener(type,cancelMove,{passive:true,signal:controller.signal});
    }
    const begin=performance.now();
    const duration=matchMedia('(prefers-reduced-motion: reduce)').matches ||
      Math.abs(offset())>innerHeight*2 ? 0 : 320;
    function move(now){
      if(!item.isConnected || item.hidden){cancelMove();return;}
      if(now-begin >= duration){
        cancelMove();
        followAnchor(()=>{if(item.isConnected && !item.hidden)scrollBy(0,offset());});
        return;
      }
      // Recalculate the destination on each frame as virtual cards hydrate.
      const progress=1-(1-(now-begin)/duration)**3;
      scrollTo(0,start+(scrollY+offset()-start)*progress);
      frame=requestAnimationFrame(move);
    }
    move(begin);
  };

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
  function visibleAnchor() {
    const day=visibleDay(timeline);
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
  // The live feed is anonymous. Only the timeline renderer can decide if a
  // changed pin belongs in this viewer's watch, radius and confidence filters.
  // Batch bursts by pin and reuse each rendered page for adjacent changes.
  if (!timeline.dataset.searchResults) {
    const changes = new Map();
    const scope = new URL(timeline.querySelector('a.pager')?.href || location.href);
    scope.pathname = pagePath('/timeline-fragment');
    for (const key of ['pin','around','from_date_time','last_pin_id']) scope.searchParams.delete(key);
    if (initial.get('f') === 'watch') scope.searchParams.set('hasFavorite','1');
    const clock = new Intl.DateTimeFormat('sv-SE',{timeZone:zone,year:'numeric',month:'2-digit',day:'2-digit'});
    let busy = false, timer = 0;

    function applyCard(id,slot) {
      const old = document.getElementById('pin-'+id);
      const previous = old?.closest('[data-day]');
      const current = slot && document.getElementById(slot.closest('[data-day]').id);
      if (!previous && !current) return;
      const anchor = visibleAnchor();
      const top = anchor?.getBoundingClientRect().top;
      if (old) {
        windowing.unobserve(old);
        impressions.unobserve(old);
        measures.unobserve(old);
        visible.delete(old);
        monitor(old);
        old.remove();
      }
      if (current) {
        const grid = current.querySelector('.cards');
        grid.querySelector('.day-notes')?.remove();
        const start = Date.parse(slot.dataset.start);
        const next = Array.from(grid.querySelectorAll('[data-start]')).find(other => {
          const at = Date.parse(other.dataset.start);
          return at > start || (at === start && Number(other.id.slice(4)) > id);
        });
        grid.insertBefore(slot,next || null);
        windowing.observe(slot);
        if (!seen.has(id)) impressions.observe(slot);
      }
      const changed = new Set([previous,current].filter(Boolean));
      for (const day of changed) {
        if (day.querySelector('[data-start]')) arrange(day);
        else if (!day.matches('.today') && !day.querySelector('[data-marker]')) day.remove();
        else day.querySelector('.day-content').classList.remove('has-more');
      }
      measureDays(changed);
      if (anchor?.isConnected && !anchor.hidden) scrollBy(0,anchor.getBoundingClientRect().top-top);
      document.dispatchEvent(new Event('cp-results'));
    }

    async function drain() {
      if (busy || document.hidden || !changes.size) return;
      busy = true;
      const batch = Array.from(changes.values()).sort((a,b) =>
        Date.parse(a.utcStartDateTime)-Date.parse(b.utcStartDateTime) || a.id-b.id);
      const first = batch[0];
      const url = new URL(scope);
      if ('pin-'+first.id === focusId) url.searchParams.set('pin',first.id);
      else {
        url.searchParams.set('from_date_time',first.utcStartDateTime);
        url.searchParams.set('last_pin_id',first.id-1);
      }
      try {
        const response = await fetch(url,{mode:'same-origin',cache:'no-store',redirect:'error'});
        if (!response.ok) return;
        const fragment = document.createElement('template');
        fragment.innerHTML = await response.text();
        if (!fragment.content.querySelector('[data-day],.empty')) return;
        for (const pin of batch) {
          if (changes.get(pin.id) !== pin) continue;
          const slot = fragment.content.getElementById('pin-'+pin.id);
          // Only the first requested pin is known to be within this cursor.
          if (!slot && pin !== first) continue;
          changes.delete(pin.id);
          applyCard(pin.id,slot);
        }
      } catch { /* Keep the current cards if the site cannot be reached. */ }
      finally {
        if (changes.get(first.id) === first) changes.delete(first.id);
        busy = false;
        if (changes.size) timer = setTimeout(drain,150);
      }
    }
    document.addEventListener('cp-pin-change',({detail:{type,pin}}) => {
      const at = new Date(pin.utcStartDateTime);
      const day = Number.isFinite(at.getTime()) &&
        (pin.allDay ? at.toISOString().slice(0,10) : clock.format(at));
      if (type === 'pin:remove' || !day || !document.getElementById('day-'+day)) {
        changes.delete(pin.id);
        applyCard(pin.id,null);
        return;
      }
      changes.set(pin.id,pin);
      clearTimeout(timer);
      timer = setTimeout(drain,350);
    });
    document.addEventListener('visibilitychange',drain);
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
    if(cancelMove)return count;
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
// Pin buttons can be repeated or serialized as the reader scrolls. Keep
// committed changes in this page only, and restore any remounted button.
const pinToggles=(()=>{
  const saved=new Map(), pending=new Set();
  const buttons=path=>document.querySelectorAll('button[data-toggle="'+path+'"]');
  function sync(button) {
    const path=button.dataset.toggle, state=saved.get(path);
    if(pending.has(path)) {
      button.dataset.toggleSaving='';
      button.disabled=true;
    } else if(button.hasAttribute('data-toggle-saving')) {
      button.disabled=false;
      delete button.dataset.toggleSaving;
    }
    const before=button.getAttribute('aria-pressed')==='true', on=state?.on??before;
    if(before!==on)button.setAttribute('aria-pressed',on);
    if(button.hasAttribute('data-like-picker')) {
      if(state)button.dataset.likePicker=state.reaction;
      if(on!==before||on&&button.querySelector('[data-emoji]')?.dataset.emoji!==button.dataset.likePicker)
        button.dispatchEvent(new Event('cp-reaction',{bubbles:true}));
    }
    const metric=button.querySelector('[data-count]');
    if(metric&&state) {
      const count=Number(metric.dataset.count || metric.textContent || 0);
      const next=Number.isInteger(state.count)?state.count:count+Number(on)-Number(before);
      if(Number.isFinite(next)) {
        metric.dataset.count=String(Math.max(0,next));
        metric.textContent=compactViews.format(Math.max(0,next));
      }
    }
    if(root.lang!=='en')return;
    if(path.endsWith('/thread-watch')) {
      button.title=button.textContent=on?'Stop watching this thread':'Watch this thread';
    }else if(metric&&button.closest('.pin-story,.pin-card')) {
      const like=path.endsWith('/like'), count=Number(metric.dataset.count||metric.textContent);
      const label=like?(on?'Unlike this pin':'Like this pin'):(on?'Stop watching':'Watch this pin');
      button.title=label;
      button.setAttribute('aria-label',label+' ('+count+(like?' likes)':' watching)'));
    }
  }
  function commit(path,state) {
    saved.set(path,state);
    for(const b of buttons(path))sync(b);
  }
  // Only an explicit add that actually received a 401 can be resumed. Never
  // turn a failed removal into an add or toggle off an existing selection.
  const returnKey='chronopin.pin-action';
  const returnPath=()=>location.pathname+location.search+location.hash;
  function remember(path,reaction) {
    try {
      sessionStorage.setItem(returnKey,JSON.stringify({path,reaction,page:returnPath(),time:Date.now()}));
    } catch { /* Without session storage the reader can press the button again. */ }
  }
  function takeAction() {
    if (document.querySelector('section.account[data-landing]')) return;
    try {
      const raw=sessionStorage.getItem(returnKey);
      if (!raw) return;
      sessionStorage.removeItem(returnKey);
      const item=JSON.parse(raw), age=Date.now()-item.time;
      if (item.page!==returnPath() || !(age>=0 && age<15*60*1000)) return;
      if (!/^\/api\/pins\/[1-9]\d*\/(like|favorite|thread-watch)$/.test(item.path)) return;
      if (item.reaction!==undefined && (!item.path.endsWith('/like') ||
          !['love','haha','wow','sad','angry','like'].includes(item.reaction))) return;
      return item;
    } catch { /* Expired or unavailable tab state requires a fresh click. */ }
  }
  async function change(button,reaction,resuming=false) {
    const path=button.dataset.toggle;
    const parsed=/^\/api\/pins\/([1-9]\d*)\/(like|favorite|thread-watch)$/.exec(path);
    if(!parsed || button.disabled || pending.has(path))return;
    const [,id,key]=parsed;
    const on=reaction===undefined?button.getAttribute('aria-pressed')!=='true':!!reaction;
    const paths=[path];
    if(key!=='like')paths.push('/api/pins/'+id+'/'+(key==='favorite'?'thread-watch':'favorite'));
    for(const url of paths) {
      pending.add(url);
      for(const b of buttons(url))sync(b);
    }
    try {
      const res=await fetch(path,{
        method:on?'POST':'DELETE',mode:'same-origin',redirect:'error',cache:'no-store',
        signal:AbortSignal.timeout(15000),headers:{'content-type':'application/json'},
        body:JSON.stringify(key==='like' && on?{reaction:reaction||'love'}:{})
      });
      if(res.status===401 && !resuming){
        if(on)remember(path,reaction);
        promptLogin();
        return;
      }
      if(!res.ok) throw Error(res.status);
      const data=await res.json();
      if(key==='thread-watch'){
        const watching=data.watching??on;
        commit(path,{on:watching});
        const ids=new Set(data.pinIds||[Number(id)]);
        for(const b of document.querySelectorAll('button[data-toggle$="/favorite"]')) {
          if(!ids.has(Number(b.dataset.toggle.split('/')[3])))continue;
          saved.set(b.dataset.toggle,{on:watching});
          sync(b);
        }
      }else if(key==='like'){
        const liked=data.hasLike??on;
        commit(path,{on:liked,count:data.likeCount,reaction:liked?(data.myReaction||reaction||'love'):''});
      }else{
        const watching=data.hasFavorite??on;
        commit(path,{on:watching,count:data.favoriteCount});
        if(!resuming&&watching===on&&button.isConnected&&!matchMedia('(prefers-reduced-motion: reduce)').matches){
          button.getAnimations().filter(a=>a.id==='watch-pop').forEach(a=>a.cancel());
          button.animate([{scale:'.93'},{scale:watching?'1.15':'1.04',offset:.44},{scale:'1'}],
            {id:'watch-pop',duration:300,easing:'ease-out'});
          if(watching){
            const eyes=document.createElement('span');
            eyes.className='watch-reaction';
            eyes.setAttribute('aria-hidden','true');
            eyes.textContent='👀';
            button.append(eyes);
            const rise=eyes.animate([
              {transform:'translateY(0) scale(.4)',opacity:0},
              {transform:'translateY(-18px) scale(1.12) rotate(-9deg)',opacity:1,offset:.28},
              {transform:'translateY(-25px) scale(1) rotate(6deg)',opacity:1,offset:.65},
              {transform:'translateY(-37px) scale(.8)',opacity:0}
            ],{duration:740,easing:'ease-out'});
            rise.onfinish=rise.oncancel=()=>eyes.remove();
          }
        }
      }
      if(key!=='like') document.dispatchEvent(new Event('cp-watch-change'));
    }finally{
      for(const url of paths) {
        pending.delete(url);
        for(const b of buttons(url))sync(b);
      }
    }
  }
  for(const b of document.querySelectorAll('button[data-toggle$="/thread-watch"]'))sync(b);
  document.addEventListener('DOMContentLoaded',async()=>{
    const action=takeAction();
    const related=document.querySelector('section[data-related]');
    if (!action && !related) return;
    let loading, observer;
    async function showRelated(feedback=document.createElement('div')) {
      observer?.disconnect();
      related.setAttribute('aria-busy','true');
      // Avoid a loading flash or any gap for a fast empty response.
      let waiting;
      if (feedback.isConnected) resultsFeedback(feedback,'Loading…');
      else waiting=setTimeout(()=>{
        resultsFeedback(feedback,'Loading…');
        related.append(feedback);
      },250);
      try {
        const response=await fetch(pagePath('/pin/'+related.dataset.related+'/related/cards'),{
          mode:'same-origin',redirect:'error',cache:'no-store',signal:AbortSignal.timeout(15000)
        });
        if (!response.ok) throw Error(response.status);
        const grid=related.querySelector('.results-grid');
        grid.innerHTML=await response.text();
        feedback.remove();
        related.hidden=!grid.childElementCount;
      } catch {
        resultsFeedback(feedback,'Unable to load results. Please try again.',()=>{
          loading=showRelated(feedback);
        });
        if (!feedback.isConnected) related.append(feedback);
      } finally {
        clearTimeout(waiting);
        related.querySelector('h2').hidden=false;
        related.setAttribute('aria-busy','false');
      }
    }
    const load=()=>loading??=showRelated();
    if(related){
      observer=new IntersectionObserver(entries=>{
        if(entries.some(entry=>entry.isIntersecting))void load();
      },{rootMargin:'400px 0px'});
      observer.observe(related);
    }
    if(!action || !await window.cpChatAccount)return;
    // On long pin pages the clicked card is still far below the viewport.
    if(!buttons(action.path).length && related)await load();
    const target=buttons(action.path)[0];
    if(!target || target.disabled)return;
    if(target.getAttribute('aria-pressed')!=='true') {
      try {await change(target,action.reaction,true)}
      catch {showRetry(target)}
    }
    requestAnimationFrame(()=>(target.closest('.pin-card')||target).scrollIntoView({block:'center'}));
  },{once:true});
  return {sync,change};
})();
document.addEventListener('click',async e=>{
  const button=e.target.closest('button[data-toggle]');
  if(!button || button.disabled)return;
  try {await pinToggles.change(button)}
  catch {showRetry(button)}
});
function showRetry(button){
  const message=document.createElement('span');
  message.setAttribute('role','alert');
  message.textContent=cpLabel('Please retry');
  button.after(message);
  setTimeout(()=>message.remove(),2000);
}

const profileTabs=document.querySelector('.profile-sections');
if(profileTabs){
  const edges=()=>{
    const track=profileTabs.getBoundingClientRect();
    const first=profileTabs.firstElementChild.getBoundingClientRect(),last=profileTabs.lastElementChild.getBoundingClientRect();
    profileTabs.toggleAttribute('data-start-fade',Math.min(first.left,last.left)<track.left-1);
    profileTabs.toggleAttribute('data-end-fade',Math.max(first.right,last.right)>track.right+1);
  };
  profileTabs.addEventListener('scroll',edges,{passive:true});
  const showTab=()=>{
    const tab=profileTabs.querySelector('[aria-current]');
    if(!tab)return;
    const track=profileTabs.getBoundingClientRect(), r=tab.getBoundingClientRect();
    if(r.left<track.left || r.right>track.right)profileTabs.scrollLeft+=(r.left+r.right-track.left-track.right)/2;
    edges();
  };
  showTab();
  new ResizeObserver(showTab).observe(profileTabs);
  document.fonts.ready.then(showTab);
}
for(const form of document.querySelectorAll('form[data-settings]')){
  const button=form.querySelector('button:not([type=button])'),status=form.querySelector('[role=status]');
  button.disabled=false;
  const mode=form.dataset.settings;
  if(mode==='password'){
    const hint=form.querySelector('#password-hint'),bar=hint.querySelector('[data-strength]');
    const input=form.elements.newPassword,confirm=form.elements.confirm;
    function update(){
      const value=input.value;
      const score=[value.length>=8,value.length>=12,/[a-z]/.test(value)&&/[A-Z]/.test(value),/\d/.test(value),/[^a-z0-9]/i.test(value)].filter(Boolean).length;
      const level=['Weak','Weak','Fair','Good','Strong','Strong'][score];
      bar.hidden=!value;
      bar.dataset.strength=level;
      bar.firstElementChild.style.width=Math.max(10,score*20)+'%';
      hint.firstElementChild.textContent=value?level:'Use 3 or more characters.';
      confirm.setCustomValidity(confirm.value && value!==confirm.value?'New passwords must match.':'');
    }
    form.addEventListener('input',()=>{update();status.textContent='';});
    form.addEventListener('reset',()=>queueMicrotask(update));
    update();
  }
  form.addEventListener('submit',async event=>{
    event.preventDefault();
    if(button.disabled)return;
    const data=new FormData(form),body={};
    if(mode==='password'){
      if(data.get('newPassword')!==data.get('confirm')){
        status.textContent='New passwords must match.';
        return;
      }
      body.oldPassword=data.get('oldPassword');
      body.newPassword=data.get('newPassword');
    }else if(mode==='notifications'){
      for(const k of ['remindBeforeStart','weeklyDigest'])body[k]=data.has(k);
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
      body.showCardStockPrices=data.has('showCardStockPrices');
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
        window.cpTheme(body.themePreference);
      }else if(mode==='password')form.reset();
      else if(mode==='location'){
        const saved=await res.json();
        for(const key of ['latitude','longitude','name'])form.elements.namedItem(key).value=saved.location?.[key]??'';
        form.elements.namedItem('locationFromDevice').checked=saved.locationFromDevice;
      }
      status.textContent=mode==='password'?'Password changed.':'Changes saved.';
    }catch{status.textContent='Could not confirm your changes. Please reload and check.';}
    finally{button.disabled=false;}
  });
}

for (const b of document.querySelectorAll('button[data-relation$="/follow"]')) b.setAttribute('aria-pressed',b.dataset.method==='DELETE');
// A successful block ends a follow, including when it was initiated
// from the pin or comment menu instead of the account controls.
function syncPinBlock(group,id,blocked) {
  if(!['users','companies'].includes(group)||!/^[1-9]\d*$/.test(id))return;
  const base='/api/'+group+'/'+id;
  for(const block of document.querySelectorAll('[data-pin-main-end] [data-relation="'+base+'/block"]')) {
    const row=block.closest('.relation');
    const contact=row.querySelector('.chat-contact');
    if(contact)contact.hidden=blocked;
    block.dataset.method=blocked?'DELETE':'PUT';
    block.setAttribute('aria-pressed',blocked);
    block.textContent=cpLabel(blocked?'Unblock':'Block');
    let follow=row.querySelector('[data-relation$="/follow"]');
    if(blocked)follow?.remove();
    else if(!follow) {
      follow=document.createElement('button');
      follow.type='button';
      follow.dataset.relation=base+'/follow';
      follow.dataset.method='POST';
      follow.setAttribute('aria-pressed','false');
      follow.textContent=cpLabel('Follow');
      block.before(follow);
    }
  }
}
document.addEventListener('click',async event=>{
  const action=event.target.closest('button[data-relation]');
  if(!action||action.disabled)return;
  const row=action.closest('.relation');
  const status=row?.querySelector('[role=status]');
  const method=action.dataset.method, url=action.dataset.relation;
  const parsed=/^\/api\/(users|companies)\/([1-9]\d*)\/(follow|block)$/.exec(url);
  if(!parsed||!status)return;
  const [,group,id,kind]=parsed;
  if(method==='PUT'&&!confirm('Block '+row.querySelector('a').textContent+'? This also ends existing follows.'))return;
  const locked=row.querySelectorAll('button:is([data-relation],.user-menu):not(:disabled)');
  for(const b of locked)b.disabled=true;
  status.textContent=cpLabel('Saving…');
  try{
    const response=await fetch(url,{method,mode:'same-origin',redirect:'error',cache:'no-store',signal:AbortSignal.timeout(15000)});
    if(response.status===401){promptLogin();return;}
    if(!response.ok){
      const body=await response.json().catch(()=>({}));
      status.textContent=body.message||'Could not update this account.';
      return;
    }
    if(kind==='follow' && action.closest('.profile-page')) {
      location.reload();
      return;
    }
    if(kind==='follow'){
      const data=await response.json();
      const following=data.following??(method==='POST');
      for(const b of document.querySelectorAll('[data-relation="'+url+'"]')){
        b.dataset.method=following?'DELETE':'POST';
        b.setAttribute('aria-pressed',following);
        if (b.classList.contains('pin-follow')) {
          b.textContent=following?b.dataset.following:b.dataset.idle;
        } else {
          b.textContent=cpLabel(following?'Unfollow':'Follow');
        }
        const totals=b.closest('.pin-social')?.querySelector('[data-follow-totals]') ||
          b.closest('.search-social')?.querySelector('span');
        if(totals && Number.isInteger(data.followerCount)) {
          const n=data.followerCount;
          totals.textContent=n+(n===1?' follower':' followers')+
            (Number.isInteger(data.followingCount)?' · '+data.followingCount+' following':'');
        }
      }
    }else if(action.closest('[data-pin-main-end]')){
      const blocked=method==='PUT';
      syncPinBlock(group,id,blocked);
      document.dispatchEvent(new CustomEvent('cp-block',{detail:{group,id,blocked}}));
    }else {
      // Profile lists need the next matching record and updated pagination.
      location.reload();
    }
    status.textContent='';
  }catch{status.textContent='Could not confirm this change. Please refresh.';}
  finally{for(const b of locked)b.disabled=false;}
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
    if(strip && row.childElementCount) {
      row.setAttribute('role','group');
      row.setAttribute('aria-label',labels?.label || 'Sponsored');
      if(labels?.disclosures?.length)row.setAttribute('aria-description',labels.disclosures.join(' '));
      group.append(row);
    } else if(group.childElementCount && labels?.disclosures?.length) {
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
    if(!host.querySelector('[data-placement=pin-bottom]'))add(host,'pin-bottom',strip.dataset.pin);
    host.classList.add('ad-detail');
    if(!column)side.className='ad-rail';
    else side.hidden=true; // Wait for pin-detail.js to measure the available space.
  }
  const map=document.querySelector('.map-screen #map');
  const filters=document.getElementById('map-filter');
  if(map && filters) {
    const strip=add(map.parentElement,'map-strip');
    map.after(strip);
    // Layer switches now reuse the same map. Only show ads on the Pins layer.
    const syncLayer=()=>{strip.hidden=Boolean(filters.elements.show.value);};
    syncLayer();
    filters.addEventListener('mapfilterschange',syncLayer);
    setInterval(()=>{
      if(document.hidden || strip.hidden) return;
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
