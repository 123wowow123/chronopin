// Notification contents stay out of shared pages. Only fetch personal previews
// when the reader actually opens the bell. Live counts use the existing stream.
;(() => {
  const t=window.cpLabel;
  const language=document.documentElement.lang||'en';
  const relative=new Intl.RelativeTimeFormat(language,{numeric:'auto',style:'short'});
  const dayFormat=new Intl.DateTimeFormat(language,{month:'short',day:'numeric',timeZone:'UTC'});
  function dates(container) {
    const now=new Date();
    for(const el of container.querySelectorAll('time[data-day],time[data-ago]')) {
      const stamp=new Date(el.dateTime);
      if(!Number.isFinite(stamp.getTime()))continue;
      if(el.hasAttribute('data-day')) {
        const diff=(Date.UTC(now.getFullYear(),now.getMonth(),now.getDate())-stamp)/86400000;
        el.textContent=diff===0?t('Today'):diff===1?t('Yesterday'):dayFormat.format(stamp);
      }else{
        const seconds=Math.max(0,(now-stamp)/1000);
        const [size,unit]=seconds<60?[1,'second']:seconds<3600?[60,'minute']:seconds<86400?[3600,'hour']:[86400,'day'];
        el.textContent=relative.format(-Math.floor(seconds/size),unit);
        el.title=stamp.toLocaleString(language);
      }
    }
  }
  dates(document);
  document.addEventListener('error',e=>{
    if(e.target.matches?.('.notice-face img'))e.target.remove();
  },true);
  const guest=document.querySelectorAll('[data-guest-trades]');
  let guestLoading=false,guestTime=0;
  async function trades(){
    if(guestLoading||Date.now()-guestTime<60000)return;
    guestLoading=true;
    try{
      const response=await fetch(pagePath('/trades/preview'),{mode:'same-origin',redirect:'error'});
      if(!response.ok)throw Error();
      const template=document.createElement('template');
      template.innerHTML=await response.text();
      dates(template.content);
      for(const target of guest)target.replaceChildren(template.content.cloneNode(true));
      guestTime=Date.now();
    }catch{
      for(const target of guest)if(!target.childElementCount){
        const link=document.createElement('a');
        link.href=pagePath('/trades');link.className='nav-row';link.textContent=t('Notable trades');
        target.replaceChildren(link);
      }
    }finally{guestLoading=false;}
  }
  for(const target of guest){
    const popover=target.closest('details');
    popover?.addEventListener('toggle',()=>{if(popover.open)trades();});
  }

  const inbox=document.querySelector('#inbox');
  if(!inbox)return;
  const preview=inbox.querySelector('#inbox-items');
  const badge=inbox.querySelector('summary > [data-unread-badge]');
  const trigger=inbox.querySelector('summary');
  const title=trigger.getAttribute('aria-label');
  let loading=false,updated=0,generation=0,premiumTime=0,openedByReader=false;
  async function premium(){
    const target=inbox.querySelector('[data-premium-preview]');
    if(!target||Date.now()-premiumTime<60000)return;
    try{
      const since=new Date(Date.now()-86400000).toISOString().slice(0,10);
      const response=await fetch('/api/traders/recent?since='+since,{cache:'no-store',mode:'same-origin',redirect:'error'});
      if(!response.ok)return;
      const data=await response.json();
      target.replaceChildren();
      if(data.locked){
        const link=document.createElement('a');
        link.className='notice-premium';
        link.href=pagePath('/premium');
        link.innerHTML='<svg class="nav-icon" aria-hidden="true" viewBox="0 0 24 24"><path d="M4 17 2 5l6 5 4-7 4 7 6-5-2 12zM5 21h14"/></svg>';
        link.append(t("Premium: follow traders' portfolio moves"));
        target.append(link);
      }else if(data.positions?.length){
        for(const row of data.positions.slice(0,5)){
          const link=document.createElement('a');
          link.className='notice-premium';
          link.href=pagePath('/person/'+encodeURIComponent(row.traderSlug)+'#premium-trades');
          link.textContent=[row.traderName,row.action,row.ticker,Number.isFinite(row.estimatedPnlPercent)?row.estimatedPnlPercent.toFixed(1)+'%':''].join(' ');
          target.append(link);
        }
      }
      premiumTime=Date.now();
    }catch{/* Optional premium content must never block alerts. */}
  }
  function count(n){
    badge.textContent=n>9?'9+':String(n);
    badge.hidden=!(n>0);
    trigger.setAttribute('aria-label',n>0?title+' ('+n+')':title);
  }
  async function update(){
    if(!inbox.open||loading||document.hidden||Date.now()-updated<30000)return;
    const revision=++generation;
    loading=true;preview.setAttribute('aria-busy','true');
    if(!preview.firstChild){
      const wait=document.createElement('p');
      wait.className='notice-empty';wait.textContent=t('Loading…');
      preview.append(wait);
    }
    try{
      const response=await fetch(pagePath('/notifications/preview'),{mode:'same-origin',redirect:'error',cache:'no-store'});
      if(response.status===401){inbox.hidden=true;return;}
      if(!response.ok)throw Error();
      const html=await response.text();
      if(generation!==revision)return;
      const template=document.createElement('template');
      template.innerHTML=html;
      const list=template.content.querySelector('.notices');
      if(!list)throw Error();
      count(Number(list.dataset.unread));
      dates(list);
      preview.replaceChildren(list);
      updated=Date.now();
      if(openedByReader && inbox.open) {
        openedByReader=false;
        markRead(list.querySelector('[data-read-all]'),true);
      }
    }catch{
      const error=document.createElement('p'),again=document.createElement('button');
      error.className='notice-empty';
      again.textContent=t('Try again');
      again.onclick=()=>{error.remove();update();};
      error.append(t('Notifications unavailable.')+' ',again);
      if(preview.querySelector('.notices'))preview.prepend(error);
      else preview.replaceChildren(error);
    }finally{loading=false;preview.removeAttribute('aria-busy');}
  }
  document.addEventListener('cp-inbox',event=>{
    const unread=event.detail?.unreadCount;
    if(!Number.isInteger(unread))return;
    if(unread!==Number(preview.querySelector('.notices')?.dataset.unread))updated=0;
    count(unread);
    if(inbox.open)update();
  });
  const existing=document.querySelector('main .notices');
  if(existing)count(Number(existing.dataset.unread));
  // Only acknowledge a deliberate opening, never a hover, background poll,
  // live count update or a response that arrived after the panel closed.
  trigger.addEventListener('click',()=>{openedByReader=!inbox.open;});
  inbox.addEventListener('toggle',()=>{
    if(!inbox.open){openedByReader=false;return;}
    if(openedByReader && Date.now()-updated<30000) {
      openedByReader=false;
      markRead(preview.querySelector('[data-read-all]'),true);
    }
    dates(preview);update();premium();
  });
  document.addEventListener('visibilitychange',update);
  document.addEventListener('keydown',e=>{
    if(e.key==='Escape'&&inbox.open){inbox.open=false;trigger.focus();}
  });
  document.addEventListener('click',e=>{
    if(!inbox.contains(e.target))inbox.open=false;
    markRead(e.target.closest('[data-read-all]'),false);
  });
  async function markRead(button,automatic){
    if(!button||button.disabled)return;
    const status=button.nextElementSibling;
    button.disabled=true;
    if(!automatic)status.textContent=t('Saving…');
    try{
      const response=await fetch('/api/notifications/read',{method:'POST',mode:'same-origin',redirect:'error'});
      if(!response.ok)throw Error();
      generation++;
      count(0);
      document.querySelectorAll('.notices [data-new],.notices [data-read-all]').forEach(el=>el.remove());
      document.querySelectorAll('.notices').forEach(el=>el.dataset.unread='0');
      if(!automatic)status.textContent=t('Saved.');
      setTimeout(()=>document.querySelectorAll('.notice-controls:not(:has(button))').forEach(el=>el.remove()),automatic?0:1500);
    }catch{
      button.disabled=false;
      if(!automatic)status.textContent=t('Unable to save changes.');
    }
  }
})();
