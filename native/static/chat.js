(() => {
  const thread = document.getElementById('conversation');
  const form = document.getElementById('compose');
  const inbox = document.getElementById('chat-inbox');
  if (!inbox && !thread) return;
  const peer = Number(thread?.dataset.user);
  const params = new URLSearchParams(location.search);
  const earlier = params.has('before');
  const url = thread ? '/api/messages/' + peer : '/api/messages';
  const query = new URLSearchParams();
  const key = thread ? 'before' : 'limit';
  if (params.has(key)) query.set(key, params.get(key));
  const element = (tag, text = '') => {
    const node = document.createElement(tag);
    node.textContent = text;
    return node;
  };
  const summary = m => m.unsent ? 'Message removed' : m.body || 'Photo attachment';
  function showInbox(data) {
    const rows = [element('h2', 'Inbox · ' + data.unreadCount + ' unread')];
    if (!data.conversations.length) rows.push(element('p', 'No messages yet.'));
    for (const c of data.conversations) {
      const row = element('article');
      const link = element('a', c.other.userName);
      link.href = pagePath('/messages?with=' + c.other.id);
      row.append(link, c.unread ? ' · Unread' : '', element('p', summary(c.lastMessage)));
      rows.push(row);
    }
    inbox.replaceChildren(...rows);
  }
  function message(m, data) {
    const mine = m.senderId !== peer;
    const row = element('article');
    row.append(element('strong', mine ? 'You' : data.with.userName), ' ', element('time', m.utcCreatedDateTime));
    if (m.replyTo) row.append(element('blockquote', summary(m.replyTo)));
    row.append(element('p', summary(m)));
    if (m.unsent) return row;
    for (const file of (m.images || []).slice(0,10)) {
      if (!thread.dataset.images || !file.startsWith('message/') || file.includes('..') || file.includes('\\')) continue;
      const link = element('a'), img = element('img');
      link.rel = 'noreferrer';
      link.target = '_blank';
      img.loading = 'lazy';
      img.alt = 'Message attachment';
      link.href = img.src = thread.dataset.images + file.slice(8).split('/').map(encodeURIComponent).join('/');
      link.append(img);
      row.append(link);
    }
    for (const action of ['Reply', mine ? 'Unsend' : 'Report']) {
      const button = element('button', action);
      button.type = 'button';
      button.dataset.id = m.id;
      button.dataset.action = action;
      row.append(button);
    }
    if (mine && m.id <= data.otherLastReadMessageId) row.append(element('small', ' Read'));
    return row;
  }
  let lastRead = 0;
  function showThread(data) {
    if (data.with.id !== peer) return;
    const list = document.getElementById('chat-list');
    const pagination = document.getElementById('chat-pagination');
    if (data.blocked) {
      list.replaceChildren(element('p', 'This conversation is blocked.'));
      pagination.replaceChildren();
      form.hidden = true;
      return;
    }
    form.hidden = false;
    const rows = data.messages.map(m => message(m, data));
    // Keep unchanged nodes in place so read receipts don't reload images.
    for (const [i, row] of rows.entries()) {
      const existing = list.children[i];
      if (!existing) list.append(row);
      else if (!existing.isEqualNode(row)) existing.replaceWith(row);
    }
    while (list.children.length > rows.length) list.lastElementChild.remove();
    pagination.replaceChildren();
    if (data.hasMore && rows.length) {
      const link = element('a','Earlier messages');
      const next = new URLSearchParams(params);
      next.set('before', data.messages[0].id);
      link.href = pagePath('/messages?' + next);
      pagination.append(' · ',link);
    }
    const latest = data.messages.at(-1);
    if (!earlier && !document.hidden && latest?.senderId === peer && latest.id > lastRead) {
      lastRead = latest.id;
      fetch(url + '/read', {method:'POST'}).then(res => {
        if (!res.ok && lastRead === latest.id) lastRead = 0;
      }).catch(() => { if (lastRead === latest.id) lastRead = 0; });
    }
  }
  // Events are invalidations. Re-read the authorized page, including quotes,
  // on reconnect and after unsends. Never replace the composer or search box.
  let queued = false, loading = false, stream;
  async function refresh() {
    queued = true;
    if (loading) return;
    loading = true;
    try {
      while (queued) {
        queued = false;
        const res = await fetch(url + (query.size ? '?' + query : ''), {cache:'no-store'});
        if (!res.ok) return;
        const data = await res.json();
        if (!queued) (inbox ? showInbox : showThread)(data);
      }
    } catch {
      // Preserve the existing page while offline.
    } finally {
      loading = false;
    }
  }
  function connect() {
    if (!window.EventSource) { refresh(); return; }
    stream = new EventSource('/api/live');
    stream.addEventListener('open', refresh);
    stream.addEventListener('messages', refresh);
    stream.addEventListener('dm', event => {
      let data;
      try { data = JSON.parse(event.data); } catch { return; }
      if (inbox || data?.with?.id === peer || (data?.kind === 'read' && data.userId === peer)) {
        if (thread && data?.message?.unsent && data.message.id === replyToId)
          preview.querySelector('span').textContent = 'Message removed';
        refresh();
      }
    });
  }
  addEventListener('pagehide', () => stream?.close());
  addEventListener('pageshow', event => { if (event.persisted) connect(); });
  document.addEventListener('visibilitychange', () => { if (!document.hidden) refresh(); });
  if (inbox) { connect(); return; }
  const output = thread.querySelector('output');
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
      else refresh();
      return true;
    } catch {
      output.textContent = 'Check your connection and try again.';
    } finally {
      button.disabled = false;
    }
  }
  const preview=document.querySelector('#reply-preview');
  const uploaded=new Map();
  let replyToId=null;
  connect();
  preview.querySelector('button').onclick=()=>{preview.hidden=true;replyToId=null;};
  form.addEventListener('submit', async event => {
    event.preventDefault();
    const button=form.querySelector('[type=submit]');
    if(button.disabled || form.hidden)return;
    const input=form.querySelector('textarea'), picker=form.querySelector('[type=file]');
    const draft=input.value, body=draft.trim(), reply=replyToId;
    const files=[...picker.files];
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
      if (await update(button,'','POST',{body,images,replyToId:reply,listingId:listingId>0?listingId:null})) {
        if (input.value === draft) input.value='';
        if (files.length === picker.files.length && files.every((f,i)=>f===picker.files[i])) picker.value='';
        if (replyToId === reply) {preview.hidden=true;replyToId=null;}
        uploaded.clear();
        output.textContent=earlier ? 'Sent. Open Latest messages to view it.' : 'Sent.';
      }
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
