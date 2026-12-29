'use strict';
(async()=>{
  const status=document.getElementById('map-status');
  const map=L.map('map',{preferCanvas:true}).setView([28,0],2);
  L.tileLayer('https://tile.openstreetmap.org/{z}/{x}/{y}.png',{
    attribution:'© <a href="https://www.openstreetmap.org/copyright">OpenStreetMap</a> contributors',
    maxZoom:19
  }).addTo(map);
  const params=new URLSearchParams(location.search);
  const form=document.getElementById('map-filter');
  for(const key of ['from','to','q']) {
    if(params.has(key)) form.elements[key].value=params.get(key);
    const input=form.elements[key];
    if(input.value) params.set(key,key==='q'?input.value:input.value+(key==='to'?'T23:59:59.999Z':'T00:00:00Z'));else params.delete(key);
  }
  try{
    const res=await fetch('/api/pins.geojson?'+params);
    if(!res.ok) throw Error(res.status);
    const data=await res.json();
    const markers=L.geoJSON(data,{
      pointToLayer:(_,at)=>L.circleMarker(at,{radius:6,color:'#154078',weight:1,fillColor:'#3374d0',fillOpacity:.84}),
      onEachFeature:({properties:p},marker)=>{
        const popup=document.createElement('div');
        const link=document.createElement('a');
        const path=new URL(p.url,location.origin).pathname;
        if(path.startsWith('/pin/')) link.href=path;
        link.textContent=p.title;
        popup.append(link,document.createElement('br'),p.address||'',document.createElement('br'),p.start?.slice(0,10)||'');
        marker.bindPopup(popup);
      }
    }).addTo(map);
    if(markers.getBounds().isValid()) map.fitBounds(markers.getBounds(),{padding:[30,30],maxZoom:13});
    status.textContent=data.features.length.toLocaleString()+' pins';
  } catch {status.textContent='Could not load pins.';}
})();
