'use strict';
(()=>{
  const t=key=>window.cpLabel?.(key)||key;
  const maxBytes=15*1024*1024;
  // Keep one id per selected file, even when the server committed the
  // upload but the browser lost its response and the reader retries.
  function uploadId(){
    return Array.from(crypto.getRandomValues(new Uint8Array(16)),byte=>byte.toString(16).padStart(2,'0')).join('');
  }
  function validate(files){
    if(files.some(file=>!file.type.startsWith('image/')||!file.size))return t('Choose an image file.');
    if(files.some(file=>file.size>maxBytes))return t('Photos can be up to 15 MB.');
    return '';
  }
  function button(label,text,click){
    const node=document.createElement('button');
    node.type='button';
    node.setAttribute('aria-label',label);
    node.textContent=text;
    node.onclick=click;
    return node;
  }
  function preview(src){
    const img=document.createElement('img');
    img.src=src;
    img.alt='';
    return img;
  }
  function rating(form,status){
    const field=form.elements.stars;
    const required=field.required;
    const label=field.parentElement;
    const group=document.createElement('div');
    group.className='photo-stars';
    group.setAttribute('role','radiogroup');
    group.setAttribute('aria-label',label.textContent.trim());
    group.setAttribute('aria-required',String(required));
    field.type='hidden';
    label.after(group);
    const buttons=[];
    function paint(n=Number(field.value)){
      buttons.forEach((b,i)=>{
        b.classList.toggle('filled',i<n);
        b.setAttribute('aria-checked',String(i+1===Number(field.value)));
        b.tabIndex=i+1===(Number(field.value)||1)?0:-1;
      });
    }
    function select(value){
      field.value=value||'';
      paint();
      status.textContent='';
    }
    for(let n=1;n<=5;n++){
      const name=t(n===1?'{count} star':'{count} stars').replace('{count}',n);
      const b=button(name,'★',()=>select(Number(field.value)===n?0:n));
      b.setAttribute('role','radio');
      b.addEventListener('mouseenter',()=>paint(n));
      b.addEventListener('keydown',e=>{
        const next={ArrowLeft:n-1,ArrowDown:n-1,ArrowRight:n+1,ArrowUp:n+1,Home:1,End:5}[e.key];
        if(typeof next!=='number')return;
        e.preventDefault();
        const value=(next+4)%5+1;
        select(value);
        buttons[value-1].focus();
      });
      group.append(b);
      buttons.push(b);
    }
    group.addEventListener('mouseleave',()=>paint());
    if(required)form.addEventListener('submit',event=>{
      if(field.value)return;
      event.preventDefault();
      event.stopImmediatePropagation();
      status.textContent=t('Choose a star rating first.');
      buttons[0].focus();
    },true);
    paint();
    return ()=>select(0);
  }

  // Keep fractions in the natural coordinate system of the oriented image,
  // so a selection survives a device rotation and resizing in the viewer.
  function editor(host,status){
    const frame=host.querySelector('.photo-stage');
    const image=frame.querySelector('img');
    const regions=frame.querySelector('.photo-regions');
    const outline=frame.querySelector('.photo-draft');
    const actions=host.querySelector('.photo-tag-actions');
    const list=host.querySelector('.photo-tag-list');
    const select=actions.querySelector('select');
    const add=actions.querySelector('[data-tag-add]');
    const cancel=actions.querySelector('[data-tag-cancel]');
    const clamp=(value,low=0,high=1)=>Math.max(low,Math.min(high,value));
    const tags=[];
    let draft=null,origin=null;
    const point=e=>{
      const r=image.getBoundingClientRect();
      return {x:clamp((e.clientX-r.left)/r.width),y:clamp((e.clientY-r.top)/r.height)};
    };
    function place(node,box){
      const {x,y,w,h}=box;
      Object.assign(node.style,{left:x*100+'%',top:y*100+'%',width:w*100+'%',height:h*100+'%'});
    }
    function clear(){
      origin=draft=null;
      outline.hidden=actions.hidden=true;
      select.value='';
      add.disabled=true;
    }
    function draw(){
      regions.replaceChildren();
      list.replaceChildren();
      for(const [index,tag] of tags.entries()){
        const rect=document.createElement('span');
        rect.className='photo-tag';
        rect.setAttribute('aria-hidden','true');
        const label=document.createElement('span');
        label.textContent=tag.item;
        rect.dataset.right=tag.x+tag.w/2>.5;
        rect.dataset.bottom=tag.y+tag.h>.85;
        rect.append(label);
        place(rect,tag);
        regions.append(rect);
        const chip=document.createElement('li');
        chip.append(tag.item,button(t('Remove tag {item}').replace('{item}',()=>tag.item),'×',()=>{
          tags.splice(index,1);
          draw();
          (list.children[index]?.firstElementChild||list.lastElementChild?.firstElementChild||frame).focus();
        }));
        list.append(chip);
      }
      frame.classList.toggle('tag-limit',tags.length>=12);
    }
    function available(){
      if(host.closest('fieldset')?.disabled || !image.naturalWidth)return false;
      if(tags.length<12)return true;
      status.textContent=t('Choose up to 12 tags.');
      return false;
    }
    function move(e){
      if(!origin||origin.id!==e.pointerId)return;
      const {x,y}=point(e);
      draft={x:Math.min(origin.x,x),y:Math.min(origin.y,y),w:Math.abs(x-origin.x),h:Math.abs(y-origin.y)};
      place(outline,draft);
      outline.hidden=false;
    }
    frame.addEventListener('pointerdown',e=>{
      if(!e.isPrimary||e.button!==0||!available())return;
      frame.setPointerCapture(e.pointerId);
      status.textContent='';
      clear();
      origin={id:e.pointerId,...point(e)};
      move(e);
    });
    frame.addEventListener('pointermove',move);
    frame.addEventListener('pointerup',e=>{
      if(!origin||origin.id!==e.pointerId)return;
      move(e);
      origin=null;
      if(draft.w<.02 || draft.h<.02){
        clear();
        status.textContent=t('Draw a larger box over the dish.');
        return;
      }
      actions.hidden=false;
      select.focus({preventScroll:true});
    });
    for(const event of ['pointercancel','lostpointercapture']){
      frame.addEventListener(event,e=>{if(origin?.id===e.pointerId)clear()});
    }
    frame.addEventListener('keydown',e=>{
      if(origin||!['ArrowLeft','ArrowRight','ArrowUp','ArrowDown',' ','Enter'].includes(e.key))return;
      e.preventDefault();
      if(!available())return;
      status.textContent='';
      draft??={x:.35,y:.35,w:.3,h:.3};
      const dx=e.key==='ArrowLeft'?-.02:e.key==='ArrowRight'?.02:0;
      const dy=e.key==='ArrowUp'?-.02:e.key==='ArrowDown'?.02:0;
      if(e.shiftKey){
        draft.w=clamp(draft.w+dx,.02,1-draft.x);
        draft.h=clamp(draft.h+dy,.02,1-draft.y);
      }else{
        draft.x=clamp(draft.x+dx,0,1-draft.w);
        draft.y=clamp(draft.y+dy,0,1-draft.h);
      }
      place(outline,draft);
      actions.hidden=outline.hidden=false;
      if(!dx&&!dy)select.focus();
    });
    select.onchange=()=>add.disabled=!select.value;
    add.onclick=()=>{
      if(!draft||origin||!select.value||tags.length>=12)return;
      tags.push({item:select.value,...draft});
      clear();
      draw();
      frame.focus({preventScroll:true});
    };
    cancel.onclick=()=>{clear();frame.focus({preventScroll:true})};
    image.onerror=()=>{status.textContent=t('Choose an image file.')};
    return {
      reset(src){
        clear();
        tags.length=0;
        draw();
        if(src)image.src=src;
        else image.removeAttribute('src');
      },
      cancel(){
        if(!draft)return false;
        cancel.click();
        return true;
      },
      complete(){
        if(!draft)return true;
        status.textContent=t('Choose a menu item');
        select.focus();
        return false;
      },
      tags
    };
  }

  function photos(form){
    const dialog=form.closest('dialog');
    for(const node of form.querySelectorAll('strong,p,label,button,option:not([data-tag])')){
      if(node.firstChild?.nodeType===Node.TEXT_NODE)node.firstChild.data=t(node.firstChild.data);
    }
    for(const node of form.querySelectorAll('[aria-label]'))node.setAttribute('aria-label',t(node.getAttribute('aria-label')));
    form.elements.caption.placeholder=t(form.elements.caption.placeholder);
    const status=dialog.querySelector('.photo-status');
    const pick=dialog.querySelector('[data-pick-photos]');
    const close=dialog.querySelector('[data-reader-close]');
    const input=dialog.querySelector('input[type=file]');
    const choices=form.querySelector('.photo-choices');
    const upload=form.querySelector('[type=submit]');
    const fields=form.querySelector('fieldset');
    const caption=form.elements.caption;
    const host=fields.querySelector('[data-region-editor]');
    const tags=host&&editor(host,status);
    const resetRating=rating(form,status);
    let queue=[];
    function show(){
      choices.replaceChildren();
      const single=queue.length===1;
      caption.parentElement.hidden=!single;
      form.hidden=queue.length===0;
      if(host){
        host.hidden=!single;
        fields.querySelector('[data-tag-many]').hidden=single;
        tags.reset(single?queue[0].url:null);
      }
      if(!host||!single)for(const entry of queue)choices.append(preview(entry.url));
    }
    function discard(){
      for(const entry of queue)URL.revokeObjectURL(entry.url);
      queue=[];
      caption.value='';
      resetRating();
      show();
    }
    pick.disabled=false;
    pick.onclick=()=>input.click();
    input.addEventListener('change',()=>{
      const files=Array.from(input.files);
      input.value='';
      if(!files.length||fields.disabled)return;
      status.textContent=validate(files);
      if(status.textContent)return;
      discard();
      queue=files.map(file=>({file,url:URL.createObjectURL(file),id:uploadId()}));
      show();
      form.scrollIntoView({block:'nearest',behavior:'instant'});
    });
    dialog.addEventListener('cancel',e=>{
      if(fields.disabled||tags?.cancel())e.preventDefault();
    });
    dialog.addEventListener('close',()=>{
      discard();
      status.textContent='';
      if(location.hash==='#add-photos')history.replaceState(history.state,'',location.pathname+location.search+'#photos');
    });
    form.querySelector('[data-photo-cancel]').onclick=()=>{discard();pick.focus()};
    form.addEventListener('submit',async event=>{
      event.preventDefault();
      if(fields.disabled||!queue.length||tags&&!tags.complete())return;
      pick.disabled=fields.disabled=close.disabled=true;
      dialog.setAttribute('aria-busy','true');
      upload.textContent=t('Uploading…');
      status.textContent='';
      const single=queue.length===1;
      const count=queue.length;
      try{
        while(queue.length){
          const data=new FormData();
          data.set('uploadId',queue[0].id);
          data.set('file',queue[0].file);
          if(single&&caption.value.trim())data.set('caption',caption.value.trim());
          if(form.elements.stars.value)data.set('stars',form.elements.stars.value);
          if(single&&tags?.tags.length)data.set('tags',JSON.stringify(tags.tags));
          const response=await fetch(form.action,{method:'POST',mode:'same-origin',redirect:'error',body:data});
          if(!response.ok){
            const message=({413:'Photos can be up to 15 MB.',429:'That is as many photos as one day allows. Please try again tomorrow.',401:'Please sign in again.',403:'Verify your email address.'})[response.status];
            throw new Error(t(message||'The photo could not be uploaded. Please try again.'));
          }
          URL.revokeObjectURL(queue.shift().url);
        }
        dialog.close();
        if(location.protocol==='http:'||location.protocol==='https:'){
          history.replaceState(history.state,'','#add-photos');
          location.reload();
        }
      } catch(error){
        // Already saved files must never be sent again. A failed single upload
        // keeps its caption, stars and tags so the reader can retry as-is.
        if(queue.length!==count)show();
        status.textContent=error.name==='Error'?error.message:t('The photo could not be uploaded. Please try again.');
      } finally{
        pick.disabled=fields.disabled=close.disabled=false;
        dialog.removeAttribute('aria-busy');
        upload.textContent=t('Upload photo');
      }
    });
  }

  function review(form){
    const field=form.querySelector('input[name=photos]');
    const grid=form.querySelector('.review-attachments');
    if(!field||!grid)return;
    const status=form.querySelector('[role=status]');
    const saved=[...grid.querySelectorAll('[data-attached]')];
    const pending=new Map();
    rating(form,status);
    const picker=button(t('Add photos'),t('Add photos'),()=>field.click());
    const pickerRow=document.createElement('div');
    pickerRow.className='review-file-picker';
    const hint=document.createElement('small');
    hint.textContent=t('Up to five photos · 15 MB each');
    const label=field.closest('label');
    (label||field).before(pickerRow);
    (label||field).hidden=true;
    pickerRow.append(picker,hint);
    function count(){
      return saved.filter(node=>!node.hidden).length+pending.size;
    }
    function update(){
      picker.disabled=field.disabled=count()>=5;
      status.textContent='';
    }
    for(const node of saved)node.querySelector('button').onclick=()=>{node.hidden=true;update()};
    field.addEventListener('change',()=>{
      const files=Array.from(field.files);
      field.value='';
      if(!files.length)return;
      const error=validate(files) || (count()+files.length>5?'Choose up to five photos per review.':'');
      if(error){status.textContent=t(error);return}
      for(const file of files){
        const url=URL.createObjectURL(file);
        const box=document.createElement('div');
        const remove=button(t('Remove')+' '+file.name,'×',()=>{
          pending.delete(url);
          URL.revokeObjectURL(url);
          box.remove();
          update();
        });
        pending.set(url,{file,id:uploadId()});
        box.append(preview(url),remove);
        grid.append(box);
      }
      update();
    });
    form.addEventListener('formdata',event=>{
      const data=event.formData;
      data.set('removePhotoIds',JSON.stringify(saved.filter(node=>node.hidden).map(node=>Number(node.dataset.attached))));
      data.delete('photos');
      for(const {file,id} of pending.values()){
        data.append('uploadId',id);
        data.append('photos',file);
      }
    });
    update();
    return ()=>{
      for(const url of pending.keys())URL.revokeObjectURL(url);
      pending.clear();
    };
  }

  // The per-dish dialog creates its form only when the reader opens a dish.
  window.cpReviewAttachments=review;
  window.cpReviewScore=(node,value)=>{
    if(!node||!Number.isFinite(value)||value<=0)return;
    const stars=document.createElement('span');
    stars.className='review-stars';
    stars.setAttribute('aria-hidden','true');
    stars.style.setProperty('--score',Math.min(100,20*value)+'%');
    stars.textContent='★★★★★';
    node.prepend(stars);
  };
  const summary=document.querySelector('#reviews .review-summary');
  if(summary)window.cpReviewScore(summary,Number(summary.dataset.average));
  for(const time of document.querySelectorAll('#reviews article time')){
    const when=new Date(time.dateTime);
    if(Number.isFinite(when.getTime()))time.textContent=when.toLocaleDateString(document.documentElement.lang||'en');
  }
  for(const form of document.querySelectorAll('.reader-library form[data-request=photo]'))photos(form);
  for(const form of document.querySelectorAll('form[data-request=review]'))review(form);
})();
