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
  const messages = new Map();
  let popup, forwardDialog;
  function controls(row,id,mine) {
    row.dataset.message = id;
    row.dataset.mine = mine;
    const tools = element('span');
    tools.className = 'message-tools';
    for (const action of mine ? ['Menu','Reply'] : ['Reply','Menu']) {
      const button = element('button');
      button.type = 'button';
      button.dataset.id = id;
      button.dataset.action = action;
      button.title = action==='Menu' ? 'More actions' : 'Reply';
      button.setAttribute('aria-label',button.title);
      if (action==='Menu') {
        button.setAttribute('aria-expanded','false');
        button.setAttribute('aria-haspopup','menu');
      }
      const svg = document.createElementNS('http://www.w3.org/2000/svg','svg');
      svg.setAttribute('aria-hidden','true');
      svg.setAttribute('viewBox','0 0 24 24');
      svg.setAttribute('width','16');
      svg.setAttribute('height','16');
      const path = document.createElementNS(svg.namespaceURI,'path');
      path.setAttribute('d',action==='Menu' ?
        'M12 3a2 2 0 1 0 0 4 2 2 0 1 0 0-4M12 10a2 2 0 1 0 0 4 2 2 0 1 0 0-4M12 17a2 2 0 1 0 0 4 2 2 0 1 0 0-4' :
        'M4 10l6-6M4 10l6 6M4 10h9a7 7 0 0 1 7 7v2');
      svg.append(path);
      button.append(svg);
      tools.append(button);
    }
    const line=element('div'), content=element('div');
    line.className='message-line';
    content.className='message-content';
    content.append(...row.querySelectorAll(':scope > p,:scope > a'));
    if (mine) line.append(tools,content);
    else line.append(content,tools);
    row.append(line);
  }
  // Hydrate the server-rendered thread even if the live connection is offline.
  for (const row of thread?.querySelectorAll('#chat-list article') || []) {
    const reply=row.querySelector('[data-action=Reply]');
    if (!reply) continue;
    const mine=!!row.querySelector('[data-action=Unsend]');
    row.querySelectorAll('button[data-action]').forEach(button=>button.remove());
    controls(row,reply.dataset.id,mine);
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
    controls(row,m.id,mine);
    if (mine && m.id <= data.otherLastReadMessageId) row.append(element('small', ' Read'));
    return row;
  }
  let lastRead = 0;
  function showThread(data) {
    if (data.with.id !== peer) return;
    const list = document.getElementById('chat-list');
    const pagination = document.getElementById('chat-pagination');
    messages.clear();
    if (data.blocked) {
      popup?.close(false);
      forwardDialog?.close();
      list.replaceChildren(element('p', 'This conversation is blocked.'));
      pagination.replaceChildren();
      form.hidden = true;
      return;
    }
    form.hidden = false;
    for (const m of data.messages) if (!m.unsent) messages.set(m.id,m);
    if (forwardDialog && !messages.has(Number(forwardDialog.dataset.message))) forwardDialog.close();
    if (popup && !messages.has(popup.id)) popup.close(false);
    const rows = data.messages.map(m => message(m, data));
    // Keep unchanged nodes in place so read receipts don't reload images.
    for (const [i, row] of rows.entries()) {
      const existing = list.children[i];
      if (!existing) list.append(row);
      else if (!existing.isEqualNode(row)) {
        if (popup && existing.contains(popup.button)) popup.close(false);
        existing.replaceWith(row);
      }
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
    if (button.dataset.action==='Menu') {
      if (popup?.button===button) popup.close(true);
      else showMenu(button);
    }
  });
  function showMenu(button) {
    popup?.close(false);
    const mine=button.closest('article').dataset.mine==='true';
    const id=Number(button.dataset.id);
    if (!Number.isSafeInteger(id) || id<=0) return;
    const menu=element('div'), listeners=new AbortController(), signal=listeners.signal;
    menu.id='message-actions';
    menu.tabIndex=-1;
    menu.setAttribute('role','menu');
    menu.setAttribute('aria-label','More actions');
    document.body.append(menu);
    button.setAttribute('aria-controls',menu.id);
    button.setAttribute('aria-expanded','true');
    const state=popup={id,button,close};
    const observer=new ResizeObserver(position);
    observer.observe(menu);
    observer.observe(button);
    function close(restore=true) {
      if (popup!==state) return;
      popup=null;
      observer.disconnect();
      listeners.abort();
      button.removeAttribute('aria-controls');
      button.setAttribute('aria-expanded','false');
      menu.remove();
      if (restore && button.isConnected) button.focus({preventScroll:true});
    }
    function position() {
      if (popup!==state) return;
      const r=button.getBoundingClientRect();
      if (!button.isConnected || !r.width || r.bottom<0 || r.top>=innerHeight) return close(false);
      const left=Math.max(8,Math.min(mine?r.right-menu.offsetWidth:r.left,document.documentElement.clientWidth-8-menu.offsetWidth));
      const up=innerHeight-r.bottom<260 && (r.top>menu.offsetHeight+18 || r.top>innerHeight-r.bottom);
      const top=Math.max(8,Math.min(up?r.top-10-menu.offsetHeight:r.bottom+10,innerHeight-menu.offsetHeight-8));
      menu.classList.toggle('above',up);
      Object.assign(menu.style,{top:top+'px',left:left+'px'});
      menu.style.setProperty('--tail',Math.max(8,Math.min(r.left+r.width/2-left-6,menu.offsetWidth-20))+'px');
    }
    const outside=e=>{if (!menu.contains(e.target) && !button.contains(e.target)) close(false)};
    document.addEventListener('pointerdown',outside,{capture:true,signal});
    document.addEventListener('focusin',outside,{signal});
    window.addEventListener('scroll',position,{capture:true,passive:true,signal});
    window.addEventListener('resize',position,{signal});
    window.addEventListener('pagehide',()=>close(false),{signal});
    document.addEventListener('keydown',e=>{
      if (e.key==='Tab' || e.key==='Escape') {
        if (e.key==='Escape') {e.preventDefault();e.stopPropagation()}
        close();
        return;
      }
      const list=[...menu.querySelectorAll('button:not(:disabled)')];
      const i=list.indexOf(document.activeElement),n=list.length;
      const k={ArrowDown:(i+1)%n,ArrowUp:(i+n-1)%n,Home:0,End:n-1}[e.key];
      if (list[k]) {e.preventDefault();list[k].focus()}
    },{capture:true,signal});
    function view(...rows) {
      if (popup!==state) return;
      menu.replaceChildren(...rows);
      position();
      (menu.querySelector('button')||menu).focus({preventScroll:true});
    }
    function item(action,label,run) {
      const b=element('button',label);
      b.type='button';
      b.dataset.action=action;
      b.setAttribute('role','menuitem');
      b.onclick=run;
      return b;
    }
    function result(ok) {
      const text=element('p',ok?'Thanks - an admin will take a look.':'That didn’t go through. Try again.');
      text.className=ok?'success':'danger';
      text.setAttribute('role','status');
      view(text);
    }
    async function change(reason) {
      menu.querySelectorAll('button').forEach(b=>b.disabled=true);
      const ok=reason?await update(button,'/'+id+'/report','POST',{reason}):await update(button,'/'+id,'DELETE');
      if (!ok || reason) return result(!!ok);
      messages.delete(id);
      if (replyToId===id) preview.querySelector('span').textContent='Message removed';
      close();
      const row=button.closest('article');
      if (row?.isConnected) {
        row.querySelectorAll('a,.message-tools,blockquote,small').forEach(n=>n.remove());
        row.querySelector('p').textContent='Message removed';
        row.removeAttribute('data-message');
      }
    }
    function report() {
      const reasons=[['spam','Spam'],['harassment','Harassment or hate'],['misleading','Misleading'],['other','Something else']];
      view(element('p','What’s wrong with this message?'),...reasons.map(([reason,label])=>item(reason,label,()=>change(reason))));
    }
    function unsend() {
      const confirm=item('ConfirmUnsend','Unsend',()=>change());
      confirm.className='danger';
      view(element('p','Unsend for everyone? It can’t be undone.'),confirm,item('Cancel','Cancel',()=>close()));
    }
    const forward=item('Forward','Forward',()=>{
      close();
      showForward(id,button);
    });
    if (mine) view(item('Unsend','Unsend',unsend),forward);
    else view(forward,item('Report','Report',report));
  }

  async function showForward(id,trigger) {
    // Get the authorized, current body and attachment keys. Never infer a
    // forward from displayed placeholders, quoted text or attachment URLs.
    if (!messages.has(id)) await refresh();
    const message=messages.get(id);
    if (!message || form.hidden || forwardDialog) {
      output.textContent='This message is no longer available.';
      return;
    }
    const body=message.body||'', images=message.images||[];
    const dialog=forwardDialog=element('dialog');
    dialog.id='message-forward';
    dialog.dataset.message=id;
    dialog.setAttribute('aria-label','Forward');
    const head=element('div'), close=element('button','×'), quote=element('div'), feedback=element('p');
    head.className='forward-head';
    close.type='button';
    close.setAttribute('aria-label','Close');
    close.onclick=()=>dialog.close();
    head.append(element('h2','Forward'),close);
    quote.className='forward-preview';
    for (const name of images.slice(0,5)) {
      if (!thread.dataset.images || !name.startsWith('message/') || name.includes('..') || name.includes('\\')) continue;
      const img=element('img');
      img.src=thread.dataset.images+name.slice(8).split('/').map(encodeURIComponent).join('/');
      img.alt='Message attachment';
      quote.append(img);
    }
    if (images.length>5) quote.append(element('span','+'+(images.length-5)));
    if (body) quote.append(element('p',body));
    feedback.setAttribute('role','status');
    const search=element('input'), tabs=element('div'), list=element('div');
    search.type='search';
    search.placeholder='Search people';
    search.maxLength=80;
    search.setAttribute('aria-label','Search people');
    tabs.className='forward-tabs';
    list.className='forward-list';
    let timer,request,tab='user',chats=[];
    const sent=new Set(),pending=new Set();
    async function send(user,button) {
      if (!dialog.open || sent.has(user.id) || pending.has(user.id) || !messages.has(id)) return;
      pending.add(user.id);
      button.disabled=true;
      try {
        const response=await fetch('/api/messages/'+user.id,{
          mode:'same-origin',redirect:'error',method:'POST',headers:{'content-type':'application/json'},
          body:JSON.stringify({body,images})
        });
        if (!response.ok) throw Error();
        sent.add(user.id);
        feedback.className='success';
        feedback.textContent='Sent to '+user.userName;
        if (peer===user.id) refresh();
      } catch {
        feedback.className='danger';
        feedback.textContent='That didn’t go through. Try again.';
      } finally {
        pending.delete(user.id);
        for (const item of list.querySelectorAll('button')) if (item.dataset.recipient===String(user.id)) {
          item.disabled=sent.has(user.id);
          item.lastElementChild.textContent=item.disabled?'Sent':'Send';
        }
      }
    }
    function results(people) {
      list.replaceChildren();
      for (const user of people) {
        if (!Number.isSafeInteger(user?.id) || user.id<=0 || !user.userName) continue;
        const pick=element('button'), avatar=element('span',Array.from(user.userName.replace(/^@/,''))[0]?.toUpperCase()||'@');
        pick.type='button';
        pick.dataset.recipient=user.id;
        pick.disabled=sent.has(user.id)||pending.has(user.id);
        pick.append(avatar,element('strong',user.userName),element('span',sent.has(user.id)?'Sent':'Send'));
        pick.onclick=()=>send(user,pick);
        list.append(pick);
      }
      if (!list.childElementCount) list.append(element('p',search.value.trim()?'No matching people found.':'No conversations here yet.'));
    }
    function showChats() {
      if (search.value.trim()) return;
      for (const b of tabs.children) b.setAttribute('aria-pressed',b.dataset.tab===tab);
      results(chats.filter(c=>tab==='unread'?c.unread:!!c.marketplace===(tab==='marketplace')).map(c=>c.other));
    }
    for (const [key,name] of [['user','User'],['marketplace','Marketplace'],['unread','Unread']]) {
      const b=element('button',name);
      b.type='button';
      b.dataset.tab=key;
      b.onclick=()=>{tab=key;showChats()};
      tabs.append(b);
    }
    search.oninput=()=>{
      clearTimeout(timer);
      request?.abort();
      const q=search.value.trim();
      tabs.hidden=!!q;
      if (!q) return showChats();
      list.replaceChildren(element('p','Searching…'));
      const token=request=new AbortController();
      timer=setTimeout(async()=>{
        try {
          const res=await fetch('/api/messages/people?q='+encodeURIComponent(q),{signal:token.signal,cache:'no-store',mode:'same-origin',redirect:'error'});
          if (!res.ok) throw Error();
          const data=await res.json();
          if (!token.signal.aborted) results(data.people);
        } catch {if (!token.signal.aborted) list.replaceChildren(element('p','Unable to search. Please try again.'))}
      },200);
    };
    dialog.append(head,quote,feedback,search,tabs,list);
    dialog.addEventListener('click',e=>{
      if(e.target!==dialog)return;
      const r=dialog.getBoundingClientRect();
      if(e.clientX<r.left||e.clientX>r.right||e.clientY<r.top||e.clientY>r.bottom) dialog.close();
    });
    const leave=()=>dialog.close();
    window.addEventListener('pagehide',leave);
    dialog.onclose=()=>{
      window.removeEventListener('pagehide',leave);
      clearTimeout(timer);
      request?.abort();
      dialog.remove();
      forwardDialog=null;
      if(trigger.isConnected) trigger.focus({preventScroll:true});
    };
    document.body.append(dialog);
    dialog.showModal();
    search.focus();
    list.append(element('p','Loading…'));
    try {
      const res=await fetch('/api/messages',{mode:'same-origin',redirect:'error',cache:'no-store'});
      if (!res.ok) throw Error();
      chats=(await res.json()).conversations;
      showChats();
    } catch {if(!search.value.trim()) list.replaceChildren(element('p','Unable to load chats. Search for a person instead.'))}
  }
})();
