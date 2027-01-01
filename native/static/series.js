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
    const pts=s.points.filter(p=>Number.isFinite(p.value)&&Number.isFinite(Date.parse(p.day)))
      .sort((a,b)=>Date.parse(a.day)-Date.parse(b.day));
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
    seek.setAttribute('aria-label',title);seek.disabled=pts.length<2;
    function show(index){
      const p=pts[index];
      seek.value=index;live.textContent=display(p);seek.setAttribute('aria-valuetext',live.textContent);
      dot.setAttribute('cx',x(p));dot.setAttribute('cy',y(p));
    }
    show(current?pts.indexOf(current):pts.length-1);
    seek.oninput=()=>show(seek.valueAsNumber);
    svg.onpointerdown=svg.onpointermove=e=>{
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
          const a=add(plot,'a',s.source||t('Source'));a.href=url.href;a.target='_blank';a.rel='noopener noreferrer nofollow';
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
  const stocks=document.querySelector('[data-stock-alerts]');
  stocks?.addEventListener('click',event=>{
    const target=event.target.closest('.stock-group button');
    if(!target)return;
    const opening=target.getAttribute('aria-expanded')==='false';
    for(const button of stocks.querySelectorAll('.stock-group button')){
      const active=opening && button===target;
      button.setAttribute('aria-expanded',String(active));
      document.getElementById(button.getAttribute('aria-controls')).hidden=!active;
    }
  });
  for(const row of document.querySelectorAll('[data-price]')){
    bind(row.querySelector('[data-prices]'),'/api/stocks/'+encodeURIComponent(row.dataset.price),row.dataset.price);
  }
})();

(()=>{
  // The cost comparison has its own year tabs. The pin stays in view when
  // comparing it with an earlier or later generation of models.
  function modelCost(section, data, pin) {
    const points=data.points.filter(p=>Number.isFinite(p.elo)&&Number.isFinite(p.price)&&p.price>0);
    if(!points.length)return;
    const pinned=points.find(p=>p.key!=null&&p.key===data.pinned);
    const also=points.filter(p=>p!==pinned&&data.also?.includes(p.key));
    const years=data.years?.length?data.years:[...new Set(points.map(p=>p.year))].sort((a,b)=>b-a);
    const video=data.kind==='video', missing=!!(data.unscored||data.performanceUnpublished);
    const price=n=>'$'+(n>=10?Math.round(n):n>=1?Number(n.toFixed(2)):n.toFixed(2));
    const unit=video?'/s':'/M';
    let year=years[0], selected=null, hover=null;
    section.className='model-cost';
    section.innerHTML=`<h2>Cost vs. quality <span></span></h2>
      <div class="cost-surface">
        <div class="cost-tools">
          <div role="tablist" aria-label="Release year"></div>
          <button type="button" aria-label="Names" title="Names" aria-pressed="false"></button>
          <button type="button" aria-expanded="false" aria-label="Expand chart" title="Expand chart">
            <svg viewBox="0 0 16 16" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.5" aria-hidden="true"><path d="M2 6V2h4m4 0h4v4m0 4v4h-4m-4 0H2v-4"/></svg>
          </button>
        </div>
        <p role="status" hidden>Performance has not been published for this model yet.</p>
        <svg class="cost-field" viewBox="0 0 640 380" role="img"></svg>
        <output></output>
        <p>Higher is better, further left is cheaper. Grey line shows the best score each price buys.
          <a href="https://arena.ai/leaderboard${video?'/text-to-video':''}" target="_blank" rel="noopener noreferrer">LMArena scores</a> ·
          ${video?'Published API prices':'<a href="https://openrouter.ai/models" target="_blank" rel="noopener noreferrer">OpenRouter prices</a>'}
        </p>
      </div>`;
    const q=s=>section.querySelector(s);
    const tabs=q('[role=tablist]'), names=q('[aria-pressed]'), expand=q('[aria-expanded]');
    const svg=q('.cost-field'), caption=q('output');
    if(data.publishedOn)q('h2 span').textContent='Arena scores of '+data.publishedOn;
    q('[role=status]').hidden=!missing;
    const dialog=document.createElement('dialog');
    dialog.className='comparison-dialog cost-dialog';
    dialog.setAttribute('aria-label','Cost vs. quality');
    const home=document.createComment('cost comparison');
    section.before(home);
    document.body.append(dialog);
    function expanded(open) {
      expand.setAttribute('aria-expanded',String(open));
      const label=open?'Close expanded chart':'Expand chart';
      expand.setAttribute('aria-label',label);
      expand.title=label;
      expand.querySelector('path').setAttribute('d',open?'M3 3l10 10M13 3L3 13':'M2 6V2h4m4 0h4v4m0 4v4h-4m-4 0H2v-4');
      if(open){
        dialog.append(section);
        dialog.showModal();
      }else{
        dialog.close();
        home.after(section);
      }
      expand.focus({preventScroll:true});
    }
    expand.onclick=()=>expanded(!dialog.open);
    dialog.oncancel=e=>{e.preventDefault();expanded(false)};
    dialog.onclick=e=>{if(e.target===dialog)expanded(false)};
    for(const y of years){
      const button=document.createElement('button');
      button.type='button';
      button.setAttribute('role','tab');
      button.textContent=y;
      if(y===(pinned||data.unpriced)?.year)button.className='cost-release';
      button.onclick=()=>{year=y;selected=hover=null;draw()};
      tabs.append(button);
    }
    tabs.onkeydown=e=>{
      const i=years.indexOf(year),n=years.length;
      const target={ArrowLeft:(i+n-1)%n,ArrowRight:(i+1)%n,Home:0,End:n-1}[e.key];
      if(target==null)return;
      e.preventDefault();
      tabs.children[target].focus();
      tabs.children[target].click();
    };
    names.onclick=()=>{
      names.setAttribute('aria-pressed',String(names.getAttribute('aria-pressed')!=='true'));
      draw();
    };
    function shape(tag,attrs,text,parent=svg){
      const node=document.createElementNS(svg.namespaceURI,tag);
      for(const [k,v] of Object.entries(attrs))node.setAttribute(k,v);
      if(text!=null)node.textContent=text;
      parent.append(node);
      return node;
    }
    function draw(){
      Array.from(tabs.children).forEach((b,i)=>{
        b.tabIndex=years[i]===year?0:-1;
        b.setAttribute('aria-selected',String(years[i]===year));
      });
      const field=points.filter(p=>p.year===year&&p!==pinned&&!also.includes(p));
      names.hidden=!field.some(p=>p.thread);
      const shown=[...field,...also];
      if(pinned)shown.push(pinned);
      const prices=shown.map(p=>p.price), scores=shown.map(p=>p.elo);
      if(data.unscored?.price>0)prices.push(data.unscored.price);
      if(Number.isFinite(data.unpriced?.elo))scores.push(data.unpriced.elo);
      if(!prices.length)prices.push(...points.map(p=>p.price));
      if(!scores.length)scores.push(...points.map(p=>p.elo));
      const left=Math.log10(Math.min(...prices))-.15, right=Math.log10(Math.max(...prices))+.15;
      const low=Math.min(...scores),high=Math.max(...scores),pad=Math.max(8,(high-low)/12);
      const step=high-low+2*pad>240?50:20;
      const floor=Math.floor((low-pad)/step)*step,ceil=Math.ceil((high+pad)/step)*step;
      const x=v=>48+(Math.log10(v)-left)*576/(right-left), y=v=>336-(v-floor)*320/(ceil-floor);
      const cx=p=>x(p.price), cy=p=>y(p.elo);
      const frontier=shown.filter(p=>p.frontier&&p.year===year).sort((a,b)=>a.price-b.price);
      const top=new Set(frontier.slice().sort((a,b)=>b.elo-a.elo).slice(0,2));
      svg.replaceChildren();
      svg.setAttribute('aria-label',year+' · '+shown.length+' models · Arena Elo vs. '+(video?'price per second':'price per million tokens'));
      const text=(x,y,t,anchor='middle')=>shape('text',{x,y,'text-anchor':anchor},t);
      for(let i=0;i<32&&floor+i*step<=ceil;i++){
        const score=floor+i*step,at=y(score);
        shape('line',{x1:48,x2:624,y1:at,y2:at,stroke:'var(--line)'});
        text(40,at+4,score,'end');
      }
      for(let e=Math.floor(left);e<=Math.ceil(right);e++){
        for(const m of [1,2,5]){
          const n=m*10**e, at=x(n);
          if(at<48||at>624)continue;
          shape('line',{x1:at,x2:at,y1:16,y2:336,stroke:'var(--line)','stroke-dasharray':'2 4'});
          text(at,352,price(n));
        }
      }
      text(336,374,video?'$ per second of video (720p standard tier, log scale)':'$ per million tokens (5:1 input:output, log scale)');
      text(0,0,video?'Arena Elo (text-to-video)':'Arena Elo (text)').setAttribute('transform','translate(12 176) rotate(-90)');
      if(frontier.length)shape('path',{d:frontier.map((p,i)=>i?'H'+cx(p)+'V'+cy(p):'M'+cx(p)+' '+cy(p)).join(' '),
        'data-frontier':'',stroke:'var(--subtle)','stroke-width':1.5,fill:'none','stroke-linejoin':'round'});
      if(data.unpriced){
        const p=data.unpriced,at=y(p.elo);
        shape('line',{x1:48,x2:624,y1:at,y2:at,stroke:'var(--link)','stroke-width':2,'stroke-dasharray':'6 4'});
        text(54,at-8,p.name+' · '+p.elo+' Elo','start');
      }
      const isThread=p=>p.thread&&!missing;
      const color=p=>p===pinned||also.includes(p)?'var(--link)':isThread(p)?'#ef4444':p.frontier?'var(--muted)':'var(--subtle)';
      const labels=new Map();
      for(const p of shown){
        const main=p===pinned,own=main||also.includes(p);
        const pos={cx:cx(p),cy:cy(p)};
        if(own)shape('circle',{...pos,r:main?15:13,fill:'var(--link)','fill-opacity':.2,stroke:'var(--link)','stroke-width':1.5});
        const dot=shape('circle',{...pos,r:own?(main?7:6):isThread(p)?5.5:p.frontier?4.5:3.5,
          fill:color(p),opacity:own?(main?1:.55):isThread(p)||p.frontier?1:.6,stroke:'var(--panel)','stroke-width':own?2:1,
          'data-point':'',tabindex:'0',role:'button','aria-label':p.name+' · '+p.elo+' Elo · '+price(p.price)+unit});
        if(main)dot.setAttribute('data-pinned','');
        dot.onfocus=()=>inspect(p);
        dot.onblur=()=>inspect(null);
        dot.onkeydown=e=>{if(e.key==='Enter'||e.key===' '){e.preventDefault();selected=p;inspect(null)}};
        if(!own&&!top.has(p)&&!(isThread(p)&&names.getAttribute('aria-pressed')==='true'))continue;
        const at=cx(p),edge=at>422?'end':at<163?'start':'middle';
        const label=text(at,Math.max(13,cy(p)+(own?(main?-22:26):4)),p.name,edge);
        label.setAttribute('class',own?'cost-own':isThread(p)?'cost-thread':'cost-best');
        if(main)label.setAttribute('data-model-label','');
        labels.set(p,label);
      }
      // Put the pinned name first, then fit the other labels on free rows
      // above or below their points. Close prices often share the same x.
      const occupied=[];
      for(const [p,label] of [...labels].reverse()){
        const bounds=label.getBBox();
        const width=Math.min(562,bounds.width);
        const at=Math.max(48,Math.min(bounds.x,624-width));
        const base=Number(label.getAttribute('y'));
        const offset=[0,-18,-36,-54,18,36,54].find(d=>{
          const y=base+d;
          return y>=14 && y<=333 && !occupied.some(r=>r.left<at+width+5 && r.right>at-5 && Math.abs(r.y-y)<17);
        });
        if(offset===undefined){label.remove();continue}
        label.setAttribute('text-anchor','start');
        label.setAttribute('x',at);
        label.setAttribute('y',base+offset);
        occupied.push({left:at,right:at+width,y:base+offset});
      }
      const marks=shape('g',{'pointer-events':'none'});
      function inspect(p){
        hover=p;
        marks.replaceChildren();
        labels.forEach((node,q)=>node.style.visibility=q===hover||q===selected?'hidden':'');
        for(const q of new Set([selected,hover])){
          if(!q)continue;
          const at=cx(q);
          shape('circle',{cx:at,cy:cy(q),r:q===pinned?19:9,fill:'var(--ink)','fill-opacity':.1,stroke:'var(--ink)','stroke-width':2},null,marks);
          shape('text',{x:at,y:Math.max(13,cy(q)-(q===pinned?26:14)),'text-anchor':at>422?'end':at<163?'start':'middle',class:'cost-own'},q.name,marks);
        }
        const q=hover||selected||pinned;
        caption.replaceChildren();
        if(q){
          const name=document.createElement(q.pinId&&q.pinId!==pin?'a':'span');
          if(name.tagName==='A'){
            const path='/pin/'+Number(q.pinId);
            name.href=typeof pagePath==='function'?pagePath(path):path;
          }
          name.textContent=q.name;
          name.style.setProperty('--dot',color(q));
          caption.append(name,' '+q.elo+' Elo · '+price(q.price)+unit+' · '+q.year);
        }else if(data.unpriced)caption.textContent=data.unpriced.name+' · '+data.unpriced.elo+' Elo · '+data.unpriced.year+' · No current public price is available.';
        else if(data.unscored)caption.textContent=data.unscored.name+' · '+price(data.unscored.price)+unit+' · Not rated yet';
        else if(!missing)caption.textContent='No current public price is available.';
      }
      function pick(e){
        const pos=new DOMPoint(e.clientX,e.clientY).matrixTransform(svg.getScreenCTM().inverse());
        let nearest=null,dist=22;
        for(const p of shown){
          const d=Math.hypot(cx(p)-pos.x,cy(p)-pos.y);
          if(d<dist){nearest=p;dist=d}
        }
        return nearest;
      }
      svg.onpointerdown=svg.onpointermove=e=>{const p=pick(e);if(p!==hover)inspect(p)};
      svg.onpointerleave=e=>{if(e.pointerType!=='touch')inspect(null)};
      svg.onclick=e=>{selected=pick(e);inspect(null)};
      inspect(null);
    }
    draw();
  }

  const root=document.querySelector('[data-model-pin]');
  if(!root)return;
  const pin=Number(root.dataset.modelPin),saved=JSON.parse(root.dataset.models);
  // Reserve the original order independently of network response order.
  function mount(api, render){
    const section=document.createElement('section');
    section.dataset.chart=api;
    section.hidden=true;
    root.append(section);
    async function request(){
      try{
        const res=await fetch('/api/pins/'+pin+'/'+api,{mode:'same-origin'});
        if(res.status===204||res.status===404){section.remove();return}
        if(!res.ok)throw Error();
        const data=await res.json();
        if(!data?.points?.length){section.remove();return}
        section.replaceChildren();
        render(section,data);
        section.hidden=!section.hasChildNodes();
      }catch{
        const retry=document.createElement('button');
        retry.type='button';
        retry.textContent='Retry '+titles[api];
        retry.onclick=()=>{retry.disabled=true;request()};
        section.replaceChildren(retry);
        section.hidden=false;
      }
    }
    request();
  }
  const titles={'model-chart':'Cost vs. quality','eci-chart':'Capabilities over time','param-chart':'Model size over time','time-horizon':'Task length','training':'Model training'};
  mount('model-chart',(box,data)=>modelCost(box,data,pin));
  mount('eci-chart',(box,data)=>comparison(box,data,[['eci','Epoch Capabilities Index (ECI)']]));
  mount('param-chart',(box,data)=>comparison(box,data,[['params','Parameters (billions)']]));
  mount('time-horizon',(box,data)=>comparison(box,data,[['p80','METR 80% (minutes)'],['p50','METR 50% (minutes)']]));
  const stored=[['params','Parameters (billions)'],['compute','Training compute (FLOP)'],['days','Training days']].filter(([key])=>saved.some(p=>Number.isFinite(p[key])));
  if(stored.length){
    const section=document.createElement('section');
    section.dataset.chart='training';
    root.append(section);
    comparison(section,{points:saved},stored);
  }

  function comparison(box,data,modes){
    const api=box.dataset.chart;
    const horizon=api==='time-horizon',params=api==='param-chart',eci=api==='eci-chart';
    box.className='model-plot';
    box.innerHTML=`<h2></h2><div class="cost-surface">
      <div class="editor-actions">
        <select aria-label="Metric"></select><select aria-label="Release year"></select>
        <label><input type="checkbox" checked> Log scale</label>
      </div>
      <div data-graph></div><output></output><p></p></div>`;
    const [metric,year]=box.querySelectorAll('select'),log=box.querySelector('input');
    const plot=box.querySelector('[data-graph]'),info=box.querySelector('output');
    const heading=box.querySelector('h2'),note=box.querySelector('p');
    metric.hidden=horizon||modes.length<2;
    year.hidden=api!=='training';
    if(eci||params)log.parentElement.hidden=true;
    log.checked=!eci;
    modes.forEach(([,name],i)=>metric.add(new Option(name,i)));
    const sources={
      'eci-chart':['Hollow dots mark open weights. The line tracks the best score so far. Bars show 90% confidence intervals.','Epoch AI ECI','https://epoch.ai/eci'],
      'param-chart':['Hollow dots are published counts. Filled dots are estimates.','IKP estimates','https://01.me/research/ikp/#/calibration'],
      'time-horizon':['Task duration in human minutes. Bars show 90% confidence intervals.','METR time horizons','https://metr.org/time-horizons/']
    };
    if(sources[api]){
      const [text,label,url]=sources[api],a=document.createElement('a');
      a.href=url;a.textContent=label;a.target='_blank';a.rel='noopener noreferrer';
      note.append(text,' ',a);
    }else note.remove();
    // Move the chart instead of cloning it so filters and pending loads survive.
    const expand=document.createElement('button'),dialog=document.createElement('dialog');
    dialog.className='comparison-dialog';
    dialog.setAttribute('aria-label',titles[api]);
    expand.type='button';expand.textContent='Expand chart';
    expand.setAttribute('aria-haspopup','dialog');
    expand.setAttribute('aria-label','Expand chart');
    expand.setAttribute('aria-expanded','false');
    log.parentElement.after(expand);
    const anchor=document.createComment('model chart');
    box.before(anchor);
    document.body.append(dialog);
    expand.onclick=()=>{
      if(dialog.open){collapse();return;}
      dialog.append(box);
      expand.textContent='Close chart';
      expand.setAttribute('aria-label','Close chart');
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
      expand.setAttribute('aria-label','Expand chart');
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
    const fmt=v=>Number(v.toPrecision(4)).toString();
    function toggle(label,action) {
      const button=document.createElement('button');
      button.type='button';button.textContent=label;button.onclick=action;
      expand.before(button);
      return button;
    }
    const recent=toggle('2025+',()=>{
      year.value='';
      recent.setAttribute('aria-pressed',recent.getAttribute('aria-pressed')!=='true');
      draw();
    });
    const names=toggle('Thread names',()=>{
      names.setAttribute('aria-pressed',names.getAttribute('aria-pressed')!=='true');
      draw();
    });
    const readings=['p50','p80'].map(key=>toggle(key.slice(1)+'%',()=>{
      metric.value=modes.findIndex(([k])=>k===key);
      draw();
    }));
    function draw(reset=false){
      const [key,name]=modes[metric.value];
      const previous=reset?null:plot.querySelector('select')?.selectedOptions[0]?.text;
      plot.replaceChildren();info.textContent='';
      const all=data.points.map(p=>{
        const v=p[key];
        const x=Date.parse(p.date);
        const y=v?.minutes??v;
        const bounds=v?.minutes?v:p;
        const interval=[bounds.low,bounds.high].filter(n=>Number.isFinite(n)&&(!log.checked||n>0));
        return {p,x,y,interval,frontier:p.frontier,yr:p.date?.slice(0,4),own:p.pinId===pin||p.key!=null&&(p.key===data.pinned||data.also?.includes(p.key))};
      }).filter(q=>Number.isFinite(q.x)&&Number.isFinite(q.y)&&(!log.checked||q.y>0));
      if(horizon){
        let best=0;
        for(const q of all.sort((a,b)=>a.x-b.x)){
          q.frontier=q.y>best;
          best=Math.max(best,q.y);
        }
      }
      const cut=api==='eci-chart'||params||horizon;
      const canNarrow=cut && all.some(q=>q.yr<'2025') &&
        all.some(q=>q.yr>='2025'&&(!data.pinned||q.p.key===data.pinned));
      recent.hidden=!canNarrow;
      readings.forEach((button,i)=>{
        button.hidden=!horizon;
        button.setAttribute('aria-pressed',key===(i?'p80':'p50'));
      });
      if(reset){
        names.setAttribute('aria-pressed','false');
        recent.setAttribute('aria-pressed',canNarrow);
        year.replaceChildren(new Option('All years',''));
        for(const y of Array.from(new Set(all.map(q=>String(q.yr)).filter(y=>/^\d{4}$/.test(y)))).sort().reverse())year.add(new Option(y,y));
      }
      const narrow=canNarrow && recent.getAttribute('aria-pressed')==='true';
      const rows=all.filter(q=>year.value ? (String(q.yr)===year.value) : (!narrow || q.yr>='2025')).sort((a,b)=>Number(!!a.own)-Number(!!b.own)||a.x-b.x);
      heading.textContent=horizon?'Task length AI completes '+key.slice(1)+'% of the time':
        narrow?titles[api].replace('over time','since 2025'):titles[api];
      names.hidden=!rows.some(q=>q.p.thread&&!q.own);
      if(!rows.length){info.textContent='No comparable data.';return;}
      const svg=document.createElementNS('http://www.w3.org/2000/svg','svg');
      svg.setAttribute('viewBox','0 0 600 312');svg.setAttribute('aria-label',name);
      function add(tag,attrs,text){
        const node=document.createElementNS(svg.namespaceURI,tag);
        for(const [k,v] of Object.entries(attrs))node.setAttribute(k,v);
        if(text!=null)node.textContent=text;
        svg.append(node);return node;
      }
      const trend=horizon||params?fit(horizon?all:rows,horizon):null;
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
      const x=axis('x',85,552,false,v=>new Date(v).toISOString().slice(0,7));
      const y=axis('y',260,18,log.checked,fmt);
      add('text',{x:315,y:306,'text-anchor':'middle',fill:'currentColor','font-size':13},'Release date');
      if(samples.length){
        const line=field=>samples.map(q=>x(q.time)+','+y(q[field]));
        if(params)add('polygon',{'data-spread':'',points:line('low').concat(line('high').reverse()).join(' '),fill:'var(--link)',opacity:.14});
        add('polyline',{'data-trend':key,points:line('value').join(' '),fill:'none',stroke:'currentColor','stroke-dasharray':'5 4','stroke-width':1.5});
      }
      for(const q of rows){
        if(q.interval.length)add('line',{'data-interval':'',x1:x(q.x),x2:x(q.x),y1:y(Math.min(q.y,...q.interval)),y2:y(Math.max(q.y,...q.interval)),stroke:'currentColor',opacity:.55,'stroke-width':1.5});
      }
      if(eci){
        let best=-Infinity;
        const steps=[];
        for(const q of [...all].sort((a,b)=>a.x-b.x)){
          if(q.y<=best)continue;
          if(q.x>=lo&&best>=Math.min(...rows.map(r=>r.y))){
            if(!steps.length)steps.push(x(lo)+','+y(best));
            steps.push(x(q.x)+','+y(best));
          }
          best=q.y;
          if(q.x>=lo)steps.push(x(q.x)+','+y(best));
        }
        steps.push(x(hi)+','+y(best));
        add('polyline',{'data-frontier':'',points:steps.join(' '),stroke:'var(--subtle)',opacity:.7,fill:'none','stroke-width':2});
      }
      const picker=document.createElement('select');picker.setAttribute('aria-label','Model');
      let active;
      function show(i){
        const {p,y}=rows[i],range=p[key]?.minutes?p[key]:p;
        const bounds=Number.isFinite(range.low)&&Number.isFinite(range.high)?fmt(range.low)+'–'+fmt(range.high):'';
        info.textContent=[p.name,p.organization,p.date,fmt(y)+(params?'B':horizon?' min':''),bounds,p.basis].concat(rows[i].frontier?'Frontier':'').filter(Boolean).join(' · ');
        if(p.pinId&&p.pinId!==pin&&Number.isInteger(p.pinId)){
          const a=document.createElement('a');a.href=pagePath('/pin/'+p.pinId);a.textContent='View pin';info.append(' · ',a);
        }
        active?.remove();
        active=add('circle',{cx:rows[i].circle.getAttribute('cx'),cy:rows[i].circle.getAttribute('cy'),r:10,stroke:'currentColor',fill:'none','pointer-events':'none','aria-hidden':'true'});
        picker.value=String(i);
      }
      rows.forEach(({p,x:u,y:v,own},i)=>{
        const color=own?'var(--link)':p.thread?'#e3565e':rows[i].frontier?'#17a287':'var(--subtle)';
        const circle=add('circle',{cx:x(u),cy:y(v),r:own?7:p.thread?5:4,fill:p.open?'var(--panel)':color,stroke:color,'stroke-width':2,'data-point':'',role:'img','aria-label':p.name+' · '+fmt(v)});
        rows[i].circle=circle;
        circle.onpointerenter=circle.onclick=()=>show(i);
        if(p.thread&&!own&&names.getAttribute('aria-pressed')==='true'){
          const end=x(u)>320;
          add('text',{x:x(u)+(end?-8:8),y:y(v)+4,'text-anchor':end?'end':'start',fill:'currentColor','font-size':11,'pointer-events':'none','data-thread-label':''},p.name);
        }
        picker.add(new Option(p.name+(own?' ★':''),i));
      });
      const primary=rows.find(q=>q.p.key!=null&&q.p.key===data.pinned)||rows.find(q=>q.own);
      picker.onchange=()=>show(Number(picker.value));
      plot.append(svg);
      if(samples.length){
        const legend=document.createElement('small');
        legend.textContent=params?'Dashed line: exponential fit · Shading: ±1 residual standard deviation in log space':'Dashed line: exponential fit to record task horizons';
        plot.append(legend);
      }
      plot.append(picker);
      const prior=Array.from(picker.options).findIndex(o=>o.text===previous);
      show(prior>=0?prior:Math.max(0,rows.indexOf(primary)));
    }
    metric.onchange=()=>draw(true);
    log.onchange=()=>draw();
    year.onchange=()=>{recent.setAttribute('aria-pressed','false');draw();};
    draw(true);
  }
})();

// The pin is cacheable. Resolve current earnings separately, as for prices.
;(() => {
  const panel = document.querySelector('[data-earnings]');
  if (!panel) return;
  const t = window.cpLabel || (key => key);
  const lang = document.documentElement.lang || 'en';
  const finite = Number.isFinite;
  function add(parent, tag, text) {
    const node = document.createElement(tag);
    if (text) node.textContent = text;
    parent.append(node);
    return node;
  }
  function mark(parent, tag, attrs, text) {
    const node = document.createElementNS('http://www.w3.org/2000/svg',tag);
    for (const [key,value] of Object.entries(attrs)) node.setAttribute(key,value);
    if (text) node.textContent = text;
    parent.append(node);
    return node;
  }
  function search(parent, label, field, value) {
    const a = add(parent,'a',t(label));
    const term = /\s/.test(value) ? '"'+value+'"' : value;
    const href = '/search?q='+encodeURIComponent(field+':'+term);
    a.href = typeof pagePath === 'function' ? pagePath(href) : href;
    a.title = t('View pins')+' · '+value;
  }
  const color = key => 'var(--color-'+key+')';
  const digits = {minimumFractionDigits:2,maximumFractionDigits:2};
  const number = new Intl.NumberFormat(lang,digits);
  const signed = new Intl.NumberFormat(lang,{...digits,signDisplay:'exceptZero'});
  const percent = new Intl.NumberFormat(lang,{...digits,style:'percent'});
  const margin = p => finite(p.earnings) && p.revenue > 0 ? p.earnings/p.revenue : null;
  function axis(svg,values,format,right = false) {
    const low = Math.min(0,...values), high = Math.max(0,...values);
    const raw = (high-low || 1)/3, mag = 10**Math.floor(Math.log10(raw));
    const step = ([1,2,2.5,5,10].find(n => n*mag >= raw) || 10)*mag;
    const floor = Math.floor(low/step), top = Math.max(floor+1,Math.ceil(high/step));
    const y = value => 14+152*(top-value/step)/(top-floor);
    for (let i = floor; i <= top; i++) {
      const at = y(i*step);
      if (!right) mark(svg,'line',{x1:66,x2:396,y1:at,y2:at,stroke:color('line'),'stroke-dasharray':i ? '3 4' : 'none'});
      mark(svg,'text',{x:right ? 404 : 58,y:at+4,'text-anchor':right ? 'start' : 'end',fill:color('muted')},format(i*step));
    }
    return y;
  }
  function plot(host, rows, eps, money) {
    host.replaceChildren();
    const live = add(host,'output');
    const svg = mark(host,'svg',{viewBox:'0 0 440 220','text-anchor':'middle','font-size':11,fill:'currentColor',role:'group'});
    const values = rows.flatMap(p => eps ? [p.actual,p.estimate] : [p.revenue,p.earnings]).filter(finite);
    const y = axis(svg,values,eps ? number.format : money.format);
    const slot = 330/rows.length, x = i => 66+(i+.5)*slot;
    if (!eps && rows.some(p => finite(margin(p)))) {
      const ym = axis(svg,rows.map(margin).filter(finite),new Intl.NumberFormat(lang,{style:'percent',maximumFractionDigits:1}).format,true);
      const points = rows.flatMap((p,i) => finite(margin(p)) ? [x(i)+','+ym(margin(p))] : []);
      mark(svg,'polyline',{points:points.join(' '),stroke:color('success'),'stroke-width':2,fill:'none'});
      rows.forEach((p,i) => {
        if (finite(margin(p))) mark(svg,'circle',{cx:x(i),cy:ym(margin(p)),r:4,fill:color('success')});
      });
    }
    const initial = eps ? Math.max(0,rows.findLastIndex(p => finite(p.actual))) : rows.length-1;
    const guide = mark(svg,'line',{y1:14,y2:166,stroke:color('subtle'),'stroke-dasharray':'3 3'});
    const groups = rows.map((p,i) => {
      const g = mark(svg,'g',{tabindex:0,role:'img'});
      const label = String(p.label || p.end);
      const summary = [label];
      mark(g,'rect',{x:x(i)-slot/2,y:0,width:slot,height:220,fill:'transparent'});
      mark(g,'text',{x:x(i),y:184},label);
      if (eps) {
        const diff = finite(p.actual) && finite(p.estimate) ? Math.round((p.actual-p.estimate)*100)/100 : null;
        const fill = color(diff < 0 ? 'danger' : 'success');
        summary.push(t('Estimate')+' '+(finite(p.estimate) ? number.format(p.estimate) : '—'));
        if (finite(p.estimate)) mark(g,'circle',{cx:x(i),cy:y(p.estimate),r:9,fill:'none',stroke:color('subtle'),'stroke-width':2});
        if (finite(p.actual)) {
          summary.push(t('Actual')+' '+signed.format(p.actual));
          mark(g,'circle',{cx:x(i),cy:y(p.actual),r:8,fill});
        } else {
          summary.push(t('Upcoming'));
          mark(g,'text',{x:x(i),y:202},t('Upcoming'));
        }
        if (finite(diff)) {
          const verdict = t(diff > 0 ? 'Beat' : diff < 0 ? 'Miss' : 'Met');
          mark(g,'text',{x:x(i),y:198,fill,'font-weight':600},verdict);
          mark(g,'text',{x:x(i),y:211,fill},signed.format(diff));
          summary.push(verdict+' '+signed.format(diff));
        }
      } else {
        const width = Math.min(slot*.3,30);
        for (const [value,label,offset,tone] of [[p.revenue,'Revenue',-width-1,'link'],[p.earnings,'Earnings',1,'warning']]) {
          if (!finite(value)) continue;
          mark(g,'rect',{x:x(i)+offset,y:Math.min(y(0),y(value)),width,height:Math.abs(y(value)-y(0)),rx:2,fill:color(tone),opacity:.84});
          summary.push(t(label)+' '+money.format(value));
        }
        if (finite(margin(p))) {
          summary.push(t('Profit Margin')+' '+percent.format(margin(p)));
          mark(g,'text',{x:x(i),y:202,fill:color('success')},percent.format(margin(p)));
        }
      }
      g.setAttribute('aria-label',summary.join(' · '));
      g.onpointerenter = g.onfocus = g.onclick = () => show(i);
      g.onkeydown = e => {
        const j = {Home:0,End:rows.length-1,ArrowRight:i+1,ArrowLeft:i-1}[e.key];
        if (!Number.isInteger(j)) return;
        e.preventDefault();
        groups[Math.max(0,Math.min(rows.length-1,j))].focus();
      };
      return g;
    });
    function show(i) {
      live.textContent = groups[i].getAttribute('aria-label');
      guide.setAttribute('x1',x(i));
      guide.setAttribute('x2',x(i));
    }
    const reset = () => {
      const focus = groups.indexOf(document.activeElement);
      show(focus < 0 ? initial : focus);
    };
    svg.onpointerleave = e => { if (e.pointerType === 'mouse') reset(); };
    svg.onfocusout = () => show(initial);
    show(initial);
  }
  function display(data) {
    if (!data?.symbol && !data?.company) return;
    const valid = rows => Array.isArray(rows) ? rows.filter(p => p && (p.label || p.end)) : [];
    const eps = valid(data.eps);
    const reported = eps.filter(q => finite(q.actual)).slice(-4);
    const upcoming = eps.find(q => !finite(q.actual) && finite(q.estimate) && q.end > (reported.at(-1)?.end || ''));
    if (upcoming) reported.push(upcoming);
    const quarterly = valid(data.quarterly).filter(p => finite(p.revenue));
    const annual = valid(data.annual).filter(p => finite(p.revenue));
    if (!reported.length && !quarterly.length && !annual.length) return;
    const currency = /^[A-Z]{3}$/.test(data.currency) ? {style:'currency',currency:data.currency} : {};
    const money = new Intl.NumberFormat(lang,{notation:'compact',maximumFractionDigits:1,...currency});
    const top = add(panel,'header'), heading = add(top,'h2');
    heading.id = 'earnings-heading';
    search(heading,'Earnings Trends','tag','Earnings');
    if (data.symbol) {
      const a = add(top,'a',data.symbol+' · Yahoo Finance ↗');
      a.href = 'https://finance.yahoo.com/quote/'+encodeURIComponent(data.symbol.replace('.','-'))+'/financials/';
      a.target = '_blank'; a.rel = 'noopener nofollow';
    }
    function card(title,rows,eps) {
      const box = add(panel,'div'), head = add(box,'header');
      search(add(head,'h3'),title,data.symbol ? 'ticker' : 'company',data.symbol || data.company);
      const host = add(box,'div');
      if (!eps && quarterly.length && annual.length) {
        const group = add(head,'div');
        group.setAttribute('role','group');
        group.setAttribute('aria-label',t(title));
        for (const [name,items] of [['Annual',annual],['Quarterly',quarterly]]) {
          const button = add(group,'button',t(name));
          button.type = 'button';
          button.setAttribute('aria-pressed',items === rows);
          button.onclick = () => {
            for (const b of group.children) b.setAttribute('aria-pressed',b === button);
            plot(host,items,false,money);
          };
        }
      }
      plot(host,rows,eps,money);
    }
    if (reported.length) card('Earnings Per Share',reported,true);
    if (quarterly.length || annual.length) card('Revenue vs. Earnings',quarterly.length ? quarterly : annual,false);
    add(panel,'small',data.source ? [data.source === 'wikidata' ? 'Wikidata' : 'Company reports',data.currency].filter(Boolean).join(' · ') : 'Nasdaq · '+t('Fiscal period end'));
    panel.hidden = false;
  }
  fetch('/api/pins/'+panel.dataset.earnings+'/earnings-trends',{mode:'same-origin'})
    .then(res => res.ok && res.json()).then(data => display(data?.trends)).catch(() => {});
})();
