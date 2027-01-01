'use strict';
(async()=>{
  const status=document.getElementById('map-status');
  const element=document.getElementById('map');
  const form=document.getElementById('map-filter');
  const screen=element.closest('.map-screen');
  const tools=screen.querySelector('[data-map-tools]');
  const layers=screen.querySelector('.map-layers');
  const drawer=document.querySelector('[data-drawer-panels]');
  const mobile=matchMedia('(width < 64rem)');
  const labels=window.cpLabel || (text=>text);
  const list=document.querySelector('.map-list');
  // The accessible list is collapsed by default. Surface empty searches
  // independently of its count, without covering the layer controls.
  const empty=document.createElement('p');
  empty.className='map-empty';
  empty.setAttribute('aria-hidden','true');
  empty.hidden=true;
  screen.append(empty);
  const more=list.querySelector('button');
  let market=form.elements.show.value==='market';
  const spans=form.querySelector('[data-map-span]');
  // A bookmark's absolute date stays in effect until its slider moves.
  const boundaries=[['from','past'],['to','future']];
  for(const [name,side] of boundaries) {
    form.elements[side].addEventListener('change',()=>delete form.elements[name].dataset.absolute);
  }
  form.addEventListener('formdata',({formData})=>{
    for(const [name,side] of boundaries) {
      const date=form.elements[name];
      if(date.hasAttribute('data-absolute')) formData.delete(side);
      else {
        formData.delete(name);
        if(formData.get(side)==='')formData.set(side,'all');
      }
    }
  });
  function switchLayer(){
    const listings=form.elements.show.value==='market';
    spans.hidden=listings;
    spans.querySelector('fieldset').disabled=listings;
    for(const [name] of boundaries)form.elements[name].disabled=listings;
  }
  switchLayer();
  if(!window.L||!window.cpMaps){status.textContent='Map unavailable.';return;}
  const map=window.cpMaps.create(element);
  // The server renders exact UTC boundaries for the first visit. Update the
  // same inputs on subsequent changes, including Back and Forward. Match
  // event_bound's month overflow for past dates and clamping for future dates.
  function relativeDate(span,now,future) {
    const match=/^(\d+(?:\.\d+)?)(m|h|d|w|mo|y)$/i.exec(span);
    if(!match)return '';
    const unit=match[2].toLowerCase();
    const n=Number(match[1])*(future?1:-1);
    const date=new Date(now);
    if(unit==='mo'||unit==='y'){
      const month=date.getUTCMonth()+n*(unit==='y'?12:1);
      const day=date.getUTCDate();
      date.setUTCMonth(month);
      if(future && date.getUTCDate()!==day)date.setUTCDate(0);
    }else{
      date.setTime(now+n*({m:60000,h:3600000,d:86400000,w:604800000})[unit]);
    }
    return Number.isNaN(date.getTime())?'':date.toISOString();
  }
  const fallback=screen.querySelector('.map-fallback');
  const back=screen.querySelector('.map-return');
  function syncFilters(query) {
    const values={created_within:query.get('created_within')??query.get('posted')??''};
    if(values.created_within==='all')values.created_within='';
    const listings=query.has('listing')||query.has('listings')||query.get('show')==='market';
    form.elements.show.value=listings?'market':query.get('show')||'';
    form.elements.q.value=query.get('q')||'';
    if(form.elements.f)form.elements.f.disabled=query.get('f')!=='watch';
    switchLayer();
    const now=Date.now();
    const alternative=new URL(fallback.href);
    const scope=new URLSearchParams(query);
    scope.set('view','list');
    if(listings)scope.set('show','market');
    for(const [name,side] of boundaries){
      const date=form.elements[name];
      const absolute=query.has(name);
      const span=absolute?'':query.get(side)||(query.has('pin')?'all':'1y');
      values[side]=span==='all'?'':span;
      const exact=relativeDate(values[side],now,side==='future');
      date.toggleAttribute('data-absolute',absolute);
      if(exact)date.dataset.boundary=exact;
      else delete date.dataset.boundary;
      date.value=(absolute?query.get(name):exact).slice(0,10);
      scope.delete(side);
      scope.set(name,date.value);
    }
    alternative.search=scope;
    fallback.href=alternative;
    if(back)back.hidden=!query.has('pin')&&!query.has('returnTo');
    for(const a of layers.querySelectorAll('a')){
      const url=new URL(a.href);
      const name=url.searchParams.get('show')||'';
      url.search='';
      for(const key of ['q','from','to','past','future','f','created_within','posted','lang']){
        if(query.has(key))url.searchParams.set(key,query.get(key));
      }
      if(name==='restaurants' && name!==form.elements.show.value){
        for(const [field,side] of boundaries){
          url.searchParams.delete(field);
          url.searchParams.set(side,'all');
        }
      }
      url.searchParams.set('show',name);
      a.href=url;
      if(form.elements.show.value===name)a.setAttribute('aria-current','page');
      else a.removeAttribute('aria-current');
    }
    form.dispatchEvent(new CustomEvent('mapfilterschange',{bubbles:true,detail:values}));
  }
  function apply(url) {
    const sameQuery=(url.searchParams.get('q')||'').trim()===(new URL(location.href).searchParams.get('q')||'').trim();
    if(url.href!==location.href)history.pushState(null,'',url);
    syncFilters(url.searchParams);
    refresh(url.searchParams,sameQuery);
  }
  form.dataset.live='';
  form.addEventListener('submit',event=>{
    event.preventDefault();
    const url=new URL(form.action);
    url.search=new URLSearchParams(new FormData(form));
    apply(url);
  });
  const cloud=document.querySelector('.panel-cloud');
  function follow(event){
    const a=event.target.closest('a[href]');
    if(!a||event.defaultPrevented||event.button||event.ctrlKey||event.metaKey||
        event.altKey||event.shiftKey||a.target||a.origin!==location.origin||
        a.pathname!==location.pathname)return;
    event.preventDefault();
    if(cloud?.open)cloud.close();
    if(layers.contains(a)){
      drawer?.closest('dialog[open]')?.close();
      if(a.hasAttribute('aria-current'))return;
    }
    apply(new URL(a.href));
  }
  // Keep modified clicks and the non-script links working as ordinary GETs.
  for(const node of [form,layers,cloud,document.querySelector('[data-watched]')])node?.addEventListener('click',follow);
  window.addEventListener('popstate',()=>{
    const query=new URLSearchParams(location.search);
    syncFilters(query);
    refresh(query,true);
  });
  map.setView([39.8283,-98.5795],4,{animate:false});
  if (document.documentElement.dir==='rtl') map.zoomControl.setPosition('topright');
  screen.dataset.ready='';
  function positionLayers(){
    if (mobile.matches && drawer) drawer.prepend(layers);
    else screen.append(layers);
  }
  positionLayers();
  mobile.addEventListener('change',positionLayers);
  new ResizeObserver(()=>map.invalidateSize({pan:false})).observe(element);
  function closeList(){
    list.open=false;
    list.querySelector('summary').focus({preventScroll:true});
  }
  document.addEventListener('keydown',event=>{
    if(event.key==='Escape' && list.open && !document.querySelector('dialog[open]')) closeList();
  });
  let pending,active;
  const link=(title,path)=>{
    const a=document.createElement('a');
    a.href=pagePath(path);
    a.textContent=title;
    return a;
  };
  const price=p=>p.price==null?'':(p.currency||'')+' '+p.price;
  function describe(p){
    const div=document.createElement('div');
    div.className='map-result';
    if(market){
      div.append(link(p.title,'/map?show=market&listing='+p.id));
      div.append(document.createElement('br'),[p.status,price(p),p.location?.name].filter(Boolean).join(' · '));
      const photo=p.photos?.find(name=>/^listing\/[\w-]+\.[a-z0-9]+$/i.test(name));
      if(photo&&element.dataset.media){
        const img=document.createElement('img');
        img.src=element.dataset.media+photo.slice(8);
        img.alt=p.title;
        img.loading='lazy';
        div.append(img);
      }
      const summary=document.createElement('p');
      summary.textContent=p.description;
      div.append(summary);
      if(p.pinId)div.append(link('View pin','/pin/'+p.pinId),' · ');
      if(p.seller?.id){
        const message=link(labels('Message')+' '+p.seller.userName,'/messages?with='+p.seller.id+'&listing='+p.id);
        message.dataset.chatName=p.seller.userName;
        if(p.seller.pictureUrl)message.dataset.chatPicture=p.seller.pictureUrl;
        div.append(message);
        window.cpChatAccount?.then(id=>{if(id===p.seller.id)message.remove();});
      }
    }else{
      const details=[p.address,p.utcStartDateTime?.slice(0,10),p.specialLabel,
        p.megawatts!=null?p.megawatts+' MW':'',p.ratingPercent!=null?p.ratingPercent+'%':''].filter(Boolean);
      const url=p.restaurantHref?.startsWith('/pin/')?p.restaurantHref:'/pin/'+p.id;
      div.append(link(p.title,url),document.createElement('br'),details.join(' · '));
    }
    return div;
  }
  function marketQuery(params){
    const result=new URLSearchParams();
    for(const key of ['lang','created_within'])if(params.has(key))result.set(key,params.get(key));
    if(params.has('listings'))result.set('pin',params.get('listings'));
    // Listings inherit the pin and tag terms, including numbered thread pins.
    const terms=(params.get('q')||'').match(/(?:^|\s)-?(?:pin|tag|category):(?:"[^"]+"|\S+)/gi)||[];
    if(terms.length)result.set('q',terms.map(term=>term.trim()
      .replace(/^(-?)category:/i,'$1tag:')
      .replace(/^(pin:.*)/i,value=>value.replace(/=[\p{L}\p{N}]{1,4}(?=,|$)/gu,''))).join(' '));
    return result;
  }
  // Only a confirmed empty layer disappears. A failed count must never
  // strand a visitor on one layer. Ignore responses for superseded filters.
  function checkLayers(params,signal){
    const choices=[...layers.querySelectorAll('a')];
    const draw=()=>{layers.hidden=choices.filter(a=>!a.hidden).length<2;};
    for(const a of choices){
      const name=new URL(a.href).searchParams.get('show')||'';
      if(a.hasAttribute('aria-current')){
        a.hidden=false;
        continue;
      }
      let request;
      if(name==='market'){
        request=get('/api/listings/map?'+marketQuery(params),signal).then(body=>body.listings.length);
      }else{
        const query=new URLSearchParams();
        for(const key of ['q','f','from','to','near','created_within'])if(params.has(key))query.set(key,params.get(key));
        if(name==='restaurants'){
          // Switching to Restaurants opens the full time span.
          query.set('show',name);
          query.delete('from');
          query.delete('to');
        }
        query.set('count','1');
        request=get('/api/pins/map?'+query,signal).then(body=>body.count);
      }
      request.catch(()=>null).then(count=>{
        if(signal.aborted||pending&&pending.signal!==signal)return;
        a.hidden=count===0;
        draw();
      });
    }
    draw();
  }
  function dates(p){
    const start=Date.parse(p.utcStartDateTime);
    if(!Number.isFinite(start))return '';
    const fmt=new Intl.DateTimeFormat(document.documentElement.lang||'en',{
      year:'numeric',month:'2-digit',day:'2-digit',timeZone:p.allDay?'UTC':undefined
    });
    const first=fmt.format(start);
    const last=Date.parse(p.utcEndDateTime)-(p.allDay?86400000:0);
    return last>start&&fmt.format(last)!==first?first+' – '+fmt.format(last):first;
  }
  function thumbnail(raw){
    if(typeof raw!=='string')return '';
    const legacy='https://chronopin.blob.core.windows.net/thumb/';
    if(raw.startsWith(legacy)&&!/[?#]/.test(raw))return 'https://img.chronopin.com/thumb/'+raw.slice(legacy.length);
    if(/^https?:\/\//i.test(raw))return raw;
    if(!element.dataset.media||!/^[\w.-][\w./-]*$/.test(raw)||raw.includes('..'))return '';
    return element.dataset.media.replace(/listing\/$/,'')+raw;
  }
  function popup(p){
    if(market)return describe(p);
    const box=document.createElement('div');
    const content=document.createElement('div');
    content.className='map-result';
    const name=link(p.title,p.restaurantHref?.startsWith('/pin/')?p.restaurantHref:'/pin/'+p.id);
    content.append(name);
    if(p.specialLabel){
      const special=document.createElement('div');
      special.textContent=p.specialLabel;
      content.append(special);
    }
    const row=document.createElement('div');
    row.className='map-date';
    const when=dates(p);
    if(when)row.append((p.buildStatus?labels(p.buildStatus==='Withdrawn'?'Withdrawn':'Groundbreaking')+' ':'')+when);
    const cost=document.createElement('span');
    if(Number(p.price)&&/^[a-z]{3}$/i.test(p.priceCurrency)){
      cost.textContent=new Intl.NumberFormat(document.documentElement.lang||'en',{
        style:'currency',currency:p.priceCurrency,maximumFractionDigits:2,minimumFractionDigits:0,
        notation:Math.abs(p.price)>=1e6?'compact':'standard'
      }).format(p.price);
      if(p.price<0)cost.className='negative';
    }else if(/^\${1,4}$/.test(p.restaurantPriceRange))cost.textContent=p.restaurantPriceRange;
    if(cost.textContent)row.append(cost);
    if(row.hasChildNodes())content.append(row);
    const media=p.media?.find(m=>Number(m.type)===3)||p.media?.[0];
    const sources=[...new Set([thumbnail(media?.thumbName),Number(media?.type)===1&&thumbnail(media.originalUrl)].filter(Boolean))];
    if(sources.length){
      const target=name.cloneNode(false);
      const photo=document.createElement('img');
      photo.alt=p.title;
      photo.referrerPolicy='no-referrer';
      photo.onerror=()=>{
        if(sources.length)photo.src=sources.shift();
        else target.remove();
      };
      photo.src=sources.shift();
      target.append(photo);
      box.append(target);
    }
    box.append(content);
    return box;
  }
  const pinIcon=past=>L.divIcon({
    className:past?'map-pin past':'map-pin',
    html:'<svg width="24" height="36" viewBox="0 0 24 36" aria-hidden="true"><path fill="currentColor" stroke="#0005" d="M12 0C5.373 0 0 5.373 0 12c0 9 12 24 12 24s12-15 12-24C24 5.373 18.627 0 12 0z"/><circle cx="12" cy="12" r="5" fill="white"/></svg>',
    iconSize:[24,36],iconAnchor:[12,36],popupAnchor:[0,-32]
  });
  const pins=[pinIcon(false),pinIcon(true)];
  function labelledIcon(past,label){
    const icon=document.createElement('span');
    icon.innerHTML=pins[Number(past)].options.html;
    const badge=document.createElement('b');
    badge.textContent=label;
    badge.style.fontSize=label.length>2?'8px':label.length>1?'10px':'12px';
    icon.append(badge);
    return L.divIcon({...pins[Number(past)].options,html:icon});
  }
  // A transient preview must not displace a clicked pin or pan the map
  // under the pointer. Keep one popup of each kind across all world copies.
  function previews(signal){
    let preview,sticky,delay;
    function clear(){
      clearTimeout(delay);
      preview?.close();
      preview=null;
    }
    function leave(){
      clearTimeout(delay);
      delay=setTimeout(clear,200);
    }
    function open(p,point,pinned){
      clear();
      if(sticky?.isOpen()&&sticky.getLatLng().equals(point)&&sticky.pinId===p.id)return;
      const card=L.popup({
        autoPan:false,autoClose:false,closeButton:false,offset:[0,market?-24:-25],
        className:'pin-popup',minWidth:200,maxWidth:200,maxHeight:260
      }).setLatLng(point).setContent(popup(p));
      if(pinned){
        sticky?.close();
        sticky=card;
        sticky.pinId=p.id;
        card.openOn(map);
        return;
      }
      preview=card.addTo(map);
      const box=card.getElement();
      box.addEventListener('mouseenter',()=>clearTimeout(delay));
      box.addEventListener('mouseleave',leave);
    }
    map.on('movestart',clear);
    signal.addEventListener('abort',()=>{
      map.off('movestart',clear);
      clear();
      sticky?.close();
    },{once:true});
    return {open,leave};
  }
  function plot(rows,layer,markerLabels,selected,fit,signal){
    const markers=new Map();
    const bounds=L.latLngBounds([]);
    const now=Date.now();
    const dense=rows.length>1500&&!market;
    const palette=getComputedStyle(element);
    const colors=['--color-future','--color-past'].map(key=>palette.getPropertyValue(key).trim());
    const {open,leave}=previews(signal);
    for(const p of rows){
      const {latitude,longitude}=market?p.location||{}:p;
      if(!Number.isFinite(latitude)||!Number.isFinite(longitude)||markers.has(p.id))continue;
      const past=!market&&Date.parse(p.utcStartDateTime)<=now;
      const label=markerLabels.get(p.id);
      const nearest=()=>L.latLng(latitude,longitude+360*Math.round((map.getCenter().lng-longitude)/360));
      function make(turn){
        const point=L.latLng(latitude,longitude+360*turn);
        const marker=dense&&!label&&selected!==p.id
          ? L.circleMarker(point,{radius:6,color:'#0006',weight:1,fillColor:colors[Number(past)],fillOpacity:.9,bubblingMouseEvents:false})
          : L.marker(point,{icon:market?listingIcon(p):label?labelledIcon(past,label):pins[Number(past)],riseOnHover:true});
        marker.on({
          mouseover:event=>{if(!event.originalEvent?.sourceCapabilities?.firesTouchEvents)open(p,point,false);},
          mouseout:leave,
          click:()=>open(p,point,true),
          keypress:event=>{if(event.originalEvent.key==='Enter')open(p,point,true);}
        });
        marker.addTo(layer);
        marker.getElement()?.setAttribute('aria-label',label?label+' · '+p.title:p.title);
        return marker;
      }
      markers.set(p.id,{latitude,longitude,make,copies:new Map(),getLatLng:nearest,openPopup:()=>open(p,nearest(),true)});
      bounds.extend([latitude,longitude]);
    }
    if(fit&&bounds.isValid()){
      if(markers.has(selected))map.setView(markers.get(selected).getLatLng(),Math.max(map.getZoom(),11),{animate:false});
      else map.fitBounds(bounds,{padding:[30,30],maxZoom:13,animate:false});
    }
    // Leaflet repeats tiles, but a marker belongs to a single longitude.
    // Allocate only the copies intersecting the padded view. The lists,
    // sponsorship context and numbered stepper still count each ID once.
    function sync(){
      const visible=map.getBounds();
      const padded=visible.pad(.25);
      const ids=[];
      for(const [id,entry] of markers){
        const {longitude,latitude,copies}=entry;
        const outside=latitude<padded.getSouth()||latitude>padded.getNorth();
        const first=Math.ceil((padded.getWest()-longitude)/360);
        const last=Math.floor((padded.getEast()-longitude)/360);
        for(const [turn,marker] of copies){
          if(!outside&&turn>=first&&turn<=last)continue;
          layer.removeLayer(marker);
          copies.delete(turn);
        }
        if(outside)continue;
        for(let turn=first;turn<=last;turn++){
          if(!copies.has(turn))copies.set(turn,entry.make(turn));
        }
        if(!market&&ids.length<40&&copies.size&&visible.contains(entry.getLatLng()))ids.push(id);
      }
      if(!market)element.dataset.visiblePins=ids.join(',');
    }
    sync();
    map.on('moveend',sync);
    signal.addEventListener('abort',()=>map.off('moveend',sync),{once:true});
    return markers;
  }
  function stepper(markers,markerLabels,params,selected,keepView){
    const stops=Array.from(markerLabels).filter(([id])=>markers.has(id))
      .sort((a,b)=>a[1].localeCompare(b[1],undefined,{numeric:true}));
    if(!stops.length)return;
    const bar=document.createElement('div');
    bar.className='map-steps';
    bar.setAttribute('role','group');
    bar.setAttribute('aria-label',labels('Walk through the numbered pins'));
    const counter=document.createElement('output');
    let index=-1;
    function step(i){
      index=(i+stops.length)%stops.length;
      const [id,label]=stops[index];
      counter.textContent=label+' / '+stops.length;
      const marker=markers.get(id);
      map.setView(marker.getLatLng(),Math.max(map.getZoom(),8),{animate:false});
      marker.openPopup();
    }
    function action(direction,title){
      const button=document.createElement('button');
      button.type='button';
      button.title=labels(title);
      button.setAttribute('aria-label',button.title);
      button.textContent=direction>0?'›':'‹';
      button.onclick=()=>step(index<0?(direction<0?-1:0):index+direction);
      return button;
    }
    counter.textContent='– / '+stops.length;
    bar.append(action(-1,'Previous pin'),counter,action(1,'Next pin'));
    if(stops.length>1)screen.append(bar);
    const at=stops.findIndex(([id])=>id===Number(params.get('at')));
    if(!keepView && !selected && at>=0)step(at);
  }
  function listingIcon(row) {
    const mark=document.createElement('span');
    mark.textContent=price(row)||row.kind||'Marketplace';
    return L.divIcon({html:mark,iconSize:[42,26],iconAnchor:[21,26],popupAnchor:[0,-24],className:'map-price'});
  }
  // Locate belongs to the map, independent of the current results and layers.
  function addLocationControl() {
    const locate=document.createElement('button');
    locate.type='button';
    locate.className='map-location';
    locate.title=labels('My location');
    locate.setAttribute('aria-label',locate.title);
    locate.innerHTML='<svg viewBox="0 0 24 24" width="20" height="20" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="2"><circle cx="12" cy="12" r="8"/><circle cx="12" cy="12" r="2"/><path d="M12 2v3M12 19v3M2 12h3M19 12h3"/></svg>';
    const error=document.createElement('div');
    error.className='map-location-error';
    error.setAttribute('role','alert');
    screen.append(error,locate);
    let marker;
    function finish(failed){
      locate.disabled=false;
      locate.removeAttribute('aria-busy');
      error.textContent=failed?labels('Location is unavailable.'):'';
    }
    locate.onclick=()=>{
      if(!navigator.geolocation)return finish(true);
      error.textContent='';
      locate.disabled=true;
      locate.setAttribute('aria-busy','true');
      navigator.geolocation.getCurrentPosition(({coords})=>{
        finish(false);
        // Pan to an approximate position, even when viewing a wrapped world.
        const lat=Math.round(coords.latitude*100)/100;
        const lon=Math.round(coords.longitude*100)/100;
        const point=[lat,lon+360*Math.round((map.getCenter().lng-lon)/360)];
        marker?.remove();
        marker=L.marker(point,{
          icon:L.divIcon({className:'map-location-dot',iconSize:[16,16]}),
          title:locate.title,alt:locate.title
        }).addTo(map);
        map.setView(point,Math.max(13,map.getZoom()));
      },()=>finish(true),{enableHighAccuracy:true,timeout:10000});
    };
  }
  async function get(url,signal){
    const response=await fetch(url,{signal});
    if(!response.ok)throw Error(response.status);
    return response.json();
  }
  async function showHazards(markers,params,layer,signal){
    const windowParams=new URLSearchParams();
    for(const key of ['from','to'])if(params.has(key))windowParams.set(key,params.get(key));
    const {shapes}=await get('/api/pins/hazards?'+windowParams,signal);
    if(signal.aborted)return;
    for(const shape of shapes){
      // Do not show extra shapes for pins outside the selected filters.
      if(!markers.has(shape.pinId))continue;
      if(shape.kind==='track' && Array.isArray(shape.points)){
        let center=map.getCenter().lng;
        const track=shape.points.map(([lat,lng])=>[lat,center=lng+360*Math.round((center-lng)/360)]);
        L.polyline(track,{color:'#e11d48',weight:2.5,opacity:.8,interactive:false}).addTo(layer);
      }else if(shape.geometry){
        const flood=shape.kind==='flood';
        L.geoJSON(shape.geometry,{interactive:false,style:{color:flood?'#0284c7':'#dc2626',weight:1.5,fillOpacity:flood ? .3 : .18}}).addTo(layer);
      }
    }
  }
  async function refresh(query,keepView){
    pending?.abort();
    const request=pending=new AbortController();
    const {signal}=request;
    const params=new URLSearchParams(query);
    const listingsView=form.elements.show.value==='market';
    const selected=Number(params.get(listingsView?'listing':'pin'));
    element.setAttribute('aria-busy','true');
    try{
      params.set('lang',document.documentElement.lang);
      if(form.elements.created_within.value) params.set('created_within',form.elements.created_within.value);
      const raw=form.elements.q.value.trim();
      if(!raw)params.delete('q');
      if(/(?:^|\s)within:(?:me|local)(?:\s|$)/i.test(raw)&&!params.has('near')){
        // A location search can use the same approximate city as the timeline.
        // Do not request device coordinates just by opening the map.
        const zone=Intl.DateTimeFormat().resolvedOptions().timeZone;
        const city=await get('/api/place?tz='+encodeURIComponent(zone),signal).catch(()=>null);
        if(Number.isFinite(city?.latitude)&&Number.isFinite(city?.longitude))params.set('near',city.latitude+','+city.longitude);
      }
      for(const key of ['from','to']){
        const {value,dataset}=form.elements[key];
        if(dataset.boundary)params.set(key,dataset.boundary);
        else if(value)params.set(key,value+(key==='to'?'T23:59:59.999Z':'T00:00:00Z'));
        else params.delete(key);
      }
      if(signal.aborted)return;
      checkLayers(params,signal);
      let rows;
      if(listingsView){
        if(selected>0){
          const {listing}=await get('/api/listings/'+selected,signal);
          rows=listing&&listing.status!=='sold'?[listing]:[];
        }else{
          rows=(await get('/api/listings/map?'+marketQuery(params),signal)).listings;
        }
      }else{
        if(selected>0&&!raw)params.set('q','pin:'+selected);
        rows=(await get('/api/pins/map?'+params,signal)).pins;
        // A "To map" target stays visible even outside the chosen dates.
        if(selected>0&&!rows.some(row=>row.id===selected)){
          const pin=await get('/api/pins/'+selected,signal).catch(()=>null);
          if(pin&&Number.isFinite(pin.latitude)&&Number.isFinite(pin.longitude))rows.push(pin);
        }
      }
      if(signal.aborted)return;
      // Retain the previous markers and tiles until the new result is ready.
      // Release the old popups, shape layers and listeners together.
      active?.abort();
      active=request;
      pending=null;
      market=listingsView;
      tools.replaceChildren();
      screen.querySelector('.map-steps')?.remove();
      list.querySelector('ol').replaceChildren();
      more.hidden=true;
      fallback.className='map-fallback';
      screen.append(fallback);
      delete element.dataset.visiblePins;
      const layer=L.featureGroup().addTo(map);
      signal.addEventListener('abort',()=>map.removeLayer(layer),{once:true});
      // The search service strips marker labels before matching pin IDs. Keep
      // only the original short alphanumeric format, and render it as text.
      const markerLabels=new Map();
      if(!market) for(const match of raw.matchAll(/(?:^|\s)["']?pin:["']?([^\s"']+)/gi)){
        for(const term of match[1].split(',')){
          const pair=/^(\d+)=([\p{L}\p{N}]{1,4})$/u.exec(term);
          if(pair)markerLabels.set(Number(pair[1]),pair[2]);
        }
      }
      const fit=params.get('fit');
      const fitResults=fit!=='view' && (fit==='results'||selected>0||params.has('q')||params.has('listings')||form.elements.show.value==='restaurants');
      const markers=plot(rows,layer,markerLabels,selected,!keepView&&fitResults,signal);
      stepper(markers,markerLabels,params,selected,keepView);
      if(!market && /(?:^|\s)(?:tag|category):"?disaster"?(?:$|\s)/i.test(raw)){
        showHazards(markers,params,layer,signal).catch(()=>{if(!signal.aborted)tools.append(labels('Some map layers could not be loaded.'));});
      }
      const focusId=selected>0?selected:!market&&rows.length===1?rows[0].id:0;
      const latlng=markers.get(focusId)?.getLatLng();
      window.cpMaps.decorate(map,tools,market?0:focusId,latlng?[latlng.lat,latlng.lng]:null,undefined,true,!keepView,signal)
        .catch(()=>{if(!signal.aborted)status.textContent='Some map layers could not be loaded.';});
      if(!screen.querySelector('.map-location'))addLocationControl();
      let offset=0;
      function append(){
        for(const p of rows.slice(offset,offset+30)){
          const li=document.createElement('li');
          li.append(describe(p));
          const marker=markers.get(p.id);
          if(marker){
            const button=document.createElement('button');
            button.textContent='Locate';
            button.onclick=()=>{
              closeList();
              element.focus({preventScroll:true});
              map.setView(marker.getLatLng(),14);
              marker.openPopup();
            };
            li.append(button);
          }
          list.querySelector('ol').append(li);
        }
        offset+=30;
        more.hidden=offset>=rows.length;
      }
      list.addEventListener('toggle',()=>{if(list.open&&!offset)append();},{signal});
      more.onclick=append;
      if(list.open)append();
      if(selected>0){
        if(markers.has(selected))markers.get(selected).openPopup();
        else list.open=true;
      }
      empty.hidden=markers.size>0;
      empty.textContent=labels('No matching results.');
      status.textContent=markers.size?markers.size.toLocaleString()+(market?' listings':' pins'):empty.textContent;
    }catch{
      if(signal.aborted)return;
      empty.hidden=true;
      status.textContent='Could not load results. Check the filters and try again.';
      fallback.className='list-retry';
      list.append(fallback);
      list.open=true;
    }finally{
      if(!signal.aborted)element.removeAttribute('aria-busy');
    }
  }
  await refresh(new URLSearchParams(location.search),false);
})();
