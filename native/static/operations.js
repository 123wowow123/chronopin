'use strict';
(()=>{
 const el=id=>document.getElementById(id);
 async function request(name,body){
   const init={method:body?'POST':'GET',mode:'same-origin'};
   if(body){init.headers={'Content-Type':'application/json'};init.body=JSON.stringify(body);}
   const res=await fetch('/api/admin/'+name,init);
   if(!res.ok)throw Error(res.status===503?'Delivery or indexing is disabled.':'Request failed ('+res.status+').');
   return res.json();
 }
 function handle(id,target,fn){
   const node=el(id),status=el(target);
   if(!node)return;
   node.addEventListener(node.tagName==='FORM'?'submit':'click',async event=>{
     event.preventDefault();
     const button=event.submitter||node;
     if(button.disabled)return;
     button.disabled=true;
     try{status.textContent=await fn(node,button);}
     catch(e){status.textContent=e.message;}
     finally{button.disabled=false;}
   });
 }
 handle('test-digest','digest-result',async()=>confirm('Send a test email to your own account?')?(await request('weekly-digest',{})).message:'Canceled.');
 handle('activities','activity-result',async(node,button)=>{
   const cities=node.elements.cities.value.split(',').map(v=>v.trim()).filter(Boolean);
   const index=button.value==='index',dryRun=button.value!=='seed'&&!index;
   if(!dryRun&&!confirm(index?'Reindex all activity pins?':'Import missing activities for '+(cities.join(', ')||'all cities')+'?'))return 'Canceled.';
   const result=await request('activity-seed',{index,dryRun,cities:cities.length?cities:undefined});
   return JSON.stringify(result,null,2);
 });
 handle('wiki-queue','wiki-result',async node=>{
   const q=new URLSearchParams(new FormData(node));q.set('limit','25');
   const {sources,total}=await request('source-wikis?'+q);
   el('wiki-list').replaceChildren();
   for(const source of sources){
     const b=document.createElement('button');
     b.type='button';b.textContent=source.url;
     b.onclick=()=>{
       const fields=el('wiki-edit').elements;
       fields.url.value=source.url;
       fields.wiki.value=JSON.stringify({title:source.title||'',summary:'',body:'',tags:[]},null,2);
       fields.wiki.focus();
     };
     el('wiki-list').append(b);
   }
   return total+' sources pending';
 });
 handle('wiki-edit','wiki-result',async node=>{
   const fields=node.elements,rewrite=fields.rewrite.checked;
   const wiki=JSON.parse(fields.wiki.value);
   if(!wiki.parts&&(!wiki.title?.trim()||!wiki.body?.trim()))throw Error('Supply the title and body.');
   if(rewrite&&!confirm('Replace the existing wiki?'))return 'Canceled.';
   const result=await request('source-wikis',{rewrite,wikis:[{url:fields.url.value,wiki,generatedBy:'human:admin'}]});
   return result.results[0].status;
 });
})();
