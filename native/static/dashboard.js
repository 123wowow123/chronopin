'use strict';
for (const form of document.querySelectorAll('[data-setting]')) {
  const key=form.dataset.setting, url='/api/admin/'+key;
  const section=form.querySelector('fieldset'), target=form.querySelector('div'), status=form.querySelector('[role=status]');
  const save=form.querySelector('button');
  const scores=JSON.parse(form.dataset.scores || '[]');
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
      if(scores.length){
        const threshold=checked.checked?range.valueAsNumber:0;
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
    label.append(key==='timeline-confidence'&&name==='enabled'?'Hide low-confidence pins on the home timeline':name.replaceAll('-',' '),input);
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
