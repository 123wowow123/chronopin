(() => {
  const panel = document.getElementById('weekly-outlook');
  if (!panel) return;
  const slots = Array.from(panel.querySelectorAll('.weekly-pick'));
  const dates = panel.querySelectorAll('.weekly-heading time');
  const updated = panel.querySelector('.weekly-note time');
  const locale = document.documentElement.lang || undefined;
  const percent = new Intl.NumberFormat(locale, {
    style:'percent', maximumFractionDigits:2, signDisplay:'exceptZero'
  });
  const stamp = new Intl.DateTimeFormat(locale, {
    month:'short', day:'numeric', hour:'numeric', minute:'2-digit'
  });
  const day = new Intl.DateTimeFormat(locale, {month:'short', day:'numeric'});
  const validTime = value => typeof value === 'string' && Number.isFinite(Date.parse(value));
  const local = path => typeof pagePath === 'function' ? pagePath(path) : path;

  function predictionDate(el, date) {
    const valid = validTime(date);
    el.dateTime = valid ? date : '';
    el.title = valid ? stamp.format(Date.parse(date)) : '';
    el.textContent = valid ? 'Predicted ' + day.format(Date.parse(date)) : '';
  }
  function lastUpdated(time) {
    updated.dateTime = Number.isFinite(time) ? new Date(time).toISOString() : '';
    updated.textContent = Number.isFinite(time) ? 'Updated ' + stamp.format(time) + '.' : '';
  }

  // Keep an existing link, including focus and the server-provided slug,
  // when its associated evidence has not changed.
  function evidence(node, rows) {
    const items = Array.isArray(rows) ? rows.filter(item =>
      item && Number.isSafeInteger(item.pinId) && item.pinId > 0) : [];
    const links = node.querySelectorAll('a');
    const title = item => item.title?.trim() || '#' + item.pinId;
    if (items.length === links.length && items.every((item, i) =>
      links[i].pathname.split('/pin/').at(-1).split('/')[0] === String(item.pinId) &&
      links[i].textContent === title(item))) return;
    const fragment = document.createDocumentFragment();
    items.forEach((item, i) => {
      const link = document.createElement('a');
      link.textContent = title(item);
      link.href = local('/pin/' + item.pinId);
      if (i) fragment.append(' · ');
      fragment.append(link);
    });
    node.replaceChildren(fragment);
  }

  function update(slot, index, pick) {
    slot.hidden = !pick;
    const week = pick?.week || {};
    const predictedAt = Number.isFinite(week.predicted) ? week.predictedAt : null;
    predictionDate(dates[index], predictedAt);
    predictionDate(slot.querySelector('.weekly-mobile-date time'), predictedAt);
    if (!pick) return;
    slot.dataset.side = pick.side;
    slot.querySelector('h3').textContent = 'Top ' + pick.side;
    const link = slot.querySelector('[data-trade-ticker]');
    if (link.dataset.tradeTicker !== pick.symbol) {
      link.dataset.tradeTicker = pick.symbol;
      link.textContent = pick.symbol;
      link.href = local('/search?q=ticker%3A' + encodeURIComponent(pick.symbol));
      slot.querySelector('.weekly-interest').hidden = true;
    }
    const name = slot.querySelector('.weekly-name');
    name.textContent = name.title = pick.name || '';
    const revision = slot.querySelector('.weekly-revision');
    const revised = Number.isFinite(week.latestPredicted) && validTime(week.updatedAt);
    revision.dateTime = revised ? week.updatedAt : '';
    revision.textContent = revised
      ? 'Updated prediction ' + stamp.format(Date.parse(week.updatedAt)) + ': ' + percent.format(week.latestPredicted / 100)
      : '';

    // Actual is a fraction. Both predictions are percentage points.
    const original = Number.isFinite(week.predicted) ? percent.format(week.predicted / 100) : '—';
    const actual = document.createElement('span');
    actual.textContent = Number.isFinite(week.actual) ? percent.format(week.actual) : '—';
    if (week.actual > 0) actual.dataset.direction = 'up';
    if (week.actual < 0) actual.dataset.direction = 'down';
    const values = slot.querySelector('.weekly-values');
    values.replaceChildren(original + ' / ', actual);
    values.title = [revision.textContent, week.reason].filter(Boolean).join('\n');
    values.parentElement.title = 'Week of ' + pick.weekOf + ' · Original forecast / actual move so far';
    slot.querySelector('.weekly-news').textContent = pick.rationale || '';
    evidence(slot.querySelector('.weekly-evidence'), pick.evidence);
  }

  // One same-origin request for the two stored three-day interest series.
  // The external Trends page is opened only by following the chart link.
  let requested = '';
  async function interest() {
    const symbols = slots.filter(slot => !slot.hidden)
      .map(slot => slot.querySelector('[data-trade-ticker]').dataset.tradeTicker)
      .filter(symbol => /^[A-Z][A-Z0-9.-]{0,9}$/i.test(symbol));
    const key = symbols.join(',');
    if (!key || key === requested) return;
    requested = key;
    try {
      const response = await fetch('/api/trades/search-interest?symbols=' + encodeURIComponent(key));
      if (!response.ok) throw Error();
      const {series} = await response.json();
      if (requested !== key) return;
      for (const slot of slots) {
        const symbol = slot.querySelector('[data-trade-ticker]').dataset.tradeTicker;
        const values = series?.[symbol];
        if (slot.hidden || !Array.isArray(values) || !values.length || !values.every(Number.isFinite)) continue;
        const link = slot.querySelector('.weekly-interest');
        const points = values.map((v,i) => [
          (1.5 + i / Math.max(1, values.length - 1) * 53).toFixed(1),
          (14.5 - Math.max(0, Math.min(100,v)) * .13).toFixed(1)
        ]);
        link.querySelector('polyline').setAttribute('points', points.join(' '));
        const dot = link.querySelector('circle');
        dot.setAttribute('cx', points.at(-1)[0]);
        dot.setAttribute('cy', points.at(-1)[1]);
        link.title = symbol + ' search interest now ' + values.at(-1) + ' of 100';
        link.querySelector('svg').setAttribute('aria-label', link.title);
        link.href = 'https://trends.google.com/trends/explore?q=' + encodeURIComponent(symbol + ' stock') + '&geo=US&date=now%207-d';
        link.hidden = false;
      }
    } catch {
      if (requested === key) requested = '';
    }
  }

  let loading = false;
  async function refresh() {
    if (loading || document.hidden) return;
    loading = true;
    try {
      const options = typeof AbortSignal !== 'undefined' && AbortSignal.timeout
        ? {signal:AbortSignal.timeout(45000)} : {};
      const res = await fetch('/api/trades/outlook', options);
      if (!res.ok) return;
      const {picks} = await res.json();
      if (!Array.isArray(picks)) return;
      const ordered = ['bullish','bearish'].map(side => picks.find(pick =>
        pick?.side === side && typeof pick.symbol === 'string' && pick.symbol)).filter(Boolean);
      if (picks.length && !ordered.length) return;
      slots.forEach((slot,i) => update(slot,i,ordered[i]));
      lastUpdated(Math.max(...ordered.filter(p => validTime(p.generatedAt)).map(p => Date.parse(p.generatedAt))));
      panel.hidden = !ordered.length;
      interest();
    } catch {
      // Keep the last successful reading during a temporary outage.
    } finally {
      loading = false;
    }
  }

  for (const date of panel.querySelectorAll('.weekly-heading time, .weekly-mobile-date time')) {
    predictionDate(date,date.dateTime);
  }
  lastUpdated(Date.parse(updated.dateTime));
  interest();
  refresh();
  setInterval(() => { requested = ''; refresh(); }, 300000);
  document.addEventListener('visibilitychange', refresh);
})();
