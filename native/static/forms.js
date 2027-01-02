'use strict';
// Shared by the listing, review and photo-tagging forms in this bundle.
const cpPhotoFiles=(()=>{
  const t=key=>window.cpLabel?.(key)||key;
  const maxBytes=15*1024*1024;
  // Byte limits are checked before sending. A 413 for an accepted file can
  // also mean that its decoded dimensions exceeded the server's limits.
  const dimensions=()=>t('Choose a smaller photo (up to 40 MP and 16,000 px per side).');
  function heic(file){
    return /^image\/hei[cf]$/i.test(file.type) ||
      (!file.type||file.type==='application/octet-stream')&&/\.hei[cf]$/i.test(file.name);
  }
  const accepts=file=>file.type.startsWith('image/')||heic(file);
  function validate(files){
    if(files.some(file=>!accepts(file)||!file.size))return t('Choose an image file.');
    if(files.some(file=>file.size>maxBytes))return t('Photos can be up to 15 MB.');
    return '';
  }
  function selection(file){
    return {file,url:URL.createObjectURL(file),controller:new AbortController()};
  }
  function release(entry){
    entry.controller.abort();
    URL.revokeObjectURL(entry.url);
  }
  // Prefer the device's decoder. Only browsers unable to display a selected
  // HEIC need a temporary JPEG. Serialize these requests for multi-photo picks.
  let previews=Promise.resolve();
  function preview(entry,status,img=document.createElement('img')){
    const {file,url,controller:{signal}}=entry;
    if(!img.hasAttribute('alt'))img.alt='';
    const fail=code=>{
      if(!signal.aborted)status.textContent=code===413?dimensions():
        t(code===503||code===429?'The photo could not be uploaded. Please try again.':'Choose an image file.');
    };
    img.onerror=()=>{
      img.onerror=fail;
      if(!heic(file))return fail();
      previews=previews.then(async()=>{
        if(signal.aborted||img.src!==url)return;
        const data=new FormData();
        data.set('file',file);
        const response=await fetch('/api/media/photo-preview',{method:'POST',mode:'same-origin',redirect:'error',body:data,signal});
        if(!response.ok||response.headers.get('content-type')!=='image/jpeg')return fail(response.status);
        const jpeg=await response.blob();
        if(signal.aborted||img.src!==url)return;
        URL.revokeObjectURL(url);
        img.src=entry.url=URL.createObjectURL(jpeg);
      }).catch(fail);
    };
    img.src=url;
    return img;
  }
  return {accepts,validate,selection,release,preview,dimensions};
})();
// Only server-rendered account forms can select an operation. Avoid taking
// destination URLs from query strings or redirects in API responses.
for(const form of document.querySelectorAll('form[data-request]')){
  // Reader photos have an independent queue. Each file has its own multipart request.
  if(form.dataset.request==='photo')continue;
  const status=form.querySelector('[role=status]');
  const button=form.querySelector('button:not([type=button])');
  if(!status||!button)continue;
  button.disabled=false;
  for(const field of form.querySelectorAll('input[type=file][accept="image/*"]'))field.accept='image/*,.heic,.heif';
  if(form.dataset.request==='listing') configureListing(form);
  if(form.dataset.request==='avatar'){
    const input=form.elements.picture,original=form.closest('.profile-picture').firstElementChild;
    const preview=document.createElement('img');
    preview.alt='Selected profile picture';
    preview.hidden=true;
    original.after(preview);
    input.onchange=()=>{
      if(preview.src)URL.revokeObjectURL(preview.src);
      const pic=input.files[0];
      input.setCustomValidity(pic?.size>5*1024*1024?'Choose a picture up to 5 MB.':'');
      preview.hidden=!(pic && input.validity.valid);
      original.hidden=!preview.hidden;
      if(!preview.hidden)preview.src=URL.createObjectURL(pic);
      else if(pic)input.reportValidity();
    };
    preview.onerror=()=>{preview.hidden=true;original.hidden=false;};
  }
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
      const files=Array.from(form.querySelectorAll('[data-files],[data-listing-video]')).flatMap(field=>Array.from(field.files));
      const max={item:10,home:50,vehicle:20,job:1}[body.kind];
      const pictures=files.filter(cpPhotoFiles.accepts);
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
            if(res.status===413&&cpPhotoFiles.accepts(file)){
              status.textContent=cpPhotoFiles.dimensions();
              button.disabled=false;
              return;
            }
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
      const payload=['avatar','review'].includes(mode)?{body:data}:{headers:{'content-type':'application/json'},body:JSON.stringify(body)};
      const res=await fetch(form.action,{method:form.dataset.method||'POST',mode:'same-origin',...payload});
      const result=await res.json().catch(()=>null);
      if(!res.ok){
        if(mode==='review'&&res.status===413){status.textContent=cpPhotoFiles.dimensions();return}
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
      }else if(mode==='listing'){
        const id=result?.listing?.id;
        if(form.dataset.create==='true' && Number.isSafeInteger(id) && id>0) location.replace(pagePath('/map?show=market&listing='+id));
        else location.assign(pagePath('/listings'));
      }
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

// Place suggestions commit the display name and both coordinates together.
// Preserve explicit coordinate entry for offline and unlisted locations.
for(const form of document.querySelectorAll('.profile-page form:has([data-listing-place])')){
  configurePlace(form,()=>{});
}
function configurePlace(form,preview) {
  const place=form.querySelector('[data-listing-place]');

  const field=place.querySelector('[role=combobox]');
  const locate=place.querySelector('[data-listing-locate]');
  const list=place.querySelector('[role=listbox]');
  const manual=place.querySelector('[data-location-manual]');
  const notice=place.querySelector('[role=alert]');
  const lang=document.documentElement.lang||'en';
  const {latitude,longitude}=form.elements;
  const name=form.elements.namedItem('name');
  const icon=place.querySelector('svg');
  const text=key=>window.cpLabel?.(key)||key;
  let places=[],active=-1,timer,request;
  function message(value='') {
    notice.hidden=!value;
    notice.textContent=value;
  }
  const coordinates=()=>latitude.value && longitude.value ? latitude.value+', '+longitude.value : '';
  function dismiss() {
    clearTimeout(timer);
    request?.abort();
    field.setAttribute('aria-expanded','false');
    field.removeAttribute('aria-activedescendant');
    list.hidden=true;
    active=-1;
  }
  function restore() {
    dismiss();
    field.value=name.value||coordinates();
  }
  function pick(result) {
    name.value=result.name||'';
    latitude.value=result.latitude;
    longitude.value=result.longitude;
    message();
    restore();
    preview();
  }
  function activate(index,scroll) {
    if(active>=0) list.children[active].setAttribute('aria-selected','false');
    const choice=list.children[index];
    choice.setAttribute('aria-selected','true');
    active=index;
    field.setAttribute('aria-activedescendant',choice.id);
    if(scroll) choice.scrollIntoView({block:'nearest'});
  }
  function valid(p) {
    return Number.isFinite(p?.latitude)&&Math.abs(p.latitude)<=90&&
      Number.isFinite(p.longitude)&&Math.abs(p.longitude)<=180;
  }
  function display(rows) {
    places=rows.filter(valid);
    list.replaceChildren();
    if(!places.length){message(text('No matches'));return;}
    places.forEach((p,i)=>{
      const option=document.createElement('li');
      option.setAttribute('role','option');
      option.setAttribute('aria-selected','false');
      option.id=list.id+'-'+i;
      const body=document.createElement('span');
      const title=document.createElement('strong');
      const details=document.createElement('small');
      title.textContent=p.label;
      const kind=({postcode:'Postal code',region:'Region',city:'City',street:'Street',address:'Address',country:'Country',county:'County',place:'Place',neighborhood:'Neighborhood'})[p.kind];
      details.textContent=[kind&&text(kind),p.detail].filter(Boolean).join(' · ');
      body.append(title,details);
      option.append(icon.cloneNode(true),body);
      option.addEventListener('mouseenter',()=>activate(i,false));
      option.addEventListener('mousedown',event=>event.preventDefault());
      option.addEventListener('click',()=>pick(p));
      list.append(option);
    });
    const room=field.getBoundingClientRect();
    const boundary=form.querySelector('.listing-fields').getBoundingClientRect();
    const below=Math.min(innerHeight,boundary.bottom)-room.bottom;
    const above=room.top-Math.max(52,boundary.top);
    const up=below<200 && above>below;
    list.toggleAttribute('data-above',up);
    list.style.maxHeight=Math.min(320,Math.max(100,(up?above:below)-12))+'px';
    list.hidden=false;
    list.scrollTop=0;
    field.setAttribute('aria-expanded','true');
    activate(0,false);
  }
  field.addEventListener('input',()=>{
    dismiss();
    message();
    const q=field.value.trim();
    if(q.length<2)return;
    const params=new URLSearchParams({q,lang});
    if(coordinates()){
      params.set('lat',latitude.value);
      params.set('lon',longitude.value);
    }
    const controller=request=new AbortController();
    timer=setTimeout(async()=>{
      try{
        const response=await fetch('/api/place/autocomplete?'+params,{signal:controller.signal,mode:'same-origin'});
        if(!response.ok)throw Error();
        const data=await response.json();
        if(!controller.signal.aborted && field===document.activeElement)display(data);
      }catch{
        if(!controller.signal.aborted)message(text('Location search unavailable. Enter coordinates manually.'));
      }
    },300);
  });
  field.addEventListener('blur',restore);
  field.addEventListener('keydown',event=>{
    if(event.isComposing)return;
    if(event.key==='Escape' && (!list.hidden || field.value!==(name.value||coordinates()))){
      event.preventDefault();
      event.stopPropagation();
      restore();
      message();
    }else if(event.key==='Enter'){
      event.preventDefault();
      if(!list.hidden && active>=0)pick(places[active]);
    }else if(!list.hidden && ['ArrowUp','ArrowDown'].includes(event.key)){
      event.preventDefault();
      activate((active+(event.key==='ArrowUp'?-1:1)+places.length)%places.length,true);
    }
  });
  manual.addEventListener('input',()=>{restore();message();});
  form.addEventListener('invalid',event=>{
    if(manual.contains(event.target)){
      manual.open=true;
      message(text('Choose a location or enter coordinates.'));
    }
  },true);
  locate.addEventListener('click',async()=>{
    if(!navigator.geolocation){message(text('Location is unavailable.'));return;}
    message();
    dismiss();
    locate.disabled=true;
    locate.setAttribute('aria-busy','true');
    try{
      const {coords}=await new Promise((resolve,reject)=>navigator.geolocation.getCurrentPosition(resolve,reject,{maximumAge:300000,timeout:15000}));
      const params=new URLSearchParams({lat:coords.latitude.toFixed(2),lon:coords.longitude.toFixed(2),lang});
      const response=await fetch('/api/place/reverse?'+params,{mode:'same-origin'});
      if(!response.ok)throw Error();
      const data=await response.json();
      if(!valid(data))throw Error();
      pick(data);
    }catch(err){
      message(text(err.code===1?'Location permission denied.':'Unable to find your location. Enter coordinates manually.'));
    }finally{
      locate.disabled=false;
      locate.removeAttribute('aria-busy');
    }
  });

  restore();
  if(!form.closest('.listing-editor')){
    const clear=document.createElement('button');
    clear.type='button';
    clear.className='clear-place';
    clear.textContent='Clear location';
    clear.onclick=()=>{name.value=latitude.value=longitude.value='';restore();message();field.focus();};
    manual.before(clear);
  }
  return {name,coordinates,lang,text};
}

function configureListing(form) {
  const editor=form.closest('.listing-editor');
  const {name,coordinates,lang,text}=configurePlace(form,preview);
  const benefits=form.querySelector('select[multiple]');
  if(benefits){
    const chips=document.createElement('div');
    chips.dataset.benefits='';
    chips.setAttribute('role','group');
    chips.setAttribute('aria-label',benefits.getAttribute('aria-label'));
    benefits.hidden=true;
    benefits.after(chips);
    const sync=()=>Array.from(chips.children).forEach((chip,i)=>{
      chip.setAttribute('aria-pressed',String(i?benefits.options[i-1].selected:!benefits.selectedOptions.length));
    });
    for(const option of [null,...benefits.options]){
      const chip=document.createElement('button');
      chip.type='button';
      chip.textContent=option?.textContent||text('None');
      chip.addEventListener('click',()=>{
        if(option)option.selected=!option.selected;
        else benefits.selectedIndex=-1;
        sync();
        preview();
      });
      chips.append(chip);
    }
    sync();
  }
  const card=editor.querySelector('.listing-preview');
  const title=card.querySelector('[data-preview-title]');
  const fallback=title.textContent;
  const cash=new Intl.NumberFormat(lang,{style:'currency',currency:'USD'});
  function preview(){
    const selected=key=>form.querySelector('[data-detail="'+key+'"]');
    const value=key=>{
      const el=selected(key);
      if(!el)return '';
      if(el.type==='checkbox')return el.checked?text('Yes'):'';
      if(el.options)return Array.from(el.selectedOptions).filter(o=>o.value).map(o=>o.textContent).join(', ');
      return el.value.trim();
    };
    title.textContent=form.elements.namedItem('title')?.value.trim()||
      ['year','make','model','propertyType','offer'].map(value).filter(Boolean).join(' ')||fallback;
    card.querySelector('[data-preview-price]').textContent=form.elements.price.value===''?'':cash.format(form.elements.price.valueAsNumber);
    card.querySelector('[data-preview-place]').textContent=name.value||coordinates();
    card.querySelector('[data-preview-description]').textContent=form.elements.description.value;
    const facts=card.querySelector('dl');
    facts.replaceChildren();
    for(const item of form.querySelectorAll('[data-detail]')){
      const display=value(item.dataset.detail);
      if(!display)continue;
      const term=document.createElement('dt'),definition=document.createElement('dd');
      term.textContent=item.getAttribute('aria-label');
      definition.textContent=display;
      facts.append(term,definition);
    }
  }
  form.addEventListener('input',preview);
  configureListingMedia(form,card);
  const back=editor.querySelector('[data-listing-back]');
  if(form.dataset.create==='true' && document.referrer===back.href){
    back.addEventListener('click',event=>{
      if(event.button||event.shiftKey||event.altKey||event.ctrlKey||event.metaKey||history.length<2)return;
      event.preventDefault();
      history.back();
    });
  }
  preview();
}

function configureListingMedia(form,card){
  let selectedMedia;
  const uploads=Array.from(form.querySelectorAll('[data-files],[data-listing-video]'));
  const picture=card.querySelector('.listing-picture');
  const placeholder=Array.from(picture.children);
  const info=form.querySelector('[data-file-info]');
  const hint=info.textContent;
  for(const input of uploads){
    const target=input.closest('label');
    target.addEventListener('dragover',event=>{event.preventDefault();target.dataset.over='';});
    target.addEventListener('dragleave',()=>delete target.dataset.over);
    target.addEventListener('drop',event=>{
      event.preventDefault();
      delete target.dataset.over;
      const files=event.dataTransfer.files;
      if(!files.length)return;
      input.files=files;
      input.dispatchEvent(new Event('change'));
    });
    input.addEventListener('change',()=>{
      const files=uploads.flatMap(node=>Array.from(node.files));
      const file=files[0];
      info.textContent=files.length?files.map(f=>f.name).join(', '):hint;
      if(selectedMedia)cpPhotoFiles.release(selectedMedia);
      selectedMedia=null;
      picture.replaceChildren(...placeholder);
      if(!file)return;
      if(file.type.startsWith('video/')){
        const video=document.createElement('video');
        video.controls=video.muted=true;
        selectedMedia=cpPhotoFiles.selection(file);
        video.src=selectedMedia.url;
        picture.replaceChildren(video);
      }else{
        const error=cpPhotoFiles.validate([file]);
        if(error){info.textContent=error;return}
        selectedMedia=cpPhotoFiles.selection(file);
        picture.replaceChildren(cpPhotoFiles.preview(selectedMedia,info));
      }
    });
  }
}
