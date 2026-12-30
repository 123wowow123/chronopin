// Public profiles contain labels and a slug only. Never persist a viewer's
// positions in storage or restore them from the browser's back/forward cache.
;(() => {
  const box = document.querySelector('#premium-trades [data-portfolio]');
  if (!box) return;
  const t = JSON.parse(box.dataset.labels);
  const slug = box.dataset.portfolio;
  const node = (tag, text, cls) => {
    const el = document.createElement(tag);
    if (text != null) el.textContent = text;
    if (cls) el.className = cls;
    return el;
  };
  const price = n => Number.isFinite(n) ? '$' + n.toFixed(2) : '—';
  const percent = n => node('strong', Number.isFinite(n) ? (n > 0 ? '+' : '') + n + '%' : '—',
    !Number.isFinite(n) ? '' : n < 0 ? 'portfolio-loss' : 'portfolio-gain');
  const verbs = new Map([['buy', t.bought], ['sell', t.sold], ['hold', t.holding], ['swap', t.swapped]]);
  const kinds = new Map([['stock', t.kindStock], ['call', t.kindCalls], ['put', t.kindPuts], ['short', t.kindShort]]);
  function card(row) {
    const li = node('li'), top = node('div'), name = node('b'), change = node('span');
    name.append((verbs.get(row.action) || row.action) + ' ' + row.ticker + ' ',
      node('span', (kinds.get(row.instrument) || row.instrument) + ' · ' + row.tradeDate));
    if (Number.isFinite(row.entryPrice)) {
      change.append(t.entry + ' ' + price(row.entryPrice) + ' · ' + t.entryNow + ' ' + price(row.lastPrice) + ' · ');
    }
    change.append(percent(row.estimatedPnlPercent));
    top.append(name, change);
    li.append(top);
    if (row.instrument === 'put' || row.instrument === 'call') {
      li.append(node('p', t.strike + ' ' + price(row.strikePrice) + ' · ' + t.expires + ' ' + (row.expirationDate || '—')));
    }
    if (Number.isFinite(row.maxGainPercent) && Number.isFinite(row.maxDrawdownPercent)) {
      const range = node('small');
      range.append(t.sinceTrade + ' ' + t.best + ' ', percent(row.maxGainPercent), ' · ' + t.worst + ' ', percent(row.maxDrawdownPercent));
      li.append(range);
    }
    if (row.summary) li.append(node('p', row.summary));
    try {
      const url = new URL(row.sourceUrl);
      if (url.protocol === 'https:' || url.protocol === 'http:') {
        const a = node('a', t.source.replace('{title}', () => row.sourceTitle || url.hostname));
        a.href = url.href;
        a.target = '_blank';
        a.rel = 'noopener noreferrer';
        li.append(a);
      }
    } catch { /* The dated position remains useful without a source link. */ }
    return li;
  }
  function group(label, rows) {
    const section = node('section'), list = node('ul');
    section.setAttribute('aria-label', label);
    for (const row of rows) list.append(card(row));
    section.append(node('h3', label + ' (' + rows.length + ')'), list);
    return section;
  }
  let order = 'newest';
  function unlocked(data) {
    const stats = node('div', null, 'portfolio-stats');
    const moves = node('div'), average = node('div'), label = node('label'), sort = node('select');
    moves.append(node('span', t.statMoves), node('strong', data.count));
    average.append(node('span', t.statAvg), percent(data.averagePnlPercent));
    const choices = [
      ['newest', t.sortNewest], ['oldest', t.sortOldest],
      ['best', t.sortBest, 'estimatedPnlPercent', -1], ['worst', t.sortWorst, 'estimatedPnlPercent', 1],
      ['peak', t.sortPeak, 'maxGainPercent', -1], ['drawdown', t.sortDrawdown, 'maxDrawdownPercent', 1]
    ];
    for (const [key, text] of choices) sort.add(new Option(text, key));
    sort.value = order;
    label.append(t.sort, sort);
    stats.append(moves, average, label);
    const sections = node('div', null, 'portfolio-groups');
    function render() {
      order = sort.value;
      const [, , field, dir] = choices[sort.selectedIndex];
      const rows = [...data.positions].sort((a, b) => {
        if (!field) return (order === 'newest' ? -1 : 1) * a.tradeDate.localeCompare(b.tradeDate);
        const x = a[field], y = b[field];
        if (!Number.isFinite(x)) return Number.isFinite(y) ? 1 : 0;
        if (!Number.isFinite(y)) return -1;
        return dir * (x - y);
      });
      const columns = node('div', null, 'portfolio-columns');
      const gains = [], losses = [], missing = [];
      for (const row of rows) {
        const value = row.estimatedPnlPercent;
        if (!Number.isFinite(value)) missing.push(row);
        else (value < 0 ? losses : gains).push(row);
      }
      if (gains.length) columns.append(group(t.gains, gains));
      if (losses.length) columns.append(group(t.losses, losses));
      sections.replaceChildren(columns);
      if (missing.length) sections.append(group(t.unscored, missing));
    }
    sort.onchange = render;
    render();
    box.replaceChildren(stats, sections, node('small', t.disclaimer));
  }
  function locked(count) {
    const panel = node('div', null, 'portfolio-locked');
    const title = t.lockedTitle.replace(/\{(name|count)\}/g, (_, key) => key === 'name' ? box.dataset.person : count);
    const a = node('a', t.goPremium);
    a.href = box.dataset.premiumUrl;
    panel.append(node('h3', title), node('p', t.lockedBody), a);
    box.replaceChildren(panel);
  }
  let pending;
  function clear() {
    pending?.abort();
    pending = null;
    const message = node('div', t.loading);
    message.setAttribute('role', 'status');
    message.setAttribute('aria-busy', 'true');
    box.replaceChildren(message);
  }
  async function load() {
    clear();
    const controller = new AbortController();
    pending = controller;
    const timer = setTimeout(() => controller.abort(), 30000);
    try {
      const res = await fetch('/api/traders/' + slug, {
        method:'GET', mode:'same-origin', credentials:'same-origin', redirect:'error',
        cache:'no-store', signal:controller.signal
      });
      if (!res.ok) throw Error();
      const data = await res.json();
      if (pending !== controller) return;
      if (!Number.isSafeInteger(data.count) || data.count < 0) throw Error();
      if (!data.count) box.replaceChildren(node('p', t.statMoves + ' · 0'));
      else if (data.locked === true) locked(data.count);
      else if (data.locked === false && Array.isArray(data.positions) &&
               data.positions.length === data.count && data.positions.every(p => p.traderSlug === decodeURIComponent(slug))) unlocked(data);
      else throw Error();
    } catch {
      if (pending !== controller) return;
      const retry = node('button', t.retry);
      retry.type = 'button';
      retry.onclick = load;
      const message = node('p', t.error);
      message.setAttribute('role', 'status');
      box.replaceChildren(message, retry);
    } finally {
      clearTimeout(timer);
      if (pending === controller) pending = null;
    }
  }
  // A sign-out or plan change in another tab invalidates a previous answer.
  // Clear before the page can be snapshotted and recheck when it is shown.
  document.addEventListener('visibilitychange', () => document.hidden ? clear() : load());
  window.addEventListener('pagehide', clear);
  window.addEventListener('pageshow', e => { if (e.persisted && !pending && !document.hidden) load(); });
  load();
})();

// Public life phases remain readable without this enhancement. A single
// shared chart keeps the scale fixed when a reader switches between phases.
;(() => {
  const chart = document.querySelector('[data-person-phases]');
  if (!chart) return;
  const plot = chart.querySelector('.phase-plot');
  const tip = chart.querySelector('.phase-tip');
  const controls = chart.querySelector('.phase-switch');
  const buttons = [...chart.querySelectorAll('[data-view]')];
  const layers = [...chart.querySelectorAll('[data-phase-layer]')];
  const notes = chart.querySelector('.phase-notes');
  const compare = chart.querySelector('[data-phase-compare]');
  const legend = chart.querySelector('.phase-legend');
  const panels = [...notes.querySelectorAll('[data-phase-panel]')];
  let pinned = null;
  function show(vertex) {
    tip.replaceChildren();
    tip.hidden = !vertex;
    if (!vertex) return;
    const entry = document.getElementById(vertex.dataset.vertex);
    const phase = entry.closest('[data-phase-panel]');
    const name = document.createElement('strong');
    name.textContent = phase.querySelector('h3').textContent;
    tip.append(name, ...Array.from(entry.childNodes, node => node.cloneNode(true)));
    const area = plot.getBoundingClientRect(), point = vertex.getBoundingClientRect();
    const left = point.left + point.width / 2 - area.left - tip.offsetWidth / 2;
    tip.style.left = Math.max(0, Math.min(left, area.width - tip.offsetWidth)) + 'px';
    const top = point.top - area.top - tip.offsetHeight;
    tip.style.top = (top > 0 ? top : point.bottom - area.top) + 'px';
  }
  function pin(vertex) {
    pinned?.setAttribute('aria-pressed', 'false');
    pinned = pinned === vertex ? null : vertex;
    pinned?.setAttribute('aria-pressed', 'true');
    show(pinned);
  }
  function view(key) {
    pin(null);
    const overlap = key === 'all';
    for (const button of buttons) button.setAttribute('aria-pressed', String(button.dataset.view === key));
    for (const layer of layers) layer.toggleAttribute('hidden', !overlap && layer.dataset.phaseLayer !== key);
    notes.hidden = overlap;
    for (const panel of panels) panel.hidden = !overlap && panel.dataset.phasePanel !== key;
    if (compare) compare.hidden = !overlap;
    if (legend) legend.hidden = !overlap;
  }
  if (controls) {
    controls.hidden = false;
    for (const button of buttons) button.addEventListener('click', () => {
      const both = button.dataset.view === 'all' && button.getAttribute('aria-pressed') === 'true';
      view(both ? String(layers.length - 1) : button.dataset.view);
    });
    view('all');
  }
  for (const vertex of chart.querySelectorAll('[data-vertex]')) {
    vertex.setAttribute('role', 'button');
    vertex.setAttribute('tabindex', '0');
    vertex.setAttribute('aria-pressed', 'false');
    vertex.addEventListener('pointerenter', e => {if (e.pointerType !== 'touch' && !pinned) show(vertex);});
    vertex.addEventListener('pointerleave', () => {if (!pinned) show(chart.querySelector('[data-vertex]:focus-visible'));});
    vertex.addEventListener('focus', () => {if (!pinned) show(vertex);});
    vertex.addEventListener('blur', () => {if (!pinned) show(null);});
    vertex.addEventListener('click', () => pin(vertex));
    vertex.addEventListener('keydown', e => {
      if (e.key === 'Enter' || e.key === ' ') {
        e.preventDefault();
        if (!e.repeat) pin(vertex);
      }
    });
  }
  document.addEventListener('click', e => {
    if (pinned && !tip.contains(e.target) && !e.target.closest('[data-vertex]')) pin(null);
  });
  document.addEventListener('keydown', e => {
    if (e.key !== 'Escape' || tip.hidden) return;
    if (tip.contains(document.activeElement)) pinned?.focus({preventScroll:true});
    pin(null);
  });
})();

// District data comes from the same public Census record as the source link.
// Fetch map tiles only when the district is near the viewport.
;(() => {
  const host = document.querySelector('[data-district-map]');
  if (!host) return;
  host.hidden = false;
  async function draw() {
    let map;
    try {
      await window.cpMaps.load();
      const outline = window.L.geoJSON(JSON.parse(host.dataset.districtMap), {
        style:{color:'#0d9488', weight:2, fillOpacity:.18}, interactive:false
      });
      const bounds = outline.getBounds();
      if (!bounds.isValid()) throw Error();
      map = window.cpMaps.create(host);
      map.scrollWheelZoom.disable();
      map.on('click focus', () => map.scrollWheelZoom.enable());
      map.on('mouseout blur', () => map.scrollWheelZoom.disable());
      outline.addTo(map);
      const fit = () => map.fitBounds(bounds, {padding:[16,16], maxZoom:16, animate:false});
      fit();
      map.on('resize', fit);
    } catch {
      map?.remove();
      const retry = document.createElement('button');
      retry.type = 'button';
      retry.textContent = 'Retry map';
      retry.onclick = () => {host.replaceChildren(); draw();};
      host.replaceChildren('Map unavailable. ', retry);
    }
  }
  if (!('IntersectionObserver' in window)) return void draw();
  const observer = new IntersectionObserver(entries => {
    if (!entries.some(entry => entry.isIntersecting)) return;
    observer.disconnect();
    draw();
  }, {rootMargin:'240px'});
  observer.observe(host);
})();
