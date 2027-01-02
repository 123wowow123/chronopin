;(() => {
  const desk = document.querySelector('.forecast-desk');
  if (!desk) return;
  const all = (el, selector) => Array.from(el.querySelectorAll(selector));
  const filter = desk.querySelector('.desk-filter');
  if (filter) {
    const query = filter.querySelector('input');
    const buttons = all(filter, '[data-group]');
    const choices = all(filter, '[data-pills]');
    const sections = all(desk, '[data-section]');
    const empty = desk.querySelector('.desk-empty');
    let group, sector;
    function apply() {
      const term = query.value.trim().toLowerCase();
      let matches = 0;
      for (const section of sections) {
        let count = 0, short = 0;
        const active = !group || group === section.dataset.section;
        for (const card of all(section, '.desk-card')) {
          card.hidden = !active || (sector && card.dataset.industry !== sector) || !card.dataset.search.includes(term);
          if (card.hidden) continue;
          count++;
          if (card.closest('.desk-short')) short++;
        }
        section.hidden = !count;
        section.querySelector('h2 span').textContent = String(count).padStart(2, '0');
        const list = section.querySelector('.desk-short');
        if (list) {
          list.hidden = !short;
          list.querySelector('h3 span').textContent = short;
        }
        matches += count;
      }
      empty.hidden = matches > 0;
      empty.textContent = 'No forecasts match “' + query.value + '”.';
    }
    function read() {
      const [g, s] = location.hash.slice(1).split('/');
      group = buttons.some(b => b.dataset.group === g) ? g : '';
      sector = '';
      for (const button of buttons) button.setAttribute('aria-pressed', button.dataset.group === group);
      for (const row of choices) {
        row.hidden = row.dataset.pills !== group;
        if (row.hidden) continue;
        const pills = all(row, 'button');
        sector = pills.some(b => b.dataset.sector === s) ? s : '';
        for (const button of pills) button.setAttribute('aria-pressed', button.dataset.sector === sector);
      }
      apply();
    }
    function write(g, s) {
      const url = new URL(location.href);
      url.hash = g + (s ? '/' + s : '');
      if (query.value.trim()) url.searchParams.set('q', query.value.trim());
      else url.searchParams.delete('q');
      history.replaceState(history.state, '', url);
    }
    filter.querySelector('.desk-tabs').hidden = false;
    filter.addEventListener('click', event => {
      const button = event.target.closest('button');
      if (!button) return;
      write(button.dataset.group ?? group, button.dataset.sector);
      read();
    });
    query.addEventListener('input', () => { write(group, sector); apply(); });
    filter.addEventListener('submit', event => { event.preventDefault(); apply(); });
    addEventListener('hashchange', read);
    read();
  }
  const tones = ['var(--green)', '#109889', '#db861d', '#9362cd', '#dc5164', '#3e91c8', '#a88537', '#bc5090'];
  // Both views share visible readings and, when available, their history tables.
  function draw(card) {
    const host = card.querySelector('.desk-chart');
    const lines = all(card, '[data-line]').map((line, i) => {
      const kind = line.dataset.line;
      const color = kind === 'earlier' ? 'var(--soft)' : tones[i % tones.length];
      line.style.setProperty('--tone', color);
      const label = line.querySelector('span').textContent;
      const points = line.hasAttribute('data-value') ? [{
        x: line.querySelector('.desk-period').textContent, value: Number(line.dataset.value),
        text: line.querySelector('b').textContent, kind, color, label
      }] : all(line, 'tr').map(row => ({
        x: row.cells[0].textContent, value: Number(row.dataset.value), text: row.cells[1].textContent, kind, color, label
      }));
      return {color, kind, points};
    });
    const points = lines.flatMap(line => line.points);
    // A shared period belongs above the values. Mixed vintages stay on each row.
    const list = card.querySelector('.desk-lines');
    const periods = all(list, '.desk-period');
    const common = periods.length > 1 && periods.every(p => p.textContent === periods[0].textContent);
    list.querySelector('.desk-asof')?.remove();
    for (const period of periods) period.hidden = common;
    if (common) {
      const asof = document.createElement('div');
      asof.className = 'desk-asof';
      const period = periods[0].textContent;
      asof.textContent = /^\d{4}-\d{2}-\d{2}$/.test(period) && Number.isFinite(Date.parse(period))
        ? new Date(period).toLocaleDateString(document.documentElement.lang || 'en', {year:'numeric',month:'short',day:'numeric',timeZone:'UTC'})
        : period;
      list.prepend(asof);
    }
    if (!points.length) return;
    const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
    svg.setAttribute('aria-hidden', 'true');
    const tip = document.createElement('output');
    host.replaceChildren(svg, tip);
    function shape(tag, attrs, text) {
      const node = document.createElementNS(svg.namespaceURI, tag);
      for (const [key, value] of Object.entries(attrs)) node.setAttribute(key, value);
      if (text !== undefined) node.textContent = text;
      svg.append(node);
      return node;
    }
    const label = (x, y, text, anchor = 'middle') => shape('text', {x, y, fill:'currentColor', 'text-anchor':anchor}, text);
    const values = points.map(p => p.value);
    const categorical = points.some(p => !/^\d{4}(-\d{2}-\d{2})?$/.test(p.x));
    const bars = lines.some(l => l.kind === 'projection') && lines.every(l => l.kind !== 'earlier' && (l.kind === 'projection' || l.points.length < 2)) && points.length <= 8;
    const min = Math.min(...values, ...(bars || categorical ? [0] : []));
    const max = Math.max(...values, ...(bars || categorical ? [0] : []));
    const range = max - min || 1;
    if (categorical) {
      svg.setAttribute('viewBox', '0 0 320 ' + points.length * 25);
      const x = v => 102 + (v - min) / range * 153;
      points.forEach((p, i) => {
        const y = i * 25 + 13;
        p.cx = x(p.value);
        p.cy = y;
        label(1, y + 3, p.x.length > 18 ? p.x.slice(0,17) + '…' : p.x, 'start');
        shape('rect', {x:Math.min(p.cx, x(0)), y:y - 7, height:14, width:Math.abs(p.cx - x(0)), fill:p.color, rx:2});
        label(318, y + 3, p.text, 'end');
      });
    } else {
      svg.setAttribute('viewBox', '0 0 320 185');
      // Use rounded intervals without forcing a zero baseline on narrow ranges.
      const unit = 10 ** Math.floor(Math.log10(range / 3));
      const step = [1, 2, 2.5, 5, 10].find(n => n * unit >= range / 3) * unit;
      const bottom = Math.floor(min / step), top = Math.max(bottom + 1, Math.ceil(max / step));
      const y = v => 156 - (v / step - bottom) / (top - bottom) * 134;
      const tick = new Intl.NumberFormat('en-US', {notation:'compact', maximumSignificantDigits:6});
      for (let i = 0; i <= Math.min(6, top - bottom); i++) {
        const value = (bottom + i) * step;
        shape('line', {x1:50, x2:310, y1:y(value), y2:y(value), stroke:'var(--rule)'});
        label(45, y(value) + 3, (card.dataset.prefix === '$' ? '$' : '') + tick.format(value), 'end');
      }
      if (bars) {
        const width = 260 / points.length;
        points.forEach((p, i) => {
          const w = Math.min(46, width * .67);
          p.cx = 50 + width * (i + .5);
          p.cy = y(p.value);
          shape('rect', {x:p.cx - w / 2, y:Math.min(y(0), p.cy), width:w, height:Math.abs(y(0) - p.cy), rx:2,
            fill:p.color, opacity:p.kind === 'projection' ? .65 : 1});
          label(p.cx, 174, p.x.slice(0,4));
          if (p.text.length * 6 < width) label(p.cx, Math.min(y(0), p.cy) - 5, p.text);
        });
      } else {
        const time = p => Date.parse(p.x.length === 4 ? p.x + '-07-01' : p.x);
        const ordered = points.slice().sort((a,b) => time(a) - time(b));
        const first = ordered[0], last = ordered.at(-1);
        const delta = time(last) - time(first);
        label(50,174,first.x,'start');
        if (delta) label(310,174,last.x,'end');
        for (const line of lines) {
          for (const p of line.points) {
            p.cx = delta ? 50 + 260 * (time(p) - time(first)) / delta : 180;
            p.cy = y(p.value);
          }
          shape('polyline', {points:line.points.map(p => p.cx + ',' + p.cy).join(' '),
            'stroke-width':1.8, 'stroke-linejoin':'round', 'stroke-linecap':'round',
            'stroke-dasharray':({projection:'5 4', earlier:'1 4'})[line.kind] || 'none',
            fill:'none', stroke:line.color});
          const markers = line.points.length <= 12 ? line.points : line.points.slice(-1);
          for (const p of markers) shape('circle',{cx:p.cx, cy:p.cy, r:2.7, fill:p.color, stroke:'var(--paper-raised)', 'stroke-width':1});
        }
      }
    }
    const marker = shape('circle', {r:4, stroke:'var(--paper-raised)', 'stroke-width':1.5, visibility:'hidden'});
    function inspect(event) {
      const pos = new DOMPoint(event.clientX, event.clientY).matrixTransform(svg.getScreenCTM().inverse());
      const distance = p => Math.hypot(p.cx - pos.x, p.cy - pos.y);
      const nearest = points.reduce((a,b) => distance(a) < distance(b) ? a : b);
      marker.setAttribute('cx', nearest.cx);
      marker.setAttribute('cy', nearest.cy);
      marker.setAttribute('fill', nearest.color);
      marker.setAttribute('visibility', 'visible');
      tip.textContent = [nearest.x, nearest.text, nearest.label].filter(Boolean).join(' · ');
    }
    svg.addEventListener('pointerdown', inspect);
    svg.addEventListener('pointermove', inspect);
    svg.addEventListener('pointerleave', event => {
      if (event.pointerType !== 'touch') {
        marker.setAttribute('visibility','hidden');
        tip.textContent = '';
      }
    });
  }
  const dialog = desk.querySelector('.desk-dialog');
  const sidebar = desk.hasAttribute('data-pin-forecasts');
  const cards = all(desk, '.desk-grid .desk-card');
  for (const card of cards) {
    draw(card);
    const button = card.querySelector('.desk-expand');
    button.hidden = sidebar;
    button.addEventListener('click', () => {
      const copy = card.cloneNode(true);
      copy.querySelector('.desk-expand').remove();
      dialog.querySelector('div').replaceChildren(copy);
      draw(copy);
      dialog.showModal();
      dialog.scrollTop = 0;
    });
  }
  dialog.addEventListener('click', event => {
    if (event.target === dialog) dialog.close();
  });
  dialog.addEventListener('close', () => dialog.querySelector('div').replaceChildren());

  function addLine(card, line, kind) {
    if (!line.points?.length) return;
    const number = new Intl.NumberFormat('en-US', {minimumFractionDigits:card.dataset.prefix === '$' ? 2 : 0,maximumFractionDigits:2});
    const single = line.points.length === 1;
    const details = document.createElement(single ? 'div' : 'details');
    details.dataset.line = kind;
    const summary = single ? details : document.createElement('summary');
    summary.className = 'desk-reading';
    const label = document.createElement('span');
    const period = document.createElement('span');
    period.className = 'desk-period';
    if (Number.isSafeInteger(line.pinId) && line.pinId > 0) {
      const link = document.createElement('a');
      link.href = '/pin/' + line.pinId;
      link.textContent = line.label;
      label.append(link);
    } else label.textContent = line.label;
    const table = single ? null : document.createElement('table');
    if (table) table.createCaption().textContent = kind;
    const latest = document.createElement('b');
    for (const point of line.points) {
      const value = card.dataset.prefix + number.format(point.value) + card.dataset.suffix;
      if (table) {
        const row = table.insertRow();
        row.dataset.value = point.value;
        row.insertCell().textContent = point.x;
        row.insertCell().textContent = value;
      } else details.dataset.value = point.value;
      if (kind !== 'projection' || !latest.textContent) {
        latest.textContent = value;
        period.textContent = point.x;
      }
    }
    summary.append(label, latest, period);
    if (table) {
      const history = document.createElement('div');
      history.className = 'desk-history';
      history.append(table);
      details.append(summary, history);
    }
    const container = card.querySelector('.desk-lines');
    if (sidebar) container.append(details);
    else container.prepend(details);
  }

  function request(group) {
    if (!group.length) return Promise.resolve();
    const targets = new Map(group.map(card => [card.dataset.slug, card]));
    const slugs = Array.from(targets.keys());
    return fetch('/api/industry-forecasts?slugs=' + encodeURIComponent(slugs.join(',')))
      .then(response => response.ok ? response.json() : [])
      .then(data => {
        for (const panel of data) {
          const card = targets.get(panel.slug);
          if (!card) continue;
          for (const line of panel.lines) {
            if (sidebar || line.kind === 'live') addLine(card, line, line.kind);
          }
          if (sidebar) {
            if (panel.projection) addLine(card, panel.projection, 'projection');
            for (const line of panel.earlier || []) addLine(card, line, 'earlier');
          }
          draw(card);
          if (sidebar) card.querySelector('.desk-expand').hidden = !card.querySelector('.desk-chart svg');
        }
      }).catch(() => { /* The industry links and cited sources remain available offline. */ });
  }
  if (sidebar) {
    const visible = cards.filter(card => !card.closest('.pin-more-forecasts'));
    desk.setAttribute('aria-busy','true');
    const load = () => request(visible).finally(() => {
      desk.removeAttribute('aria-busy');
      desk.dispatchEvent(new Event('forecasts-ready'));
    });
    if ('IntersectionObserver' in window) {
      const observer = new IntersectionObserver(entries => {
        if (!entries.some(entry => entry.isIntersecting)) return;
        observer.disconnect();
        load();
      }, {rootMargin:'320px'});
      // Pin pages can distribute the cards across both columns.
      for (const card of visible) observer.observe(card);
    } else load();
    const more = desk.querySelector('.pin-more-forecasts');
    more?.addEventListener('toggle', function opened() {
      if (!more.open) return;
      more.removeEventListener('toggle', opened);
      const remaining = cards.slice(visible.length);
      for (let i = 0; i < remaining.length; i += 100) request(remaining.slice(i, i + 100));
    });
  } else request(cards.filter(card => card.hasAttribute('data-live')));
})();
