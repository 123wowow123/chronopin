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
  function clean(html,blocks=null,serializing=false){
    const template=make('template');
    template.innerHTML=html;
    const output=template.content.ownerDocument.createElement('div');
    let unsupported=false;
    function visit(from,dest,depth){
      if(depth>64){unsupported=true;return;}
      for(const node of from.childNodes){
        if(node.nodeType===3){dest.append(node.data);continue;}
        if(node.nodeType!==1)continue;
        const tag=node.localName;
        // The original block parser saved embedded media as iframe elements.
        // Keep those bytes in the editor's own map, never in the live page.
        if(blocks&&serializing&&tag==='span'&&blocks.has(node.dataset.savedBlock)){
          dest.append(blocks.get(node.dataset.savedBlock).cloneNode(true));continue;
        }
        if(blocks&&!serializing&&/^(iframe|video|audio)$/.test(tag)){
          const key=String(blocks.size);
          blocks.set(key,node.cloneNode(true));
          const pill=dest.ownerDocument.createElement('span');pill.className='saved-media';
          pill.contentEditable='false';pill.dataset.savedBlock=key;
          pill.textContent='▸ '+(node.title||node.getAttribute('src')||tag);
          dest.append(pill);continue;
        }
        if(/^(script|style|iframe|svg|math|noscript|template|object|form|embed|audio|video)$/.test(tag)){unsupported=true;continue;}
        if(!/^(p|br|h[1-6]|b|i|em|strong|div|blockquote|ol|ul|li|s|strike|u|a|code|pre|figure|figcaption|img|hr|sub|sup|cite|table|caption|tbody|thead|tfoot|tr|th|td|del|ins|span|mark|small|abbr|details|summary|dl|dt|dd)$/.test(tag)){
          unsupported=true;visit(node,dest,depth+1);continue;
        }
        const el=dest.ownerDocument.createElement(tag);
        if(tag==='img'||tag==='a'){
          const attr=tag==='img'?'src':'href',raw=node.getAttribute(attr);
          const relative=raw&&/^([#?]|\/(?![\/\\])|\.\.?\/)/.test(raw)&&!/[\u0000-\u001f\\]/.test(raw);
          if(!safe(raw)&&!relative&&!(tag==='a'&&/^mailto:[^\s]+$/i.test(raw))){
            unsupported=true;if(tag==='a')visit(node,dest,depth+1);continue;
          }
          el.setAttribute(attr,raw);
          if(tag==='img'){el.alt=node.getAttribute('alt')||'';el.loading='lazy';el.referrerPolicy='no-referrer';}
          if(tag==='a'&&node.target==='_blank'){el.target='_blank';el.rel='noopener noreferrer';}
        }
        if(node.title)el.title=node.title;
        if(/^(td|th)$/.test(tag)){
          for(const attr of ['colspan','rowspan'])if(/^\d{1,4}$/.test(node.getAttribute(attr)))el.setAttribute(attr,node.getAttribute(attr));
          if(/^(row|col|rowgroup|colgroup)$/.test(node.scope))el.scope=node.scope;
        }
        if(tag==='ol'){
          if(node.hasAttribute('start'))el.start=node.start;
          if(node.reversed)el.reversed=true;
          if(/^[1aAiI]$/.test(node.type))el.type=node.type;
        }
        if(tag==='li'&&node.hasAttribute('value'))el.value=node.value;
        if(tag==='img')for(const attr of ['height','width'])if(/^\d{1,5}$/.test(node.getAttribute(attr)))el.setAttribute(attr,node.getAttribute(attr));
        if(tag==='cite'&&safe(node.dataset.ref)){
          el.dataset.ref=node.dataset.ref;
          if(!serializing){el.contentEditable='false';el.textContent='[ref]';el.title=node.dataset.ref;}
          else el.removeAttribute('title');
          dest.append(el);continue;
        }
        visit(node,el,depth+1);
        dest.append(el);
      }
    }
    visit(template.content,output,0);
    output.unsupported=unsupported;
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
    const blocks=new Map();
    const warning=make('p','source-warning','Some blocks require HTML mode. Keep editing here to preserve them.');
    const render=()=>{
      const next=new Map(),parsed=clean(area.value,next);
      warning.hidden=!parsed.unsupported;
      if(parsed.unsupported)return false;
      blocks.clear();for(const [key,value] of next)blocks.set(key,value);
      content.replaceChildren(...Array.from(parsed.childNodes));
      return true;
    };
    const sync=()=>{
      const cleaned=clean(content.innerHTML,blocks,true);
      area.value=cleaned.textContent.trim()||cleaned.querySelector('img,cite,iframe,video,audio,hr,table')?cleaned.innerHTML:'';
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
      ['formatBlock','Heading','H2','H2'],['formatBlock','Subheading','H3','H3'],['formatBlock','Minor heading','H4','H4'],
      ['formatBlock','Code block','Code','pre'],['removeFormat','Remove formatting','Tx'],['formatBlock','Paragraph','¶','P'],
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
    button('Table',()=>{
      const rows=Number(prompt(t('Rows'),'3')),cols=Number(prompt(t('Columns'),'3'));
      if(!Number.isInteger(rows)||!Number.isInteger(cols)||rows<1||cols<1||rows>50||cols>12)return;
      const table=make('table');
      for(let i=0;i<rows;i++){
        const row=table.insertRow();
        for(let j=0;j<cols;j++){
          const cell=make(i?'td':'th');if(!i)cell.scope='col';
          cell.textContent=i?'…':String(j+1);row.append(cell);
        }
      }
      command('insertHTML',table.outerHTML+'<p><br></p>');
    });
    button('Embed link',()=>{
      const url=prompt(t('Media URL'),'https://');
      if(!url)return;
      if(!safe(url))return void(status.textContent=t('Check the URL.'));
      const figure=make('figure'),link=make('a');
      link.href=safe(url);link.textContent=prompt(t('Media title'))||url;figure.append(link);
      command('insertHTML',figure.outerHTML+'<p><br></p>');
    });
    button('Cite',()=>{
      const urls=[...new Set([form.elements.sourceUrl.value,...Array.from(form.querySelectorAll('[data-set="references"] [data-key="url"]'),x=>x.value)].filter(v=>/^https?:\/\//i.test(v)&&safe(v)))];
      if(!urls.length)return void(status.textContent=t('Add a source URL or reference before citing it.'));
      const choice=urls.length===1?1:Number(prompt(urls.map((url,i)=>(i+1)+'. '+url).join('\n'),'1'));
      if(!urls[choice-1])return;
      const cite=make('cite');cite.contentEditable='false';cite.dataset.ref=urls[choice-1];cite.textContent='[ref]';cite.title=cite.dataset.ref;
      command('insertHTML',cite.outerHTML+' ');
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
      if(!area.hidden&&!render())return;
      area.hidden=!area.hidden;content.hidden=!area.hidden;
      source.setAttribute('aria-pressed',String(!area.hidden));
      for(const item of bar.children)if(item!==source)item.disabled=!area.hidden;
      cursor=null;if(area.hidden)content.focus();else area.focus();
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
    area.hidden=render();content.hidden=!area.hidden;
    source.setAttribute('aria-pressed',String(!area.hidden));
    for(const item of bar.children)if(item!==source)item.disabled=!area.hidden;
    area.id='source-'+area.name;
    label.htmlFor=area.id;
    label.after(wrap);
    wrap.append(bar,warning,content,area,picker);
  }
  editor(form.elements.description);
  editor(form.elements.longFormSummary);
  const quick=document.querySelector('[data-quick-pin]');
  if(quick){
    const fields=quick.querySelector('fieldset');
    const link=quick.querySelector('#quick-url');
    const note=quick.querySelector('#quick-note');
    const review=form.closest('.pin-review');
    function openEditor(data, message){
      const inputs=form.elements;
      inputs.sourceUrl.value=link.validity.valid ? link.value.trim() : '';
      inputs.title.value=data.title||'';
      if(Array.isArray(data.tags)) inputs.tags.value=data.tags.join(', ');
      // Treat both imported metadata and the user's note as plain text.
      const content=form.querySelector('.rich-body');
      content.textContent=[note.value.trim(),data.description].filter(Boolean).join('\n\n');
      content.dispatchEvent(new Event('input',{bubbles:true}));
      const published=new Date(data.utcStartDateTime);
      if(data.utcStartDateTime && Number.isFinite(published.getTime())){
        published.setMinutes(published.getMinutes()-published.getTimezoneOffset());
        inputs.utcStartDateTime.value=published.toISOString().slice(0,16);
      }
      quick.closest('[data-quick-start]').hidden=true;
      review.hidden=false;
      review.querySelector('[data-review-message]').textContent=t(message);
      inputs.title.focus();
    }
    quick.querySelector('[data-manual]').addEventListener('click',()=>openEditor({},'Enter the pin details before publishing.'));
    quick.querySelector('[type=submit]').disabled=false;
    quick.addEventListener('submit',async event=>{
      event.preventDefault();
      if(fields.disabled)return;
      const feedback=quick.querySelector('[role=status]');
      if(!/^https?:\/\//i.test(link.value.trim())){
        feedback.textContent=t('Use an HTTP or HTTPS link.');
        link.focus();
        return;
      }
      fields.disabled=true;
      feedback.textContent=t('Reading the link…');
      let data;
      try{
        const response=await fetch('/api/scrape',{method:'POST',mode:'same-origin',
          headers:{'Content-Type':'application/json'},
          body:JSON.stringify({url:link.value.trim(),note:note.value.trim()}),
          signal:AbortSignal.timeout(30000)});
        if(response.ok)data=await response.json();
      }catch{
        // A private or unavailable page can still be entered by hand.
      }
      openEditor(data||{},data?'Review the title and event date. The page date may be its publication date.':'Unable to read this link. Fill in the pin details before publishing.');
    });
  }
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
