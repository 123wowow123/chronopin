// Enhance the server-rendered pin without hiding citations from direct links.
(() => {
  const page=document.querySelector('[data-pin-page]');
  if(!page)return;
  // Use the natural column heights, not the stretched grid tracks. Wait for
  // the deferred chart scripts to bind the original cards before moving any.
  function balancePin() {
    const grid=page.querySelector('[data-pin-grid]');
    const main=grid?.querySelector('[data-pin-main-end]');
    const rail=grid?.querySelector('[data-pin-side]');
    const strip=rail?.querySelector('[data-placement="pin-strip"]');
    const tail=rail?.querySelector('[data-placement="pin-side"]');
    if(!main || !rail || !strip || !tail)return;
    const wide=matchMedia('(min-width:1024px)');
    const desk=rail.querySelector('[data-pin-forecasts]');
    const charts=desk?.querySelector('.desk-grid');
    const fill=document.createElement('div');
    fill.className='pin-fill desk-grid';
    if(charts)fill.dataset.pinForecasts='';
    main.append(fill);
    const stripOrigin=document.createComment('pin strip');
    strip.before(stripOrigin);
    const deskOrigin=document.createComment('pin forecasts');
    desk?.before(deskOrigin);
    const discussion=rail.querySelector(':scope > .discussion');
    const bottom=el=>el.getBoundingClientRect().bottom;
    function contentGap() {
      let gap=bottom(rail)-bottom(main);
      // Exclude both placements so inserting an ad cannot flip its own column.
      for(const box of [strip,tail]) {
        if(box.offsetHeight)gap+=(box.parentElement===main?1:-1)*(box.offsetHeight+16);
      }
      // Chart placement takes priority over the trailing discussion.
      if(discussion?.parentElement===main)gap+=2*(discussion.offsetHeight+24);
      return gap;
    }
    function fitCharts() {
      if(!charts)return;
      if(!wide.matches) {
        if(desk.parentElement!==rail)deskOrigin.after(desk);
        if(fill.childElementCount)charts.prepend(...fill.children);
        return;
      }
      if([desk,fill].some(el=>el.matches(':focus-within,:has(dialog[open],details[open])')))return;
      // Transfer leading cards one at a time. Keep Show more and the industry
      // links with the last card. A small buffer absorbs text rewrapping.
      const fromRail=contentGap()>0;
      while(true) {
        const allMoved=desk.parentElement===main;
        if(fromRail && allMoved)break;
        let item;
        if(fromRail)item=charts.childElementCount>1?charts.firstElementChild:desk;
        else item=allMoved?desk:fill.lastElementChild;
        const gap=contentGap();
        if(!item || (fromRail?gap:-gap)<=item.offsetHeight+80)break;
        if(item===desk) {
          if(fromRail)fill.after(desk);
          else deskOrigin.after(desk);
        } else if(fromRail)fill.append(item);
        else charts.prepend(item);
      }
    }
    function fit() {
      fitCharts();
      const gap=wide.matches?contentGap():0;
      if(gap>0 && strip.parentElement!==main)fill.before(strip);
      if(gap<=0 && strip.parentElement!==rail)stripOrigin.after(strip);
      // Reserve one row until the strip loads. Request only what fits, since
      // sponsored impressions are counted on delivery. Never reload an iframe.
      const row=(strip.offsetHeight||160)+16;
      let remaining=gap>0?gap-row:gap+row;
      // Use a short discussion before requesting a long run of ads. Keep
      // anchored comments and active editors in place while the reader types.
      if(discussion && !desk?.hasAttribute('aria-busy') &&
         !discussion.matches(':focus-within,:has(:target,dialog[open],details[open])')) {
        // Leave room for the change in text wrapping between columns.
        const buffer=discussion.parentElement===main?80:200;
        const move=wide.matches && remaining>discussion.offsetHeight+buffer;
        if(move && discussion.parentElement===rail) {
          if(tail.parentElement===main)tail.before(discussion);
          else main.append(discussion);
        } else if(!move && discussion.parentElement===main) {
          if(tail.parentElement===rail)tail.before(discussion);
          else rail.append(discussion);
        }
      }
      if(discussion?.parentElement===main)remaining-=2*(discussion.offsetHeight+24);
      const shorter=wide.matches && remaining>0?main:rail;
      if(tail.parentElement!==shorter && !tail.querySelector('.adsbygoogle'))shorter.append(tail);
      if(!tail.childElementCount) {
        const count=wide.matches?Math.min(8,Math.round((Math.abs(remaining)-32)/150)):2;
        tail.hidden=count<1 || (wide.matches && desk?.hasAttribute('aria-busy')===true);
        tail.dataset.count=String(Math.max(1,count));
      }
    }
    fit();
    let frame;
    const balance=new ResizeObserver(()=>{
      cancelAnimationFrame(frame);
      frame=requestAnimationFrame(fit);
    });
    for(const item of [main,rail,grid.firstElementChild,strip,tail])balance.observe(item);
    desk?.addEventListener('forecasts-ready',fit,{once:true});
    wide.addEventListener('change',fit);
  }
  if(document.readyState==='complete')balancePin();
  else document.addEventListener('DOMContentLoaded',balancePin,{once:true});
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
      // Show progress without taking width from the thread or rewrapping rows.
      const thumb=document.createElement('span');
      thumb.className='thread-scroll';
      thumb.setAttribute('aria-hidden','true');
      list.after(thumb);
      let fade;
      list.addEventListener('scroll',()=>{
        const {scrollTop,scrollHeight,clientHeight}=list;
        if(scrollHeight<=clientHeight)return;
        const size=Math.max(24,clientHeight*clientHeight/scrollHeight);
        thumb.style.height=size+'px';
        thumb.style.top=(list.offsetTop+scrollTop*(clientHeight-size)/(scrollHeight-clientHeight))+'px';
        thumb.classList.add('scrolling');
        clearTimeout(fade);
        fade=setTimeout(()=>thumb.classList.remove('scrolling'),800);
      },{passive:true});
    }
  }
  // Only the author and admins receive this element. Both updates are
  // reauthorized on the server, and are made only on an explicit click.
  const editor=page.querySelector('[data-manage-thread]');
  if(editor){
    const pin=editor.dataset.manageThread, base='/api/pins/'+pin+'/';
    const alert=editor.querySelector('[role=alert]');
    const toggle=editor.querySelector('[data-subthread]');
    async function save(endpoint,body){
      if(editor.hasAttribute('aria-busy'))return;
      editor.setAttribute('aria-busy','true');
      alert.hidden=true;
      for(const button of editor.querySelectorAll('button'))button.disabled=true;
      try{
        const response=await fetch(base+endpoint,{method:'PUT',mode:'same-origin',redirect:'error',
          headers:{'Content-Type':'application/json'},body:JSON.stringify(body)});
        if(!response.ok)throw new Error();
        location.reload();
      }catch{
        editor.removeAttribute('aria-busy');
        for(const button of editor.querySelectorAll('button'))button.disabled=false;
        alert.textContent='Could not change the thread. Please try again.';
        alert.hidden=false;
      }
    }
    if(toggle){
      toggle.onclick=()=>save('subthread',{subthread:toggle.dataset.subthread==='true'});
      editor.hidden=false;
    }
    async function suggest(){
      const response=await fetch(base+'thread-suggestion',{mode:'same-origin',cache:'no-store'});
      if(!response.ok)return;
      const {parent,current}=await response.json();
      if(!parent||!Number.isInteger(parent.id)||editor.hasAttribute('aria-busy'))return;
      const key='thread-suggestion:'+pin+':'+parent.id;
      try{if(localStorage.getItem(key)==='1')return;}catch{}
      function link(item){
        const a=document.createElement('a');
        const path='/pin/'+item.id;
        a.href=typeof pagePath==='function'?pagePath(path):path;
        a.textContent=item.title;
        return a;
      }
      const box=document.createElement('div'), intro=document.createElement('p');
      if(current)intro.append('This pin responds to ',link(current),'. ');
      else intro.append('This pin stands on its own. ');
      intro.append('In this thread it would follow ',link(parent),'.');
      const move=document.createElement('button'),keep=document.createElement('button');
      move.type=keep.type='button';
      move.textContent='Move it there';
      keep.textContent='Keep it here';
      move.onclick=()=>save('thread-suggestion',{parentId:parent.id});
      keep.onclick=()=>{
        try{localStorage.setItem(key,'1');}catch{}
        box.remove();
        alert.hidden=true;
        editor.hidden=!toggle;
      };
      box.append(intro,move,keep);
      editor.prepend(box);
      editor.hidden=false;
    }
    suggest().catch(()=>{}); // Suggestions are optional when the lookup is unavailable.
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
