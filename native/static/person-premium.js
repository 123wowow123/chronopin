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
