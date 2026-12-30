// The feed URL stays visible for manual selection if clipboard access is denied.
;(() => {
  for(const root of document.querySelectorAll('.calendar-subscribe')) {
    const trigger=root.querySelector('summary');
    const panel=root.querySelector('[role=menu]');
    const items=[...panel.querySelectorAll('[role=menuitem]')];
    const button=root.querySelector('[data-calendar-copy]');
    const label=button.querySelector('b'),original=label.textContent;
    const field=panel.querySelector('input');
    let reset;
    function place() {
      if(!root.open)return;
      root.style.removeProperty('--calendar-offset');
      const anchor=trigger.getBoundingClientRect(),box=panel.getBoundingClientRect();
      const width=document.documentElement.clientWidth;
      root.style.setProperty('--calendar-offset',Math.max(12-box.left,Math.min(0,width-12-box.right))+'px');
      root.classList.toggle('above',anchor.bottom+box.height+20>innerHeight && anchor.top>box.height+76);
    }
    function close(){
      root.open=false;
      trigger.focus({preventScroll:true});
    }
    root.addEventListener('toggle',()=>{
      trigger.setAttribute('aria-expanded',String(root.open));
      if(root.open)place();
      else {field.hidden=true;clearTimeout(reset);label.textContent=original;}
    });
    root.addEventListener('keydown',event=>{
      if(event.key==='Escape' && root.open) {
        event.preventDefault();close();return;
      }
      if(event.target===field)return;
      if(!['ArrowUp','ArrowDown','Home','End'].includes(event.key))return;
      event.preventDefault();
      if(!root.open)root.open=true;
      const i=items.indexOf(document.activeElement);
      const last=items.length-1;
      const next=event.key==='Home'?0:event.key==='End'?last:event.key==='ArrowDown'?(i+1)%items.length:i<=0?last:i-1;
      items[next].focus();
    });
    document.addEventListener('pointerdown',event=>{if(!root.contains(event.target))root.open=false;});
    document.addEventListener('focusin',event=>{if(!root.contains(event.target))root.open=false;});
    window.addEventListener('resize',place);
    items[0].addEventListener('click',close);
    button.addEventListener('click',async()=>{
      try{
        await navigator.clipboard.writeText(button.dataset.calendarCopy);
        label.textContent=button.dataset.copied;
        clearTimeout(reset);
        reset=setTimeout(()=>label.textContent=original,2000);
      }catch{
        field.hidden=false;
        field.focus();field.select();
        place();
      }
    });
  }
})();
