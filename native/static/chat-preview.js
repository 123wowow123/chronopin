;(() => {
  const menu=document.getElementById('messages-menu');
  if (!menu) return;
  const summary=menu.querySelector('summary.nav-messages');
  const badge=summary.querySelector('[data-unread-badge]');
  const panel=menu.querySelector('.inbox-panel');
  const input=menu.querySelector('input[type=search]');
  const tabs=[...menu.querySelectorAll('[data-chat-filter]')];
  const list=menu.querySelector('[data-message-preview]');
  const t=key=>window.cpLabel?.(key)||key;
  const ago=new Intl.RelativeTimeFormat(document.documentElement.lang||'en',{numeric:'auto'});
  const gradients=['#fcc849,#fb7f91,#c4264c','#7dd3fc,#3b82f6,#312e81','#bef264,#10b981,#065f46',
    '#f9a8d4,#c084fc,#6d28d9','#fde68a,#fb923c,#b91c1c','#67e8f9,#818cf8,#7e22ce'];
  function el(tag,cls,text) {
    const node=document.createElement(tag);
    if (cls) node.className=cls;
    if (text) node.textContent=text;
    return node;
  }
  const handle=name=>name.trim().replace(/^@+/,'').toLowerCase();
  const valid=user=>Number.isSafeInteger(user?.id)&&user.id>0&&typeof user.userName==='string';
  function face(user,online=false) {
    const name=user.userName;
    const words=name.match(/[A-Z]?[a-z\d]+|[A-Z]+(?![a-z])|\d+/g)||[];
    const initials=((words[0]?.[0]||Array.from(handle(name))[0]||'@')+(words.length>1?words.at(-1)[0]:'')).toUpperCase();
    let hash=0x811c9dc5;
    for (const c of handle(name)) hash=Math.imul(hash^c.charCodeAt(0),0x01000193)>>>0;
    const avatar=el('span','chat-preview-face',initials);
    avatar.style.setProperty('--chat-gradient',gradients[hash%gradients.length]);
    avatar.setAttribute('aria-hidden','true');
    if (online) avatar.classList.add('online');
    const src=user.pictureUrl;
    if (typeof src==='string' && src && !/[\\\x00-\x20]/.test(src)) {
      const img=el('img');
      img.alt='';
      img.loading='lazy';
      img.referrerPolicy='no-referrer';
      img.onerror=()=>img.remove();
      if (/^https:\/\/|^\/(?!\/)/i.test(src)) img.src=src;
      else if (panel.dataset.avatars && /^[\w-][\w./-]*$/.test(src) && !src.includes('..')) img.src=panel.dataset.avatars+src;
      if (img.hasAttribute('src')) avatar.append(img);
    }
    return avatar;
  }
  function timeAgo(stamp) {
    const seconds=(Date.parse(stamp)-Date.now())/1000;
    if (!Number.isFinite(seconds)) return '';
    for (const [unit,size,next] of [['second',1,60],['minute',60,60],['hour',3600,24],['day',86400,30],['month',2592000,12],['year',31536000,Infinity]]) {
      const n=Math.round(seconds/size);
      if (Math.abs(n)<next) return '· '+ago.format(n,unit);
    }
  }
  function row(user,chat) {
    const li=el('li'), link=el('a','chat-preview-row');
    link.href=pagePath('/messages?with='+user.id);
    link.dataset.peer=user.id;
    const text=el('span','chat-preview-copy');
    text.append(el('strong','',user.userName));
    link.append(face(user,chat?.online),text);
    if (chat) {
      const m=chat.lastMessage, mine=m.senderId!==user.id;
      const count=m.images?.length||0;
      const snippet=m.unsent?(mine?'You unsent a message':user.userName+' unsent a message'):
        (mine?'You: ':'')+(m.body||(count===1?'Photo':count+' photos'));
      const time=el('time','',timeAgo(m.utcCreatedDateTime));
      time.dateTime=m.utcCreatedDateTime||'';
      const line=el('span','chat-preview-snippet');
      line.append(el('span','',snippet),time);
      text.append(line);
      if (chat.unread) {
        link.classList.add('unread');
        const dot=el('span','chat-preview-dot');
        dot.setAttribute('aria-label',t('Unread'));
        link.append(dot);
      } else if (mine && chat.otherLastReadMessageId>=m.id) {
        const seen=el('span','chat-preview-seen');
        seen.title='Seen by '+user.userName;
        seen.setAttribute('aria-label',seen.title);
        seen.append(face(user));
        link.append(seen);
      }
    } else link.classList.add('person');
    li.append(link);
    return li;
  }

  let conversations=null, people=[], filter='user', failed=false, searchFailed=false;
  let lookup, loading, debounce, searching=false, unread;
  function render() {
    if (!menu.open || !menu.isConnected) return;
    const q=handle(input.value);
    const all=conversations||[];
    const ids=new Set(all.map(c=>c.other.id));
    const selected=all.filter(c=>(filter==='unread'?c.unread:!!c.marketplace===(filter==='marketplace')) &&
      (!q||handle(c.other.userName).includes(q)));
    const found=q?people.filter(person=>!ids.has(person.id)):[];
    const fragment=document.createDocumentFragment();
    if (selected.length) {
      const rows=el('ul');
      for (const chat of selected) rows.append(row(chat.other,chat));
      fragment.append(rows);
    }
    if (found.length) {
      const rows=el('ul');
      for (const person of found) rows.append(row(person));
      fragment.append(el('h3','',t('People')),rows);
    }
    if (failed||searchFailed) {
      const retry=el('button','chat-preview-retry',t('Try again'));
      retry.type='button';
      retry.onclick=()=>{if (failed) load();if (searchFailed) search()};
      fragment.append(el('p','','Chats unavailable.'),retry);
    } else if (!selected.length&&!found.length) {
      const message=searching || conversations===null?t('Loading…'):q?'No one found':
        filter==='unread'?'No unread chats':filter==='marketplace'?'No chats about listings yet':'No chats yet. Search for someone to start one.';
      fragment.append(el('p','',t(message)));
    }
    const focused=list.contains(document.activeElement)?document.activeElement.dataset.peer:null;
    list.replaceChildren(fragment);
    if (focused) [...list.querySelectorAll('[data-peer]')].find(a=>a.dataset.peer===focused)?.focus({preventScroll:true});
  }
  function count(n) {
    if (!Number.isSafeInteger(n) || n<0) return;
    unread=n;
    badge.hidden=!n;
    badge.textContent=n>99?'99+':String(n);
    summary.setAttribute('aria-label',n?summary.title+', '+n+' unread':summary.title);
  }
  async function read(suffix,signal) {
    const response=await fetch('/api/messages'+suffix,{mode:'same-origin',redirect:'error',cache:'no-store',credentials:'same-origin',signal});
    if (response.status===401) {menu.open=false;menu.hidden=true}
    if (!response.ok) throw Error();
    return response.json();
  }
  async function load() {
    loading?.abort();
    const request=loading=new AbortController();
    failed=false;
    list.setAttribute('aria-busy','true');
    if (!conversations) render();
    try {
      const data=await read('',request.signal);
      if (request.signal.aborted||!menu.open) return;
      conversations=data.conversations.filter(c=>valid(c.other)&&c.lastMessage);
      count(data.unreadCount);
    } catch {if (!request.signal.aborted) failed=true}
    finally {
      if (loading===request) {
        loading=null;
        list.removeAttribute('aria-busy');
        render();
      }
    }
  }
  function search() {
    clearTimeout(debounce);
    lookup?.abort();
    people=[];
    searchFailed=false;
    const q=handle(input.value);
    list.scrollTop=0;
    searching=!!q;
    render();
    if (!q) return;
    const request=lookup=new AbortController();
    debounce=setTimeout(async()=>{
      try {
        const data=await read('/people?q='+encodeURIComponent(q),request.signal);
        if (!request.signal.aborted) people=data.people.filter(valid);
      } catch {if (!request.signal.aborted) searchFailed=true}
      finally {if (!request.signal.aborted) {searching=false;render()}}
    },200);
  }
  function select(tab) {
    filter=tab.dataset.chatFilter;
    for (const button of tabs) {
      button.setAttribute('aria-selected',button===tab);
      button.tabIndex=button===tab?0:-1;
    }
    list.setAttribute('aria-labelledby',tab.id);
    list.scrollTop=0;
    render();
  }
  tabs.forEach((tab,i)=>{
    tab.addEventListener('click',()=>select(tab));
    tab.addEventListener('keydown',event=>{
      const step=document.documentElement.dir==='rtl'?-1:1;
      const next={ArrowRight:i+step,ArrowLeft:i-step,Home:0,End:tabs.length-1}[event.key];
      if (typeof next!=='number') return;
      event.preventDefault();
      const pick=tabs[(next+tabs.length)%tabs.length];
      select(pick);
      pick.focus();
    });
  });
  input.addEventListener('input',search);
  function reset() {
    clearTimeout(debounce);
    lookup?.abort();
    loading?.abort();
    conversations=null;
    people=[];
    searching=failed=searchFailed=false;
    input.value='';
    list.replaceChildren();
  }
  menu.addEventListener('toggle',()=>{
    summary.setAttribute('aria-expanded',menu.open);
    if (menu.open) {select(tabs[0]);load()}
    else reset();
  });
  document.addEventListener('cp-messages',event=>{
    count(event.detail?.unreadCount);
    if (menu.open) load();
  });
  window.addEventListener('pagehide',()=>{menu.open=false;reset()});
  // The shared live feed normally provides the first unread count. When the
  // stream is unavailable, fetch a single authorized row for its total.
  setTimeout(async()=>{
    if (unread!=null || menu.open || !menu.isConnected || document.hidden) return;
    try {
      const data=await read('?limit=1');
      if (unread==null) count(data.unreadCount);
    } catch { /* Opening Chats retries without changing other account tools. */ }
  },2500);
})();
