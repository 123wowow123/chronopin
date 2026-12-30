'use strict';
(()=>{
  const section=document.querySelector('[data-series]');

  const t=window.cpLabel||((s)=>s);

  const lang=document.documentElement.lang||'en';
  const fmt=new Intl.NumberFormat(lang,{maximumSignificantDigits:7});
  const add=(parent,name,text='')=>{
    const el=document.createElement(name);el.textContent=text;parent.append(el);return el;
  };
  function chart(parent,s){
    const pts=s.points.filter(p=>Number.isFinite(p.value)&&Number.isFinite(Date.parse(p.day)));
    if(!pts.length)return;
    const title=s.label||s.seriesId;
    const plot=add(parent,'figure');
    add(plot,'figcaption',title);
    const date=new Intl.DateTimeFormat(lang,{timeZone:'UTC',month:'short',year:'numeric',...(s.frequency==='monthly'?{}:{day:'numeric'})});
    const display=p=>date.format(new Date(p.day))+' · '+fmt.format(p.value)+' '+(s.units||'');
    const live=add(plot,'output');
    const svg=document.createElementNS('http://www.w3.org/2000/svg','svg');
    svg.setAttribute('viewBox','0 0 540 168');
    svg.setAttribute('aria-label',title);svg.setAttribute('role','img');
    plot.append(svg);
    function mark(name,attrs){
      const child=document.createElementNS(svg.namespaceURI,name);
      for(const [k,v] of Object.entries(attrs))child.setAttribute(k,v);
      svg.append(child);return child;
    }
    const start=Date.parse(pts[0].day),end=Date.parse(pts.at(-1).day);
    const min=pts.reduce((n,p)=>Math.min(n,p.value),Infinity);
    const max=pts.reduce((n,p)=>Math.max(n,p.value),-Infinity);
    const x=p=>end===start?270:10+520*(Date.parse(p.day)-start)/(end-start);
    const y=p=>max===min?84:156-144*(p.value-min)/(max-min);
    const current=pts.find(p=>p.day===s.marked);
    if(current)mark('line',{x1:x(current),x2:x(current),y1:0,y2:168,stroke:'currentColor','stroke-dasharray':'4 4'});
    mark('polyline',{points:pts.map(p=>x(p)+','+y(p)).join(' '),fill:'none',stroke:'var(--link)','stroke-width':2});
    const dot=mark('circle',{r:5,fill:'currentColor'});
    const seek=add(plot,'input');seek.type='range';seek.min=0;seek.max=pts.length-1;
    seek.setAttribute('aria-label',title);
    function show(index){
      const p=pts[index];
      seek.value=index;live.textContent=display(p);seek.setAttribute('aria-valuetext',live.textContent);
      dot.setAttribute('cx',x(p));dot.setAttribute('cy',y(p));
    }
    show(current?pts.indexOf(current):pts.length-1);
    seek.oninput=()=>show(seek.valueAsNumber);
    svg.onpointermove=e=>{
      const bounds=svg.getBoundingClientRect(),pos=540*(e.clientX-bounds.left)/bounds.width;
      let start=0,end=pts.length-1;
      while(start<end){
        const mid=(start+end)>>1;
        if(x(pts[mid])+x(pts[mid+1])<pos*2)start=mid+1;else end=mid;
      }
      show(start);
    };
    add(plot,'small',date.format(new Date(pts[0].day))+' – '+date.format(new Date(pts.at(-1).day)));
    if(s.sourceUrl){
      try{
        const url=new URL(s.sourceUrl);
        if(['http:','https:'].includes(url.protocol)){
          const a=add(plot,'a',s.source||t('Source'));a.href=url.href;a.rel='noreferrer nofollow';
        }
      }catch{}
    }
  }
  function bind(host,path,stock){
    const button=host.querySelector('button'),status=host.querySelector('[role=status]');
    button.onclick=async()=>{
      button.disabled=true;
      status.textContent=t('Loading…');
      try{
        const res=await fetch(path,{mode:'same-origin'});
        if(!res.ok||res.status===204)throw Error();
        const pending=document.createDocumentFragment();
        const data=await res.json();
        if(stock){
          const points=data.closes.map(p=>({day:p.day,value:p.close})).sort((a,b)=>a.day.localeCompare(b.day));
          chart(pending,{label:stock+' · '+fmt.format(data.price)+(data.delayed && data.priceDate?' · '+data.priceDate:''),points});
        }else for(const s of data)chart(pending,s);
        if(!pending.childElementCount)throw Error();
        host.append(pending);status.textContent='';button.remove();
      }catch{
        status.textContent=t('Data unavailable.');button.disabled=false;button.textContent=t('Try again');
      }
    };
  }
  if(section)bind(section,'/api/pins/'+section.dataset.series+'/series');
  for(const row of document.querySelectorAll('[data-price]')){
    bind(row.querySelector('[data-prices]'),'/api/stocks/'+encodeURIComponent(row.dataset.price),row.dataset.price);
  }
})();

(()=>{
  const box=document.querySelector('[data-model-pin]');
  if(!box)return;
  const pin=Number(box.dataset.modelPin),saved=JSON.parse(box.dataset.models);
  const [metric,year]=box.querySelectorAll('select'),log=box.querySelector('input');
  const load=box.querySelector('button'),plot=box.querySelector('[data-graph]'),info=box.querySelector('output');
  // Move the chart instead of cloning it so filters and pending loads survive.
  const expand=document.createElement('button'),dialog=document.createElement('dialog');
  dialog.className='comparison-dialog';
  dialog.setAttribute('aria-label','Compare models');
  expand.type='button';expand.textContent='Expand chart';
  expand.setAttribute('aria-haspopup','dialog');
  expand.setAttribute('aria-expanded','false');
  load.after(expand);
  const anchor=document.createComment('model chart');
  box.before(anchor);
  document.body.append(dialog);
  expand.onclick=()=>{
    if(dialog.open){collapse();return;}
    dialog.append(box);
    expand.textContent='Close chart';
    expand.setAttribute('aria-expanded','true');
    dialog.showModal();
    expand.focus({preventScroll:true});
  };
  dialog.onclick=e=>{if(e.target===dialog)collapse();};
  dialog.oncancel=e=>{e.preventDefault();collapse();};
  function collapse(){
    dialog.close();
    anchor.after(box);
    expand.textContent='Expand chart';
    expand.setAttribute('aria-expanded','false');
    expand.focus({preventScroll:true});
  };

  // Least squares in log space. The IKP band spans one residual standard
  // deviation. For METR, use records across the full release history.
  function fit(rows,horizon){
    const points=rows.filter(q=>q.y>0&&(!horizon||q.frontier));
    if(points.length<(horizon?3:2))return null;
    const sum=f=>points.reduce((a,q)=>a+f(q),0);
    const mx=sum(q=>q.x)/points.length,my=sum(q=>Math.log(q.y))/points.length;
    const den=sum(q=>(q.x-mx)**2);
    if(!den)return null;
    const slope=sum(q=>(q.x-mx)*(Math.log(q.y)-my))/den;
    const at=x=>my+slope*(x-mx);
    const sd=horizon?0:Math.sqrt(sum(q=>(Math.log(q.y)-at(q.x))**2)/points.length);
    return (x,d=0)=>Math.exp(at(x)+d*sd);
  }
  const modes=[
    ['params','Parameters (billions)',''],['compute','Training compute (FLOP)',''],['days','Training days',''],
    ['elo','Cost vs. quality (Arena Elo)','model-chart'],['eci','Epoch capabilities index','eci-chart'],
    ['params','IKP parameter estimates (billions)','param-chart'],
    ['p80','METR 80% (minutes)','time-horizon'],['p50','METR 50% (minutes)','time-horizon']
  ].filter(([key,,api])=>api||saved.some(p=>Number.isFinite(p[key])));
  modes.forEach(([,name],i)=>metric.add(new Option(name,i)));
  const cache=new Map([['',{points:saved}]]);
  const fmt=v=>Number(v.toPrecision(4)).toString();
  function draw(reset=false){
    const [key,name,api]=modes[metric.value];
    const data=cache.get(api),cost=key==='elo';
    plot.replaceChildren();info.textContent='';
    year.hidden=!data;load.hidden=!!data;
    if(!data)return;
    const all=data.points.map(p=>{
      const v=p[key];
      const x=cost?p.price:Date.parse(p.date);
      const y=v?.minutes??v;
      const bounds=v?.minutes?v:p;
      const interval=!cost?[bounds.low,bounds.high].filter(n=>Number.isFinite(n)&&(!log.checked||n>0)):[];
      return {p,x,y,interval,frontier:p.frontier,yr:cost?p.year:p.date?.slice(0,4),own:p.pinId===pin||p.key!=null&&(p.key===data.pinned||data.also?.includes(p.key))};
    }).filter(q=>Number.isFinite(q.x)&&Number.isFinite(q.y)&&(!log.checked||(cost?q.x:q.y)>0));
    const horizon=api==='time-horizon',params=api==='param-chart';
    if(horizon){
      let best=0;
      for(const q of all.sort((a,b)=>a.x-b.x)){
        q.frontier=q.y>best;
        best=Math.max(best,q.y);
      }
    }
    if(reset){
      year.replaceChildren(new Option('All years',''));
      for(const y of Array.from(new Set(all.map(q=>String(q.yr)))).sort().reverse())year.add(new Option(y,y));
    }
    const rows=all.filter(q=>!year.value||String(q.yr)===year.value).sort((a,b)=>Number(!!a.own)-Number(!!b.own)||a.x-b.x);
    if(!rows.length){info.textContent='No comparable data.';return;}
    const svg=document.createElementNS('http://www.w3.org/2000/svg','svg');
    svg.setAttribute('viewBox','0 0 600 312');svg.setAttribute('aria-label',name);
    function add(tag,attrs,text){
      const node=document.createElementNS(svg.namespaceURI,tag);
      for(const [k,v] of Object.entries(attrs))node.setAttribute(k,v);
      if(text)node.textContent=text;
      svg.append(node);return node;
    }
    const trend=horizon||params?fit(all,horizon):null;
    const times=rows.map(q=>q.x),lo=Math.min(...times),hi=Math.max(...times);
    const samples=trend&&hi>lo?Array.from({length:49},(_,i)=>{
      const time=lo+(hi-lo)*i/48;
      return {time,value:trend(time),low:trend(time,-1),high:trend(time,1)};
    }):[];
    if(samples.some(q=>!Number.isFinite(q.high)||q.low<=0))samples.length=0;
    function axis(key,start,end,logged,format){
      const f=logged?Math.log10:v=>v,vals=rows.map(q=>f(q[key]));
      if(key==='y'){
        for(const q of rows)vals.push(...q.interval.map(f));
        for(const q of samples)vals.push(f(q.low),f(q.high));
      }
      const min=Math.min(...vals),max=Math.max(...vals);
      for(let i=0;i<=4;i++){
        if(min===max&&i!==2)continue;
        const at=start+i*(end-start)/4,val=min+i*(max-min)/4;
        if(key==='y')add('line',{x1:85,x2:552,y1:at,y2:at,stroke:'currentColor',opacity:.15});
        add('text',{x:key==='x'?at:78,y:key==='x'?281:at+4,'text-anchor':key==='x'?'middle':'end',fill:'currentColor','font-size':13},format(logged?10**val:val));
      }
      return n=>max===min?(start+end)/2:start+(end-start)*(f(n)-min)/(max-min);
    }
    const x=axis('x',85,552,log.checked&&cost,v=>cost?'$'+fmt(v):new Date(v).toISOString().slice(0,7));
    const y=axis('y',260,18,log.checked&&!cost,fmt);
    const unit=data.kind==='video'?'USD per second':'USD per million tokens';
    add('text',{x:315,y:306,'text-anchor':'middle',fill:'currentColor','font-size':13},cost?unit:'Release date');
    if(samples.length){
      const line=field=>samples.map(q=>x(q.time)+','+y(q[field]));
      if(params)add('polygon',{'data-spread':'',points:line('low').concat(line('high').reverse()).join(' '),fill:'var(--link)',opacity:.14});
      add('polyline',{'data-trend':key,points:line('value').join(' '),fill:'none',stroke:'currentColor','stroke-dasharray':'5 4','stroke-width':1.5});
    }
    for(const q of rows){
      if(q.interval.length)add('line',{'data-interval':'',x1:x(q.x),x2:x(q.x),y1:y(Math.min(q.y,...q.interval)),y2:y(Math.max(q.y,...q.interval)),stroke:'currentColor',opacity:.55,'stroke-width':1.5});
    }
    const picker=document.createElement('select');picker.setAttribute('aria-label','Model');
    let active;
    function show(i){
      const {p,y,yr}=rows[i],range=p[key]?.minutes?p[key]:p;
      const bounds=Number.isFinite(range.low)&&Number.isFinite(range.high)?fmt(range.low)+'–'+fmt(range.high):'';
      info.textContent=[p.name,p.organization,cost?yr:p.date,fmt(y),bounds,cost?fmt(p.price)+' '+unit:p.basis,rows[i].frontier?'Frontier':''].filter(Boolean).join(' · ');
      if(p.pinId&&p.pinId!==pin&&Number.isInteger(p.pinId)){
        const a=document.createElement('a');a.href=pagePath('/pin/'+p.pinId);a.textContent='View pin';info.append(' · ',a);
      }
      active?.setAttribute('stroke','none');active=rows[i].circle;active.setAttribute('stroke','currentColor');
      picker.value=String(i);
    }
    rows.forEach(({p,x:u,y:v,own},i)=>{
      const color=own?'#e3565e':rows[i].frontier?'#17a287':'var(--link)';
      const circle=add('circle',{cx:x(u),cy:y(v),r:own?7:4,fill:color,'stroke-width':2});
      rows[i].circle=circle;
      circle.onpointerenter=circle.onclick=()=>show(i);
      picker.add(new Option(p.name+(own?' ★':''),i));
    });
    picker.onchange=()=>show(Number(picker.value));
    plot.append(svg);
    if(samples.length){
      const legend=document.createElement('small');
      legend.textContent=params?'Dashed line: exponential fit · Shading: ±1 residual standard deviation in log space':'Dashed line: exponential fit to record task horizons';
      plot.append(legend);
    }
    plot.append(picker);
    show(Math.max(0,rows.findIndex(q=>q.own)));
  }
  load.onclick=async()=>{
    const api=modes[metric.value][2];
    load.disabled=true;
    try{
      const res=await fetch('/api/pins/'+pin+'/'+api,{mode:'same-origin'});
      if(!res.ok||res.status===204)throw Error();
      const data=await res.json();
      if(!Array.isArray(data.points))throw Error();
      cache.set(api,data);
      if(api===modes[metric.value][2])draw(true);
    }catch{if(api===modes[metric.value][2])info.textContent='Data unavailable.';}
    finally{load.disabled=false;}
  };
  metric.onchange=()=>draw(true);
  log.onchange=()=>draw(true);
  year.onchange=()=>draw();
  draw(true);
})();
