'use strict';
window.cpMaps=(()=>{
  const t=window.cpLabel||((s)=>s);
  const el=(tag,text)=>{
    const item=document.createElement(tag);
    if(text)item.textContent=text;
    return item;
  };
  let loading;
  async function load(){
    if(window.L)return;
    if(!loading)loading=new Promise((resolve,reject)=>{
      const css=el('link');css.rel='stylesheet';css.href='/assets/leaflet.css';
      const lib=el('script');lib.src='/assets/leaflet.js';lib.onload=resolve;
      lib.onerror=()=>{loading=null;reject(new Error('Leaflet unavailable'));};
      document.head.append(css,lib);
    });
    return loading;
  }
  function create(host){
    const map=L.map(host,{preferCanvas:true}).setView([28,0],2);
    L.tileLayer('https://tile.openstreetmap.org/{z}/{x}/{y}.png',{
      attribution:'© <a href="https://www.openstreetmap.org/copyright">OpenStreetMap</a> contributors',
      maxZoom:19
    }).addTo(map);
    L.control.scale().addTo(map);
    return map;
  }
  function button(parent,text,action){
    const b=el('button',t(text));b.type='button';b.onclick=action;parent.append(b);return b;
  }
  function near(lon,center){return lon+360*Math.round((center-lon)/360);}
  function fit(map,layer){
    if(layer.getBounds().isValid())map.fitBounds(layer.getBounds(),{padding:[30,30],maxZoom:15});
  }
  function ruler(map,tools,point){
    const layer=L.featureGroup().addTo(map);
    const trace=[],readout=el('span');readout.setAttribute('aria-live','polite');
    let active=false;
    const calc=()=>{
      layer.clearLayers();
      trace.forEach(p=>L.circleMarker(p,{radius:4,color:'#b91a53',fillOpacity:1}).addTo(layer));
      if(trace.length>1)L.polyline(trace,{color:'#b91a53',weight:3,dashArray:'5 4'}).addTo(layer);
      const km=trace.reduce((s,p,i)=>s+(i?map.distance(trace[i-1],p):0),0)/1000;
      readout.textContent=trace.length>1?km.toFixed(2)+' km · '+(km*.621371).toFixed(2)+' mi':active?t('Select points on the map.'):'';
      undo.hidden=clear.hidden=trace.length===0;
    };
    const measure=button(tools,'Measure distance',()=>{
      active=!active;measure.setAttribute('aria-pressed',String(active));
      map.getContainer().style.cursor=active?'crosshair':'';
      measure.textContent=t(active?'Finish measuring':'Measure distance');
      calc();
    });
    const undo=button(tools,'Undo point',()=>{trace.pop();calc();});
    const clear=button(tools,'Clear',()=>{trace.length=0;calc();});
    const me=button(tools,'My location',()=>{
      if(!navigator.geolocation)return void(readout.textContent=t('Location is unavailable.'));
      me.disabled=true;
      navigator.geolocation.getCurrentPosition(({coords})=>{
        me.disabled=false;trace.length=0;
        trace.push([coords.latitude,near(coords.longitude,point?.[1]??map.getCenter().lng)]);
        if(point)trace.push(point);
        calc();fit(map,layer);
      },()=>{me.disabled=false;readout.textContent=t('Location is unavailable.');},{timeout:10000});
    });
    map.on('click',e=>{
      if(!active)return;
      trace.push([e.latlng.lat,near(e.latlng.lng,trace.at(-1)?.[1]??map.getCenter().lng)]);calc();
    });
    tools.append(readout);calc();
  }
  function credit(parent,row){
    if(!row.source&&!row.label)return;
    let link=el('span');
    try{
      const url=new URL(row.sourceUrl);
      if(/^https?:$/.test(url.protocol)){
        link=el('a');link.href=url.href;link.rel='noopener noreferrer';link.target='_blank';
      }
    }catch{}
    link.textContent=[row.label,row.source,row.vintage,row.status].filter(Boolean).join(' · ');
    parent.append(link);
  }
  function elevation(parent,profile){
    if(!Array.isArray(profile)||profile.length<2)return;
    const pts=profile.filter(p=>Array.isArray(p)&&p.every(Number.isFinite));
    if(pts.length<2)return;
    const min=pts.reduce((m,p)=>Math.min(m,p[1]),Infinity);
    const max=pts.reduce((m,p)=>Math.max(m,p[1]),-Infinity);
    const km=pts.at(-1)[0];if(!(km>0))return;
    const svg=document.createElementNS('http://www.w3.org/2000/svg','svg');
    svg.setAttribute('viewBox','0 0 500 100');svg.setAttribute('role','img');
    const summary=t('Elevation')+' · '+min+'–'+max+' m · '+km.toFixed(1)+' km';
    svg.setAttribute('aria-label',summary);
    const path=document.createElementNS(svg.namespaceURI,'polyline');
    path.setAttribute('points',pts.map(([x,y])=>[x*500/km,97-94*(y-min)/Math.max(1,max-min)].join(',')).join(' '));
    path.setAttribute('stroke','currentColor');path.setAttribute('stroke-width','2');path.setAttribute('fill','none');
    svg.append(path);parent.append(el('span',summary),svg);
  }
  const style={
    site:['#2563eb',.06,'6 4'],wildfire:['#dc2626',.18],flood:['#0284c7',.3],district:['#0f766e',.08,'5 3'],
    building:['#7c3aed',.45],cooling:['#0891b2',.45],generator:['#ea580c',.55],substation:['#ca8a04',.5],
    power:['#16a34a',.5],pipeline:['#78350f',0],powerline:['#475569',0,'2 5'],route:['#e11d48',0]
  };
  function draw(map,tools,point,track,shape,initialFit){
    const layer=L.featureGroup().addTo(map);
    const selection=el('div');selection.className='map-key';
    const redraws=shape?.geojson?.districtRedraws||[];
    const choose=el('select');choose.setAttribute('aria-label',t('District plan'));
    choose.append(new Option(t('All districts'),''));
    const version=el('select');version.setAttribute('aria-label',t('Compare boundaries'));
    for(const [k,v] of [['compare','Compare'],['before','Before'],['after','After']])version.append(new Option(t(v),k));
    if(redraws.length){
      for(const r of redraws)choose.append(new Option(r.name,r.id));
      tools.append(choose,version);
    }
    button(tools,'Fit map',()=>fit(map,layer));
    tools.append(selection);
    const link=(p,label)=>{const node=el('span',label);p.bindTooltip(node);};
    function render(recenter){
      selection.replaceChildren();layer.clearLayers();
      const plan=redraws.find(r=>r.id===choose.value);
      version.hidden=!plan;
      const show=!plan?[['main',shape?.geojson?.features||[]]]:
        ['after','before'].filter(k=>version.value==='compare'||version.value===k).map(k=>[k,plan[k].features]);
      if(point&&!plan)L.circleMarker(point,{radius:7,color:'#fff',weight:2,fillColor:'#1d4ed8',fillOpacity:1}).addTo(layer);
      if(!plan&&track?.points?.length>1){
        let center=point?.[1]??track.points[0][1];
        const line=track.points.map(([y,x])=>[y,center=near(x,center)]);
        L.polyline(line,{color:'#b91a53',weight:3,dashArray:track.estimated?'6 4':null}).addTo(layer);
        credit(selection,{...track,label:[track.label||t('Track'),track.estimated?t('Estimated'):''].filter(Boolean).join(' · ')});
      }
      if(shape&&!plan)credit(selection,shape);
      for(const [v,features] of show){
        if(plan)credit(selection,plan[v]);
        const groups=new Map();
        for(const feature of features){
          const p=feature.properties||{};
          const k=p.kind||'site';
          if(!groups.has(k))groups.set(k,L.featureGroup().addTo(layer));
          const group=groups.get(k);
          const [color,fill,dashArray]=style[k]||style.site;
          const center=point?.[1]??map.getCenter().lng;
          const layerStyle={color:v==='before'?'#b45309':color,weight:2.5,fillOpacity:v==='before'?0:fill,dashArray:v==='before'?'7 4':v==='after'?null:dashArray};
          const vector=L.geoJSON(feature,{style:layerStyle,coordsToLatLng:c=>L.latLng(c[1],near(c[0],center))}).addTo(group);
          const description=el('div');
          description.append(el('strong',p.name||t(k)),el('br'),[p.observedAt,p.vintage,p.lengthM?p.lengthM+' m':'',p.altitudeM?p.altitudeM+' m':'',p.opened,p.firstGp].filter(Boolean).join(' · '));
          if(p.source){description.append(el('br'));credit(description,p);}
          vector.bindPopup(description);
          if(k==='route'&&feature.geometry?.type==='LineString'){
            const line=feature.geometry.coordinates;
            if(line.length>1){
              const end=line.at(-1),start=line[0],loop=Math.hypot(end[0]-start[0],end[1]-start[1])<0.003;
              for(const [coord,label] of (loop?[[start,'Start / finish']]:[[start,'Start'],[end,'Finish']])){
                const marker=L.circleMarker([coord[1],near(coord[0],center)],{radius:6,fillOpacity:1,color:label==='Finish'?'#be123c':'#15803d'}).addTo(group);
                link(marker,t(label));
              }
              elevation(selection,p.profile);
            }
          }
        }
        for(const [kind,group] of groups){
          const key=el('label'),box=el('input');box.type='checkbox';box.checked=true;
          box.onchange=()=>box.checked?layer.addLayer(group):layer.removeLayer(group);
          key.append(box,el('span',(plan?t(v==='before'?'Before':'After')+' · ':'')+t(kind)));
          key.style.borderBottom='3px solid '+(v==='before'?'#b45309':(style[kind]||style.site)[0]);selection.append(key);
        }
      }
      if(recenter)fit(map,layer);
    }
    choose.onchange=version.onchange=()=>render(true);
    render(initialFit);
  }
  async function read(path){
    const res=await fetch(path);
    if(res.status===204)return null;
    if(!res.ok)throw Error(res.status);
    return res.json();
  }
  async function decorate(map,tools,id,point,track,hasShape=true,initialFit=true){
    ruler(map,tools,point);
    if(!(id>0))return;
    // Detail requests may finish after the reader has panned or zoomed.
    const center=map.getCenter(),zoom=map.getZoom();
    const [details,shape]=await Promise.allSettled([
      track===undefined?read('/api/pins/'+id):null,
      hasShape?read('/api/pins/'+id+'/site-shape'):null
    ]);
    if(details.status==='rejected'||shape.status==='rejected')tools.append(el('span',t('Some map layers could not be loaded.')));
    const recenter=initialFit && map.getZoom()===zoom && center.equals(map.getCenter());
    draw(map,tools,point,track??details.value?.flightPath,shape.value,recenter);
  }
  function stops(map,tools,id){
    const rows=Array.from(document.querySelectorAll('.thread li'));
    const pins=rows.map((li,i)=>({li,i})).filter(({li})=>li.hasAttribute('data-stop'));
    if(!pins.length)return;
    const layer=L.featureGroup();
    let center=map.getCenter().lng;
    const points=pins.map(({li})=>[Number(li.dataset.lat),center=near(Number(li.dataset.lon),center)]);
    const bounds=L.latLngBounds(points);
    const length=points.reduce((d,p,i)=>d+(i?map.distance(points[i-1],p):0),0);
    if(length>0&&length<=map.distance(bounds.getSouthWest(),bounds.getNorthEast())*2.5){
      L.polyline(points,{color:'#2563eb',weight:2,dashArray:'4 6'}).addTo(layer);
    }
    for(const [index,{li,i}] of pins.entries()){
      const link=li.querySelector('a').cloneNode(true);
      const icon=L.divIcon({className:'stop'+(Number(li.dataset.stop)===id?' current':''),html:String(i+1),iconSize:[26,26]});
      L.marker(points[index],{icon,title:link.textContent}).bindPopup(link).addTo(layer);
    }
    let previous;
    const toggle=button(tools,'Thread',()=>{
      if(map.hasLayer(layer)){
        map.removeLayer(layer);
        map.setView(previous.center,previous.zoom);
      }else{
        previous={center:map.getCenter(),zoom:map.getZoom()};
        layer.addTo(map);fit(map,layer);
      }
      toggle.setAttribute('aria-pressed',String(map.hasLayer(layer)));
    });
    toggle.setAttribute('aria-pressed','false');
    toggle.dataset.threadMap='';
    if(points.length&&pins.every(({li})=>Number(li.dataset.stop)!==id))toggle.click();
  }
  const panel=document.querySelector('.pin-map');
  if(panel){
    let map,opening=false;
    panel.addEventListener('toggle',async()=>{
      if(!panel.open||opening)return;
      if(map){map.invalidateSize();return;}
      opening=true;
      try{
        await load();
        map=create(panel.querySelector('.map-viewport'));
        map.scrollWheelZoom.disable();
        map.on('click focus',()=>map.scrollWheelZoom.enable());
        map.on('mouseout blur',()=>map.scrollWheelZoom.disable());
        const y=JSON.parse(panel.dataset.lat),x=JSON.parse(panel.dataset.lon);
        const point=Number.isFinite(y)&&Number.isFinite(x)?[y,x]:null;
        await decorate(map,panel.querySelector('[data-map-tools]'),Number(panel.dataset.pin),point,JSON.parse(panel.dataset.track),panel.dataset.shape==='true');
        stops(map,panel.querySelector('[data-map-tools]'),Number(panel.dataset.pin));
      }catch{panel.querySelector('[data-map-tools]').textContent=t('Map unavailable.');}
      finally{opening=false;}
    });
  }
  return {load,create,decorate};
})();
