// Enhance the server-rendered pin without hiding citations from direct links.
(() => {
  const page=document.querySelector('[data-pin-page]');
  if(!page)return;
  // These are already calendar days in the viewer's zone. Applying that
  // offset a second time would shift dates for visitors west of Greenwich.
  const ranges=page.querySelector('.date-ranges');
  const lang=document.documentElement.lang;
  if (ranges && lang && lang!=='en') {
    const locale=({th:'th-u-ca-gregory',pt:'pt-BR',zh:'zh-CN'})[lang] || lang;
    const options={year:'numeric',month:'short',day:'numeric',timeZone:'UTC'};
    const dates=new Intl.DateTimeFormat(locale,options);
    const day=value=>{
      const [year,month,date]=value.split(/-(?=\d{2}(?:-|$))/).map(Number);
      const d=new Date(0);
      d.setUTCFullYear(year,month-1,date);
      return d;
    };
    const format=date=>date.getUTCFullYear()<=0
      ? new Intl.DateTimeFormat(locale,{...options,era:'short'}).format(date)
      : dates.format(date);
    for (const el of ranges.querySelectorAll('time[datetime]')) {
      el.textContent=format(day(el.dateTime));
    }
    for (const dd of ranges.querySelectorAll('[data-claim-days]')) {
      const days=dd.dataset.claimDays.split(' ');
      dd.title=dd.title.split('\n').map((line,i)=>days[i]
        ? line.replace(/^.+?(?= \()/,()=>format(day(days[i]))) : line).join('\n');
    }
    for (const el of ranges.querySelectorAll('[data-day-range]')) {
      const [from,to]=el.dataset.dayRange.split(' ').map(day);
      const span=dates.formatRange(from,to).replace(/[\u2009\u202f]/g,' ');
      el.textContent=el.dataset.dayLabel.replace('{range}',span);
    }
  }
  const list=page.querySelector('.thread ol');
  if (list) {
    const relative=new Intl.RelativeTimeFormat(document.documentElement.lang || 'en',{numeric:'always'});
    const times=list.querySelectorAll('time[datetime]');
    const day=(d,utc)=>utc?Date.UTC(d.getUTCFullYear(),d.getUTCMonth(),d.getUTCDate()):
      Date.UTC(d.getFullYear(),d.getMonth(),d.getDate());
    function updateAges(){
      const today=day(new Date(),false);
      for (const el of times) {
        const date=day(new Date(el.dateTime),el.dataset.allDay==='true');
        if (!Number.isFinite(date)) continue;
        const days=Math.round((date-today)/86400000);
        const label=days===0?(window.cpLabel?.('Today')||'Today'):relative.format(days,'day');
        if(el.textContent!==label)el.textContent=label;
      }
    }
    updateAges();
    if(times.length) setInterval(updateAges,60000);
    const rows=list.querySelectorAll('[data-thread-row]');
    if(rows.length>8){
      // Measure the first eight actual rows. A wrapped title or a changed
      // author adds height, so a fixed pixel limit cuts off the next row.
      const measure=()=>{
        const height=rows[8].offsetTop-rows[0].offsetTop;
        if(height>0)list.style.maxHeight=height+'px';
      };
      measure();
      const current=list.querySelector('a[aria-current=page]');
      if(current){
        const row=current.getBoundingClientRect(),box=list.getBoundingClientRect();
        list.scrollTop+=row.top-box.top-(box.height-row.height)/2;
      }
      // Remeasure after resizing without pulling a reader back to the current pin.
      new ResizeObserver(measure).observe(list);
      document.fonts?.ready.then(measure);
    }
  }
  const more=page.querySelector('[data-reference-more]');
  if(more){
    const rest=[...page.querySelectorAll('.story-sources li[id^="ref-"]')].slice(5);
    const label=more.textContent;
    function expand(open){
      for(const row of rest)row.hidden=!open;
      more.setAttribute('aria-expanded',String(open));
      more.textContent=open?'Show fewer references':label;
    }
    function reveal(){
      const target=rest.find(row=>'#'+row.id===location.hash);
      if(target){
        expand(true);
        target.scrollIntoView({block:'start'});
      }
    }
    expand(false);
    more.hidden=false;
    more.addEventListener('click',()=>{
      const collapse=more.getAttribute('aria-expanded')==='true';
      const top=more.getBoundingClientRect().top;
      expand(!collapse);
      // Keep the toggle under the pointer when a long bibliography folds.
      if(collapse)scrollBy({top:more.getBoundingClientRect().top-top,behavior:'instant'});
    });
    window.addEventListener('hashchange',reveal);
    page.addEventListener('click',e=>{
      const id=e.target.closest('a[href^="#ref-"]')?.hash;
      if(id && rest.some(row=>'#'+row.id===id))expand(true);
    });
    reveal();
  }
  const form=page.querySelector('form[data-correction]');
  if(!form)return;
  const section=form.closest('.pin-correction');
  const details=form.closest('details');
  const box=form.elements.feedback;
  const output=section.querySelector('[data-feedback]');
  const status=section.querySelector('[role=status]');
  const send=form.querySelector('[type=submit]');
  const url='/api/pins/'+form.dataset.correction+'/ai-feedback';
  let generation=0,timer;
  function show(items){
    output.replaceChildren();
    for(const item of items){
      const row=document.createElement('div');
      row.textContent=item.feedback;
      const note=document.createElement('small');
      note.textContent=item.status==='open'?'Checking sources':item.aiReasoning||
        (item.status==='applied'?'Applied':'Reviewed');
      row.append(note);
      output.append(row);
    }
  }
  async function load(){
    if(document.hidden)return;
    const version=++generation;
    try {
      const response=await fetch(url,{cache:'no-store',mode:'same-origin'});
      if(!response.ok)return;
      const items=await response.json();
      if(version!==generation||!Array.isArray(items))return;
      show(items);
      if(items.some(item=>item.status==='open')){
        clearTimeout(timer);
        timer=setTimeout(load,30000);
      }
    }catch{ /* Sending remains available if history cannot be loaded. */ }
  }
  form.addEventListener('reset',()=>{details.open=false;status.textContent='';});
  form.addEventListener('submit',async e=>{
    e.preventDefault();
    const feedback=box.value.trim();
    if(!feedback||send.disabled)return;
    ++generation;
    send.disabled=true;
    status.textContent='Sending…';
    try {
      const response=await fetch(url,{method:'POST',mode:'same-origin',
        headers:{'Content-Type':'application/json'},body:JSON.stringify({feedback})});
      if(!response.ok){
        status.textContent=response.status===429?'Daily limit reached. Please try again tomorrow.':'Could not send the suggestion. Please try again.';
        return;
      }
      form.reset();
      status.textContent='Suggestion sent.';
      load();
    }catch{
      status.textContent='Could not send the suggestion. Please try again.';
    }finally{send.disabled=false;}
  });
  details.hidden=false;
  if(location.hash==='#suggest')details.open=true;
  document.addEventListener('visibilitychange',()=>{clearTimeout(timer);if(!document.hidden)load();});
  load();
})();
