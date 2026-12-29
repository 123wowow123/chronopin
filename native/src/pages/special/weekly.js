(() => {
  const list = document.querySelector('#weekly-outlook > div');
  if (!list) return;
  const percent = new Intl.NumberFormat('en-US', {
    style: 'percent', maximumFractionDigits: 2, signDisplay: 'exceptZero'
  });
  const stamp = new Intl.DateTimeFormat(undefined, {
    month: 'short', day: 'numeric', hour: 'numeric', minute: '2-digit'
  });
  const forecast = n => Number.isFinite(n) ? percent.format(n / 100) : '—';
  function append(parent, tag, text) {
    const el = document.createElement(tag);
    el.textContent = text;
    parent.append(el);
    return el;
  }
  function card(pick) {
    const article = document.createElement('article');
    const week = pick.week || {};
    append(article, 'h3', [pick.side, pick.symbol, pick.name, 'Week of ' + pick.weekOf].filter(Boolean).join(' · '));
    // Actual is a fraction, both predictions are already percentage points.
    const actual = Number.isFinite(week.actual) ? percent.format(week.actual) : '—';
    append(article, 'p', forecast(week.predicted) + ' / ' + actual).title = week.reason || '';
    if (Number.isFinite(week.latestPredicted) && week.updatedAt) {
      append(article, 'p', 'Updated prediction ' + stamp.format(new Date(week.updatedAt)) + ': ' + forecast(week.latestPredicted));
    }
    append(article, 'p', pick.rationale);
    for (const item of pick.evidence || []) {
      if (!Number.isSafeInteger(item.pinId) || item.pinId <= 0) continue;
      append(article, 'a', item.title || '#' + item.pinId).href = '/pin/' + item.pinId;
      article.append(' ');
    }
    return article;
  }
  let loading = false;
  async function refresh() {
    if (loading || document.hidden) return;
    loading = true;
    try {
      const res = await fetch('/api/trades/outlook', { signal: AbortSignal.timeout(45000) });
      if (!res.ok) return;
      const { picks } = await res.json();
      list.replaceChildren(...picks.sort((a, b) => b.side.localeCompare(a.side)).map(card));
      list.parentElement.hidden = picks.length === 0;
    } catch {
      // Keep the last successful reading during a temporary outage.
    } finally {
      loading = false;
    }
  }
  refresh();
  setInterval(refresh, 300000);
  document.addEventListener('visibilitychange', refresh);
})();
