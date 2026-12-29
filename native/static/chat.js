(() => {
  const thread = document.getElementById('conversation');
  const form = document.getElementById('compose');
  const output = thread.querySelector('output');
  const url = '/api/messages/' + thread.dataset.user;
  const latest = pagePath('/messages?with=' + thread.dataset.user);
  async function update(button, path, method, data) {
    button.disabled = true;
    try {
      const res = await fetch(url + path, {
        method, headers: {'content-type':'application/json'}, body: JSON.stringify(data)
      });
      if (!res.ok) {
        const error = await res.json().catch(() => ({}));
        output.textContent = error.message || 'Could not save. Please try again.';
        return;
      }
      if (path.endsWith('/report')) output.textContent = 'Report submitted.';
      else location.assign(latest);
    } catch {
      output.textContent = 'Check your connection and try again.';
    } finally {
      button.disabled = false;
    }
  }
  if (!new URLSearchParams(location.search).has('before')) {
    fetch(url + '/read', {method:'POST'}).catch(() => {});
  }
  const preview=document.querySelector('#reply-preview');
  const uploaded=new Map();
  let replyToId=null;
  preview.querySelector('button').onclick=()=>{preview.hidden=true;replyToId=null;};
  form.addEventListener('submit', async event => {
    event.preventDefault();
    const button=form.querySelector('[type=submit]');
    if(button.disabled)return;
    const body=form.querySelector('textarea').value.trim();
    const files=[...form.querySelector('[type=file]').files];
    if(!body&&!files.length){output.textContent='Write a message or add photos.';return;}
    if(files.length>10||files.some(f=>f.size>15*1024*1024)){output.textContent='Choose up to ten images of 15 MB each.';return;}
    button.disabled=true;
    const images=[];
    try{
      for(const [index,file] of files.entries()){
        output.textContent='Uploading '+(index+1)+' of '+files.length+'…';
        if(!uploaded.has(file)){
          const data=new FormData();data.append('file',file);
          const res=await fetch('/api/messages/media',{method:'POST',mode:'same-origin',body:data});
          if(!res.ok)throw Error();
          uploaded.set(file,(await res.json()).name);
        }
        images.push(uploaded.get(file));
      }
      output.textContent='Sending…';
      const listingId=Number(new URLSearchParams(location.search).get('listing'));
      await update(button,'','POST',{body,images,replyToId,listingId:listingId>0?listingId:null});
    }catch{output.textContent='Unable to upload photos. Try again.';}
    finally{button.disabled=false;}
  });
  thread.addEventListener('click', event => {
    const button = event.target.closest('button[data-action]');
    if (!button) return;
    if(button.dataset.action==='Reply'){
      replyToId=Number(button.dataset.id);
      preview.querySelector('span').textContent=button.closest('article').querySelector('p').textContent.slice(0,140);
      preview.hidden=false;
      form.querySelector('textarea').focus();
      return;
    }
    const path = '/' + button.dataset.id;
    if (button.dataset.action === 'Unsend') {
      if (confirm('Remove this message for both people?')) update(button, path, 'DELETE');
    } else {
      const reason = prompt('Reason for reporting this message (spam, harassment, misleading, other)');
      if (!reason) return;
      if (!['spam','harassment','misleading','other'].includes(reason)) {
        output.textContent = 'Choose spam, harassment, misleading or other.';
        return;
      }
      update(button, path + '/report', 'POST', {reason});
    }
  });
})();
