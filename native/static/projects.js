;(() => {
  const box = document.querySelector('.build-scroll');
  if (box) {
    const page = box.closest('.builds');
    const controls = page.querySelector('.project-controls');
    const list = box.querySelector('ul');
    const rows = Array.from(list.children);
    const sector = controls.querySelectorAll('[data-sector]');
    const sort = controls.querySelector('select');
    const map = controls.querySelector('[data-map-projects]');
    const numbers = page.querySelectorAll('.project-stats strong');
    const money = new Intl.NumberFormat(document.documentElement.lang,{style:'currency',currency:'USD',notation:'compact'});
    const power = new Intl.NumberFormat(document.documentElement.lang,{maximumFractionDigits:1});
    controls.hidden = false;
    box.scrollLeft = 800;
    function update() {
      const {sector:kind, category} = controls.querySelector('[data-sector][aria-pressed=true]').dataset;
      const active = new Set(Array.from(controls.querySelectorAll('[data-status][aria-pressed=true]'),b=>b.dataset.status));
      const chosen = rows.filter(row=>active.has(row.dataset.status) && (!kind || row.dataset.sector===kind) &&
        (!category || row.dataset.category===category));
      const field = sort.value;
      const dir = field==='cost' || field==='size' ? -1 : 1;
      chosen.sort((a,b)=>dir*(a.dataset[field]-b.dataset[field]) || a.dataset.id-b.dataset.id);
      list.replaceChildren(...chosen);
      box.hidden = map.hidden = !chosen.length;
      page.querySelector('.project-empty').hidden = !!chosen.length;
      const url = new URL(map.href);
      url.searchParams.set('q','pin:'+chosen.map(row=>row.dataset.id).join(','));
      for (const k of ['past','future']) url.searchParams.set(k,'all');
      url.searchParams.set('fit','results');
      map.href = url;
      const sum = k => chosen.reduce((total,row)=>total+Number(row.dataset[k]),0);
      numbers[0].textContent = chosen.length;
      numbers[1].textContent = sum('cost') ? money.format(sum('cost')) : '–';
      const mw = sum('power');
      numbers[2].textContent = !mw ? '–' : mw>=1000 ? power.format(mw/1000)+' GW' : power.format(mw)+' MW';
      numbers[3].textContent = sum('finishing');
    }
    for (const b of sector) b.onclick=()=>{
      const target = b.getAttribute('aria-pressed')==='true' ? sector[0] : b;
      for (const chip of sector) chip.setAttribute('aria-pressed',chip===target);
      update();
    };
    for (const b of controls.querySelectorAll('[data-status]')) b.onclick=()=>{
      b.setAttribute('aria-pressed',b.getAttribute('aria-pressed')!=='true');
      update();
    };
    sort.onchange=update;
    controls.querySelector('[data-project-today]')?.addEventListener('click',()=>{
      const axis = box.querySelector('.build-years div');
      box.scrollLeft = parseFloat(box.style.getPropertyValue('--today'))*axis.clientWidth/100 -
        (box.clientWidth-axis.previousElementSibling.offsetWidth)/2;
    });
    update();
  }
  const host = document.querySelector('[data-dams-map]');
  if (!host) return;
  document.addEventListener('DOMContentLoaded',()=>{
    if (!window.L || !window.cpMaps) return;
    const position = el => [Number(el.dataset.lat),Number(el.dataset.lon)];
    const states = Array.from(document.querySelectorAll('.project-table tbody tr'));
    const dams = Array.from(document.querySelectorAll('.dam-projects li')).filter(el=>position(el).every(Number.isFinite));
    if (!states.length && !dams.length) return;
    host.parentElement.hidden = false;
    const map = window.cpMaps.create(host);
    map.scrollWheelZoom.disable();
    map.on('click focus',()=>map.scrollWheelZoom.enable());
    host.addEventListener('mouseleave',()=>map.scrollWheelZoom.disable());
    const layer = L.layerGroup().addTo(map);
    const buttons = host.parentElement.querySelectorAll('[data-metric]');
    function show(metric) {
      layer.clearLayers();
      for (const button of buttons) button.setAttribute('aria-pressed',button.dataset.metric===metric);
      const max = Math.max(1,...states.map(row=>Number(row.dataset[metric])));
      for (const row of states) {
        const v = Number(row.dataset[metric]);
        const tip = document.createElement('strong');
        tip.textContent = row.cells[0].textContent+' · '+row.cells[['count','cost','storage','mw'].indexOf(metric)+1].textContent;
        const details = document.createElement('div');
        details.textContent = Array.from(row.cells,(cell,i)=>i ? row.closest('table').rows[0].cells[i].textContent+' '+cell.textContent : cell.textContent).join(' · ');
        L.circleMarker(position(row),{radius:v>0?10+34*Math.sqrt(v/max):7,color:'#0369a1',weight:2,fillColor:'#0ea5e9',fillOpacity:v>0?.35:.12})
          .bindPopup(details).bindTooltip(tip).addTo(layer);
      }
      for (const dam of dams) {
        const link=dam.querySelector('a').cloneNode(false);
        link.textContent=dam.querySelector('strong').textContent;
        L.circleMarker(position(dam),{radius:4,color:'#be123c',weight:1,fillColor:'#e11d48',fillOpacity:.9}).bindPopup(link).addTo(layer);
      }
    }
    for (const button of buttons) button.onclick=()=>show(button.dataset.metric);
    show('cost');
    map.fitBounds([...states,...dams].map(position),{padding:[40,40],maxZoom:6});
  });
})();
