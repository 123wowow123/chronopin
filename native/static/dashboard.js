'use strict';
for (const form of document.querySelectorAll('[data-setting]')) {
  const key=form.dataset.setting, url='/api/admin/'+key;
  const section=form.querySelector('fieldset'), target=form.querySelector('div'), status=form.querySelector('[role=status]');
  function control(name,value) {
    const label=document.createElement('label'), input=document.createElement('input');
    input.name=name;
    if(typeof value==='boolean'){input.type='checkbox';input.checked=value;}
    else if(typeof value==='number'){input.type='number';input.value=value;input.required=true;input.min=0;input.max=100;}
    else{input.type='text';input.value=value??'';input.maxLength=200;}
    label.append(name.replaceAll('-',' '),input);
    target.append(label);
  }
  function show(value) {
    target.replaceChildren();
    if(key==='multilingual') {
      for(const code of ['es','fr','de','ja','zh','ko','hi','ar','th','it','ru','pt','ms','vi','id'])control(code,value.locales.includes(code));
    } else if(key==='adsense-slots'){
      for(const slot of ['timeline-row','timeline-side','pin-strip','pin-side','drawer','map-strip','card-grid','pin-bottom'])control(slot,value[slot]||'');
    } else {
      for(const [name,val] of Object.entries(value))control(name,val);
    }
    section.disabled=false;
  }
  fetch(url,{mode:'same-origin'}).then(async response=>{
    if(!response.ok)throw Error();
    show(await response.json());
    status.textContent='';
  }).catch(()=>{status.textContent='Cannot load settings. Please refresh.';});
  form.addEventListener('submit',async event=>{
    event.preventDefault();
    if(section.disabled)return;
    const body=key==='multilingual'?{locales:[]}:{};
    for(const field of target.querySelectorAll('input')){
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
