;(() => {
  const root = document.querySelector('.people-page');
  if (!root) return;
  const get = s => root.querySelector(s), prefix = location.pathname.match(/^(.*?)\/people\/?$/)?.[1] || '';
  const people = JSON.parse(get('#people-index').textContent);
  const tabs = get('.people-tabs'), filters = get('.people-facets'), panel = get('#people-panel');
  const list = get('ul'), summary = get('#people-panel p'), more = get('.people-more');
  const sort = get('select'), reverse = get('.people-controls button'), search = get('input');
  const buttons = [...tabs.children], byId = new Map(people.map(p => [p.id, p]));
  const cards = new Map([...list.children].map(li => [+li.dataset.person, li]));
  const fold = s => s.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();
  const el = (tag, text, cls) => {
    const node = document.createElement(tag);
    if (text) node.textContent = text;
    if (cls) node.className = cls;
    return node;
  };
  for (const p of people) {
    p.key = fold(p.name);
    p.details = fold(p.line);
    p.party = p.party === 'Democrat' ? 'Democratic' : p.party;
  }

  // A missing score is a gap. One point or two are evidence, not a polygon.
  function radar(phases) {
    const shape = (tag, attrs) => {
      const node = document.createElementNS('http://www.w3.org/2000/svg', tag);
      for (const [key, value] of Object.entries(attrs)) node.setAttribute(key, value);
      return node;
    };
    const svg = shape('svg', {viewBox:'0 0 60 60', width:40, height:40, role:'img', 'aria-label':'Life phases'});
    const colors = ['#3b82f6','#84cc16','#f97316','#a855f7','#06b6d4','#ec4899','#eab308','#94a3b8'];
    const points = scores => scores.flatMap((n,i) => {
      const a = i*Math.PI/4;
      return n == null ? [] : [[(30+Math.sin(a)*4.6*n).toFixed(2),(30-Math.cos(a)*4.6*n).toFixed(2)]];
    });
    for (const n of [5,2.5]) svg.append(shape('polygon',{points:points(Array(8).fill(n)).join(' '),
      stroke:'currentColor', 'stroke-width':n===5?.8:.6, opacity:n===5?.4:.15, fill:'none'}));
    phases.forEach((scores, i) => {
      const pts = points(scores), color = colors[i % colors.length], closed = pts.length > 2;
      if (pts.length >= 2) svg.append(shape(closed ? 'polygon' : 'polyline', {points:pts.join(' '), stroke:color,
        'stroke-width':1.25,'stroke-linejoin':'round',fill:closed?color:'none','fill-opacity':.22}));
      if (!closed) for (const [cx,cy] of pts) svg.append(shape('circle',{cx,cy,r:2.4,fill:color}));
    });
    return svg;
  }

  function card(p) {
    let li = cards.get(p.id);
    if (!li) {
      li = el('li');
      li.dataset.person = p.id;
      const link = el('a'), portrait = el('span',p.initials,'people-photo'), caption = el('span','','people-caption');
      link.href = prefix+'/person/'+p.slug;
      if (p.photo) {
        const img = el('img');
        Object.assign(img,{alt:'',width:250,height:312,loading:'lazy',decoding:'async',referrerPolicy:'no-referrer'});
        img.onerror = () => img.remove();
        img.src = p.photo;
        portrait.append(img);
      }
      caption.append(el('strong',p.name),el('small',p.line));
      link.append(portrait,caption);
      li.append(link);
      cards.set(p.id, li);
    }
    const photo = li.querySelector('.people-photo');
    if (!photo.dataset.ready) {
      photo.dataset.ready = 'true';
      const img = photo.querySelector('img');
      if (img?.complete && !img.naturalWidth) img.remove();
      if (p.radar.length) photo.append(radar(p.radar));
    }
    return li;
  }
  list.addEventListener('error', e => {if (e.target.tagName === 'IMG') e.target.remove()}, true);

  let tab, group, facet, descending = true, shown = 60, offset = 0;
  const all = () => true;
  function buildFilters() {
    filters.replaceChildren();
    filters.scrollLeft = 0;
    facet = all;
    function add(label, match) {
      const count = group.filter(match).length;
      if (!count || (match !== all && count === group.length)) return;
      const button = el('button',label);
      button.type = 'button';
      button.setAttribute('aria-pressed', match === all);
      button.append(el('span',String(count)));
      button.addEventListener('click', () => {
        facet = match;
        for (const b of filters.children) b.setAttribute('aria-pressed', b===button);
        reset();
      });
      filters.append(button);
    }
    add('All', all);
    add('In office', p => p.active===true);
    add('Former', p => p.active===false);
    for (const [key,max] of [['role',8],['party',6]]) {
      const counts = new Map();
      for (const p of group) if (p[key]) counts.set(p[key], (counts.get(p[key])||0)+1);
      const top = [...counts].sort(([a,x],[b,y]) => y-x || a.localeCompare(b));
      for (const [label] of top.slice(0,max)) add(label, p => p[key]===label);
    }
    add('Disclosed trades', p => p.trades>0);
    if (!group.some(p => p.active != null)) {
      add('Living', p => p.living);
      add('Deceased', p => !p.living);
    }
  }

  function render() {
    const q = fold(search.value.trim()), axis = sort.selectedIndex - 3, dir = descending ? -1 : 1;
    const found = q ? people.filter(p => p.key.includes(q)||p.details.includes(q)) : group.filter(facet);
    if (axis >= 0) for (const p of found) p.best = p.radar.reduce((v,s) => Math.max(v,s[axis]??-1),-1);
    found.sort((a,b) => {
      let delta = 0;
      if (axis >= 0) {
        if (a.best<0 || b.best<0) return (a.best<0)-(b.best<0) || a.name.localeCompare(b.name);
        delta = a.best-b.best;
      } else if (sort.value==='complete') {
        delta = a.trades-b.trades || a.axes-b.axes || a.pins-b.pins;
      } else if (!q && sort.value==='recent' && ['president','vice-president','former'].includes(tab)) {
        delta = (a.exit??'9999').localeCompare(b.exit??'9999');
      }
      const named = a.name.localeCompare(b.name);
      if (!q && sort.value==='recent') return dir*(delta || -named);
      return dir*delta || (q && b.key.startsWith(q)-a.key.startsWith(q)) || (sort.value==='name'?dir:1)*named;
    });
    tabs.hidden = !!q;
    filters.hidden = !!q || filters.children.length<2;
    panel.setAttribute('role', q ? 'region':'tabpanel');
    if (q) {
      panel.removeAttribute('aria-labelledby');
      panel.setAttribute('aria-label','Search results');
    } else {
      panel.removeAttribute('aria-label');
      panel.setAttribute('aria-labelledby','tab-'+tab);
    }
    summary.hidden = !q && !!found.length;
    summary.textContent = found.length ? found.length===1 ? '1 person matches' : found.length+' people match' : 'No one matches that name.';
    if (offset>=found.length) offset = 0;
    const slice = found.slice(offset,offset+shown).map(card);
    if (slice.length!==list.children.length || slice.some((li,i) => list.children[i]!==li)) list.replaceChildren(...slice);
    const left = found.length-offset-shown;
    more.hidden = left<=0;
    more.textContent = 'More · '+Math.max(0,left);
  }
  function reset() { shown=60; offset=0; render() }
  function choose(key, initial=false) {
    const picked = buttons.find(b => b.dataset.key===key) || buttons[0];
    tab = picked.dataset.key;
    group = tab==='all' ? people : people.filter(p => p.tab===tab);
    for (const b of buttons) {
      b.setAttribute('aria-selected',b===picked);
      b.tabIndex = b===picked ? 0 : -1;
    }
    buildFilters();
    if (initial) {
      offset = Math.max(0,parseInt(new URLSearchParams(location.search).get('offset'),10)||0);
      render();
    } else {
      history.replaceState(history.state,'','#'+encodeURIComponent(tab));
      reset();
    }
    if (tab!=='all') picked.scrollIntoView({block:'nearest',inline:'nearest'});
  }
  buttons.forEach((b,i) => {
    b.onclick = () => choose(b.dataset.key);
    b.onkeydown = e => {
      const n = buttons.length, step = tabs.matches(':dir(rtl)') ? -1 : 1;
      const index = {ArrowRight:(i+n+step)%n,ArrowLeft:(i+n-step)%n,Home:0,End:n-1}[e.key];
      if (typeof index!=='number') return;
      e.preventDefault();
      buttons[index].focus();
      buttons[index].click();
    };
  });
  search.oninput = reset;
  search.form.onsubmit = e => {e.preventDefault();reset()};
  function direction(value) {
    descending = value;
    reverse.title = value?'Sort descending':'Sort ascending';
    reverse.setAttribute('aria-label', reverse.title);
    reverse.classList.toggle('ascending',!value);
    reset();
  }
  sort.onchange = () => direction(true);
  reverse.onclick = () => direction(!descending);
  more.onclick = () => {shown+=60;render()};
  choose(location.hash.slice(1),true);
  window.addEventListener('hashchange', () => choose(location.hash.slice(1)));

  const watch = get('.people-watch'), alert = get('.people-alert'), aside = get('aside');
  const login = () => location.assign(prefix+'/login?redirect='+encodeURIComponent(location.pathname+location.search+location.hash));
  let watching = false, signedIn = false;
  function setWatch(value) {
    watching = !!value;
    watch.setAttribute('aria-pressed',watching);
    watch.querySelector('span').textContent = watching?'Watching all trades':'Notify me of all trades';
    watch.title = watching?'Stop notifications about all stock trades':'Get a notification for every new stock trade anyone here discloses';
  }
  async function request(path,method='GET') {
    const r = await fetch('/api/people/'+path, {method,mode:'same-origin',credentials:'same-origin',
      redirect:'error',cache:'no-store',signal:AbortSignal.timeout(15000)});
    if (r.status===401) return null;
    if (!r.ok) throw Error();
    return r.json();
  }
  const lang = document.documentElement.lang || 'en';
  const money = new Intl.NumberFormat(lang,{style:'currency',currency:'USD',notation:'compact',maximumFractionDigits:1});
  const relative = new Intl.RelativeTimeFormat(lang,{numeric:'auto'});
  const overrides = new Map(), pending = new Set();
  const paths = {
    trend:'m3 17 6-6 4 4 8-8M15 7h6v6',
    pin:'M12 21s-7-6.2-7-11a7 7 0 1 1 14 0c0 4.8-7 11-7 11zM14.5 10a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0',
    eye:'M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7S2 12 2 12zM15 12a3 3 0 1 1-6 0 3 3 0 0 1 6 0',
    off:'M3 3l18 18M6 6.6A19 19 0 0 0 2 12s4 7 10 7a10 10 0 0 0 5-1.4M10 5.2q1-.2 2-.2c6 0 10 7 10 7l-2.4 3.5M9.9 9.9a3 3 0 0 0 4.2 4.2',
    dots:'M12 5h.01M12 12h.01M12 19h.01'
  };
  function icon(key) {
    const svg = document.createElementNS('http://www.w3.org/2000/svg','svg');
    const path = document.createElementNS(svg.namespaceURI,'path');
    svg.setAttribute('viewBox','0 0 24 24');
    svg.setAttribute('aria-hidden','true');
    path.setAttribute('d',paths[key]);
    svg.append(path);
    return svg;
  }
  function link(path,text,cls) {
    const a = el('a',text,cls);
    a.href = prefix + path;
    return a;
  }
  function button(label,action,cls) {
    const b = el('button',label,cls);
    b.type = 'button';
    b.onclick = action;
    return b;
  }
  function avatar(name,url) {
    const parts = name.replace(/\(.*?\)/g,'').trim().split(/\s+/);
    const initials = ((parts[0]?.[0]||'')+(parts.length>1?parts.at(-1)[0]:'')).toUpperCase();
    const mark = el('span',initials,'people-avatar');
    mark.setAttribute('aria-hidden','true');
    if (/^https:\/\//i.test(url || '')) {
      const photo = el('img');
      Object.assign(photo,{alt:'',loading:'lazy',decoding:'async',referrerPolicy:'no-referrer'});
      photo.onerror=()=>photo.remove();
      photo.src=url;
      mark.append(photo);
    }
    return mark;
  }
  const ticker = symbol => link('/search?q='+encodeURIComponent('ticker:'+symbol),symbol);
  const watched = (id,fallback) => overrides.get(id) ?? !!fallback;
  let current, scope, expanded = false, premiumAll = false;
  // One action menu follows its row without inheriting a panel's clipping.
  const popup = el('div',null,'people-popup');
  popup.id='people-watch-menu';
  popup.hidden=true;
  popup.setAttribute('role','menu');
  root.append(popup);
  let trigger, above, frame;
  function close(refocus=false) {
    if (!trigger) return;
    const old = trigger;
    trigger = null;
    popup.hidden = true;
    old.setAttribute('aria-expanded','false');
    old.removeAttribute('aria-controls');
    if (refocus) old.focus({preventScroll:true});
    popup.replaceChildren();
  }
  function position() {
    if (!trigger) return;
    const box = trigger.getBoundingClientRect();
    if (!trigger.isConnected || box.bottom<0 || box.top>innerHeight) return close();
    const x = Math.max(8,Math.min(innerWidth-popup.offsetWidth-8,box.right-popup.offsetWidth));
    popup.style.left = x+'px';
    popup.style.top = Math.max(8,Math.min(innerHeight-popup.offsetHeight-8,
      above?box.top-popup.offsetHeight-10:box.bottom+10))+'px';
    popup.style.setProperty('--arrow',Math.max(12,Math.min(popup.offsetWidth-12,box.left+box.width/2-x))+'px');
  }
  function follow() {
    if (!trigger) return;
    cancelAnimationFrame(frame);
    frame=requestAnimationFrame(position);
  }
  window.addEventListener('scroll',follow,true);
  window.addEventListener('resize',follow);
  document.addEventListener('pointerdown',e=>{
    if (trigger && !trigger.contains(e.target) && !popup.contains(e.target)) close();
  });
  document.addEventListener('focusin',e=>{
    if (trigger && !trigger.contains(e.target) && !popup.contains(e.target)) close();
  });
  document.addEventListener('keydown',e=>{
    if (trigger && (e.key==='Escape'||e.key==='Tab')) {
      if (e.key==='Escape') e.preventDefault();
      close(true);
    }
  });
  function actions(id,name,on) {
    const b = button('',()=>{
      if (trigger===b) return close(true);
      close();
      trigger=b;
      above=innerHeight-b.getBoundingClientRect().bottom<260;
      popup.classList.toggle('above',above);
      b.setAttribute('aria-expanded','true');
      b.setAttribute('aria-controls',popup.id);
      const item = button('',async()=>{
        close(true);
        if (pending.has(id)) return;
        pending.add(id);
        const same = aside.querySelectorAll('[data-person-menu="'+id+'"]');
        for (const dot of same) dot.disabled=true;
        try {
          const result=await request(id+'/trade-watch',on?'DELETE':'POST');
          if (!result) return login();
          overrides.set(id,result.watching);
          alert.textContent='';
          sidebar(current);
        } catch { alert.textContent='Could not update trade notifications. Please try again.'; }
        finally {
          pending.delete(id);
          for (const dot of aside.querySelectorAll('[data-person-menu="'+id+'"]')) dot.disabled=false;
          const target = aside.querySelector('[data-person-menu="'+id+'"]') || aside.querySelector('[aria-pressed=true]') || watch;
          if (document.activeElement===document.body) target.focus({preventScroll:true});
        }
      });
      item.setAttribute('role','menuitem');
      item.classList.toggle('danger',on);
      const disc=el('span'), caption=el('span');
      disc.append(icon(on?'off':'eye'));
      caption.append(el('b',on?'Stop watching':'Notify me of trades'),
        el('small',on?'Stop notifications about '+name+'’s stock trades':'Get a notification when '+name+' discloses new stock trades'));
      item.append(disc,caption);
      popup.setAttribute('aria-label',name);
      popup.append(item);
      popup.hidden=false;
      position();
      item.focus({preventScroll:true});
    },'people-dots');
    b.dataset.personMenu=id;
    b.title='More actions';
    b.disabled=pending.has(id);
    b.setAttribute('aria-label','More actions for '+name);
    b.setAttribute('aria-expanded','false');
    b.setAttribute('aria-haspopup','menu');
    b.append(icon('dots'));
    b.onkeydown=e=>{
      if (e.key==='ArrowDown' || e.key==='ArrowUp') {e.preventDefault();b.click();}
    };
    return b;
  }

  function premium(data) {
    if (!data) return;
    const section = el('section');
    if (data.locked) {
      const teaser=link('/premium',null,'people-teaser'), disc=el('span');
      disc.append(icon('trend'));
      teaser.append(disc,"Premium: follow traders’ portfolio moves");
      section.append(teaser);
    } else if (data.positions?.length) {
      const recent=data.positions.filter(p=>!data.recentSince || p.tradeDate>=data.recentSince);
      const all=premiumAll || !recent.length;
      const head=el('header'), title=el('h2','Premium');
      title.append(el('small',all?'All':'Recent'));
      head.append(title);
      if (recent.length && recent.length<data.positions.length) {
        const toggle=button(all?'Show less':'See more',()=>{
          premiumAll=!premiumAll;sidebar(current);get('.people-premium-toggle').focus({preventScroll:true});
        },'people-premium-toggle');
        toggle.setAttribute('aria-expanded',all);
        head.append(toggle);
      }
      section.append(head);
      const groups=new Map();
      for (const p of all?data.positions:recent) {
        if (!groups.has(p.traderSlug)) groups.set(p.traderSlug,[]);
        groups.get(p.traderSlug).push(p);
      }
      for (const [slug,moves] of groups) {
        const item=el('div',null,'people-row'), top=el('div',null,'people-line');
        const info=data.people?.[slug], name=moves[0].traderName;
        top.append(link('/person/'+encodeURIComponent(slug)+'#premium-trades',name),el('small',String(moves.length)));
        if (Number.isSafeInteger(info?.id)) top.append(actions(info.id,name,watched(info.id,info.watching)));
        item.append(top);
        for (const p of moves) {
          const line=el('div',null,'people-move');
          line.title=p.summary || '';
          line.append(el('span',({buy:'Bought',sell:'Sold',hold:'Holding',swap:'Swapped'})[p.action] || p.action),ticker(p.ticker));
          if (['put','call','short'].includes(p.instrument)) line.append(el('small',p.instrument));
          if (Number.isFinite(p.estimatedPnlPercent)) line.append(el('b',p.estimatedPnlPercent.toFixed(1)+'%',p.estimatedPnlPercent<0?'negative':'positive'));
          if (p.tradeDate) line.append(el('time',p.tradeDate.slice(5)));
          item.append(line);
        }
        section.append(item);
      }
    } else return;
    aside.append(section);
  }
  const sides=['Buy','Sell'];
  const total=(r,k)=>Object.values(r['trade'+k+'Values']||{}).reduce((a,b)=>a+b,r['trade'+k+'OtherValue']||0);
  const types={OP:'Options',CS:'Bond',GS:'Gov Bond',CT:'Crypto',PS:'Preferred',ET:'ETF',AB:'ABS',VA:'Annuity',HN:'Fund',OI:'Equity',OL:'LLC',RS:'Restricted',OT:'Other'};
  function totals(rows) {
    const pair=el('div',null,'people-totals');
    for (const side of sides) {
      const buy=side==='Buy', box=el('div',null,buy?'positive':'negative');
      const count=rows.reduce((sum,r)=>sum+(r['trade'+side+'s']||0),0);
      const value=rows.reduce((sum,r)=>sum+total(r,side),0);
      box.append(el('b',(buy?'Buys ':'Sells ')+count+(value?' · '+money.format(value):'')));
      const stats=new Map();
      for (const r of rows) {
        const values=r['trade'+side+'Values']||{};
        for (const symbol of new Set([...(r['trade'+side+'Tickers']||[]),...Object.keys(values)])) {
          const stat=stats.get(symbol)||{names:new Set(),value:0};
          stat.names.add(r.personId);
          stat.value+=values[symbol]||0;
          stats.set(symbol,stat);
        }
      }
      const top=[...stats].sort(([,a],[,b])=>b.names.size-a.names.size||b.value-a.value).slice(0,4);
      for (const [symbol,stat] of top) {
        const line=el('div');
        line.append(ticker(symbol),el('small',String(stat.names.size)+(stat.value?' · '+money.format(stat.value):'')));
        box.append(line);
      }
      pair.append(box);
    }
    return pair;
  }
  function tradeRow(r) {
    const p=byId.get(r.personId), name=r.personName||p?.name||'Unknown';
    const path=p?'/person/'+p.slug+'#trades':'/trades';
    const row=el('div',null,'people-row people-trade');
    const photo=link(path);
    photo.setAttribute('aria-label',name);
    photo.append(avatar(name,r.personPhotoUrl));
    const body=el('div'), top=el('div',null,'people-line');
    const heading=link(path);
    heading.append(el('b',name),' disclosed '+r.tradeCount+(r.tradeCount===1?' trade':' trades'));
    top.append(heading);
    for (const k of sides) if (total(r,k)) top.append(el('small',money.format(total(r,k)),k==='Buy'?'positive':'negative'));
    if (Number.isSafeInteger(r.personId)) top.append(actions(r.personId,name,watched(r.personId,r.watched)));
    body.append(top);
    for (const side of sides) {
      const group=el('div',null,'people-chips '+(side==='Buy'?'positive':'negative'));
      for (const symbol of r['trade'+side+'Tickers'] || []) {
        const a=ticker(symbol);
        const type=r.tradeTickerTypes?.[symbol];
        if (type) a.append(' · '+(types[type]||type));
        const warning=r.tradeConflicts?.find(c=>c.ticker===symbol);
        if (warning) { a.prepend('⚠ '); a.title=warning.committee; }
        group.append(a);
      }
      for (const asset of r['trade'+side+'Assets']||[]) group.append(el('span',asset));
      if (group.childElementCount) body.append(group);
    }
    if (r.tradeConflicts?.length) {
      const names=[...new Set(r.tradeConflicts.map(c=>c.committee))].slice(0,3);
      body.append(el('small','Possible conflict of interest · '+names.join(', '),'people-conflict'));
    }
    if (r.tradeFiledDate) {
      const date=r.tradeFiledDate.slice(0,10);
      const time=el('time','Filed '+date);
      time.dateTime=date;
      if (Number.isFinite(Date.parse(date))) time.append(' · '+relative.format(Math.floor((Date.parse(date)-Date.now())/86400000)+1,'day'));
      body.append(time);
    }
    row.append(photo,body);
    return row;
  }
  function sidebar(data) {
    close();
    current=data;
    aside.replaceChildren();
    premium(data.traderMoves);
    const recent=data.recentTrades || [];
    const initial=data.watchedTrades || [];
    const filing=r=>r.personId+'/'+(r.tradeFiling||r.id);
    const mine=[...new Map([...initial,...recent].filter(r=>watched(r.personId,r.watched)).map(r=>[filing(r),r])).values()];
    const hasWatch=initial.length || mine.length || scope==='watched';
    const selected=scope || (mine.length?'watched':'all');
    const rows=selected==='watched'?mine:recent;
    const section=el('section'), head=el('header'), title=el('h2','Notable trades');
    title.prepend(icon('trend'));
    head.append(title);
    if (hasWatch) {
      const choice=el('div',null,'people-scope');
      choice.setAttribute('role','group');
      choice.setAttribute('aria-label','Notable trades');
      for (const key of ['watched','all']) {
        const b=button(key==='all'?'All':'Watching trades',()=>{
          scope=key; expanded=false; sidebar(data);
          get('.people-scope [aria-pressed=true]').focus({preventScroll:true});
        });
        b.setAttribute('aria-pressed',selected===key);
        choice.append(b);
      }
      head.append(choice);
    }
    head.append(link(mine.length||watching?'/notifications/trades':'/trades','See more'));
    section.append(head);
    if (!rows.length) section.append(el('p','No stock trades disclosed.'));
    else {
      section.append(totals(rows));
      for (const row of expanded?rows:rows.slice(0,5)) section.append(tradeRow(row));
      if (rows.length>5) {
        const more=button(expanded?'Show less':'Show more ('+(rows.length-5)+')',()=>{
          expanded=!expanded;sidebar(data);get('.people-expand').focus({preventScroll:true});
        },'people-expand');
        more.setAttribute('aria-expanded',expanded);
        section.append(more);
      }
    }
    aside.append(section);
    if (data.recentPins?.length) {
      const box=el('section'), head=el('header'), title=el('h2','From pins & people you watch');
      title.prepend(icon('pin')); head.append(title); box.append(head);
      for (const pin of data.recentPins) {
        if (!Number.isSafeInteger(pin.id)) continue;
        const row=el('div',null,'people-row people-pin');
        const author=link('/person/'+encodeURIComponent(pin.personSlug),pin.personName);
        author.prepend(avatar(pin.personName,pin.personPhotoUrl));
        if (watched(pin.personId,pin.watched)) author.append(icon('eye'));
        row.append(author,link('/pin/'+pin.id,pin.title));
        box.append(row);
      }
      aside.append(box);
    }
    // Keep the migrated shortcut to each individually watched profile.
    const profiles=new Map((data.watchedPeople||[]).map(p=>[p.id,p]));
    for (const [id,on] of overrides) {
      if (on && byId.has(id)) profiles.set(id,byId.get(id));
      else if (!on) profiles.delete(id);
    }
    if (profiles.size) {
      const box=el('section',null,'people-following'), head=el('header'), list=el('div');
      head.append(el('h2','People you watch · '+profiles.size));
      for (const p of profiles.values()) list.append(link('/person/'+(byId.get(p.id)?.slug || encodeURIComponent(p.slug)),p.name));
      box.append(head,list);
      aside.append(box);
    }
  }
  async function load() {
    watch.disabled=true;
    alert.textContent='';
    aside.hidden=false;
    root.classList.add('with-sidebar');
    aside.setAttribute('aria-busy','true');
    aside.replaceChildren(el('p','Loading…'));
    try {
      const data=await request('sidebar');
      if (!data) {
        aside.hidden=true;
        root.classList.remove('with-sidebar');
        signedIn=false;
        return;
      }
      signedIn=true;
      setWatch(data.watchingAll);
      sidebar(data);
    } catch {
      const error=el('p','Unable to load trade notifications. ');
      error.setAttribute('role','alert');
      error.append(button('Retry',load));
      aside.replaceChildren(error);
      try {
        const data=await request('trade-watch');
        if (data) {signedIn=true;setWatch(data.watching);}
      } catch { alert.textContent='Trade notifications are unavailable. Please try again.'; }
    } finally {
      aside.removeAttribute('aria-busy');
      watch.disabled=false;
    }
  }
  watch.onclick = async () => {
    if (!signedIn) return alert.textContent ? load() : login();
    watch.disabled=true;
    try {
      const result = await request('trade-watch',watching?'DELETE':'POST');
      if (!result) return login();
      setWatch(result.watching);
      if (current) sidebar(current);
      alert.textContent='';
    } catch {alert.textContent='Could not update trade notifications. Please try again.'}
    finally {watch.disabled=false}
  };
  if (document.getElementById('inbox')) load();
  window.addEventListener('pageshow', e => {if (e.persisted) location.reload()});
})();
