'use strict';
(()=>{
  const form=document.querySelector('form[data-request="pin"]');
  if(!form)return;
  const t=window.cpLabel||((s)=>s);
  const status=form.querySelector('[role=status]');
  const make=(tag,cls,text)=>{
    const e=document.createElement(tag);
    if(cls)e.className=cls;
    if(text)e.textContent=t(text);
    return e;
  };
  function safe(raw){
    if(typeof raw!=='string'||!raw.trim())return '';
    try{
      const u=new URL(raw,location.href);
      if(/^https?:$/.test(u.protocol)&&!u.username&&!u.password)return u.href;
    }catch{}
    return '';
  }
  // Never insert author-supplied HTML into the live DOM. Rebuild supported
  // elements in a detached template and drop attributes outside the allowlist.
  function clean(html){
    const template=make('template');
    template.innerHTML=html;
    const output=make('div');
    function visit(from,dest,depth){
      if(depth>64)return;
      for(const node of from.childNodes){
        if(node.nodeType===3){dest.append(node.data);continue;}
        if(node.nodeType!==1)continue;
        const tag=node.localName;
        if(/^(script|style|iframe|svg|math|noscript|template|object|form|embed|audio|video)$/.test(tag))continue;
        if(!/^(p|br|h[1-6]|b|i|em|strong|div|blockquote|ol|ul|li|s|strike|u|a|code|pre|figure|figcaption|img|hr|sub|sup|cite|table|tbody|thead|tr|th|td)$/.test(tag)){
          visit(node,dest,depth+1);continue;
        }
        const el=make(tag);
        if(tag==='img'||tag==='a'){
          const attr=tag==='img'?'src':'href';
          const url=safe(node.getAttribute(attr));
          if(!url){if(tag==='a')visit(node,dest,depth+1);continue;}
          el.setAttribute(attr,url);
          if(tag==='img'){el.alt=node.getAttribute('alt')||'';el.loading='lazy';el.referrerPolicy='no-referrer';}
        }
        if(tag==='cite'&&safe(node.dataset.ref))el.dataset.ref=node.dataset.ref;
        visit(node,el,depth+1);
        dest.append(el);
      }
    }
    visit(template.content,output,0);
    return output;
  }
  let uploading=0;
  function editor(area){
    const label=area.closest('label');
    const title=label.textContent.slice(0,label.textContent.length-area.textContent.length).trim();
    const wrap=make('div','rich-editor');
    const bar=make('div','editor-actions');
    bar.setAttribute('role','toolbar');
    bar.setAttribute('aria-label',t('Text formatting'));
    const content=make('div','rich-body copy');
    content.contentEditable='true';
    content.setAttribute('role','textbox');
    content.setAttribute('aria-label',title);
    content.setAttribute('aria-multiline','true');
    const render=()=>content.replaceChildren(...Array.from(clean(area.value).childNodes));
    render();
    const sync=()=>{
      const cleaned=clean(content.innerHTML);
      area.value=cleaned.textContent.trim()||cleaned.querySelector('img')?cleaned.innerHTML:'';
      area.dispatchEvent(new Event('input',{bubbles:true}));
    };
    let cursor;
    function remember(){
      const sel=getSelection();
      if(sel.rangeCount&&content.contains(sel.getRangeAt(0).commonAncestorContainer))cursor=sel.getRangeAt(0).cloneRange();
    }
    function focus(){
      content.focus();
      if(cursor&&content.contains(cursor.commonAncestorContainer)){
        const sel=getSelection();sel.removeAllRanges();sel.addRange(cursor);
      }
    }
    function command(name,value){
      focus();
      document.execCommand(name,false,value);
      remember();sync();
    }
    function button(name,action,caption=name){
      const b=make('button','',caption);
      b.type='button';b.title=t(name);b.setAttribute('aria-label',t(name));
      b.addEventListener('mousedown',e=>e.preventDefault());
      b.addEventListener('click',action);bar.append(b);return b;
    }
    for(const [cmd,name,caption,value] of [
      ['bold','Bold','B'],['italic','Italic','I'],['strikeThrough','Strikethrough','S'],
      ['formatBlock','Heading','H2','H2'],['formatBlock','Paragraph','¶','P'],
      ['insertUnorderedList','Bullet list','• List'],['insertOrderedList','Numbered list','1. List'],
      ['formatBlock','Quote','❝','blockquote'],['unlink','Remove link','Unlink'],['undo','Undo','↶'],['redo','Redo','↷']
    ])button(name,()=>command(cmd,value),caption).dataset.command=cmd;
    button('Link',()=>{
      remember();const url=prompt(t('Link URL'),'https://');
      if(!url)return;
      if(!safe(url))return void(status.textContent=t('Check the URL.'));
      focus();
      if(getSelection().isCollapsed){
        const a=make('a');a.href=safe(url);a.textContent=url;command('insertHTML',a.outerHTML);
      }else command('createLink',safe(url));
    });
    async function upload(file,url){
      if(!file&&!url)return;
      if(file&&(!file.type.startsWith('image/')||file.size>15*1024*1024))return void(status.textContent=t('Choose an image up to 15 MB.'));
      if(url&&!safe(url))return void(status.textContent=t('Check the URL.'));
      remember();uploading++;status.textContent=t('Uploading image…');
      try{
        const body=new FormData();
        if(file)body.append('image',file);
        const res=await fetch(file?'/upload/uploadFile':'/upload/fetchUrl',{method:'POST',mode:'same-origin',...(file?{body}:{headers:{'content-type':'application/json'},body:JSON.stringify({url:safe(url)})})});
        if(!res.ok)throw Error();
        const result=await res.json();const src=safe(result.file?.url);
        if(!src||result.success!==1)throw Error();
        const img=make('img');img.src=src;img.alt=prompt(t('Image description'))||'';
        command('insertHTML',img.outerHTML+'<br>');status.textContent='';
      }catch{status.textContent=t('Image upload failed.');}
      finally{uploading--;}
    }
    const picker=make('input');picker.type='file';picker.accept='image/*';picker.hidden=true;
    picker.onchange=()=>{upload(picker.files[0]);picker.value='';};
    button('Image',()=>{remember();picker.click();});
    button('Image URL',()=>upload(null,prompt(t('Image URL'),'https://')));
    const source=button('HTML',()=>{
      if(uploading)return;
      area.hidden=!area.hidden;content.hidden=!area.hidden;
      source.setAttribute('aria-pressed',String(!area.hidden));
      for(const item of bar.children)if(item!==source)item.disabled=!area.hidden;
      if(area.hidden){render();content.focus();}else area.focus();
    });
    content.oninput=()=>{remember();sync();};
    content.onblur=remember;
    content.onkeydown=e=>{
      if((e.metaKey||e.ctrlKey)&&e.shiftKey&&e.key.toLowerCase()==='h'){e.preventDefault();command('formatBlock','H2');}
    };
    function insert(e){
      e.preventDefault();
      const c=e.clipboardData||e.dataTransfer;
      if(c.files.length){upload(c.files[0]);return;}
      const html=c.getData('text/html');
      if(html)command('insertHTML',clean(html).innerHTML);
      else command('insertText',c.getData('text/plain'));
    }
    content.onpaste=insert;content.ondrop=insert;
    content.ondragover=e=>e.preventDefault();
    area.hidden=true;
    area.id='source-'+area.name;
    label.htmlFor=area.id;
    label.after(wrap);
    wrap.append(bar,content,area,picker);
  }
  editor(form.elements.description);
  editor(form.elements.longFormSummary);
  const section=form.querySelector('.pin-location');
  const track=section.querySelector('[data-track]');
  const lat=form.elements.latitude,lon=form.elements.longitude;
  const hint=section.querySelector('[data-geo-help]'),draw=section.querySelector('[data-draw]');
  const label=track.querySelector('[data-track-label]'),url=track.querySelector('[data-track-url]'),estimated=track.querySelector('[data-estimated]');
  const points=JSON.parse(track.dataset.points);
  let map,pin,line,dirty=false,drawing=false;
  const valid=()=>Number.isFinite(lat.valueAsNumber)&&Number.isFinite(lon.valueAsNumber)&&lat.validity.valid&&lon.validity.valid;
  function updatePoint(center){
    if(!map)return;
    if(!valid()){if(pin)pin.remove();pin=null;return;}
    const position=[lat.valueAsNumber,lon.valueAsNumber];
    if(pin)pin.setLatLng(position);
    else pin=L.circleMarker(position,{radius:8,color:'#fff',weight:2,fillColor:'#174bba',fillOpacity:1}).addTo(map);
    if(center)map.setView(position,Math.max(map.getZoom(),12));
  }
  function trackView(){
    section.querySelector('[data-length]').textContent=points.length+' '+t('points');
    if(map){
      line?.remove();
      line=L.polyline(points,{weight:4,color:'#b43256'}).addTo(map);
    }
  }
  function choose(y,x){
    lat.value=y.toFixed(6);lon.value=x.toFixed(6);updatePoint(false);
  }
  function mode(on){
    drawing=on;draw.setAttribute('aria-pressed',String(on));
    draw.textContent=t(on?'Finish drawing':'Draw track');
    hint.textContent=t(on?'Click the map to add points in travel order.':'Select a point on the map or enter coordinates.');
  }
  async function open(){
    if(!section.open)return;
    if(map){map.invalidateSize();return;}
    try{
      await window.cpMaps.load();
      if(map)return;
      map=window.cpMaps.create(section.querySelector('.edit-map'));
      updatePoint(true);trackView();
      if(points.length>1)map.fitBounds(line.getBounds(),{padding:[20,20]});
      map.on('click',e=>{
        const p=e.latlng.wrap();
        if(!drawing){choose(p.lat,p.lng);return;}
        if(points.length>=5000)return void(hint.textContent=t('Track limit reached.'));
        const previous=points.at(-1)?.[1]??p.lng;
        const x=p.lng+360*Math.round((previous-p.lng)/360);
        if(Math.abs(x)>540)return void(hint.textContent=t('Track crosses too many world copies.'));
        points.push([+p.lat.toFixed(6),+x.toFixed(6)]);
        dirty=true;trackView();
      });
    }catch{hint.textContent=t('Map unavailable. Enter coordinates manually.');}
  }
  section.addEventListener('toggle',open);
  lat.onchange=lon.onchange=()=>updatePoint(true);
  section.querySelector('[data-geolocate]').onclick=()=>{
    if(!navigator.geolocation){hint.textContent=t('Location is unavailable.');return;}
    navigator.geolocation.getCurrentPosition(({coords})=>{choose(coords.latitude,coords.longitude);updatePoint(true);},()=>hint.textContent=t('Location is unavailable.'),{timeout:10000});
  };
  section.querySelector('[data-clear-point]').onclick=()=>{lat.value=lon.value='';updatePoint(false);};
  draw.onclick=()=>mode(!drawing);
  track.addEventListener('toggle',()=>{if(!track.open)mode(false);});
  track.addEventListener('input',()=>dirty=true);
  track.querySelector('[data-undo]').onclick=()=>{if(points.length){points.pop();dirty=true;trackView();}};
  track.querySelector('[data-clear-track]').onclick=()=>{if(points.length&&confirm(t('Clear this track?'))){points.length=0;dirty=true;trackView();}};
  trackView();
  form.pinExtras=body=>{
    if(uploading){status.textContent=t('Wait for the image upload to finish.');return false;}
    if(lat.value||lon.value){
      if(!valid()){section.open=true;hint.textContent=t('Enter both latitude and longitude.');(!lat.value?lat:lon).focus();return false;}
    }
    if('latitude' in body||'longitude' in body){
      body.latitude=lat.value?lat.valueAsNumber:null;body.longitude=lon.value?lon.valueAsNumber:null;
    }
    if(dirty){
      if(points.length===1){section.open=track.open=true;hint.textContent=t('Add another point or clear the track.');return false;}
      body.flightPath=points.length?{points,label:label.value.trim()||null,estimated:estimated.checked,sourceUrl:url.value.trim()||null}:null;
    }
    return true;
  };
})();
