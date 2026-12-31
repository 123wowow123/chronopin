;(() => {
  const locale = document.documentElement.lang || 'en';
  const day = new Intl.DateTimeFormat(locale, {dateStyle:'medium',timeZone:'UTC'});
  const month = new Intl.DateTimeFormat(locale, {month:'short',year:'numeric',timeZone:'UTC'});
  for (const box of document.querySelectorAll('.pin-review-list')) {
    const list = box.querySelector('ul');
    const rest = box.querySelector('[data-review-rest]');
    const rows = [...box.querySelectorAll('[data-review]')];
    const page = list.children.length;
    let shown = page, more;
    const reveal = count => {
      shown = Math.min(rows.length, Math.max(shown, count));
      rows.forEach((row,i) => row.hidden = i >= shown);
      if (more) more.hidden = shown === rows.length;
    };
    if (rest) {
      more = document.createElement('button');
      more.type = 'button';
      more.className = 'pr-more';
      more.textContent = rest.querySelector('summary').textContent;
      more.addEventListener('click', () => {
        const first = rows[shown];
        reveal(shown + page);
        if (more.hidden) first.querySelector('a')?.focus({preventScroll:true});
      });
      list.append(...rows.slice(page));
      rest.replaceWith(more);
      reveal(page);
    }
    const points = [];
    rows.forEach((row,i) => {
      const time = row.querySelector('time');
      if (!time) return;
      const at = Date.parse(time.dateTime);
      if (!Number.isFinite(at)) return;
      time.textContent = day.format(at);
      if (row.hasAttribute('data-sentiment')) points.push({row,i,at,value:Number(row.dataset.sentiment)});
    });
    if (points.length) draw(box.querySelector('.pr-plot'), points, reveal);
  }

  function draw(plot, points, reveal) {
    if (!plot) return;
    plot.hidden = false;
    points.sort((a,b) => a.at - b.at);
    const first = points[0].at, last = points[points.length - 1].at;
    const span = Math.max(last - first, 31 * 86400000);
    const from = (first + last - span) / 2;
    const x = at => (at - from) / span;
    const y = value => 48 - 41 * value;
    const dates = plot.querySelector('.pr-dates');
    dates.firstElementChild.textContent = month.format(from);
    dates.lastElementChild.textContent = month.format(from + span);
    const now = x(Date.now());
    if (now > 0 && now < 1) {
      const today = plot.querySelector('.pr-today');
      today.hidden = false;
      today.style.left = now * 100 + '%';
      if (now > .75) today.classList.add('pr-end');
    }

    const svg = document.createElementNS('http://www.w3.org/2000/svg','svg');
    const trend = document.createElementNS(svg.namespaceURI,'polyline');
    svg.setAttribute('viewBox','0 0 1000 96');
    svg.setAttribute('preserveAspectRatio','none');
    svg.setAttribute('aria-hidden','true');
    trend.setAttribute('vector-effect','non-scaling-stroke');
    let total = 0;
    trend.setAttribute('points',points.map((p,i) => {
      total += p.value;
      return [1000*x(p.at), y(total/(i+1))].join(',');
    }).join(' '));
    svg.append(trend);
    const end = document.createElement('i');
    end.className = 'pr-average';
    end.style.left = x(last)*100 + '%';
    end.style.top = y(total/points.length) + 'px';
    const tip = document.createElement('div');
    tip.className = 'pr-tip';
    tip.hidden = true;
    tip.setAttribute('aria-hidden','true');
    plot.append(svg, end, tip);

    let hot, selected;
    function show(p) {
      if (hot === p) return;
      hot?.button.classList.remove('pr-hot');
      hot = p;
      tip.hidden = !p;
      if (!p) return;
      p.button.classList.add('pr-hot');
      tip.style.left = Math.min(Math.max(0, plot.clientWidth*x(p.at)-tip.offsetWidth/2), plot.clientWidth-tip.offsetWidth)+'px';
      tip.style.top = y(p.value) + 'px';
      tip.classList.toggle('pr-above',y(p.value) > 70);
      const score = document.createElement('strong');
      score.textContent = p.score;
      const title = document.createElement('b');
      title.textContent = p.row.querySelector('.pr-title').textContent;
      tip.replaceChildren(score, '  '+day.format(p.at), title, p.row.querySelector('.pr-host').textContent);
      const quote = p.row.querySelector('q');
      if (quote) tip.append(quote.cloneNode(true));
    }
    function select(p) {
      if (!p) return;
      selected?.row.removeAttribute('aria-current');
      selected?.button.setAttribute('aria-pressed','false');
      selected = p;
      reveal(p.i + 1);
      p.row.setAttribute('aria-current','true');
      p.button.setAttribute('aria-pressed','true');
      show(null);
      p.row.scrollIntoView({block:'nearest',behavior:matchMedia('(prefers-reduced-motion: reduce)').matches?'instant':'smooth'});
    }
    for (const p of points) {
      const button = p.button = document.createElement('button');
      button.type = 'button';
      button.className = 'pr-point';
      button.style.left = x(p.at)*100 + '%';
      button.style.top = y(p.value) + 'px';
      p.score = (p.value > 0 ? '+' : '') + p.value.toFixed(2);
      button.setAttribute('aria-label',[p.row.querySelector('.pr-title').textContent, day.format(p.at), p.score].join(', '));
      button.setAttribute('aria-pressed','false');
      button.addEventListener('focus', () => show(p));
      button.addEventListener('blur', () => show(null));
      button.addEventListener('click', event => {
        if (!event.detail) select(p);
      });
      plot.append(button);
    }
    // Choose the closest dot even where touch targets overlap.
    function nearest(event) {
      const rect = plot.getBoundingClientRect();
      let target = null, best = 14;
      for (const p of points) {
        const distance = Math.hypot(rect.left + rect.width*x(p.at) - event.clientX, rect.top + y(p.value) - event.clientY);
        if (distance < best) { best = distance; target = p; }
      }
      return target;
    }
    plot.addEventListener('pointermove', e => show(nearest(e)));
    plot.addEventListener('pointerleave', () => show(null));
    plot.addEventListener('click', e => { if (e.detail) select(nearest(e)); });
  }
})();
