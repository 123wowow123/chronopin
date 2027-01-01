'use strict';
for (const form of document.querySelectorAll('[data-setting]')) {
  const key=form.dataset.setting, url='/api/admin/'+key;
  const section=form.querySelector('fieldset'), target=form.querySelector('div'), status=form.querySelector('[role=status]');
  const save=form.querySelector('button');
  const scores=JSON.parse(form.dataset.scores || '[]');
  const updatePreview=key==='timeline-confidence' ? pinPreview(form,scores) : null;
  function confidence(value){
    const checked=target.querySelector('[name=enabled]');
    const input=target.querySelector('[name=threshold]');
    const range=document.createElement('input');
    const row=document.createElement('div');
    const preview=document.createElement('output');
    const reset=document.createElement('button');
    reset.type='button';
    reset.textContent='Reset';
    reset.addEventListener('click',()=>{
      show(value);
      status.textContent='';
      target.querySelector('[name=enabled]').focus();
    });
    save.after(reset);
    const title=document.createElement('label');
    title.textContent='Minimum confidence';
    title.htmlFor=range.id='confidence-threshold';
    range.type='range';
    range.min=input.min;range.max=input.max;range.step=input.step='1';
    range.value=input.value;
    input.setAttribute('aria-label','Minimum confidence percentage');
    row.className='confidence-range';
    input.parentElement.replaceWith(title,row);
    row.append(range,input,'%');
    if(scores.length)target.append(preview);
    function refresh(){
      range.disabled=input.disabled=!checked.checked;
      range.setAttribute('aria-valuetext',range.value+'%');
      const valid=input.value!==''&&input.validity.valid;
      reset.hidden=valid&&value.enabled===checked.checked&&value.threshold===range.valueAsNumber;
      save.disabled=(checked.checked&&!valid)||reset.hidden;
      const threshold=checked.checked?range.valueAsNumber:0;
      updatePreview(threshold);
      if(scores.length){
        let low=0,unscored=0,total=0;
        for(const [score,n] of scores){
          total+=n;
          if(score===null)unscored+=n;
          else if(score<threshold)low+=n;
        }
        preview.textContent=low.toLocaleString()+' of '+total.toLocaleString()+' pins below the threshold · '+unscored.toLocaleString()+' unscored';
      }
    }
    range.addEventListener('input',()=>{input.value=range.value;refresh();});
    input.addEventListener('input',()=>{
      if(input.value!==''&&input.validity.valid)range.value=input.value;
      refresh();
    });
    input.addEventListener('blur',()=>{input.value=range.value;refresh();});
    checked.addEventListener('change',()=>{input.value=range.value;refresh();});
    refresh();
  }
  function control(name,value) {
    const label=document.createElement('label'), input=document.createElement('input');
    input.name=name;
    if(typeof value==='boolean'){input.type='checkbox';input.setAttribute('role','switch');input.checked=value;}
    else if(typeof value==='number'){input.type='number';input.value=value;input.required=true;input.min=0;input.max=100;}
    else{input.type='text';input.value=value??'';input.maxLength=200;}
    if (key==='timeline-confidence'&&name==='enabled') label.append(input,'Hide low-confidence pins from the home timeline');
    else{
      const text=key==='multilingual'
        ? new Intl.DisplayNames([document.documentElement.lang||'en'],{type:'language'}).of(name)
        : name.replaceAll('-',' ').replace(/^./,c=>c.toUpperCase());
      label.append(text,input);
    }
    target.append(label);
  }
  function show(value) {
    section.querySelector('button[type=button]')?.remove();
    target.replaceChildren();
    if(key==='multilingual') {
      for(const code of ['es','fr','de','ja','zh','ko','hi','ar','th','it','ru','pt','ms','vi','id'])control(code,value.locales.includes(code));
    } else if(key==='adsense-slots'){
      for(const slot of ['timeline-row','timeline-side','pin-strip','pin-side','drawer','map-strip','card-grid','pin-bottom'])control(slot,value[slot]||'');
    } else {
      for(const [name,val] of Object.entries(value))control(name,val);
    }
    section.disabled=false;
    if(key==='timeline-confidence')confidence(value);
  }
  form.addEventListener('input',()=>{status.textContent='';});
  fetch(url,{mode:'same-origin'}).then(async response=>{
    if(!response.ok)throw Error();
    show(await response.json());
    status.textContent='';
  }).catch(()=>{status.textContent='Cannot load settings. Please refresh.';});
  form.addEventListener('submit',async event=>{
    event.preventDefault();
    if(section.disabled||save.disabled)return;
    const body=key==='multilingual'?{locales:[]}:{};
    for(const field of target.querySelectorAll('input[name]')){
      if(key==='multilingual'){if(field.checked)body.locales.push(field.name);}
      else body[field.name]=field.type==='checkbox'?field.checked:field.type==='number'?field.valueAsNumber:field.value.trim();
    }
    section.disabled=true;
    status.textContent='Saving…';
    try{
      const response=await fetch(url,{method:'PUT',mode:'same-origin',headers:{'content-type':'application/json'},body:JSON.stringify(body)});
      if(!response.ok){status.textContent=response.status===400?'Check the values and try again.':'Unable to save this setting.';return;}
      show(await response.json());
      status.textContent='Saved.';
    }catch{status.textContent='Unable to confirm this change. Please refresh.';}
    finally{section.disabled=false;}
  });
}

// Keyboard users can move across periods with the arrow keys or read the table.
for (const svg of document.querySelectorAll('.traffic-canvas svg')) {
  // The table and SVG are emitted newest first. Navigate and size bars in
  // left-to-right chronological order, matching the time axis.
  const columns = [...svg.querySelectorAll('g')].reverse();
  if (!columns.length) continue;
  const tip = document.createElement('div');
  tip.className = 'traffic-tooltip';
  tip.hidden = true;
  tip.setAttribute('aria-hidden','true');
  svg.closest('.traffic-canvas').append(tip);
  svg.setAttribute('role','group');
  const hide = () => { tip.hidden = true; };
  const show = (column, x, y) => {
    tip.textContent = column.getAttribute('aria-label');
    tip.hidden = false;
    tip.style.left = Math.max(8,Math.min(x+12,innerWidth-tip.offsetWidth-8))+'px';
    tip.style.top = Math.max(8,y+tip.offsetHeight+16<innerHeight ? y+12 : y-tip.offsetHeight-12)+'px';
  };
  columns.forEach((column, index) => {
    const title = column.querySelector('title');
    column.setAttribute('role','img');
    column.setAttribute('aria-label',title.textContent);
    title.remove();
    column.tabIndex = index === 0 ? 0 : -1;
    column.addEventListener('pointermove', event => show(column,event.clientX,event.clientY));
    column.addEventListener('pointerleave', hide);
    column.addEventListener('blur', hide);
    column.addEventListener('focus', () => {
      const rect = column.getBoundingClientRect();
      show(column,rect.x+rect.width/2,rect.y);
    });
    column.addEventListener('keydown', event => {
      if (event.key === 'Escape') return hide();
      const next = {ArrowLeft:index-1, ArrowRight:index+1, Home:0, End:columns.length-1}[event.key];
      if (!columns[next]) return;
      event.preventDefault();
      column.tabIndex = -1;
      columns[next].tabIndex = 0;
      columns[next].focus();
    });
  });
  // Preserve the full hit area even for a report with just one nonempty day.
  new ResizeObserver(() => {
    hide();
    const width = svg.clientWidth / columns.length;
    if (!width) return;
    const bar = Math.max(1,Math.min(24,width-2));
    columns.forEach((column, index) => {
      for (const rect of column.querySelectorAll('rect:not(:first-child)')) {
        rect.setAttribute('x',index*width+(width-bar)/2);
        rect.setAttribute('width',bar);
      }
    });
  }).observe(svg);
  addEventListener('scroll',hide,{passive:true});
}

// Inventory periods are rendered together so switching the chart preserves
// an unsaved slider draft and never submits the settings form.
for (const report of document.querySelectorAll('[data-inventory]')) {
  const periods = report.querySelectorAll('[data-period]');
  const panels = report.querySelectorAll('[data-period-panel]');
  const chart = panel => panel.querySelector('input[value=table]');
  for (const link of periods) link.addEventListener('click', event => {
    if (event.button || event.ctrlKey || event.metaKey || event.altKey || event.shiftKey) return;
    event.preventDefault();
    const mode = chart(report.querySelector('[data-period-panel]:not([hidden])')).checked;
    for (const candidate of periods) candidate.removeAttribute('aria-current');
    link.setAttribute('aria-current','page');
    for (const panel of panels) {
      panel.hidden = panel.dataset.periodPanel !== link.dataset.period;
      if (!panel.hidden) {
        panel.querySelector(mode ? 'input[value=table]' : 'input[value=chart]').checked = true;
      }
    }
    const url = new URL(location.href);
    url.searchParams.set('days',link.dataset.period === '0' ? 'all' : link.dataset.period);
    history.replaceState(history.state,'',url);
    const days = report.parentElement.querySelector('.filters input[name=days]');
    if (days) days.value = url.searchParams.get('days');
  });
}

function pinPreview(form, scores) {
  const report = form.closest('.admin-workspace')?.querySelector('[data-inventory]');
  if (!report) return () => {};
  const grouped = report.querySelector('[data-score-groups]');
  const groups = JSON.parse(grouped.dataset.scoreGroups) || [];
  const groupBy = grouped.querySelector('select');
  const histogram = report.querySelector('[data-distribution] div');
  const number = value => value.toLocaleString();
  const counts = (rows, threshold) => {
    let shown=0, hidden=0;
    for (const [score,n] of rows) {
      if (score!==null && score<threshold) hidden+=n;
      else shown+=n;
    }
    return [shown,hidden];
  };
  const periods = [...report.querySelectorAll('[data-buckets]')].map(stats => {
    const panel=stats.closest('[data-period-panel]');
    const svg=panel.querySelector('svg');
    const bars=svg.querySelectorAll('g');
    const rows=panel.querySelectorAll('tbody tr');
    const buckets=JSON.parse(stats.dataset.buckets);
    return threshold => {
      let low=0;
      buckets.forEach((entries,i) => {
        const [shown,hidden]=counts(entries,threshold);
        const total=shown+hidden;
        low+=hidden;
        const row=rows[i], bar=bars[i], scale=Number(svg.dataset.scale);
        row.cells[2].textContent=number(shown);
        row.cells[3].textContent=number(hidden);
        bar.setAttribute('aria-label',row.cells[0].textContent+' · '+number(total)+' pins added · Showing '+number(shown)+' · Hidden '+number(hidden));
        const paint=(series,offset,amount)=>{
          const rect=bar.querySelector(series);
          rect.setAttribute('y',(100-100*offset/scale)+'%');
          rect.setAttribute('height',(100*amount/scale)+'%');
        };
        paint('.c0',total,shown);
        paint('.c1',hidden,hidden);
      });
      stats.querySelector('[data-hidden]').textContent=number(low);
    };
  });
  function breakdown(target, rows, table) {
    const total = Math.max(1,...rows.map(([,shown,hidden])=>shown+hidden));
    const body = document.createElement(table?'table':'div');
    if (table) {
      const header=body.createTHead().insertRow();
      for (const text of [groupBy.selectedOptions[0].textContent,'Showing','Hidden','Total']) {
        const th=document.createElement('th');
        th.textContent=text;
        header.append(th);
      }
    } else body.className='visibility-bars';
    const tbody=table ? body.createTBody() : null;
    for (const [name,shown,hidden] of rows) {
      if (table) {
        const row=tbody.insertRow();
        for (const text of [name,number(shown),number(hidden),number(shown+hidden)]) row.insertCell().textContent=text;
        continue;
      }
      const line=document.createElement('div'), label=document.createElement('span');
      label.textContent=name;
      const track=document.createElement('div');
      for (const [index,value] of [shown,hidden].entries()) {
        const bar=document.createElement('span');
        bar.className='c'+index;
        bar.style.width=(value*100/total)+'%';
        track.append(bar);
      }
      line.title=name+' · '+number(shown)+' showing · '+number(hidden)+' hidden';
      line.setAttribute('aria-label',line.title);
      line.append(label,track,number(shown+hidden));
      body.append(line);
    }
    target.replaceChildren(body);
  }
  let current=0;
  const drawGroups=()=>{
    const byName = new Map();
    for(const [type,label,score,n] of groups) {
      if (type!==groupBy.value) continue;
      if (!byName.has(label)) byName.set(label,[]);
      byName.get(label).push([score,n]);
    }
    const rows=[...byName].map(([name,values])=>[name,...counts(values,current)]);
    breakdown(grouped.querySelector('.traffic-table'),rows,grouped.querySelector('[value=table]').checked);
  };
  grouped.addEventListener('change',drawGroups);
  return threshold => {
    current=threshold;
    const [shown,hidden]=counts(scores,current);
    const cards=report.querySelectorAll('[data-visibility] section');
    [shown,hidden].forEach((value,i)=>{
      cards[i].querySelector('strong').textContent=number(value);
      cards[i].querySelector('small').textContent=Math.round(value*100/Math.max(1,shown+hidden))+'% of '+number(shown+hidden)+' pins';
    });
    for(const update of periods) update(current);
    const bins=Array.from({length:10},(_,i)=>{
      const from=i*10,to=i===9?100:from+9;
      return [from+'–'+to,...counts(scores.filter(([score])=>score!==null&&score>=from&&score<=to),threshold)];
    });
    breakdown(histogram,bins,false);
    drawGroups();
  };
}

// Draw a local equirectangular coastline so map views never disclose
// report locations to a tile service.
(() => {
  const report = document.querySelector('.place-report');
  if (!report) return;
  const region = typeof Intl.DisplayNames === 'function'
    ? new Intl.DisplayNames([document.documentElement.lang || 'en'], {type:'region'})
    : null;
  for (const label of document.querySelectorAll('.traffic-report [data-region-code]')) {
    const code = label.textContent;
    if (region && /^[A-Z]{2}$/.test(code)) label.textContent = region.of(code) || code;
  }
  const host = report.querySelector('[data-traffic-map]');
  const buttons = [...report.querySelectorAll('button[data-locate-place]')];
  if (!host || !buttons.length || !window.L) return;
  host.hidden = false;
  const map = L.map(host, {
    crs: L.CRS.EPSG4326, center:[14,0], zoom:0, minZoom:-1, maxZoom:6, zoomSnap:.25,
    scrollWheelZoom:false, maxBounds:[[-90,-180],[90,180]], attributionControl:false
  });
  L.imageOverlay('/assets/land-110m.svg', [[-90,-180],[90,180]], {opacity:.37}).addTo(map);
  const grid = {color:'currentColor', weight:1, interactive:false, opacity:.12};
  for (let x=-150; x<=150; x+=30) L.polyline([[-90,x],[90,x]],grid).addTo(map);
  for (let y=-60; y<=60; y+=30) L.polyline([[y,-180],[y,180]],grid).addTo(map);
  const points = L.featureGroup().addTo(map);
  let selected;
  const largest = Math.max(...buttons.map(button => Number(button.dataset.hits)));
  const reduceMotion = matchMedia('(prefers-reduced-motion: reduce)');
  for (const button of buttons) {
    const {lat,lon,hits} = button.dataset;
    const position = [Number(lat),Number(lon)];
    const caption = document.createElement('span');
    caption.textContent = button.textContent + ' · ' + host.dataset.metric + ' ' + Number(hits).toLocaleString();
    const dot = L.circleMarker(position, {
      radius:4+14*Math.sqrt(Number(hits)/largest), weight:1.5, color:'#3987e5', fillOpacity:.5
    }).bindTooltip(caption).addTo(points);
    button.previousElementSibling.hidden = true;
    button.hidden = false;
    button.title = 'Show on map';
    const locate = () => {
      selected?.closeTooltip();
      selected = dot;
      map.setView(position,Math.max(3,map.getZoom()),{animate:false});
      dot.openTooltip();
    };
    dot.on('click', locate);
    button.addEventListener('click', () => {
      host.scrollIntoView({block:'center',behavior:reduceMotion.matches ? 'instant' : 'smooth'});
      host.focus({preventScroll:true});
      locate();
    });
  }
  const overview = () => {
    selected?.closeTooltip();
    selected = null;
    map.fitBounds(points.getBounds(),{padding:[32,32],maxZoom:1,animate:false});
  };
  const reset = report.querySelector('[data-map-overview]');
  reset.hidden = false;
  reset.addEventListener('click',overview);
  overview();
  new ResizeObserver(()=>map.invalidateSize({pan:false})).observe(host);
})();
