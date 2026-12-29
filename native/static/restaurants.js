'use strict';
const catalog=document.getElementById('catalog'),record=document.getElementById('record'),
  records=document.getElementById('records'),feedback=document.getElementById('feedback'),
  archive=document.getElementById('archive'),seed=document.getElementById('seed');
let current=null,offset=0,loading=0;
const endpoint=()=>'/api/admin/restaurant-'+catalog.elements.kind.value;
const specials=()=>catalog.elements.kind.value==='specials';
async function request(url,method='GET',body){
  const res=await fetch(url,{mode:'same-origin',method,headers:{'Content-Type':'application/json'},body:JSON.stringify(body)});
  if(!res.ok)throw Error(res.status===409?'This source exists or the record changed. Reload the latest revision.':res.status===400?'Check the profile fields, sources, image credits and region.':'Request failed ('+res.status+').');
  return res.json();
}
function edit(row){
  current=row;
  const source='https://example.org/',checkedAt=new Date().toISOString().slice(0,10);
  const profile=row?.profile||(specials()?{pinSourceUrl:source,name:'',checkedAt,menus:[],specials:[]}:
    {pinSourceUrl:source,details:{pinSourceUrl:source,name:'',checkedAt,websiteUrl:null,phone:null,openingHours:[]}});
  record.hidden=false;
  document.getElementById('venue-region').hidden=!specials();
  record.elements.regionSlug.value=row?.regionSlug||catalog.elements.region.value;
  record.elements.profile.value=JSON.stringify(profile,null,2);
  record.elements.enabled.checked=row?.enabled??false;
  record.querySelector('h2').textContent=row?'Record '+row.id+' · revision '+row.revision:'New record';
  archive.hidden=!row?.enabled;
  record.elements.profile.focus();
}
async function list(){
  const pending=++loading;
  records.replaceChildren();
  feedback.textContent='Loading…';
  const q=new URLSearchParams({limit:50,offset});
  if(catalog.elements.region.value)q.set('region',catalog.elements.region.value);
  try{
    const data=await request(endpoint()+'?'+q);
    if(pending!==loading)return;
    const rows=data.content||data.venues;
    const table=document.createElement('table');
    for(const row of rows){
      const tr=table.insertRow(),button=document.createElement('button');
      button.textContent='Edit '+row.id;
      button.onclick=()=>edit(row);
      tr.insertCell().append(button);
      tr.insertCell().textContent=row.profile.pinSourceUrl;
      tr.insertCell().textContent=row.enabled?'Published':'Archived';
    }
    records.append(table);
    if(!specials())for(const delta of [-50,50]){
      if(delta<0?!offset:rows.length<50)continue;
      const b=document.createElement('button');
      b.textContent=delta<0?'Previous':'Next';
      b.onclick=()=>{offset+=delta;list();};
      records.append(b);
    }
    feedback.textContent=rows.length?'':'No matches.';
  }catch(e){feedback.textContent=e.message;}
}
function reset(){offset=0;record.hidden=true;current=null;list();}
catalog.onsubmit=e=>{e.preventDefault();reset();};
catalog.elements.kind.onchange=reset;
document.getElementById('new-record').onclick=()=>edit(null);
async function save(remove){
  if(remove&&!confirm('Archive this record?'))return;
  const url=endpoint(),body={revision:current?.revision};
  if(!remove){
    try{body.profile=JSON.parse(record.elements.profile.value);}catch{feedback.textContent='Invalid JSON.';return;}
    body.enabled=record.elements.enabled.checked;
    if(specials())body.regionSlug=record.elements.regionSlug.value.trim()||null;
  }
  const edited=current;
  record.querySelectorAll('button').forEach(button=>button.disabled=true);
  try{
    const row=await request(url+(edited?'/'+edited.id:''),remove?'DELETE':edited?'PUT':'POST',body);
    if(url===endpoint()&&current===edited){await list();edit(row);feedback.textContent='Saved revision '+row.revision+'.';}
  }catch(e){feedback.textContent=e.message;}
  finally{record.querySelectorAll('button').forEach(button=>button.disabled=false);}
}
record.onsubmit=e=>{e.preventDefault();save(false);};
archive.onclick=()=>save(true);
seed.onsubmit=async e=>{
  e.preventDefault();
  const dryRun=e.submitter?.value!=='import',regions=seed.elements.regions.value.split(',').map(s=>s.trim()).filter(Boolean);
  if(!dryRun&&!confirm('Import missing records for '+(regions.join(', ')||'all regions')+'?'))return;
  const result=document.getElementById('result');
  result.textContent='Working…';
  seed.querySelectorAll('button').forEach(button=>button.disabled=true);
  try{
    const data=await request('/api/admin/restaurant-seed','POST',{dryRun,regions:regions.length?regions:undefined,specials:seed.elements.specials.checked,userId:seed.elements.userId.valueAsNumber||undefined});
    result.textContent=JSON.stringify(data,null,2);
    if(!dryRun)list();
  }catch(e){result.textContent=e.message;}
  finally{seed.querySelectorAll('button').forEach(button=>button.disabled=false);}
};
list();
