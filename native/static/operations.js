'use strict';
(()=>{
 const el=id=>document.getElementById(id);
 async function request(name,body,method){
   const init={method:method||(body?'POST':'GET'),mode:'same-origin'};
   if(body){init.headers={'Content-Type':'application/json'};init.body=JSON.stringify(body);}
   const res=await fetch('/api/admin/'+name,init);
   if(!res.ok)throw Error(res.status===503?'The requested service is unavailable.':'Request failed ('+res.status+').');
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
 function productInput({id,pins,children,...product}){
   if(children?.length)product.children=children.map(productInput);
   return product;
 }
 handle('hub-find','hub-result',async form=>{
   const editor=el('hub-save');
   editor.hidden=true;
   const company=form.elements.company.value;
   const {hubPinId,tree}=await request('company-hub?'+new URLSearchParams({company}));
   editor.elements.company.value=tree.companyName;
   editor.elements.hubPinId.value=hubPinId||'';
   editor.elements.products.value=JSON.stringify(tree.products.map(productInput),null,2);
   editor.hidden=false;
   return tree.products.length+' top-level products';
 });
 handle('hub-save','hub-result',async form=>{
   const {company,hubPinId,products}=form.elements;
   const list=JSON.parse(products.value);
   if(!Array.isArray(list))throw Error('Enter the complete product list as an array.');
   if(!confirm('Replace all products of '+company.value+'? This removes existing product translations.'))return 'Canceled.';
   const {tree}=await request('company-hub',{company:company.value,hubPinId:Number(hubPinId.value),products:list},'PUT');
   products.value=JSON.stringify(tree.products.map(productInput),null,2);
   return 'Saved '+tree.products.length+' top-level products.';
 });
 handle('sector-status','sector-result',async()=>JSON.stringify(await request('conflicts'),null,2));
 handle('sector-refresh','sector-result',async form=>{
   const steps=new FormData(form).getAll('steps');
   if(!steps.length)throw Error('Choose a refresh step.');
   if(!confirm('Refresh '+steps.join(', ')+'?'))return 'Canceled.';
   return JSON.stringify(await request('conflicts',{steps}),null,2);
 });
 handle('sector-edit','sector-result',async form=>{
   const data=JSON.parse(form.elements.edits.value);
   if(!confirm('Apply these sector corrections and rebuild affected wikis?'))return 'Canceled.';
   return JSON.stringify(await request('conflicts',data,'PUT'),null,2);
 });
})();
