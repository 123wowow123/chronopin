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
  const more=list.querySelector('button');
  const params=new URLSearchParams(location.search);
  const market=form.elements.show.value==='market';
  const selected=Number(params.get(market?'listing':'pin'));
  const spans=form.querySelector('[data-map-span]');
  // Submit one representation per side. A changed calendar date overrides
  // just that slider, and moving the slider makes that side relative again.
  const boundaries=[['from','past'],['to','future']];
  for(const [name,side] of boundaries) {
    const date=form.elements[name];
    date.addEventListener('input',()=>date.dataset.absolute='');
    form.elements[side].addEventListener('change',()=>delete date.dataset.absolute);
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
    const dates=form.querySelector('#map-dates');
    spans.hidden=listings;
    spans.querySelector('fieldset').disabled=listings;
    dates.hidden=listings;
    dates.querySelectorAll('input').forEach(field=>field.disabled=listings);
    form.elements.q.placeholder=labels(listings?'Search listings':'Search pins');
  }
  form.elements.show.addEventListener('change',switchLayer);
  switchLayer();
  if(!window.L||!window.cpMaps){status.textContent='Map unavailable.';return;}
  const map=window.cpMaps.create(element);
  // A slider submits a new GET, but the map is still the same view. Hand
  // only its center and zoom to that navigation in this tab, never the URL.
  const viewportKey='chronopin-map-viewport';
  function remember(){
    try{
      const {lat,lng}=map.getCenter();
      sessionStorage.setItem(viewportKey,JSON.stringify({path:location.pathname,at:Date.now(),lat,lng,zoom:map.getZoom()}));
    }catch{}
  }
  function readView(){
    try{
      const data=sessionStorage.getItem(viewportKey);
      sessionStorage.removeItem(viewportKey);
      const view=JSON.parse(data);
      if(view?.path===location.pathname && Date.now()-view.at<30000 &&
        Number.isFinite(view.lat) && Math.abs(view.lat)<=90 && Number.isFinite(view.lng) &&
        Number.isInteger(view.zoom) && view.zoom>=0 && view.zoom<=19)return view;
    }catch{}
  }
  const previous=readView();
  if(previous)map.setView([previous.lat,previous.lng],previous.zoom,{animate:false});
  else map.setView([39.8283,-98.5795],4,{animate:false});
  form.addEventListener('submit',()=>{
    if(form.elements.q.value.trim()===(params.get('q')||'').trim())remember();
  });
  layers.addEventListener('click',event=>{
    if(event.target.closest('a') && !event.defaultPrevented && !event.button &&
      !event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey)remember();
  });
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
  const layer=L.featureGroup().addTo(map);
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
  function popup(p) {
    const box=document.createElement('div');
    const content=describe(p);
    if(!market && Array.isArray(p.media)) {
      const media=p.media.find(m=>Number(m.type)===3) || p.media[0];
      const thumb=media?.thumbName;
      let image;
      if(thumb && /^https?:\/\//i.test(thumb)) image=thumb;
      else if(thumb && element.dataset.media && /^[\w./-]+$/.test(thumb) && !thumb.startsWith('/') && !thumb.includes('..')) {
        image=element.dataset.media.replace(/listing\/$/,'')+thumb;
      } else if (Number(media?.type)===1 && /^https?:\/\//i.test(media.originalUrl)) image=media.originalUrl;
      if(image){
        const link=content.querySelector('a').cloneNode(false);
        const photo=document.createElement('img');
        photo.src=image;
        photo.alt=p.title;
        photo.referrerPolicy='no-referrer';
        photo.onerror=()=>link.remove();
        link.append(photo);
        box.append(link);
      }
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
  // The search service strips marker labels before matching pin IDs. Keep
  // only the original short alphanumeric format, and render it as text.
  const markerLabels=new Map();
  if(!market) for(const match of form.elements.q.value.matchAll(/(?:^|\s)["']?pin:["']?([^\s"']+)/gi)){
    for(const term of match[1].split(',')){
      const pair=/^(\d+)=([\p{L}\p{N}]{1,4})$/u.exec(term);
      if(pair)markerLabels.set(Number(pair[1]),pair[2]);
    }
  }
  function labelledIcon(past,label){
    const icon=document.createElement('span');
    icon.innerHTML=pins[Number(past)].options.html;
    const badge=document.createElement('b');
    badge.textContent=label;
    badge.style.fontSize=label.length>2?'8px':label.length>1?'10px':'12px';
    icon.append(badge);
    return L.divIcon({...pins[Number(past)].options,html:icon});
  }
  function stepper(markers){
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
    if(!previous && !selected && at>=0)step(at);
  }
  function listingIcon(row) {
    const mark=document.createElement('span');
    mark.textContent=price(row)||row.kind||'Marketplace';
    return L.divIcon({html:mark,iconSize:[42,26],iconAnchor:[21,26],popupAnchor:[0,-24],className:'map-price'});
  }
  function placeTools() {
    const [measure,,,location]=tools.querySelectorAll('button');
    if (!measure || !location) return;
    measure.setAttribute('aria-pressed','false');
    location.className='map-location';
    location.setAttribute('aria-label',location.textContent);
    location.title=location.textContent;
    location.innerHTML='<svg viewBox="0 0 24 24" width="20" height="20" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="2"><circle cx="12" cy="12" r="8"/><circle cx="12" cy="12" r="2"/><path d="M12 2v3M12 19v3M2 12h3M19 12h3"/></svg>';
    screen.append(location);
    function measureIcon() {
      const label=measure.textContent;
      measure.setAttribute('aria-label',label);
      measure.title=label;
      if (measure.getAttribute('aria-pressed')!=='true') {
        measure.innerHTML='<svg viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"><path d="m3 15 12-12 6 6L9 21zM7 11l3 3M11 7l3 3M15 3l3 3"/></svg>';
      }
    }
    measureIcon();
    measure.addEventListener('click',measureIcon);
  }
  async function get(url){
    const response=await fetch(url);
    if(!response.ok)throw Error(response.status);
    return response.json();
  }
  async function showHazards(markers){
    const windowParams=new URLSearchParams();
    for(const key of ['from','to'])if(params.has(key))windowParams.set(key,params.get(key));
    const {shapes}=await get('/api/pins/hazards?'+windowParams);
    for(const shape of shapes){
      // Do not show extra shapes for pins outside the selected filters.
      if(!markers.has(shape.pinId))continue;
      if(shape.kind==='track' && Array.isArray(shape.points)){
        let center=map.getCenter().lng;
        const track=shape.points.map(([lat,lng])=>[lat,center=lng+360*Math.round((center-lng)/360)]);
        L.polyline(track,{color:'#e11d48',weight:2.5,opacity:.8,interactive:false}).addTo(map);
      }else if(shape.geometry){
        const flood=shape.kind==='flood';
        L.geoJSON(shape.geometry,{interactive:false,style:{color:flood?'#0284c7':'#dc2626',weight:1.5,fillOpacity:flood ? .3 : .18}}).addTo(map);
      }
    }
  }
  try{
    params.set('lang',document.documentElement.lang);
    if(form.elements.created_within.value) params.set('created_within',form.elements.created_within.value);
    const raw=form.elements.q.value.trim();
    if(!raw)params.delete('q');
    let rows;
    if(market){
      if(params.has('listings'))params.set('pin',params.get('listings'));
      if(selected>0){
        const {listing}=await get('/api/listings/'+selected);
        rows=listing&&listing.status!=='sold'?[listing]:[];
      }else{
        const {listings}=await get('/api/listings/map?'+params);
        const term=raw.replace(/(?:^|\s)-?(?:pin|tag):(?:"[^"]+"|\S+)/gi,'').trim().toLocaleLowerCase();
        rows=listings.filter(p=>!term||[p.title,p.description,p.location?.name,p.kind].join(' ').toLocaleLowerCase().includes(term));
      }
    }else{
      if(selected>0)params.set('q','pin:'+selected);
      for(const key of ['from','to']){
        const {value,dataset}=form.elements[key];
        if(dataset.boundary)params.set(key,dataset.boundary);
        else if(value)params.set(key,value+(key==='to'?'T23:59:59.999Z':'T00:00:00Z'));
        else params.delete(key);
      }
      rows=(await get('/api/pins/map?'+params)).pins;
    }
    const markers=new Map();
    const now=Date.now();
    // Large unbounded searches use the existing canvas renderer so thousands
    // of DOM icons don't crowd keyboard navigation or slow map panning.
    const dense=rows.length>1500;
    const palette=getComputedStyle(element);
    for(const p of rows){
      const {latitude,longitude}=market?p.location||{}:p;
      if(!Number.isFinite(latitude)||!Number.isFinite(longitude))continue;
      const past=!market && Date.parse(p.utcStartDateTime)<=now;
      const point=[latitude,longitude];
      const label=markerLabels.get(p.id);
      const marker=dense && !label && selected!==p.id
        ? L.circleMarker(point,{radius:6,color:'#0006',weight:1,fillColor:palette.getPropertyValue(past?'--color-past':'--color-future').trim(),fillOpacity:.9})
        : L.marker(point,{icon:market?listingIcon(p):label?labelledIcon(past,label):pins[Number(past)],title:label?label+' · '+p.title:p.title,riseOnHover:true});
      marker.bindPopup(()=>popup(p),{maxHeight:260,minWidth:200,maxWidth:200,className:'pin-popup'});
      layer.addLayer(marker);
      markers.set(p.id,marker);
    }
    const fit=params.get('fit');
    const fitResults=fit!=='view' && (fit==='results'||selected>0||params.has('q')||form.elements.show.value==='restaurants');
    if(!previous && fitResults && layer.getBounds().isValid()){
      map.fitBounds(layer.getBounds(),{padding:[30,30],maxZoom:13,animate:false});
    }
    if(!market){
      const visiblePins=()=>{
        const ids=[],bounds=map.getBounds();
        for(const [id,marker] of markers){
          if(bounds.contains(marker.getLatLng())) ids.push(id);
          if(ids.length===40) break;
        }
        element.dataset.visiblePins=ids.join(',');
      };
      map.on('moveend',visiblePins);
      if(markers.size) visiblePins();
    }
    stepper(markers);
    if(!market && /(?:^|\s)(?:tag|category):"?disaster"?(?:$|\s)/i.test(raw)){
      showHazards(markers).catch(()=>tools.append(labels('Some map layers could not be loaded.')));
    }
    const focusId=selected>0?selected:!market&&rows.length===1?rows[0].id:0;
    const latlng=markers.get(focusId)?.getLatLng();
    window.cpMaps.decorate(map,tools,market?0:focusId,latlng?[latlng.lat,latlng.lng]:null,undefined,true,!previous)
      .catch(()=>status.textContent='Some map layers could not be loaded.');
    placeTools();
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
    list.addEventListener('toggle',()=>{if(list.open&&!offset)append();});
    more.onclick=append;
    if(list.open)append();
    if(selected>0){
      if(markers.has(selected))markers.get(selected).openPopup();
      else list.open=true;
    }
    status.textContent=rows.length?rows.length.toLocaleString()+(market?' listings':' pins'):'No matching results.';
  }catch{
    status.textContent='Could not load results. Check the filters and try again.';
    const fallback=screen.querySelector('.map-fallback');
    fallback.className='list-retry';
    list.append(fallback);
    list.open=true;
  }
})();
