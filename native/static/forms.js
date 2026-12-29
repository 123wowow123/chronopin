'use strict';
// Only server-rendered account forms can select an operation. Avoid taking
// destination URLs from query strings or redirects in API responses.
for(const form of document.querySelectorAll('form[data-request]')){
  const status=form.querySelector('[role=status]');
  const button=form.querySelector('button:not([type=button])');
  if(!status||!button)continue;
  button.disabled=false;
  form.querySelector('[data-locate]')?.addEventListener('click',()=>{
    if(!navigator.geolocation){status.textContent='Location is unavailable.';return;}
    status.textContent='Finding location…';
    navigator.geolocation.getCurrentPosition(({coords})=>{
      form.elements.latitude.value=coords.latitude.toFixed(2);
      form.elements.longitude.value=coords.longitude.toFixed(2);
      form.elements.namedItem('name').value='';
      status.textContent='Check the location before saving.';
    },()=>{status.textContent='Unable to find your location. Enter coordinates manually.';},{timeout:10000});
  });
  if(form.dataset.request==='signup'){
    const field=form.elements.userName;
    const hint=document.createElement('small');
    hint.setAttribute('role','status');
    field.after(hint);
    let pending;
    field.addEventListener('input',()=>{
      pending?.abort();
      hint.textContent='';
    });
    field.addEventListener('blur',async()=>{
      if(!field.validity.valid)return;
      pending?.abort();
      const controller=new AbortController();
      pending=controller;
      const handle='@'+field.value.trim();
      try{
        const res=await fetch('/api/users/handle/check',{method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify({handle}),signal:controller.signal});
        if(!res.ok)return;
        const result=await res.json();
        if(!controller.signal.aborted)hint.textContent=result.available?'Username available.':'This username is taken.';
      }catch{ /* Signup checks availability again before saving. */ }
    });
  }
  const uploaded=new Map();
  if(form.dataset.request==='pin'){
    for(const group of form.querySelectorAll('[data-set]')){
      group.addEventListener('input',()=>group.dataset.changed='true');
      group.addEventListener('click',event=>{
        const add=event.target.closest('[data-add]');
        const remove=event.target.closest('[data-remove]');
        if(add){
          const template=group.querySelector('template');
          template.before(template.content.cloneNode(true));
          template.previousElementSibling.querySelector('input').focus();
        }else if(remove)remove.closest('fieldset').remove();
        else return;
        group.dataset.changed='true';
        const summary=group.querySelector('summary');
        summary.textContent=summary.textContent.split(' (')[0]+' ('+group.querySelectorAll('fieldset').length+')';
      });
    }
    form.addEventListener('invalid',event=>{
      for(let section=event.target.closest('details');section;section=section.parentElement.closest('details'))section.open=true;
    },true);
  }
  form.addEventListener('submit',async event=>{
    event.preventDefault();
    if(button.disabled)return;
    const data=new FormData(form);
    const mode=form.dataset.request;
    const body=Object.fromEntries(data);
    if(mode==='signup'&&body.password!==body.confirm){
      status.textContent='Passwords must match.';
      return;
    }
    delete body.confirm;
    if(mode==='signup'||mode==='profile'||mode==='details'){
      if('userName' in body)body.userName='@'+body.userName.trim().replace(/^@+/,'');
      for(const k of ['birthday','phone'])if(!body[k])body[k]=null;
    }
    if(mode==='dismiss'&&!confirm(form.action.includes('/photo-reports/')?'Dismiss all reports and make this photo visible again?':'Dismiss all reports for this item?'))return;
    if(mode==='review'){
      const pics=data.getAll('photos').filter(pic=>pic.size);
      if(!pics.length)data.delete('photos');
      if(pics.length>5||pics.some(pic=>pic.size>15*1024*1024)){status.textContent='Choose up to five photos, each at most 15 MB.';return;}
    }
    if(mode==='alert-delete'&&!confirm('Remove this search alert?'))return;
    for(const box of form.querySelectorAll('input[type=checkbox][name]'))body[box.name]=box.checked;
    for(const field of form.querySelectorAll('input[type=number][name]'))body[field.name]=field.value===''?null:field.valueAsNumber;
    if(mode==='listing-delete'&&!confirm('Delete this listing?'))return;
    if(mode==='avatar-delete'&&!confirm('Remove your profile picture?'))return;
    if(mode==='listing'){
      body.details={};
      for(const item of form.querySelectorAll('[data-detail]')){
        const value=item.multiple?Array.from(item.selectedOptions,o=>o.value):
          item.type==='checkbox'?item.checked:item.type==='number'?(item.value===''?null:item.valueAsNumber):item.value.trim();
        if(value!==null&&value!=='')body.details[item.dataset.detail]=value;
      }
      body.location={latitude:body.latitude,longitude:body.longitude,name:body.name.trim()||null};
      delete body.latitude;delete body.longitude;delete body.name;
      body.photos=Array.from(form.querySelectorAll('[data-photo]:checked'),f=>f.dataset.photo);
      body.video=form.querySelector('[data-video]:checked')?.dataset.video||null;
      const files=[...form.querySelector('[data-files]').files];
      const max={item:10,home:50,vehicle:20,job:1}[body.kind];
      const pictures=files.filter(file=>file.type.startsWith('image/'));
      const videos=files.filter(file=>file.type.startsWith('video/'));
      if(videos.length+pictures.length!==files.length||pictures.length+body.photos.length>max||videos.length+Number(!!body.video)>(body.kind==='job'?0:1)){
        status.textContent='Check the file types and number of uploads.';
        return;
      }
      if(body.kind!=='job'&&!files.length&&!body.photos.length&&!body.video){status.textContent='Add a photo or video.';return;}
      if(pictures.some(f=>f.size>15*1024*1024)||videos.some(f=>f.size>100*1024*1024)){status.textContent='One of the files is too large.';return;}
      button.disabled=true;
      try{
        for(const [index,file] of files.entries()){
          status.textContent='Uploading '+(index+1)+' of '+files.length+'…';
          if(!uploaded.has(file)){
            const formData=new FormData();
            formData.append('file',file);
            const res=await fetch('/api/listings/media',{method:'POST',mode:'same-origin',body:formData});
            if(!res.ok)throw Error();
            uploaded.set(file,await res.json());
          }
          const result=uploaded.get(file);
          if(result.type==='photo')body.photos.push(result.name);
          else body.video=result.name;
        }
      }catch{status.textContent='Upload failed. Check your account and selected files.';button.disabled=false;return;}
    }
    if(mode==='birth'){
      body.place=body.name||body.latitude!==null||body.longitude!==null?{name:body.name,latitude:body.latitude,longitude:body.longitude}:null;
      for(const k of ['name','latitude','longitude'])delete body[k];
      body.time=body.time||null;
    }
    if(mode==='reaction'&&!body.reaction)body.reaction=null;
    if(mode==='comment'&&body.parentCommentId)body.parentCommentId=Number(body.parentCommentId);
    if(mode==='remove'&&!confirm('Delete this contribution?'))return;
    if(mode==='pin-delete'&&!confirm('Delete this pin?'))return;
    if(mode==='pin'){
      const editing=form.dataset.method==='PUT';
      const changed=field=>field.type==='checkbox'?field.defaultChecked!==field.checked:field.defaultValue!==field.value;
      const dayChanged=changed(form.elements.allDay);
      const dates=['utcStartDateTime','utcEndDateTime'];
      for(const key of dates){
        const value=body[key];
        if(!value){body[key]=null;continue;}
        const date=new Date(body.allDay?value.slice(0,10)+'T00:00:00Z':value);
        if(!Number.isFinite(date.getTime())){status.textContent='Check the date and time.';return;}
        body[key]=date.toISOString();
      }
      if(body.utcEndDateTime&&body.utcEndDateTime<=body.utcStartDateTime){status.textContent='The end must be after the start.';return;}
      if(dayChanged&&!body.allDay)body.allDayStated=false;
      if(body.parentId)body.parentId=Number(body.parentId);
      for(const key of ['tags','categories'])body[key]=body[key].split(',').map(tag=>tag.trim()).filter(Boolean);
      for(const field of form.querySelectorAll('[name]')){
        const key=field.name;
        if(editing&&!changed(field)&&!(dayChanged&&dates.includes(key)))delete body[key];
        else if(body[key]==='')body[key]=null;
      }
      for(const group of form.querySelectorAll('[data-set][data-changed]')){
        const records=[];
        for(const row of group.querySelectorAll('fieldset')){
          const record={};
          for(const entry of row.querySelectorAll('[data-key]')){
            record[entry.dataset.key]=entry.type==='number'?entry.valueAsNumber:entry.value.trim()||null;
          }
          if(record.score>record.scoreMax){status.textContent='A score must be no greater than its maximum.';return;}
          if(record.startDate&&record.endDate&&record.startDate>record.endDate){status.textContent='Check the reference dates.';return;}
          records.push(record);
        }
        body[group.dataset.set]=records;
      }
      if(form.pinExtras&&!form.pinExtras(body))return;
      if(editing&&Object.keys(body).length===0){status.textContent='No changes to save.';return;}
    }
    button.disabled=true;
    status.textContent='Saving…';
    try{
      const payload=['avatar','photo','review'].includes(mode)?{body:data}:{headers:{'content-type':'application/json'},body:JSON.stringify(body)};
      const res=await fetch(form.action,{method:form.dataset.method||'POST',mode:'same-origin',...payload});
      const result=await res.json().catch(()=>null);
      if(!res.ok){
        status.textContent=result?.message||(res.status===429?'Try again later.':res.status===401?'Please sign in again.':res.status===403?'This action is unavailable for your account.':'Unable to save changes. Check the form and try again.');
        return;
      }
      if(mode==='report'){status.textContent='Report submitted.';}
      else if(mode==='resend'){
        status.textContent=result?.verified?'Email already verified.':result?.sent?'Verification email requested.':'Email delivery unavailable.';
      }else if(mode==='signup'||mode==='details'){
        location.replace(accountNext);
      }else if(mode==='profile'){
        location.assign(pagePath('/profile'));
      }else if(mode==='listing'){location.assign(pagePath('/listings'));}
      else if(mode==='pin-delete'){location.assign(pagePath('/'));}
      else if(mode==='pin'){
        const id=result?.id||result?.pin?.id||form.dataset.pin;
        if(Number.isSafeInteger(Number(id))&&Number(id)>0)location.assign(pagePath('/pin/'+Number(id)));
        else status.textContent='Saved.';
      }else location.reload();
    }catch{status.textContent='Unable to confirm your changes. Please refresh.';}
    finally{button.disabled=false;}
  });
}
