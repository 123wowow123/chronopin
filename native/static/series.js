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
          chart(pending,{label:stock+' · '+fmt.format(data.price),points});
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
