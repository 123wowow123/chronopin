;(() => {
  const menu=document.getElementById('messages-menu');
  if (!menu) return;
  const summary=menu.querySelector('summary.nav-messages');
  const badge=summary.querySelector('[data-unread-badge]');
  const panel=menu.querySelector('.inbox-panel');
  const t=(key,vars={})=>(window.cpLabel?.(key)||key).replace(/\{(name|count|text)\}/g,(_,k)=>vars[k]??'');
  const share=message=>message.body||(message.images?.length===1?t('Photo'):t('{count} photos',{count:message.images?.length||0}));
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
  // Presence is a snapshot. Expire it locally if no fresh response arrives
  // instead of polling the server once for every open conversation.
  const presenceLifetime=60000;
  function face(user,online=false) {
    const name=user.userName;
    const words=name.match(/[A-Z]?[a-z\d]+|[A-Z]+(?![a-z])|\d+/g)||[];
    const initials=((words[0]?.[0]||Array.from(handle(name))[0]||'@')+(words.length>1?words.at(-1)[0]:'')).toUpperCase();
    let hash=0x811c9dc5;
    for (const c of handle(name)) hash=Math.imul(hash^c.charCodeAt(0),0x01000193)>>>0;
    const avatar=el('span','chat-preview-face',initials);
    if (initials.length>1)avatar.style.setProperty('--letter-size','.40625');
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
  function emptyState(message) {
    const box=el('div','chat-placeholder');
    const mark=el('span','chat-placeholder-icon');
    mark.append(summary.querySelector('svg').cloneNode(true));
    box.append(mark,el('p','',t(message)));
    return box;
  }
  function row(user,chat) {
    const li=el('li'), link=el('a','chat-preview-row');
    link.href=pagePath('/messages?with='+user.id);
    link.dataset.peer=user.id;
    link.dataset.chatName=user.userName;
    if(user.pictureUrl)link.dataset.chatPicture=user.pictureUrl;
    const text=el('span','chat-preview-copy');
    text.append(el('strong','',user.userName));
    link.append(face(user,chat?.online),text);
    if (chat) {
      const m=chat.lastMessage, mine=m.senderId!==user.id;
      const snippet=m.unsent?(mine?t('You unsent a message'):t('{name} unsent a message',{name:user.userName})):
        mine?t('You: {text}',{text:share(m)}):share(m);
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
        seen.title=t('Seen by {name}',{name:user.userName});
        seen.setAttribute('aria-label',seen.title);
        seen.append(face(user));
        link.append(seen);
      }
    } else link.classList.add('person');
    li.append(link);
    return li;
  }

  let unread;
  const drawer=document.querySelector('#site-menu a[href$="/messages"]');
  const mobileBadge=el('span','chat-drawer-count');
  mobileBadge.hidden=true;
  if (drawer) drawer.append(mobileBadge);
  function count(n) {
    if (!Number.isSafeInteger(n) || n<0) return;
    unread=n;
    for(const b of [badge,mobileBadge]){
      b.hidden=!n;
      b.textContent=n>9?'9+':String(n);
    }
    for(const b of [summary,drawer]) b?.setAttribute('aria-label',n?t('Chats, {count} unread',{count:n}):t('Chats'));
  }
  async function read(suffix,signal) {
    const response=await fetch('/api/messages'+suffix,{mode:'same-origin',redirect:'error',cache:'no-store',credentials:'same-origin',signal});
    if (response.status===401) {menu.open=false;menu.hidden=true;document.dispatchEvent(new Event('cp-chat-signout'));}
    if (!response.ok) throw Error();
    return response.json();
  }

  // The navbar popover and full-page panel share a list implementation, but
  // manage independent focus, filters and searches.
  function mount(container,{active,selected=()=>0,initial=''}) {
    const input=container.querySelector('input[type=search]');
    const tabs=[...container.querySelectorAll('[data-chat-filter]')];
    const list=container.querySelector('[data-message-preview]');
    let conversations=null, people=[], filter='user', failed=false, searchFailed=false;
    let lookup, loading, debounce, presenceTimer, searching=false;
    // Keep the original click target mounted while a mouse or finger is down.
    // Live responses can still update the model. Paint only the latest one.
    let pressed=null, releaseTimer, pending=false;
    function release() {
      clearTimeout(releaseTimer);
      pressed=null;
      if (pending) {
        pending=false;
        render();
      }
    }
    list.addEventListener('pointerdown',event=>{
      if (!event.isPrimary || event.button!==0) return;
      clearTimeout(releaseTimer);
      pressed=event.pointerId;
    },true);
    window.addEventListener('pointerup',event=>{
      if (pressed!==event.pointerId) return;
      // A release outside the link may not produce a click. Leave room for
      // browsers that synthesize touch clicks after pointerup.
      releaseTimer=setTimeout(release,event.pointerType==='touch'?450:100);
    },true);
    window.addEventListener('click',()=>{
      if (pressed===null) return;
      clearTimeout(releaseTimer);
      releaseTimer=setTimeout(release,0);
    },true);
    window.addEventListener('pointercancel',event=>{
      if (pressed===event.pointerId) release();
    },true);
    window.addEventListener('blur',release);
    function render() {
      if (!active() || !container.isConnected) return;
      if (pressed!==null) {pending=true;return;}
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
        fragment.append(el('p','',t('Chats unavailable.')),retry);
      } else if (!selected.length&&!found.length) {
        if (searching || conversations===null) fragment.append(el('p','',t('Loading…')));
        else fragment.append(emptyState(q?'No one found':filter==='unread'?'No unread chats':
          filter==='marketplace'?'No chats about listings yet':'No chats yet. Search for someone to start one.'));
      }
      const focused=list.contains(document.activeElement)?document.activeElement.dataset.peer:null;
      list.replaceChildren(fragment);
      highlight();
      if (focused) [...list.querySelectorAll('[data-peer]')].find(a=>a.dataset.peer===focused)?.focus({preventScroll:true});
    }
    async function load() {
      loading?.abort();
      const request=loading=new AbortController();
      failed=false;
      list.setAttribute('aria-busy','true');
      if (!conversations) render();
      try {
        const data=await read('',request.signal);
        if (request.signal.aborted||!active()) return;
        conversations=data.conversations.filter(c=>valid(c.other)&&c.lastMessage);
        clearTimeout(presenceTimer);
        if(conversations.some(c=>c.online))presenceTimer=setTimeout(()=>{
          // Also update the backing rows so filtering can't revive old dots.
          for(const chat of conversations)chat.online=false;
          for(const face of list.querySelectorAll('.chat-preview-face.online'))face.classList.remove('online');
        },presenceLifetime);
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
    // A details element is interactive before its queued toggle event.
    // Initialize controls here so opening Chats cannot overwrite early edits.
    input.value=initial;
    select(tabs[0]);
    input.addEventListener('input',search);
    function reset() {
      pending=false;
      release();
      clearTimeout(debounce);
      clearTimeout(presenceTimer);
      clearTimeout(refreshTimer);
      lookup?.abort();
      loading?.abort();
      conversations=null;
      people=[];
      searching=failed=searchFailed=false;
      input.value='';
      select(tabs[0]);
      list.replaceChildren();
    }
    function start(){
      load();
      if (input.value&&!searching) search();
    }
    function highlight(){
      for(const link of list.querySelectorAll('[data-peer]')){
        if(Number(link.dataset.peer)===selected()) link.setAttribute('aria-current','true');
        else link.removeAttribute('aria-current');
      }
    }
    let refreshTimer;
    function queue(){
      clearTimeout(refreshTimer);
      if (!document.hidden&&active()) refreshTimer=setTimeout(()=>{if(!document.hidden&&active())load();},80);
    }
    for(const type of ['cp-dm','cp-messages','cp-live-open','cp-chat-updated','visibilitychange']){
      document.addEventListener(type,queue);
    }
    window.addEventListener('online',queue);
    function focusSearch() {
      select(tabs[0]);
      input.focus();
      input.select();
    }
    return {start,highlight,reset,focusSearch};
  }
  window.cpChatUI={face,el,t,share,mount,valid,panel,presenceLifetime,emptyState};
  const preview=mount(menu,{active:()=>menu.open});
  menu.addEventListener('toggle',()=>{
    summary.setAttribute('aria-expanded',menu.open);
    if (menu.open) preview.start();
    else preview.reset();
  });
  document.addEventListener('cp-chat-signout',()=>{preview.reset();count(0);});
  document.addEventListener('cp-messages',event=>count(event.detail?.unreadCount));
  window.addEventListener('pagehide',()=>{menu.open=false;preview.reset()});
  // The shared live feed normally provides the first unread count. When the
  // stream is unavailable, fetch a single authorized row for its total.
  setTimeout(async()=>{
    if (unread!=null || menu.hidden || menu.open || !menu.isConnected || document.hidden) return;
    try {
      const data=await read('?limit=1');
      if (unread==null) count(data.unreadCount);
    } catch { /* Opening Chats retries without changing other account tools. */ }
  },2500);
})();
