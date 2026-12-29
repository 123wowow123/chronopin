'use strict';
(()=>{
  const el=id=>document.getElementById(id),queue=el('translation-source'),rows=el('translation-rows'),status=el('translation-status');
  const endpoint=table=>'/api/admin/'+(table==='pins'?'translations':table==='tips'?'pro-tip-translations':'content-translations');
  let version=0;
  function add(parent,tag,text){
    const node=document.createElement(tag);
    if(text!==undefined)node.textContent=text;
    parent.append(node);
    return node;
  }
  async function request(path,data){
    const options={mode:'same-origin'};
    if(data)Object.assign(options,{method:'POST',body:JSON.stringify(data),headers:{'Content-Type':'application/json'}});
    const result=await fetch(path,options);
    if(!result.ok)throw Error('Request failed ('+result.status+').');
    return result.json();
  }
  function editor(table,lang,row){
    const source=table==='pins'?Object.fromEntries(['title','description','longFormSummary','dateConfidenceReasoning','delayReasoning'].filter(k=>row[k]).map(k=>[k,row[k]])):
      table==='tips'?{tip:row.tip}:row.fields;
    const base={locale:lang,sourceHash:row.sourceHash};
    if(table==='pins')base.pinId=row.id;
    else if(table==='tips'){base.proTipId=row.proTipId;base.pinId=row.pinId;}
    else base.key=row.key;
    const panel=add(rows,'details');
    add(panel,'summary',(row.title||row.tip||JSON.stringify(row.key)).slice(0,128)+' · '+lang);
    const form=add(panel,'form'),fields=[];
    const changed=row.changed?.[lang];
    if(changed?.length)add(form,'p','Edited fields · '+changed.join(', '));
    for(const [key,value] of Object.entries(source)){
      if(value==null)continue;
      const structured=typeof value!=='string';
      const label=add(form,'label',key);
      add(label,'pre',structured?JSON.stringify(value,null,2):value);
      const area=add(label,'textarea');
      area.rows=structured?10:3;area.lang=lang;
      area.required=!(changed?.length&&!changed.includes(key));
      if(!area.required)area.placeholder='Leave blank to keep the current translation.';
      if(structured)area.value=JSON.stringify(value,null,2);
      fields.push({key,area,structured});
    }
    const save=add(form,'button','Save translation');
    const msg=add(form,'p');msg.setAttribute('role','status');
    form.onsubmit=async event=>{
      event.preventDefault();
      const words={};
      save.disabled=true;
      try{
        for(const {key,area,structured} of fields){
          if(!area.value&&!area.required)continue;
          words[key]=structured?JSON.parse(area.value):area.value;
        }
        const data=base.key?{...base,fields:words}:{...base,...words};
        const result=await request(endpoint(table),{table,translations:[data]});
        if(result.saved!==1)throw Error(result.skipped[0]?.reason||'Unable to save.');
        msg.textContent='Saved.';save.textContent='Saved';
      }catch(e){save.disabled=false;msg.textContent=e.message;}
    };
  }
  queue.onsubmit=async event=>{
    event.preventDefault();
    const current=++version,data=new FormData(queue);
    const table=data.get('table'),lang=data.get('locale');
    status.textContent='Loading…';rows.replaceChildren();
    try{
      const result=await request(endpoint(table)+'?'+new URLSearchParams(data)+'&limit=10');
      if(current!==version)return;
      const batch=result.pins||result.tips||result.rows;
      status.textContent=batch.length?(result.note||'Translate the text below.'):'No missing translations on this page.';
      for(const row of batch)editor(table,lang,row);
      const next=result.next??(batch.length===10?(result.pins?batch.at(-1).id:result.tips?batch.at(-1).proTipId:null):null);
      if(next!=null){
        const b=add(rows,'button','Next batch');
        b.onclick=()=>{queue.elements.after.value=next;queue.requestSubmit();};
      }
    }catch(e){status.textContent=e.message;}
  };
  queue.onchange=event=>{if(event.target.name!=='after'){++version;queue.elements.after.value=0;rows.replaceChildren();status.textContent='';}};
  el('translation-coverage').onclick=async()=>{
    const current=++version;
    rows.replaceChildren();status.textContent='Counting…';
    try{
      const result=await request(endpoint('content'));
      if(current!==version)return;
      for(const t of result.tables)add(rows,'p',t.name+' · '+t.complete+' of '+t.sources+' complete · '+t.due+' due');
      status.textContent='';
    }catch(e){status.textContent=e.message;}
  };
  el('translation-audit').onsubmit=async event=>{
    event.preventDefault();
    const report=el('translation-report');
    report.textContent='Checking…';
    try{
      const data=await request(endpoint('pins')+'/audit?'+new URLSearchParams(new FormData(event.target)));
      report.textContent=JSON.stringify(data.checks,null,2);
    }catch(e){report.textContent=e.message;}
  };
})();
