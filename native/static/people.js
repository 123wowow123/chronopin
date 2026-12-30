;(() => {
  const root = document.querySelector('.people-page');
  if (!root) return;
  const get = s => root.querySelector(s), prefix = location.pathname.split('/people')[0];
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
    if (q) panel.removeAttribute('aria-labelledby');
    else panel.setAttribute('aria-labelledby','tab-'+tab);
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
      history.replaceState(history.state,'',location.pathname+'#'+tab);
      reset();
    }
    if (tab!=='all') picked.scrollIntoView({block:'nearest',inline:'nearest'});
  }
  buttons.forEach((b,i) => {
    b.onclick = () => choose(b.dataset.key);
    b.onkeydown = e => {
      const n = buttons.length;
      const index = {ArrowRight:(i+1)%n,ArrowLeft:(i+n-1)%n,Home:0,End:n-1}[e.key];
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
  function sidebar(data) {
    aside.replaceChildren();
    function section(title,rows,entry) {
      const section = el('section');
      section.append(el('h2',title));
      for (const r of rows||[]) {
        const pair = entry(r);
        if (!pair) continue;
        const link = el('a',pair[0]);
        link.href = prefix+pair[1];
        section.append(link);
      }
      if (section.childElementCount>1) aside.append(section);
    }
    section('People you watch',data.watchedPeople,p => [p.name,'/person/'+encodeURIComponent(p.slug)]);
    const trade = r => {
      const p = byId.get(r.personId);
      return p && [p.name+' · '+(r.tradeTickers?.join(', ')||r.tradeFiledDate||'Trades'),'/person/'+p.slug];
    };
    section('Watched trades',data.watchedTrades,trade);
    section('Recent trades',data.recentTrades,trade);
    section('Recent pins',data.recentPins,p => Number.isSafeInteger(p.id) && [p.title,'/pin/'+p.id]);
    aside.hidden = !aside.childElementCount;
    root.classList.toggle('with-sidebar',!aside.hidden);
  }
  async function load() {
    watch.disabled=true;
    try {
      const data = await request('sidebar');
      if (data) {signedIn=true;setWatch(data.watchingAll);sidebar(data)}
    } catch {
      try {
        const data = await request('trade-watch');
        if (data) {signedIn=true;setWatch(data.watching)}
      } catch {alert.textContent='Trade notifications are unavailable. Please try again.'}
    } finally {watch.disabled=false}
  }
  watch.onclick = async () => {
    if (!signedIn) return alert.textContent ? load() : login();
    watch.disabled=true;
    try {
      const result = await request('trade-watch',watching?'DELETE':'POST');
      if (!result) return login();
      setWatch(result.watching);
      alert.textContent='';
    } catch {alert.textContent='Could not update trade notifications. Please try again.'}
    finally {watch.disabled=false}
  };
  if (document.getElementById('inbox')) load();
  window.addEventListener('pageshow', e => {if (e.persisted) location.reload()});
})();
