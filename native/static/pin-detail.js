// Enhance the server-rendered pin without hiding citations from direct links.
(() => {
  const page=document.querySelector('[data-pin-page]');
  if(!page)return;
  const list=page.querySelector('.thread ol');
  const current=list?.querySelector('a[aria-current=page]');
  if(current){
    const locate=()=>{
      const row=current.getBoundingClientRect(),box=list.getBoundingClientRect();
      list.scrollTop+=row.top-box.top-(box.height-row.height)/2;
    };
    locate();
    document.fonts?.ready.then(locate);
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
