// A shared inbox, dock and thread renderer. Stored state is scoped to this
// tab and account. No message bodies, uploads or drafts go in web storage.
;(() => {
  'use strict';
  if (!window.cpChatUI) return;
  const { el, t, valid, face, panel, mount, presenceLifetime, emptyState }=window.cpChatUI;
  const page=document.querySelector('[data-messages-page]');
  const menu=document.getElementById('messages-menu');
  const wide=matchMedia('(min-width:1024px)');
  const media=page?.dataset.images || (panel.dataset.avatars && panel.dataset.avatars+'message/');
  const locale=document.documentElement.lang||'en';
  const number=n=>Number.isSafeInteger(n)&&n>0;
  const notify=()=>document.dispatchEvent(new Event('cp-chat-updated'));
  const failedText=()=>t('That didn’t go through. Try again.');
  // Queue across open chats: the server has a small shared decode pool.
  // Draft controls stay live while each attachment waits for its turn.
  let photoUploads=Promise.resolve();
  const icons={
    back:'M19 12H5m6-6-6 6 6 6',
    next:'m9 18 6-6-6-6',
    close:'M6 6l12 12M6 18 18 6',
    minimize:'M5 12h14',
    image:'M6 3h12q3 0 3 3v12q0 3-3 3H6q-3 0-3-3V6q0-3 3-3zm-3 13 6-6 5 5 2-2 5 5M16 8v.1',
    smile:'M2 12a10 10 0 1 0 20 0 10 10 0 1 0-20 0M9 9v.2M15 9v.2M8 14q4 5 8 0',
    send:'M3 3l19 9-19 9 2-9zm2 9h10',
    reply:'M4 10l6-6M4 10l6 6M4 10h9a7 7 0 0 1 7 7v2',
    more:'M12 5v.2M12 12v.2M12 19v.2',
  };
  function icon(name) {
    const svg=document.createElementNS('http://www.w3.org/2000/svg','svg');
    svg.setAttribute('aria-hidden','true');
    svg.setAttribute('viewBox','0 0 24 24');
    svg.classList.add('chat-icon','chat-'+name);
    const path=document.createElementNS(svg.namespaceURI,'path');
    path.setAttribute('d',icons[name]);
    svg.append(path);
    return svg;
  }
  function button(label,symbol,run) {
    const b=el('button',symbol?'chat-button':'');
    b.type='button';
    if (symbol) {
      b.title=label;
      b.setAttribute('aria-label',label);
      b.append(icon(symbol));
    } else b.textContent=label;
    b.onclick=run;
    return b;
  }
  function imageURL(file) {
    if (!media || typeof file!=='string'||!/^message\/[\w./-]+$/.test(file)||file.includes('..')) return '';
    return media+file.slice(8).split('/').map(encodeURIComponent).join('/');
  }
  function image(src) {
    const img=el('img');
    img.alt='';
    img.referrerPolicy='no-referrer';
    img.src=src;
    return img;
  }
  function outline(user,online=false) {
    const link=el('a','chat-identity');
    const copy=el('span');
    link.href=pagePath('/search?q=user:'+encodeURIComponent(user.userName.replace(/^@+/,'')));
    copy.append(el('strong','',user.userName));
    if(online)copy.append(el('small','',t('Active now')));
    link.append(face(user,online),copy);
    return link;
  }
  async function request(route,init={}) {
    const response=await fetch(route,{mode:'same-origin',redirect:'error',credentials:'same-origin',cache:'no-store',...init});
    if(response.status===401) document.dispatchEvent(new Event('cp-chat-signout'));
    if(response.status===204)return;
    if(!response.ok){
      const failure=await response.json().catch(()=>({}));
      throw Object.assign(Error(failedText()),{code:failure?.code,status:response.status});
    }
    return response.json();
  }
  const sendJSON=(route,body)=>request(route,{method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify(body)});
  function store(key,value){
    try{
      if (value==null) sessionStorage.removeItem(key);
      else sessionStorage.setItem(key,JSON.stringify(value));
    }catch{ /* Private browsing can disable per-tab storage. */ }
  }
  function restore(key){
    try{return JSON.parse(sessionStorage.getItem(key))}catch{return null}
  }
  const threads=new Map();
  const dock=el('div','chat-dock'), windows=el('div','chat-windows'), folded=el('div','chat-folded');
  dock.append(windows,folded);
  let viewer=Number(page?.dataset.viewer)||null, peers=[], loaded=false, disabled=false;
  let pageList, pane, pageThread;
  const restricted=new Set();
  const storageKey=()=> 'chronopin.chats:'+viewer;
  const senderKey=()=> 'chronopin.messages.from:'+viewer;
  function remember(){
    if(!number(viewer)||disabled)return;
    store(storageKey(),peers.length?peers.map(({user,minimized,unread,listing,conversation})=>({
      user:{id:user.id,userName:user.userName,pictureUrl:user.pictureUrl},minimized,unread,listing,conversation
    })):null);
  }
  function remove(id){
    const thread=threads.get(id);
    thread?.destroy();
    threads.delete(id);
    peers=peers.filter(item=>item.user.id!==id);
    paintDock();
  }
  function minimize(id){
    const item=peers.find(item=>item.user.id===id);
    if(!item)return;
    item.minimized=true;
    paintDock();
    folded.querySelector('[data-user="'+id+'"] [data-restore-chat]')?.focus({preventScroll:true});
  }
  function show(user,listing){
    if(disabled||!wide.matches||!number(user?.id)||viewer===user.id||restricted.has(user.id)||!menu.isConnected)return false;
    if(page) {
      choose(user,listing);
      return true;
    }
    const prior=peers.find(item=>item.user.id===user.id);
    peers=peers.filter(item=>item!==prior);
    const entry=prior||{user};
    if(valid(user)&&user.userName)entry.user=user;
    if(number(listing))entry.listing=listing;
    entry.minimized=false;
    entry.unread=0;
    peers.unshift(entry);
    paintDock();
    const instance=threads.get(user.id);
    if(number(listing))instance?.setListing(listing);
    instance?.focus();
    return true;
  }
  window.cpOpenChat=show;
  function bubble(item){
    const {user,unread}=item;
    const host=el('span','chat-bubble');
    host.dataset.user=user.id;
    const restore=button('','',()=>show(user));
    restore.dataset.restoreChat='';
    restore.append(face(user));
    restore.title=user.userName;
    restore.setAttribute('aria-label',user.userName);
    host.append(restore);
    if(unread) {
      const mark=el('span','',unread>9?'9+':String(unread));
      mark.dataset.chatCount='';
      host.append(mark);
    }
    const close=button(t('Close')+' '+user.userName,'close',()=>remove(user.id));
    close.dataset.closeChat='';
    host.append(close);
    return host;
  }
  function paintDock(){
    if(page||disabled)return;
    let open=0;
    for(const item of peers){
      if(!item.minimized && ++open>3)item.minimized=true;
    }
    // Keep all open windows when bounding the number of incoming faces.
    let room=8-peers.filter(item=>!item.minimized).length;
    peers=peers.filter(item=>!item.minimized || room-- > 0);
    for(const [id,thread] of threads)if(!peers.some(item=>item.user.id===id)){
      thread.destroy();
      threads.delete(id);
    }
    remember();
    if(!peers.length){dock.remove();return;}
    if(!dock.isConnected)document.body.append(dock);
    folded.replaceChildren();
    let index=0;
    for(const item of peers){
      const id=item.user.id;
      if(item.minimized)folded.append(bubble(item));
      if(!item.minimized&&wide.matches&&!threads.has(id)){
        const thread=conversation(item,false);
        windows.append(thread.host);
        threads.set(id,thread);
      }
      const view=threads.get(id);
      if(!view)continue;
      view.host.style.order=index++;
      view.host.hidden=item.minimized;
      view.active(wide.matches&&!item.minimized);
    }
    windows.hidden=!peers.some(item=>!item.minimized);
    folded.hidden=!folded.childElementCount;
  }
  function signout(){
    if (disabled)return;
    disabled=true;
    if(number(viewer)){store(storageKey(),null);store(senderKey(),null);}
    peers=[];
    for(const view of threads.values())view.destroy();
    threads.clear();
    pageThread?.destroy();
    dock.remove();
    if(page){
      pageList?.reset();
      const login=el('a','',t('Log in'));
      login.href=pagePath('/login');
      page.replaceChildren(login);
    }
    menu.open=false;
    menu.hidden=true;
  }
  document.addEventListener('cp-chat-signout',signout);
  document.addEventListener('cp-block',({detail})=>{
    if(detail?.group!=='users'||disabled)return;
    const id=Number(detail.id);
    if(!number(id))return;
    if(detail.blocked){
      restricted.add(id);
      remove(id);
      if(pageThread?.id===id){
        pageThread.destroy();
        pane.replaceChildren(el('div','chat-blocked',t('You can’t message this person.')));
        pageThread=null;
      }
    }else{
      restricted.delete(id);
      if(page&&Number(new URLSearchParams(location.search).get('with'))===id)displayPage();
    }
    notify();
  });
  document.addEventListener('submit',e=>{
    if(e.target.matches('form[action$="/logout"]')) signout();
  });
  function initialize(id){
    if(loaded||disabled||!number(id))return;
    if(viewer&&viewer!==id){signout();return;}
    viewer=id;
    loaded=true;
    if(page)return;
    const saved=restore(storageKey());
    const ids=new Set(peers.map(item=>item.user.id));
    if(Array.isArray(saved))for(const item of saved.slice(0,8)){
      if(!valid(item?.user)||item.user.id===viewer||restricted.has(item.user.id)||ids.has(item.user.id))continue;
      ids.add(item.user.id);
      peers.push({user:item.user,minimized:item.minimized===true,listing:number(item.listing)?item.listing:null,
        conversation:number(item.conversation)?item.conversation:null,
        unread:number(item.unread)?item.unread:0});
    }
    paintDock();
  }
  // Use the existing live connection. A folded or offscreen chat cannot
  // acknowledge a message just because the navbar received the event.
  const delivered=new Map();
  document.addEventListener('cp-dm',({detail:event})=>{
    if(disabled||!event)return;
    const user=event.with, message=event.message;
    const id=event.kind==='read'?event.userId:user?.id;
    if(restricted.has(id))return;
    if(page){
      if(pageThread?.id===id)pageThread.event(event);
      return;
    }
    threads.get(id)?.event(event);
    if(event.kind==='read'&&id===viewer&&number(event.conversationId)){
      const item=peers.find(i=>i.conversation===event.conversationId);
      if(item){item.unread=0;paintDock();}
    }
    if(event.kind!=='message'||!valid(user)||!wide.matches||message?.senderId!==id||!number(message?.id)||id===viewer)return;
    if((delivered.get(id)||0)>=message.id)return;
    delivered.set(id,message.id);
    const prior=peers.find(item=>item.user.id===id);
    if(prior&&!prior.minimized)return;
    const waiting=prior||{minimized:true,user};
    waiting.conversation=message.conversationId;
    waiting.unread=(waiting.unread||0)+1;
    peers=[waiting,...peers.filter(item=>item!==prior)];
    paintDock();
  });
  function refresh(){
    if(document.hidden||disabled)return;
    pageThread?.refresh();
    for(const thread of threads.values())thread.refresh();
  }
  document.addEventListener('cp-live-open',refresh);
  document.addEventListener('visibilitychange',refresh);
  window.addEventListener('online',refresh);
  // A restored history entry can have an older account's DOM. Withhold it
  // until the current server identity is known, even if cookies changed.
  window.addEventListener('pagehide',e=>{
    if(!e.persisted)return;
    dock.hidden=true;
    if(page)page.hidden=true;
  });
  window.addEventListener('pageshow',async e=>{
    if(!e.persisted||disabled)return;
    try{
      const current=await request('/api/users/me');
      if(!current||current.id!==viewer)signout();
      else {
        dock.hidden=false;
        pageList?.start();
        refresh();
      }
    }catch{signout();}
    if(page)page.hidden=false;
  });
  wide.addEventListener('change',paintDock);

  // The full-page view keeps its list and scroll position when selecting a
  // thread. Only a phone adds a history entry, so the Back button returns to
  // the correct list or to the profile that launched the conversation.
  function route(id,listing){
    const q=new URLSearchParams();
    if(number(id))q.set('with',id);
    if(number(listing))q.set('listing',listing);
    return pagePath('/messages'+(q.size?'?'+q:''));
  }
  function goBack(){
    if(history.state?.chatPick||restore(senderKey())){
      if(!history.state?.chatPick)store(senderKey(),null);
      if(history.length>1){history.back();return;}
    }
    if(pageThread){
      history.replaceState(null,'',route());
      displayPage();
    } else location.assign(pagePath('/'));
  }
  function choose(user,listing){
    const url=route(user.id,listing);
    if(wide.matches)history.replaceState(null,'',url);
    else history.pushState({chatPick:true},'',url);
    displayPage(user);
  }
  function displayPage(user){
    const params=new URLSearchParams(location.search);
    const id=Number(params.get('with')||user?.id);
    pageThread?.destroy();
    pageThread=null;
    pane.replaceChildren();
    page.classList.toggle('chat-selected',number(id));
    if(number(id)){
      const entry={user:user||{id,userName:''},listing:Number(params.get('listing'))};
      pageThread=conversation(entry,true);
      pane.append(pageThread.host);
      pageThread.active(true);
      if(user)pageThread.focus();
    } else {
      const welcome=emptyState('Pick a chat, or search for someone to start one.');
      welcome.querySelector('p').before(el('h2','',t('Messages')));
      welcome.append(button(t('Search people'),null,pageList.focusSearch));
      pane.append(welcome);
    }
    pageList.highlight();
  }
  function fullPage(){
    const list=el('div','chat-page-list'),head=el('div','chat-preview-head');
    const back=button(t('Back'),'back',()=>{
      if(!wide.matches&&document.querySelector('[data-open-menu]'))document.querySelector('[data-open-menu]').click();
      else goBack();
    });
    back.dataset.backMessages='';
    head.append(back,el('h1','',t('Chats')));
    list.append(head);
    for(const selector of ['.chat-preview-tools','[data-message-preview]']){
      const section=panel.querySelector(selector).cloneNode(true);
      section.querySelectorAll('[id]').forEach(e=>e.id='page-'+e.id);
      section.querySelectorAll('[aria-controls]').forEach(e=>e.setAttribute('aria-controls','page-'+e.getAttribute('aria-controls')));
      if(section.id)section.id='page-'+section.id;
      list.append(section);
    }
    pane=el('div','chat-page-thread');
    page.classList.remove('prose','chat');
    page.classList.add('chat-page');
    const original=page.querySelector('[data-chat-fallback]');
    if(original)original.remove();
    page.replaceChildren(list,pane);
    pageList=mount(list,{active:()=>page.isConnected&&!disabled,selected:()=>pageThread?.id,
      initial:new URLSearchParams(location.search).get('q')||''});
    pageList.start();
    const id=Number(page.dataset.user);
    displayPage(number(id)?{id,userName:''}:null);
    window.addEventListener('popstate',()=>{if(!disabled)displayPage()});
  }
  document.addEventListener('click',e=>{
    if(disabled||e.defaultPrevented||e.button!==0||e.shiftKey||e.altKey||e.ctrlKey||e.metaKey)return;
    const link=e.target.closest('a[href]');
    if(!link||link.target==='_blank'||link.hasAttribute('download')||!menu.isConnected)return;
    const target=new URL(link.href,location.href);
    if(target.origin!==location.origin)return;
    if(target.pathname===pagePath('/logout')||target.pathname==='/logout'){signout();return;}
    if(target.pathname!==pagePath('/messages'))return;
    const id=Number(target.searchParams.get('with'));
    if(!number(id)||target.searchParams.has('before')){
      if(!page&&number(viewer))store(senderKey(),true);
      return;
    }
    if(id===viewer||restricted.has(id)){e.preventDefault();return;}
    const user={id,userName:link.dataset.chatName||'',pictureUrl:link.dataset.chatPicture||null};
    const listing=Number(target.searchParams.get('listing'));
    if(page)choose(user,listing);
    else if(!show(user,listing)){
      if(number(viewer))store(senderKey(),true);
      return;
    }
    e.preventDefault();
    menu.open=false;
  });
  if(page)fullPage();
  Promise.resolve(window.cpChatAccount).then(id=>{
    if(!menu.isConnected)signout();
    else initialize(id||viewer);
  });

  function stamp(iso){
    const date=new Date(iso);
    if(!Number.isFinite(date.getTime()))return '';
    const days=(Date.now()-date)/86400000;
    const options={hour:'numeric',minute:'2-digit'};
    if(days>=7)Object.assign(options,{month:'short',day:'numeric',year:days>300?'numeric':undefined});
    else if(date.toDateString()!==new Date().toDateString())options.weekday='short';
    return date.toLocaleString(locale,options);
  }
  function linked(parent,text){
    for(const [i,part] of text.split(/(https?:\/\/[^\s<]+[^\s<.,;:!?)\]'"])/g).entries()){
      if(i%2){
        const link=el('a','',part);
        link.href=part;
        link.target='_blank';
        link.rel='noopener noreferrer nofollow';
        parent.append(link);
      }else parent.append(part);
    }
  }
  function previewPhoto(src){
    const dialog=el('dialog','chat-photo-viewer');
    dialog.setAttribute('aria-label',t('View photo'));
    dialog.append(image(src),button(t('Close'),'close'));
    dialog.onclick=()=>dialog.close();
    dialog.onclose=()=>dialog.remove();
    document.body.append(dialog);
    dialog.showModal();
    return dialog;
  }
  function photos(images,open){
    const gallery=el('div','chat-photos');
    const valid=images.slice(0,10).map(imageURL).filter(Boolean);
    gallery.dataset.columns=valid.length===1?1:valid.length===2||valid.length===4?2:3;
    for(const src of valid){
      const show=button('','',()=>open(src));
      show.dataset.viewPhoto='';
      show.setAttribute('aria-label',t('View photo'));
      show.append(image(src));
      gallery.append(show);
    }
    return gallery;
  }
  function conversation(entry,full){
    const peer=entry.user.id;
    const url='/api/messages/'+peer;
    const before=full&&Number(new URLSearchParams(location.search).get('before'));
    const earlier=number(before);
    const host=el('section',full?'chat-window-page':'chat-window');
    host.dataset.user=peer;
    const header=el('div','chat-window-head');
    const title=el('div','chat-title');
    let presenceTimer;
    function expirePresence(){
      clearTimeout(presenceTimer);
      title.querySelector('.chat-preview-face')?.classList.remove('online');
      title.querySelector('small')?.remove();
    }
    function heading(online){
      clearTimeout(presenceTimer);
      const user=entry.user;
      host.setAttribute('aria-label',user.userName||t('Chats'));
      if(user.userName) title.replaceChildren(outline(user,online));
      if(online)presenceTimer=setTimeout(expirePresence,presenceLifetime);
    }
    heading(false);
    if(full){
      const back=button(t('Back'),'back',goBack);
      back.dataset.backChat='';
      header.append(back,title);
    }else{
      const fold=button(t('Minimize'),'minimize',()=>minimize(peer));
      fold.dataset.minimizeChat='';
      const close=button(t('Close'),'close',()=>{
        remove(peer);
        document.querySelector('#messages-menu summary')?.focus({preventScroll:true});
      });
      close.dataset.closeChat='';
      header.append(title,fold,close);
    }
    const thread=el('div','chat-thread');
    thread.dataset.images=media||'';
    const bars=el('div','chat-listings'), scroller=el('div','chat-scroll');
    const pagination=el('div','chat-pagination'), list=el('div','chat-list'), pending=el('div','chat-pending');
    const form=el('form','chat-compose'), preview=el('div','reply-preview'), output=el('output');
    const previewHeading=el('strong'),previewCopy=el('span');
    const tray=el('div','chat-drafts'), row=el('div','chat-composer-row');
    const input=el('textarea'), picker=el('input');
    const attach=button(t('Add a photo'),'image',()=>picker.click());
    const submit=button(t('Send'),'send');
    const emoji=button(t('Send an emoji'),'smile',()=>toggleEmoji(emojiMenu.hidden));
    const emojiMenu=el('div','chat-emoji-picker');
    const smilies=el('div','chat-emojis');
    if(full){
      thread.id='conversation';list.id='chat-list';form.id='compose';pagination.id='chat-pagination';preview.id='reply-preview';
    }
    output.setAttribute('role','status');
    list.setAttribute('aria-live','polite');
    scroller.tabIndex=0;
    scroller.setAttribute('aria-label',t('Messages'));
    scroller.append(pagination,list,pending);
    attach.dataset.chatPhoto='';
    submit.type='submit';
    emoji.dataset.chatEmoji='';
    emoji.setAttribute('aria-expanded','false');
    emoji.setAttribute('aria-haspopup','true');
    emojiMenu.hidden=true;
    emojiMenu.id='chat-emojis-'+peer;
    emojiMenu.setAttribute('role','group');
    emojiMenu.setAttribute('aria-label',t('Send an emoji'));
    emoji.setAttribute('aria-controls',emojiMenu.id);
    smilies.append(emoji,emojiMenu);
    preview.hidden=true;
    const text=el('div');
    text.append(previewHeading,previewCopy);
    preview.append(text,button(t('Cancel reply'),'close',()=>respond(null)));
    input.placeholder=t('Message');
    input.setAttribute('aria-label',input.placeholder);
    input.rows=1;
    input.maxLength=4000;
    input.disabled=true;
    picker.type='file';picker.accept='image/*,.heic,.heif';picker.multiple=true;picker.hidden=true;
    row.append(picker,attach,input,submit,smilies);
    form.append(output,preview,tray,row);
    const blocked=el('div','chat-blocked',t('You can’t message this person.'));
    blocked.hidden=true;
    const drop=el('div','chat-drop',t('Drop photos to send'));
    drop.hidden=true;
    thread.append(bars,scroller,form,blocked,drop);
    host.append(header,thread);
    const events=new AbortController();
    const {signal}=events;
    const messages=new Map(), drafts=[];
    const queued=new Map();
    let lastRead=0,replyToId=null,popup,forwardDialog,photoDialog,listingDialog;
    let active=false,ready=false,reading=false,stick=true,more=false,readThrough=0,older=false;
    let refreshQueued=false,requesting=false,sequence=0,revision=0,listingVersion='',listings=[];
    let wantFocus=false;
    let listingId=number(entry.listing)?entry.listing:null;
    const element=(tag,text='')=>el(tag,'',text);
    const summary=m=>m.unsent?(m.senderId===peer?t('{name} unsent a message',{name:entry.user.userName}):t('You unsent a message')):
      m.body||(m.images===1||m.images?.length===1?t('Photo'):t('{count} photos',{count:typeof m.images==='number'?m.images:m.images?.length||0}));
    const intro=()=> {
      const node=el('div','chat-intro');
      node.append(face(entry.user),el('strong','',entry.user.userName));
      if(!messages.size&&blocked.hidden)node.append(el('span','',t('Say hi to {name}',{name:entry.user.userName})));
      return node;
    };
    function jump(id){
      const row=list.querySelector('[data-message="'+id+'"]');
      if(!row)return;
      row.scrollIntoView({block:'center',behavior:matchMedia('(prefers-reduced-motion:reduce)').matches?'instant':'smooth'});
      row.classList.add('chat-flash');
      setTimeout(()=>row.classList.remove('chat-flash'),1500);
    }
    function respond(m){
      replyToId=m?.id||null;
      preview.hidden=!m;
      previewCopy.textContent=m?summary(m):'';
      previewHeading.textContent=m?(m.senderId===peer?t('Replying to {name}',{name:entry.user.userName}):t('Replying to yourself')):'';
      input.focus({preventScroll:true});
    }
    function renderMessage(m,prev,next,seen){
      const mine=m.senderId!==peer;
      const timestamp=Date.parse(m.utcCreatedDateTime);
      const date=stamp(m.utcCreatedDateTime);
      const row=el('article');
      row.dataset.message=m.id;
      row.dataset.mine=mine;
      if(date&&(!prev||timestamp-Date.parse(prev.utcCreatedDateTime)>900000)){
        const time=el('time','chat-stamp',date);
        time.dateTime=m.utcCreatedDateTime;
        row.append(time);
      }
      const quote=m.replyTo;
      if(quote){
        const self=quote.senderId===m.senderId;
        const context=el('div','chat-reply-line');
        const label=mine?(self?'You replied to yourself':'You replied to {name}'):(self?'{name} replied to themselves':'{name} replied to you');
        context.append(icon('reply'),t(label,{name:entry.user.userName}));
        row.append(context);
      }
      const joined=quote||(prev?.senderId===m.senderId&&timestamp-Date.parse(prev.utcCreatedDateTime)<300000);
      const line=el('div','message-line'+(joined?' joined':''));
      if(!mine){
        const slot=el('span','chat-avatar-slot');
        if(next?.senderId!==peer||!(Date.parse(next.utcCreatedDateTime)-timestamp<300000))slot.append(face(entry.user));
        line.append(slot);
      }
      const content=el('div','message-content');
      if(quote){
        const original=button(summary(quote),'',()=>jump(quote.id));
        original.className='chat-quote';
        original.classList.toggle('unsent',!!quote.unsent);
        content.append(original);
      }
      if(!m.unsent&&m.images?.length){
        const gallery=photos(m.images,src=>{
          photoDialog=previewPhoto(src);
          photoDialog.dataset.message=m.id;
        });
        gallery.title=date;
        content.append(gallery);
      }
      if(m.unsent||m.body){
        const bubble=el('p');
        bubble.title=date;
        if(m.unsent){
          bubble.className='unsent';
          bubble.textContent=summary(m);
        }else{
          if(!m.images?.length&&/^(?:\p{Extended_Pictographic}|\p{Emoji_Modifier}|\u200d|\ufe0f|\s){1,12}$/u.test(m.body)&&/\p{Extended_Pictographic}/u.test(m.body)){
            bubble.className='chat-emoji-only';
          }
          linked(bubble,m.body);
        }
        content.append(bubble);
      }
      line.append(content);
      if(!m.unsent){
        const tools=el('span','message-tools');
        for(const key of mine?['Menu','Reply']:['Reply','Menu']){
          const b=button(t(key==='Menu'?'More actions':'Reply'),key==='Menu'?'more':'reply');
          b.dataset.action=key;
          b.dataset.id=m.id;
          if(key==='Menu'){
            b.setAttribute('aria-haspopup','menu');
            b.setAttribute('aria-expanded','false');
            b.onclick=()=>popup?.button===b?popup.close():showMenu(b);
          }else b.onclick=()=>respond(messages.get(m.id));
          tools.append(b);
        }
        if(mine)line.prepend(tools);
        else line.append(tools);
      }
      row.append(line);
      if(mine&&seen===m.id){
        const receipt=el('div','chat-seen');
        receipt.title=t('Seen by {name}',{name:entry.user.userName});
        receipt.setAttribute('aria-label',receipt.title);
        receipt.append(face(entry.user));
        row.append(receipt);
      }
      return row;
    }
    function updatePagination(){
      pagination.replaceChildren();
      const first=messages.keys().next().value;
      if(more&&first){
        const link=el('a','',t('Earlier messages'));
        link.href=route(peer)+'&before='+first;
        link.dataset.older='';
        link.onclick=e=>{
          if(e.metaKey||e.shiftKey||e.ctrlKey||e.altKey)return;
          e.preventDefault();
          loadOlder();
        };
        pagination.append(link);
      }else if(!earlier)pagination.append(intro());
      if(earlier){
        const latest=el('a','',t('Latest messages'));
        latest.href=route(peer);
        pagination.append(latest);
      }
    }
    function draw(){
      if(signal.aborted||!active)return;
      const rows=[...messages.values()];
      const seen=rows.findLast(m=>m.id<=readThrough)?.id;
      // Preserve images, keyboard focus and any open actions on rows that
      // didn't change. Never reset a draft on a live event.
      const existing=new Map([...list.children].map(node=>[Number(node.dataset.message),node]));
      let cursor=list.firstElementChild;
      for(const [i,m] of rows.entries()){
        const old=existing.get(m.id);
        const row=renderMessage(m,rows[i-1],rows[i+1],seen);
        if(!old||!old.isEqualNode(row)){
          if(old){
            if(popup&&old.contains(popup.button))popup.close(false);
            old.replaceWith(row);
          }else list.insertBefore(row,cursor);
          cursor=row.nextElementSibling;
        }else cursor=old.nextElementSibling;
        existing.delete(m.id);
      }
      for(const node of existing.values())node.remove();
      if(replyToId&&messages.has(replyToId))previewCopy.textContent=summary(messages.get(replyToId));
      if(forwardDialog&&messages.get(Number(forwardDialog.dataset.message))?.unsent)forwardDialog.close();
      if(photoDialog&&messages.get(Number(photoDialog.dataset.message))?.unsent)photoDialog.close();
      if(stick)scroller.scrollTop=scroller.scrollHeight;
      markRead(rows.at(-1));
    }
    async function markRead(last){
      if(earlier||!active||!ready||document.hidden||reading||last?.senderId!==peer||last.id<=lastRead)return;
      reading=true;
      try{
        const response=await fetch(url+'/read',{method:'POST',mode:'same-origin',redirect:'error',signal});
        if(response.ok){lastRead=last.id;notify();}
      }catch{ /* Retry on the next visibility change or refresh. */ }
      finally{
        reading=false;
        // A second message can arrive while the previous receipt is pending.
        const latest=[...messages.values()].at(-1);
        if(!signal.aborted&&latest?.id>last.id)markRead(latest);
      }
    }
    function replaceMessage(m){
      if(messages.has(m.id))messages.set(m.id,m);
      for(const [id,prior] of messages)if(prior.replyTo?.id===m.id)messages.set(id,{...prior,replyTo:m});
      if(m.unsent&&replyToId===m.id)previewCopy.textContent=summary(m);
    }
    function accept(data,fromTop=false){
      if(data?.with?.id!==peer||!valid(data.with))throw Error();
      if(data.blocked){
        expirePresence();
        popup?.close(false);
        photoDialog?.close();forwardDialog?.close();listingDialog?.close();
        revision++;
        messages.clear();queued.clear();bars.replaceChildren();list.replaceChildren();pending.replaceChildren();pagination.replaceChildren();
        for(const file of [...drafts])discard(file);
        input.value='';
        replyToId=null;
        preview.hidden=true;
        blocked.hidden=false;form.hidden=true;ready=false;
        listingVersion='';
        return;
      }
      blocked.hidden=true;form.hidden=false;
      readThrough=Math.max(readThrough,data.otherLastReadMessageId||0);
      const rows=data.messages||[];
      if(!fromTop&&!earlier&&queued.size)for(const message of rows)reconcile(message);
      if(fromTop){
        more=!!data.hasMore;
        older=true;
      }else{
        if(!older)more=!!data.hasMore;
        entry.user=data.with;
        entry.conversation=data.conversationId;
        heading(data.online);
        if(!full)remember();
        if(data.listings)listings=data.listings;
      }
      if(!older)messages.clear();
      for(const m of rows){
        if(m.unsent)replaceMessage(m);
        if(!messages.get(m.id)?.unsent)messages.set(m.id,m);
      }
      const all=[...messages.values()].sort((a,b)=>a.id-b.id);
      messages.clear();
      for(const item of all)messages.set(item.id,item);
      ready=true;
      updatePagination();
      updateListings();
      draw();
      updateComposer();
      if(wantFocus&&active){input.focus({preventScroll:true});wantFocus=false;}
    }
    async function refresh(){
      if(!active||signal.aborted||disabled||document.hidden)return;
      if(requesting){refreshQueued=true;return;}
      requesting=true;
      try{
        do{
          refreshQueued=false;
          const start=revision;
          const data=await request(url+(earlier?'?before='+before:''),{signal});
          if(signal.aborted||!active)return;
          if(start!==revision){refreshQueued=true;continue;}
          accept(data);
        }while(refreshQueued);
      }catch{
        if(signal.aborted)return;
        const retry=button(t('Retry'),'',refresh);
        pagination.replaceChildren(el('span','',failedText()),retry);
      }finally{requesting=false;}
    }
    async function loadOlder(){
      if(!ready||readingOlder||!more||!active)return;
      const first=messages.keys().next().value;
      if(!first)return;
      readingOlder=true;
      pagination.setAttribute('aria-busy','true');
      try{
        const data=await request(url+'?before='+first,{signal});
        if(!active||!ready||signal.aborted)return;
        const anchor=scroller.scrollHeight-scroller.scrollTop;
        stick=false;
        accept(data,true);
        scroller.scrollTop=scroller.scrollHeight-anchor;
      }catch{if(!signal.aborted)output.textContent=failedText();}
      finally{
        readingOlder=false;
        pagination.removeAttribute('aria-busy');
      }
    }
    let readingOlder=false;
    scroller.onscroll=()=>{
      stick=scroller.scrollHeight-scroller.scrollTop-scroller.clientHeight<80;
      if(scroller.scrollTop<60&&!stick)loadOlder();
    };
    scroller.addEventListener('load',e=>{
      if(active&&stick&&e.target.tagName==='IMG')scroller.scrollTop=scroller.scrollHeight;
    },true);
    function toggleEmoji(open,restore=false){
      if(emoji.disabled)open=false;
      emojiMenu.hidden=!open;
      emoji.setAttribute('aria-expanded',String(open));
      if(open)emojiMenu.firstElementChild.focus({preventScroll:true});
      else if(restore) emoji.focus({preventScroll:true});
    }
    for(const [symbol,label] of [['❤️','Love'],['😆','Haha'],['😮','Wow'],['😢','Sad'],['😡','Angry'],['👍','Like']]){
      const pick=button(symbol,'',()=>{
        toggleEmoji(false);
        send(symbol);
      });
      pick.setAttribute('aria-label',t(label));
      pick.title=t(label);
      emojiMenu.append(pick);
    }
    emojiMenu.onkeydown=e=>{
      if(e.key==='Escape'){
        e.stopPropagation();e.preventDefault();toggleEmoji(false,true);
        return;
      }
      const i=[...emojiMenu.children].indexOf(e.target);
      const direction=document.documentElement.dir==='rtl'?-1:1;
      const k={ArrowLeft:i-direction,ArrowRight:i+direction,Home:0,End:5}[e.key];
      if(k!==undefined){e.preventDefault();emojiMenu.children[(k+6)%6].focus();}
    };
    for(const type of ['focusin','pointerdown'])document.addEventListener(type,e=>{
      if(!emojiMenu.hidden&&!smilies.contains(e.target))toggleEmoji(false);
    },{signal});
    function updateComposer(){
      const empty=!drafts.length&&!input.value.trim();
      input.disabled=!ready;
      attach.disabled=!ready||drafts.length>=10;
      submit.hidden=empty;
      submit.disabled=!ready||empty||drafts.some(p=>!p.name);
      smilies.hidden=!empty;
      emoji.disabled=!ready;
      if(!empty)toggleEmoji(false);
    }
    updateComposer();
    input.oninput=()=>{
      input.style.height='auto';
      input.style.height=Math.min(input.scrollHeight,120)+'px';
      updateComposer();
    };
    input.onkeydown=e=>{
      if(e.isComposing||e.keyCode===229)return;
      if(e.key==='Enter'&&!e.shiftKey){
        e.preventDefault();
        if(!submit.disabled)send(input.value);
      }else if(e.key==='Escape'&&replyToId){
        e.preventDefault();
        e.stopPropagation();
        respond(null);
      }
    };
    function discard(file) {
      const idx=drafts.indexOf(file);
      if(idx<0)return;
      file.request.abort();
      URL.revokeObjectURL(file.src);
      file.node.remove();
      drafts.splice(idx,1);
      updateComposer();
    }
    function isPhoto(file){
      return file.type.startsWith('image/') ||
        (!file.type||file.type==='application/octet-stream')&&/\.hei[cf]$/i.test(file.name);
    }
    function attachFile(file){
      const src=URL.createObjectURL(file);
      const node=el('div','chat-draft');
      const draft={src,node,request:new AbortController()};
      drafts.push(draft);
      node.setAttribute('aria-busy','true');
      const remove=button(t('Remove photo'),'close',()=>discard(draft));
      remove.dataset.removePhoto='';
      const preview=image(src);
      preview.onerror=()=>{
        preview.onerror=null;
        if(draft.name)preview.src=imageURL(draft.name);
      };
      node.append(preview,remove);
      tray.append(node);
      updateComposer();
      photoUploads=photoUploads.then(async()=>{
        if(draft.request.signal.aborted)return;
        const payload=new FormData();
        payload.append('file',file);
        const {name}=await request('/api/messages/media',{method:'POST',body:payload,signal:draft.request.signal});
        if(draft.request.signal.aborted)return;
        if(!imageURL(name))throw Error();
        draft.name=name;
        if(preview.complete&&!preview.naturalWidth){
          preview.onerror=null;
          preview.src=imageURL(name);
        }
        node.setAttribute('aria-busy','false');
        updateComposer();
      }).catch(error=>{
        if(draft.request.signal.aborted)return;
        discard(draft);
        output.textContent=error.code==='emailUnverified'?t('Confirm your email address to send messages.'):t('That photo didn’t upload. Try again.');
      });
    }
    function attachFiles(items){
      if(!ready||!active)return;
      output.textContent='';
      for(const file of items){
        if(!isPhoto(file))continue;
        if(drafts.length===10){output.textContent=t('Up to {count} photos per message.',{count:10});break;}
        if(file.size>15*1024*1024){output.textContent=t('Photos can be up to 15 MB.');continue;}
        attachFile(file);
      }
      input.focus({preventScroll:true});
    }
    picker.onchange=()=>{attachFiles([...picker.files]);picker.value='';};
    input.onpaste=e=>{
      const files=Array.from(e.clipboardData.files).filter(isPhoto);
      if(!files.length||e.clipboardData.getData('text/plain'))return;
      e.preventDefault();
      attachFiles(files);
    };
    thread.ondragover=e=>{
      if(!ready||!e.dataTransfer.types.includes('Files'))return;
      e.preventDefault();drop.hidden=false;
    };
    thread.ondragleave=e=>{if(!thread.contains(e.relatedTarget))drop.hidden=true;};
    thread.ondrop=e=>{
      drop.hidden=true;
      if(!e.dataTransfer.files.length)return;
      e.preventDefault();
      attachFiles(e.dataTransfer.files);
    };
    form.onsubmit=e=>{e.preventDefault();if(!submit.disabled)send(input.value);};
    function send(text){
      if(!ready||!active||signal.aborted||drafts.some(p=>!p.name))return;
      const body=text.trim();
      if(!body&&!drafts.length)return;
      const images=drafts.map(draft=>draft.name);
      const payload={body,images,replyToId,listingId};
      const row=el('div','chat-outgoing');
      if(images.length)row.append(photos(images,src=>{photoDialog=previewPhoto(src);}));
      if(body)row.append(el('p','',body));
      pending.append(row);
      stick=true;
      scroller.scrollTop=scroller.scrollHeight;
      for(const file of [...drafts])discard(file);
      input.value='';input.style.height='auto';output.textContent='';
      respond(null);
      listingId=null;entry.listing=null;
      if(!full)remember();
      updateComposer();
      const key=++sequence;
      queued.set(key,{payload,row,after:[...messages.keys()].at(-1)||0});
      submitPending(key);
    }
    function delivered(key){
      queued.get(key)?.row.remove();
      queued.delete(key);
    }
    // An interrupted request can still have committed. Reconcile an
    // unseen echo at most once, preferring an active send over an older
    // uncertain one. A definite rejection must keep its own retry button.
    function reconcile(message){
      if(message.senderId!==viewer||message.unsent||messages.has(message.id))return;
      let uncertain;
      for(const [key,item] of queued){
        const {payload}=item;
        if(message.id<=item.after||payload.body!==message.body||
            payload.replyToId!==(message.replyTo?.id||null)||
            payload.listingId!==(message.listingId||null)||
            JSON.stringify(payload.images)!==JSON.stringify(message.images||[]))continue;
        if(item.sending){delivered(key);return;}
        if(item.uncertain)uncertain??=key;
      }
      if(uncertain!==undefined)delivered(uncertain);
    }
    async function submitPending(key){
      const current=queued.get(key);
      if(!current||current.sending||current.checking||!ready||signal.aborted)return;
      const {payload,row}=current;
      if(current.uncertain){
        current.checking=true;
        try{
          const data=await request(url,{signal});
          if(signal.aborted||!active||!ready)return;
          if(data.blocked){accept(data);return;}
          for(const message of data.messages||[]){
            reconcile(message);
            if(!queued.has(key)){refresh();return;}
          }
        }catch {return;}
        finally{current.checking=false;}
      }
      current.sending=true;
      row.querySelector('button.chat-retry')?.remove();
      row.setAttribute('aria-busy','true');
      try{
        const data=await sendJSON(url,payload);
        if(!number(data?.message?.id))throw Error();
        if(signal.aborted||!ready)return;
        delivered(key);
        output.textContent='';
        notify();
        if(earlier){output.textContent=t('Latest messages');return;}
        integrate(data.message);
      }catch(error){
        if(signal.aborted||!queued.has(key))return;
        current.sending=false;
        current.uncertain=!error.status;
        row.setAttribute('aria-busy','false');
        const retry=button(t('Not sent · Tap to try again'),'',()=>submitPending(key));
        retry.className='chat-retry';
        row.append(retry);
        if(error.code==='emailUnverified')output.textContent=t('Confirm your email address to send messages.');
        if(error.code==='blocked')refresh();
        if(stick)scroller.scrollTop=scroller.scrollHeight;
      }
    }
    function integrate(message){
      if(messages.has(message.id)||earlier)return;
      revision++;
      // Sending also advances the sender's read position on the server.
      // Apply it with the reply so a later refresh cannot move Retry.
      if(message.senderId===peer)readThrough=Math.max(readThrough,message.id);
      messages.set(message.id,message);
      if(messages.size===1&&!more)updatePagination();
      draw();
      if(message.listingId&&!listings.some(l=>l.id===message.listingId))refresh();
      else updateListings();
    }
    function live(event){
      if(signal.aborted||blocked.hidden===false)return;
      const msg=event.message;
      if(event.kind==='read'){
        if(number(event.messageId))readThrough=Math.max(readThrough,event.messageId);
        draw();
      }else if(event.kind==='update'&&number(msg?.id)){
        revision++;
        replaceMessage(msg);
        draw();
        if(listings.length)refresh();
      }else if(!earlier&&event.kind==='message'&&number(msg?.id)&&ready&&active){
        reconcile(msg);
        integrate(msg);
      }
    }
    function updateListings(){
      const items=listings.slice(0,2).map(item=>{
        let {turns,lastSenderId}=item;
        for(const m of messages.values()){
          if(m.id<=item.throughMessageId||m.unsent)continue;
          if(m.senderId!==lastSenderId)turns++;
          lastSenderId=m.senderId;
        }
        return {...item,turns};
      });
      const key=JSON.stringify(items);
      if(listingVersion===key)return;
      listingVersion=key;
      bars.replaceChildren();
      for(const item of items){
        const bar=el('div','chat-listing');
        const link=el('a');
        link.href=listingHref(item);
        link.onclick=async e=>{
          if(e.button||e.ctrlKey||e.metaKey||e.shiftKey||e.altKey)return;
          e.preventDefault();
          if(link.getAttribute('aria-busy')==='true')return;
          link.setAttribute('aria-busy','true');
          try{
            const {listing}=await request('/api/listings/'+item.id,{signal});
            if(active&&!signal.aborted)listingDialog=listingDetail(listing);
          }catch{
            if(active&&!signal.aborted)location.assign(link.href);
          }finally{link.removeAttribute('aria-busy');}
        };
        const cover=el('span','chat-cover');
        const src=coverURL(item.photo);
        cover.append(src?image(src):icon('image'));
        const copy=el('span');
        copy.append(el('strong','',item.title),el('small','',price(item)));
        link.append(cover,copy,icon('next'));
        bar.append(link);
        if(item.myRating||item.turns>=7){
          const seller=item.sellerId===peer;
          const rate=button(item.myRating?'★ '+item.myRating.stars+' '+t('Rated'):seller?t('Rate seller'):t('Rate buyer'),'',()=>{
            listingDialog=ratingDialog(item,entry.user,rating=>{
              const target=listings.find(l=>l.id===item.id);
              if(target)target.myRating=rating;
              updateListings();
            });
          });
          if(item.myRating)rate.title=t('Change your rating');
          bar.append(rate);
        }
        bars.append(bar);
      }
    }
    async function update(button,path,method,data) {
      if(!active||!ready||signal.aborted)return;
      button.disabled=true;
      try{
        const res=await fetch(url+path,{mode:'same-origin',redirect:'error',method,
          headers:{'content-type':'application/json'},body:JSON.stringify(data)});
        if(!res.ok)throw Error();
        if(method==='DELETE'){
          const {message}=await res.json();
          if(!message?.unsent)throw Error();
          live({kind:'update',message});
          notify();
        }
        return true;
      }catch{output.textContent=failedText();}
      finally{button.disabled=false;}
    }
    function showMenu(button) {
      popup?.close(false);
      const mine=button.closest('article').dataset.mine==='true';
      const id=Number(button.dataset.id);
      if (!Number.isSafeInteger(id) || id<=0) return;
      const menu=element('div'), listeners=new AbortController(), signal=listeners.signal;
      menu.id='message-actions';
      menu.tabIndex=-1;
      menu.setAttribute('role','menu');
      menu.setAttribute('aria-label',t('More actions'));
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
        const b=element('button',t(label));
        b.type='button';
        b.dataset.action=action;
        b.setAttribute('role','menuitem');
        b.onclick=run;
        return b;
      }
      function result(ok) {
        const text=element('p',ok?t('Thanks - an admin will take a look.'):failedText());
        text.className=ok?'success':'danger';
        text.setAttribute('role','status');
        view(text);
      }
      async function change(reason) {
        menu.querySelectorAll('button').forEach(b=>b.disabled=true);
        const ok=reason?await update(button,'/'+id+'/report','POST',{reason}):await update(button,'/'+id,'DELETE');
        if (!ok || reason) return result(!!ok);
        close();
      }
      function report() {
        const reasons=[['spam','Spam'],['harassment','Harassment or hate'],['misleading','Misleading'],['other','Something else']];
        view(element('p',t('What’s wrong with this message?')),...reasons.map(([reason,label])=>item(reason,label,()=>change(reason))));
      }
      function unsend() {
        const confirm=item('ConfirmUnsend','Unsend',()=>change());
        confirm.className='danger';
        view(element('p',t('Unsend for everyone? It can’t be undone.')),confirm,item('Cancel','Cancel',()=>close()));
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
      if (!message || message.unsent || form.hidden || !active || forwardDialog) {
        output.textContent=t('This message is no longer available.');
        return;
      }
      const body=message.body||'', images=message.images||[];
      const dialog=forwardDialog=element('dialog');
      dialog.id='message-forward';
      dialog.dataset.message=id;
      dialog.setAttribute('aria-label',t('Forward'));
      const head=element('div'), close=element('button','×'), quote=element('div'), feedback=element('p');
      head.className='forward-head';
      close.type='button';
      close.setAttribute('aria-label',t('Close'));
      close.onclick=()=>dialog.close();
      head.append(element('h2',t('Forward')),close);
      quote.className='forward-preview';
      for (const name of images.slice(0,5)) {
        if (!imageURL(name)) continue;
        const img=element('img');
        img.src=imageURL(name);
        img.alt=t('Message attachment');
        quote.append(img);
      }
      if (images.length>5) quote.append(element('span','+'+(images.length-5)));
      if (body) quote.append(element('p',body));
      feedback.setAttribute('role','status');
      const search=element('input'), tabs=element('div'), list=element('div');
      search.type='search';
      search.placeholder=t('Search people');
      search.maxLength=80;
      search.setAttribute('aria-label',t('Search people'));
      tabs.className='forward-tabs';
      list.className='forward-list';
      let timer,request,tab='user',chats=[];
      const sent=new Set(),pending=new Set();
      async function send(user,button) {
        if (!dialog.open || sent.has(user.id) || pending.has(user.id) || messages.get(id)?.unsent || !messages.has(id) || !active) return;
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
          feedback.textContent=t('Sent to {name}',{name:user.userName});
          notify();
          if (peer===user.id) refresh();
        } catch {
          feedback.className='danger';
          feedback.textContent=t('That didn’t go through. Try again.');
        } finally {
          pending.delete(user.id);
          for (const item of list.querySelectorAll('button')) if (item.dataset.recipient===String(user.id)) {
            item.disabled=sent.has(user.id);
            item.lastElementChild.textContent=t(item.disabled?'Sent':'Send');
          }
        }
      }
      function results(people) {
        list.replaceChildren();
        for (const user of people) {
          if (!Number.isSafeInteger(user?.id) || user.id<=0 || !user.userName) continue;
          const pick=element('button'), avatar=face(user);
          pick.type='button';
          pick.dataset.recipient=user.id;
          pick.disabled=sent.has(user.id)||pending.has(user.id);
          pick.append(avatar,element('strong',user.userName),element('span',t(sent.has(user.id)?'Sent':'Send')));
          pick.onclick=()=>send(user,pick);
          list.append(pick);
        }
        if (!list.childElementCount) list.append(element('p',search.value.trim()?t('No one found'):t('No chats yet. Search for someone to start one.')));
      }
      function showChats() {
        if (search.value.trim()) return;
        for (const b of tabs.children) b.setAttribute('aria-pressed',b.dataset.tab===tab);
        results(chats.filter(c=>tab==='unread'?c.unread:!!c.marketplace===(tab==='marketplace')).map(c=>c.other));
      }
      for (const [key,name] of [['user','User'],['marketplace','Marketplace'],['unread','Unread']]) {
        const b=element('button',t(name));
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
        list.replaceChildren(element('p',t('Searching…')));
        const token=request=new AbortController();
        timer=setTimeout(async()=>{
          try {
            const res=await fetch('/api/messages/people?q='+encodeURIComponent(q),{signal:token.signal,cache:'no-store',mode:'same-origin',redirect:'error'});
            if (!res.ok) throw Error();
            const data=await res.json();
            if (!token.signal.aborted) results(data.people);
          } catch {if (!token.signal.aborted) list.replaceChildren(element('p',t('Unable to search. Please try again.')))}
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
      list.append(element('p',t('Loading…')));
      try {
        const res=await fetch('/api/messages',{mode:'same-origin',redirect:'error',cache:'no-store'});
        if (!res.ok) throw Error();
        chats=(await res.json()).conversations;
        showChats();
      } catch {if(!search.value.trim()) list.replaceChildren(element('p',t('Unable to load chats. Search for a person instead.')))}
    }
    function hideOverlays(){
      popup?.close(false);
      for(const overlay of [forwardDialog,photoDialog,listingDialog])overlay?.close();
      toggleEmoji(false);
      drop.hidden=true;
    }
    function destroy(){
      active=false;
      clearTimeout(presenceTimer);
      hideOverlays();
      events.abort();
      for(const draft of [...drafts])discard(draft);
      host.remove();
    }
    list.replaceChildren(el('p','chat-empty',t('Loading…')));
    return {
      id:peer,host,refresh,destroy,event:live,
      setListing(id){listingId=id;},
      focus(){
        if(ready)input.focus({preventScroll:true});
        else wantFocus=true;
      },
      active(value){
        if(value===active)return;
        active=value;
        if(!value){hideOverlays();return;}
        refresh();
      }
    };
  }

  // Listing context and rating controls stay attached to this conversation.
  // The server rechecks the parties and the number of turns on each rating.
  function listingHref(item){
    return pagePath(item.pinId?'/pin/'+item.pinId+'?listing='+item.id:'/map?show=market&listing='+item.id);
  }
  function coverURL(file){
    if(!panel.dataset.avatars||typeof file!=='string'||!/^[\w-][\w./-]*$/.test(file)||file.includes('..'))return '';
    return panel.dataset.avatars+file;
  }
  function price(item){
    const info=[];
    if(item.price!=null){
      try{
        info.push(new Intl.NumberFormat(locale,{style:'currency',currency:item.currency||'USD'}).format(item.price));
      }catch{info.push(String(item.price));}
    }
    if(item.status==='pending')info.push(t('Pending'));
    if(item.status==='sold')info.push(t('Sold'));
    return info.join(' · ');
  }
  function sheet(title){
    const dialog=el('dialog','chat-sheet');
    dialog.setAttribute('aria-label',title);
    const heading=el('div','chat-sheet-head');
    heading.append(el('h2','',title),button(t('Close'),'close',()=>dialog.close()));
    dialog.append(heading);
    dialog.onclick=e=>{
      if(e.target!==dialog)return;
      const r=dialog.getBoundingClientRect();
      if(e.clientX<r.left||e.clientX>r.right||e.clientY<r.top||e.clientY>r.bottom)dialog.close();
    };
    dialog.onclose=()=>dialog.remove();
    document.body.append(dialog);
    dialog.showModal();
    return dialog;
  }
  function listingDetail(item){
    const dialog=sheet(item.title);
    const media=el('div','chat-sheet-photos');
    for(const file of (item.photos||[])){
      const src=coverURL(file);
      if(src)media.append(image(src));
    }
    const link=el('a','',t('Marketplace'));
    link.href=listingHref(item);
    dialog.append(media,el('strong','',price(item)),el('p','',item.description||''),el('small','',item.location?.name||''),link);
    return dialog;
  }
  function ratingDialog(item,user,onSave){
    const seller=item.sellerId===user.id;
    const title=seller?t('Rate seller'):t('Rate buyer');
    const dialog=sheet(title);
    dialog.classList.add('chat-rate');
    const question=seller?'How was your experience buying from {name}?':'How was your experience selling to {name}?';
    dialog.append(el('strong','',t(question,{name:user.userName})),el('small','',t('Ratings and reviews are visible to everyone on Chronopin.')));
    const stars=el('div','chat-stars'), label=el('span'), subtitle=el('strong'), tags=el('div','chat-tags');
    const body=el('textarea'), warning=el('output');
    const words=['Very poor','Poor','Fair','Good','Excellent'];
    const choices=seller?[['fairPricing','Fair Pricing'],['asDescribed','Item As Described'],['onTime','On-Time Meet Up'],['communication','Communication']]:
      [['onTime','On-Time Meet Up'],['communication','Communication'],['payment','Reliable Payment'],['polite','Polite']];
    const picked=new Set(item.myRating?.tags||[]);
    let rating=item.myRating?.stars||0;
    const submit=button(t('Submit'),'',async()=>{
      if(!rating||submit.disabled)return;
      submit.disabled=true;
      try{
        const response=await sendJSON('/api/listings/'+item.id+'/ratings',{userId:user.id,stars:rating,tags:[...picked],body:body.value.trim()});
        onSave(response.rating);
        dialog.close();
      }catch{warning.textContent=failedText();submit.disabled=false;}
    });
    submit.className='chat-rate-submit';
    body.placeholder=t('Tell others about your experience (optional)');
    body.setAttribute('aria-label',body.placeholder);
    body.maxLength=750;
    body.value=item.myRating?.body||'';
    stars.setAttribute('role','radiogroup');
    stars.setAttribute('aria-label',title);
    const paint=value=>{
      label.textContent=value?t(words[value-1]):'';
      [...stars.children].forEach((b,i)=>{
        b.classList.toggle('filled',i<value);
        b.setAttribute('aria-checked',i+1===rating);
        b.tabIndex=i+1===(rating||1)?0:-1;
      });
    };
    function choose(n){
      if((rating>=4)!==(n>=4))picked.clear();
      rating=n;
      submit.disabled=!n;
      subtitle.hidden=tags.hidden=!n;
      subtitle.textContent=t(n>=4?'What went well?':'What could be improved?');
      tags.replaceChildren();
      for(const [key,text] of choices){
        const tag=button(t(text),'',()=>{
          if(picked.has(key))picked.delete(key);
          else picked.add(key);
          tag.setAttribute('aria-pressed',picked.has(key));
        });
        tag.setAttribute('aria-pressed',picked.has(key));
        tags.append(tag);
      }
      paint(rating);
    }
    words.forEach((word,i)=>{
      const star=button('★','',()=>choose(i+1));
      star.setAttribute('role','radio');
      star.setAttribute('aria-label',t(word));
      star.onmouseenter=()=>paint(i+1);
      stars.append(star);
    });
    stars.onmouseleave=()=>paint(rating);
    stars.onkeydown=e=>{
      const step={ArrowLeft:-1,ArrowRight:1,ArrowUp:-1,ArrowDown:1}[e.key];
      if(!step)return;
      e.preventDefault();
      choose(((rating||1)+step+4)%5+1);
      stars.children[rating-1].focus();
    };
    choose(rating);
    dialog.append(stars,label,subtitle,tags,body,warning,submit);
    return dialog;
  }
})();
