'use strict';
(async()=>{
  const status=document.getElementById('map-status');
  const element=document.getElementById('map');
  const form=document.getElementById('map-filter');
  const list=document.querySelector('.map-list');
  const more=list.querySelector('button');
  const params=new URLSearchParams(location.search);
  const market=form.elements.show.value==='market';
  const selected=Number(params.get(market?'listing':'pin'));
  function switchLayer(){
    const listings=form.elements.show.value==='market';
    const dates=form.querySelector('#map-dates');
    dates.hidden=listings;
    dates.querySelectorAll('input').forEach(field=>field.disabled=listings);
    form.elements.q.placeholder=listings?'Search listings':'Search pins';
  }
  form.elements.show.addEventListener('change',switchLayer);
  switchLayer();
  if(!window.L||!window.cpMaps){status.textContent='Map unavailable.';return;}
  const map=window.cpMaps.create(element);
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
      if(p.seller?.id)div.append(link('Message '+p.seller.userName,'/messages?with='+p.seller.id+'&listing='+p.id));
    }else{
      const details=[p.address,p.utcStartDateTime?.slice(0,10),p.specialLabel,
        p.megawatts!=null?p.megawatts+' MW':'',p.ratingPercent!=null?p.ratingPercent+'%':''].filter(Boolean);
      const url=p.restaurantHref?.startsWith('/pin/')?p.restaurantHref:'/pin/'+p.id;
      div.append(link(p.title,url),document.createElement('br'),details.join(' · '));
    }
    return div;
  }
  async function get(url){
    const response=await fetch(url);
    if(!response.ok)throw Error(response.status);
    return response.json();
  }
  try{
    params.set('lang',document.documentElement.lang);
    const raw=form.elements.q.value.trim();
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
        const value=form.elements[key].value;
        if(value)params.set(key,value+(key==='to'?'T23:59:59.999Z':'T00:00:00Z'));
        else params.delete(key);
      }
      rows=(await get('/api/pins/map?'+params)).pins;
    }
    const markers=new Map();
    for(const p of rows){
      const {latitude,longitude}=market?p.location||{}:p;
      if(!Number.isFinite(latitude)||!Number.isFinite(longitude))continue;
      const marker=L.circleMarker([latitude,longitude],{radius:7,color:'#154078',weight:1,fillColor:market?'#ffc460':'#3374d0',fillOpacity:.9});
      marker.bindPopup(()=>describe(p),{maxHeight:260});
      layer.addLayer(marker);
      markers.set(p.id,marker);
    }
    if(layer.getBounds().isValid())map.fitBounds(layer.getBounds(),{padding:[30,30],maxZoom:13});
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
    const focusId=selected>0?selected:!market&&rows.length===1?rows[0].id:0;
    const latlng=markers.get(focusId)?.getLatLng();
    window.cpMaps.decorate(map,document.querySelector('[data-map-tools]'),market?0:focusId,latlng?[latlng.lat,latlng.lng]:null)
      .catch(()=>status.textContent='Some map layers could not be loaded.');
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
            element.scrollIntoView({block:'center'});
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
  }catch{status.textContent='Could not load results. Check the filters and try again.';}
})();
