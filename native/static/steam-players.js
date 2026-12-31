'use strict';
(() => {
  const host = document.querySelector('[data-steam-players]');
  if (!host) return;
  const t = window.cpLabel || (key => key);
  const lang = document.documentElement.lang || 'en';
  const num = new Intl.NumberFormat(lang).format;
  const date = new Intl.DateTimeFormat(lang, {timeZone:'UTC', month:'short', day:'numeric', year:'numeric'}).format;
  const day = 86400000;
  const count = n => Number.isSafeInteger(n) && n >= 0;
  function add(parent, tag, text='') {
    const el = document.createElement(tag);
    el.textContent = text;
    parent.append(el);
    return el;
  }
  function table(figure, readings) {
    const details = add(figure, 'details');
    add(details, 'summary', t('Show as table'));
    const wrapper = add(details, 'div');
    const grid = add(wrapper, 'table');
    const heading = add(add(grid, 'thead'), 'tr');
    for (const title of ['Day (UTC)', 'Peak', 'Average', 'Readings']) add(heading, 'th', t(title)).scope = 'col';
    const body = add(grid, 'tbody');
    for (const r of [...readings].reverse()) {
      const row = add(body, 'tr');
      add(row, 'th', date(r.at)).scope = 'row';
      for (const value of [r.peak, r.average, r.samples]) add(row, 'td', num(value));
    }
  }
  function chart(figure, title, readings) {
    const first = readings[0].at, latest = readings.at(-1);
    // Leave gaps for missing UTC days and at least two weeks of axis space.
    const slots = Math.max(14, (latest.at - first) / day + 1);
    const high = Math.max(...readings.map(r => r.peak));
    const scale = 10 ** Math.floor(Math.log10(Math.max(1, high)));
    const top = [1, 2, 5, 10].find(n => n * scale >= high) * scale;
    const left = Math.max(48, num(top).length * 7 + 10);
    const slot = (632 - left) / slots;
    const width = Math.min(24, slot > 4 ? slot - 2 : slot * 0.8);
    const y = n => 158 - n / top * 146;
    function draw(parent, type, attrs) {
      const el = document.createElementNS('http://www.w3.org/2000/svg', type);
      for (const [name, value] of Object.entries(attrs)) el.setAttribute(name, value);
      parent.append(el);
      return el;
    }
    const plot = draw(figure, 'svg', {
      viewBox:'0 0 640 180', role:'img',
      'aria-label':title + ', ' + t('Daily peak') + ' ' + date(first) + ' – ' + date(latest.at) + ' · ' + t('Highest') + ' ' + num(high)
    });
    for (const v of [0, top / 2, top]) {
      draw(plot, 'line', {x1:left, x2:632, y1:y(v), y2:y(v)});
      if (v && Number.isInteger(v)) draw(plot, 'text', {x:left - 8, y:y(v) + 4, 'text-anchor':'end'}).textContent = num(v);
    }
    draw(plot, 'text', {x:left, y:174}).textContent = date(first);
    if (readings.length > 1) {
      draw(plot, 'text', {x:632, y:174, 'text-anchor':'end'}).textContent = date(first + (slots - 1) * day);
    }
    const output = add(figure, 'output');
    function read(r) {
      output.textContent = date(r.at) + ' · ' + t('Peak') + ' ' + num(r.peak)
        + ', ' + t('Average') + ' ' + num(r.average) + ' · ' + t('Readings') + ' ' + num(r.samples);
    }
    for (const r of readings) {
      const start = left + (r.at - first) / day * slot;
      const group = draw(plot, 'g', {});
      if (r.peak > 0) {
        const x = start + (slot - width) / 2, end = x + width;
        const h = y(r.peak), radius = Math.min(4, width / 2, 158 - h);
        draw(group, 'path', {d:'M' + x + ' 158V' + (h + radius) + 'Q' + x + ' ' + h + ' ' + (x + radius) + ' ' + h
          + 'H' + (end - radius) + 'Q' + end + ' ' + h + ' ' + end + ' ' + (h + radius) + 'V158Z'});
      }
      draw(group, 'rect', {x:start, y:12, width:slot, height:146, fill:'transparent'});
      group.onpointerenter = group.onpointerdown = () => read(r);
    }
    plot.onpointerleave = event => { if (event.pointerType !== 'touch') read(latest); };
    read(latest);
    table(figure, readings);
  }
  function display(app) {
    if (!count(app?.appId) || !app.appId || !['game','demo'].includes(app.kind)) return;
    const readings = (Array.isArray(app.days) ? app.days : [])
      .filter(r => r && count(r.peak) && count(r.average) && count(r.samples) && r.samples)
      .map(r => ({...r, at:Date.parse(r.day + 'T00:00:00Z')}))
      .filter(r => Number.isFinite(r.at)).sort((a,b) => a.at - b.at).slice(-365);
    if (!readings.length && !count(app.current)) return;
    const figure = add(host, 'figure');
    const header = add(figure, 'figcaption');
    const title = t(app.kind === 'demo' ? 'Steam players · demo' : 'Steam players');
    add(header, 'strong', title);
    if (count(app.current)) add(header, 'span', num(app.current) + ' ' + t('playing now'));
    if (readings.length) chart(figure, title, readings);
    const footer = add(figure, 'small');
    const link = add(footer, 'a', t('Steam app') + ' ' + app.appId);
    link.href = 'https://store.steampowered.com/app/' + app.appId + '/';
    link.target = '_blank';
    link.rel = 'noopener noreferrer';
    add(footer, 'span', t('Sampled hourly from Valve. Days are UTC.'));
  }
  fetch('/api/pins/' + host.dataset.steamPlayers + '/players', {mode:'same-origin'})
    .then(res => res.status === 200 ? res.json() : null)
    .then(apps => {
      if (Array.isArray(apps)) apps.forEach(display);
      host.hidden = !host.childElementCount;
    }).catch(() => {}); // No panel when Valve and history are both unavailable.
})();
