// Runs after the shared locale and theme helpers in timeline.js.
(() => {
  document.querySelector('.profile-tabs [aria-current="page"]')?.scrollIntoView({block:'nearest', inline:'nearest'});
  const menu = document.getElementById('site-menu');
  const input = document.getElementById('site-search');
  if (!menu || !input) return;

  const path = location.pathname.slice(pagePrefix.length) || '/';
  const params = new URLSearchParams(location.search);
  const map = path === '/map';
  const timeline = path === '/' || path === '/search';
  const watched = (map || timeline) && params.get('f') === 'watch';
  const wide = matchMedia('(min-width:64rem)');

  // Keep search and date scope when switching views. Never copy the query of
  // an unrelated page (for example an account verification URL).
  function scope(keys) {
    const values = new URLSearchParams();
    if (map || timeline) {
      for (const key of keys) if (params.get(key)) values.set(key, params.get(key));
    }
    return values;
  }
  function localPath(route, values) {
    return pagePath(route + (values.size ? '?' + values : ''));
  }
  const shared = ['q', 'f', 'from', 'to', 'past', 'future', 'posted', 'fit', 'created_within', 'predicted'];
  for (const link of document.querySelectorAll('[data-view-switch] a')) {
    const toMap = link.dataset.view === 'map';
    if (toMap ? map : timeline) link.setAttribute('aria-current', 'page');
    const values = scope(toMap ? shared : [...shared, 'sort']);
    const searching = values.has('q') || values.has('f');
    link.href = localPath(toMap ? '/map' : searching ? '/search' : '/', values);
  }
  for (const link of menu.querySelectorAll('.nav-row')) {
    if (link.pathname === location.pathname && link.search === location.search) link.setAttribute('aria-current', 'page');
  }
  const watch = menu.querySelector('[data-watched]');
  if (watch) {
    const values = scope([...shared, 'sort']);
    if (watched) values.delete('f');
    else values.set('f', 'watch');
    watch.href = localPath(map ? '/map' : values.has('q') || !watched ? '/search' : '/', values);
    watch.setAttribute('aria-checked', String(watched));
    watch.addEventListener('keydown', event => {
      if (event.key === ' ') { event.preventDefault(); watch.click(); }
    });
  }

  // These are the same cards at every size. Keep them above the filters
  // in the phone drawer and with the floating filter on smaller laptops.
  const context = document.querySelector('.search-side .search-context');
  if (context) {
    const side = context.parentElement;
    const drawer = menu.querySelector('[data-drawer-panels]');
    const filters = side.querySelector('.timeline-controls');
    const desktop = matchMedia('(min-width:1280px)');
    const position = () => {
      if (desktop.matches) side.append(context);
      else if (wide.matches) filters.append(context);
      else drawer.prepend(context);
    };
    position();
    desktop.addEventListener('change', position);
    wide.addEventListener('change', position);
    for (const logo of context.querySelectorAll('img')) {
      logo.addEventListener('error', () => logo.remove());
      if (logo.complete && !logo.naturalWidth) logo.remove();
    }
  }

  const weather = document.querySelector('[data-navbar] .nav-weather');
  const controls = document.querySelectorAll('[data-open-menu]');
  for (const trigger of controls) {
    trigger.addEventListener('click', () => {
      if (weather?.open) {
        weather.open = false;
        weather.querySelector('summary').focus();
      }
      menu.showModal();
      menu.scrollTop = 0;
      trigger.setAttribute('aria-expanded', 'true');
    });
  }
  menu.addEventListener('close', () => {
    for (const trigger of controls) trigger.setAttribute('aria-expanded', 'false');
  });
  menu.addEventListener('click', event => {
    if (!event.defaultPrevented && event.target.closest('[data-close-menu], a[href]')) menu.close();
    if (event.target !== menu) return;
    const box = menu.getBoundingClientRect();
    if (event.clientX < box.left || event.clientX > box.right || event.clientY < box.top || event.clientY > box.bottom) menu.close();
  });
  wide.addEventListener('change', () => {
    if (menu.open) menu.close();
    if (weather) weather.open = false;
  });

  let swipe;
  menu.addEventListener('touchstart', event => {
    swipe = !wide.matches && event.touches.length === 1 && !event.target.closest('input, select, textarea')
      ? event.touches[0] : null;
  }, {passive: true});
  menu.addEventListener('touchend', event => {
    if (!swipe) return;
    const end = event.changedTouches[0];
    const distance = (swipe.clientX - end.clientX) * (root.dir === 'rtl' ? -1 : 1);
    if (distance > menu.offsetWidth / 3 && distance > Math.abs(swipe.clientY - end.clientY)) menu.close();
    swipe = null;
  }, {passive: true});

  // A credential hint can be stale. Verify privately and paint only the
  // handle and avatar, using text nodes for all user-provided strings.
  function loginTarget(link) {
    if (['/login', '/signup', '/verify-email'].includes(path)) return;
    const next = path + location.search + location.hash;
    if (next !== '/') link.search = new URLSearchParams({redirect:next});
  }
  document.querySelectorAll('[data-login]').forEach(loginTarget);
  if (document.getElementById('inbox')) {
    fetch('/api/users/me', {mode:'same-origin', cache:'no-store', redirect:'error'})
      .then(response => response.ok ? response.json() : Promise.reject())
      .then(user => {
        if (!user) {
          for (const link of document.querySelectorAll('[data-login-label]')) {
            link.classList.remove('nav-create');
            link.removeAttribute('data-member');
            link.textContent = link.dataset.loginLabel;
            link.href = pagePath('/login');
            loginTarget(link);
          }
          document.querySelectorAll('[data-member], #inbox').forEach(node => node.remove());
          const mark = menu.querySelector('[data-close-menu] svg');
          document.querySelector('[data-navbar] .nav-menu-trigger').replaceChildren(mark.cloneNode(true));
          return;
        }
        window.cpCardOrigin?.(user.locationLatitude, user.locationLongitude, 'account');
        for (const field of document.querySelectorAll('[data-username]')) field.textContent = user.userName;
        for (const avatar of document.querySelectorAll('.nav-avatar')) {
          avatar.textContent = Array.from(user.userName.replace(/^@/, ''))[0]?.toUpperCase() || '@';
          if (!/^(https:\/\/|\/(?![\/\\]))/i.test(user.pictureUrl || '')) continue;
          const photo = new Image();
          photo.alt = '';
          photo.referrerPolicy = 'no-referrer';
          photo.onload = () => avatar.replaceChildren(photo);
          photo.src = user.pictureUrl;
        }
        if (user.role === 'admin') menu.querySelector('[data-admin]').hidden = false;
      }).catch(() => {}); // Account links still work if the preview fails.
  }

  // Local forecast is requested only upon opening it. Device coordinates
  // require an explicit click and are rounded to a neighbourhood.
  if (weather) {
    document.addEventListener('click', event => {
      if (!weather.contains(event.target)) weather.open = false;
    });
    document.addEventListener('keydown', event => {
      if (event.key === 'Escape' && weather.open) {
        weather.open = false;
        weather.querySelector('summary').focus();
      }
    });
  }
  for (const panel of document.querySelectorAll('.nav-weather')) {
    const report = panel.querySelector('output');
    const locate = panel.querySelector('[data-locate-weather]');
    locate.hidden = !navigator.geolocation;
    async function forecast(device) {
      locate.disabled = true;
      report.value = cpLabel('Loading…');
      try {
        let query = {tz:Intl.DateTimeFormat().resolvedOptions().timeZone};
        if (device) {
          const {coords} = await new Promise((resolve, reject) =>
            navigator.geolocation.getCurrentPosition(resolve, reject, {timeout:10000}));
          query = {lat:coords.latitude.toFixed(2), lon:coords.longitude.toFixed(2)};
          window.cpCardOrigin?.(Number(query.lat), Number(query.lon), 'device');
        }
        const response = await fetch('/api/weather?' + new URLSearchParams(query), {mode:'same-origin'});
        if (!response.ok || response.status === 204) throw Error();
        const data = await response.json();
        const fahrenheit = navigator.language === 'en-US';
        const degrees = c => Math.round(fahrenheit ? c * 1.8 + 32 : c) + (fahrenheit ? '°F' : '°C');
        const temperature = degrees(data.current.temperature);
        report.value = [data.place, temperature, '↓ ' + degrees(data.temperatureMin), '↑ ' + degrees(data.temperatureMax)].filter(Boolean).join(' · ');
        panel.querySelector('summary').title = report.value;
      } catch {
        report.value = cpLabel('Try again');
      } finally { locate.disabled = false; }
    }
    panel.addEventListener('toggle', () => {
      if (panel.open && !locate.disabled) forecast(false);
    });
    locate.addEventListener('click', () => forecast(true));
  }

  // Normal GET submission stays available when suggestions are offline.
  const form = input.form;
  if (map) {
    form.action = pagePath('/map');
    input.value = params.get('q') || '';
  }
  for (const [name,value] of scope(map ? ['f', 'from', 'to', 'past', 'future', 'show'] : ['f', 'sort', 'posted', 'past', 'future', 'created_within', 'predicted'])) {
    const field = document.createElement('input');
    field.type = 'hidden';
    field.name = name;
    field.value = value;
    form.append(field);
  }
  // Keep a real search input for copy/paste, composition and submission.
  // The collapsed row only formats the query. Each edit button selects the
  // complete raw term, preserving quotes, whitespace and boolean operators.
  const tokens = document.createElement('div');
  tokens.className = 'search-tokens';
  input.before(tokens);
  const parts = /(?:^|\s)(-?(?:company|person|user|ticker|tag|category|confidence|name|date|posted|updated|pin|site|place|rating|impact|power|mw|energy|acres|sqft|chips|water|generators|cost):(?:"[^"]+"|'[^']+'|“[^”]+”|‘[^’]+’|\S+)|[@$][\w.-]+)(?=$|\s)/gi;
  function renderTerms() {
    tokens.hidden = true;
    tokens.replaceChildren();
    const raw = input.value;
    function edit(host, label, start, end) {
      const button = document.createElement('button');
      button.type = 'button';
      button.textContent = label;
      button.addEventListener('click', () => {
        input.focus();
        input.setSelectionRange(start, end);
      });
      const item = host === tokens ? button : host;
      item.dataset.tokenStart = start;
      if (host !== tokens) item.dataset.tokenEnd = end;
      host.append(button);
      return button;
    }
    let index = 0;
    for (const match of raw.matchAll(parts)) {
      const term = match[1];
      const end = match.index + match[0].length;
      const start = end - term.length;
      const previous = raw.slice(index, start).trim();
      if (previous) edit(tokens, previous, index, start);
      const pill = document.createElement('span');
      const negative = term.startsWith('-');
      pill.dataset.pill = negative ? 'exclude' : 'include';
      const colon = term.indexOf(':');
      let key = colon > 0 ? term.slice(0, colon).toLowerCase() : '';
      let value = term.slice(colon + 1).replace(/^["'“‘]|["'”’]$/g, '');
      if (key === 'user' || key === 'ticker') {
        value = (key === 'user' ? '@' : '$') + value.replace(/^[@$]+/, '');
        key = '';
      }
      const change = edit(pill, value, start, end);
      change.dataset.dragTerm = '';
      if (key) {
        const label = document.createElement('small');
        label.textContent = key;
        change.prepend(label);
      }
      const remove = document.createElement('button');
      remove.type = 'button';
      remove.textContent = '×';
      remove.setAttribute('aria-label', cpLabel('Remove') + ' ' + term);
      remove.addEventListener('click', () => {
        input.value = [raw.slice(0,start).trim(),raw.slice(end).trim()].filter(Boolean).join(' ');
        if (input.value || watched || map) form.requestSubmit();
        else location.assign(pagePath('/'));
      });
      pill.append(remove);
      tokens.append(pill);
      index = end;
    }
    if (index) {
      if (raw.slice(index).trim()) edit(tokens, raw.slice(index).trim(), index, raw.length);
      tokens.hidden = false;
    }
  }
  renderTerms();
  input.addEventListener('focus', () => { tokens.hidden = true; });
  input.addEventListener('blur', renderTerms);

  // A modal makes the page behind it inert. Keep one real search field and
  // bring it into the cloud while open, so its terms can be dropped here.
  const cloud = document.querySelector('.panel-cloud');
  if (cloud) {
    const slot = form.closest('[data-search-slot]');
    const home = slot.parentElement;
    const next = slot.nextSibling;
    new MutationObserver(() => {
      if (cloud.open) cloud.querySelector('nav').before(slot);
      else home.insertBefore(slot, next);
    }).observe(cloud, {attributes:true, attributeFilter:['open']});
  }

  const termType = 'application/x-chronopin-term';
  const marker = document.createElement('span');
  marker.className = 'term-drop-mark';
  marker.hidden = true;
  marker.setAttribute('aria-hidden','true');
  form.append(marker);
  function validTerm(term) {
    return term && term.length <= input.maxLength && !/[\r\n]/.test(term) &&
      term.matchAll(parts).next().value?.[1] === term;
  }
  function dragEnd() {
    marker.hidden = true;
  }
  document.addEventListener('dragend', dragEnd);
  document.addEventListener('dragstart', event => {
    dragEnd();
    if (!event.dataTransfer) return;
    const link = event.target.closest('.cloud-terms a[href], .pin-card a[href]');
    if (!link || link.origin !== location.origin ||
        ![pagePath('/search'),pagePath('/map')].includes(link.pathname)) return;
    let term = new URL(link.href).searchParams.get('q') || '';
    // A cloud link includes the page query before the word it represents.
    const prefix = params.get('q');
    if (prefix && term.startsWith(prefix + ' ')) term = term.slice(prefix.length+1);
    if (validTerm(term)) event.dataTransfer.setData(termType,term);
  });
  function landing(x) {
    const field = input.getBoundingClientRect();
    if (tokens.hidden) return {at:input.value.length,x:field.left + 8};
    const bounds = tokens.getBoundingClientRect();
    if (x < bounds.left + 14) tokens.scrollLeft -= 12;
    if (x > bounds.right - 14) tokens.scrollLeft += 12;
    for (const item of tokens.children) {
      const rect = item.getBoundingClientRect();
      if (x < rect.left + rect.width / 2) {
        return {at:Number(item.dataset.tokenStart),x:Math.max(bounds.left,rect.left-3)};
      }
    }
    return {at:input.value.length,x:bounds.right+2};
  }
  function placeMarker(x) {
    marker.hidden = false;
    if (!marker.offsetParent) return;
    const parent = marker.offsetParent.getBoundingClientRect();
    const box = form.getBoundingClientRect();
    marker.style.left = (landing(x).x-parent.left) + 'px';
    marker.style.top = (box.top-parent.top+4) + 'px';
  }
  // A captured pointer keeps working when a browser treats a drag on a
  // button as a click. Leave short presses and keyboard activation alone.
  let press, suppressClick = false;
  tokens.addEventListener('pointerdown', event => {
    const button = event.target.closest('[data-drag-term]');
    if (!button || event.button !== 0 || !event.isPrimary) return;
    const pill = button.parentElement;
    const start = Number(pill.dataset.tokenStart), end = Number(pill.dataset.tokenEnd);
    const raw = input.value;
    press = {start,end,raw,term:raw.slice(start,end),id:event.pointerId,x:event.clientX,y:event.clientY};
    button.setPointerCapture(event.pointerId);
  });
  function overForm(event) {
    const r = form.getBoundingClientRect();
    return event.clientX >= r.left && event.clientX <= r.right &&
      event.clientY >= r.top-8 && event.clientY <= r.bottom+8;
  }
  tokens.addEventListener('pointermove', event => {
    if (!press || press.id !== event.pointerId) return;
    if (!press.moved && Math.hypot(event.clientX-press.x,event.clientY-press.y) < 5) return;
    press.moved = true;
    if (overForm(event)) placeMarker(event.clientX);
    else marker.hidden = true;
  });
  tokens.addEventListener('lostpointercapture', () => { press = null; marker.hidden = true; });
  tokens.addEventListener('pointerup', event => {
    const source = press;
    press = null;
    marker.hidden = true;
    if (!source?.moved || source.id !== event.pointerId) return;
    suppressClick = true;
    setTimeout(() => { suppressClick = false; }, 0);
    if (overForm(event)) submitTerm(source.term, event.clientX, source);
  });
  tokens.addEventListener('click', event => {
    if (suppressClick && event.detail) {
      event.preventDefault();
      event.stopPropagation();
    }
  }, true);
  form.addEventListener('dragover', event => {
    if (!event.dataTransfer?.types.includes(termType)) return;
    event.preventDefault();
    event.dataTransfer.dropEffect = 'copy';
    placeMarker(event.clientX);
  });
  form.addEventListener('dragleave', event => {
    if (!form.contains(event.relatedTarget)) marker.hidden = true;
  });
  function insertTerm(raw,term,at,source) {
    let left = raw.slice(0,at), right = raw.slice(at);
    if (source && source.term === term && source.raw === raw) {
      if (at >= source.start && at <= source.end) return;
      // Only normalize spaces at the old and new gap. Quoted text stays exact.
      const join = (a,b) => [a.trimEnd(),b.trimStart()].filter(Boolean).join(' ');
      if (at < source.start) right = join(raw.slice(at,source.start),raw.slice(source.end));
      else left = join(raw.slice(0,source.start),raw.slice(source.end,at));
    }
    // Treat a quoted OR as part of the value, never a group boundary.
    const group = text => text.match(/(?:[^\s"'“‘]|"[^"]*"|'[^']*'|“[^”]*”|‘[^’]*’)+/g) || [];
    const before = group(left), after = group(right);
    if (before.slice(before.lastIndexOf('OR')+1).includes(term) ||
        after.slice(0,after.includes('OR') ? after.indexOf('OR') : after.length).includes(term)) return;
    const value = [left.trim(),term,right.trim()].filter(Boolean).join(' ');
    // Do not move the only term out of an OR group, leaving an invalid query.
    const words = group(value);
    if (words[0] === 'OR' || words.at(-1) === 'OR' ||
        words.some((word,i) => word === 'OR' && words[i+1] === 'OR')) return;
    return value;
  }
  form.addEventListener('drop', event => {
    if (!event.dataTransfer?.types.includes(termType)) return;
    event.preventDefault();
    const term = event.dataTransfer.getData(termType).trim();
    dragEnd();
    submitTerm(term,event.clientX);
  });
  function submitTerm(term,x,source) {
    if (!validTerm(term)) return;
    const value = insertTerm(input.value,term,landing(x).at,source);
    if (!value) return;
    if (value.length > input.maxLength || value === input.value) return;
    input.value = value;
    close();
    renderTerms();
    form.requestSubmit();
  }

  const back = document.querySelector('[data-back-to-timeline]');
  if (back && document.referrer) {
    const source = new URL(document.referrer);
    if (source.origin === location.origin && (source.pathname === pagePath('/') || source.pathname === pagePrefix)) {
      back.hidden = false;
      back.href = source;
      back.addEventListener('click', event => {
        if (!event.metaKey && !event.ctrlKey && !event.shiftKey && history.length > 1) {
          event.preventDefault();
          history.back();
        }
      });
    }
  }
  const clear = form.querySelector('[data-clear-search]');
  const list = document.getElementById('search-suggestions');
  let timer, controller, active = -1;
  function close() {
    clearTimeout(timer);
    controller?.abort();
    active = -1;
    list.hidden = true;
    input.setAttribute('aria-expanded', 'false');
    input.removeAttribute('aria-activedescendant');
  }
  function choose(item) {
    close();
    if (item.dataset.pin) location.assign(pagePath('/pin/' + item.dataset.pin));
    else {
      input.value = item.dataset.term;
      form.requestSubmit();
    }
  }
  function option(label, term, pin, info) {
    if (!label) return;
    const item = document.createElement('li');
    item.id = 'site-option-' + list.childElementCount;
    item.setAttribute('role', 'option');
    item.setAttribute('aria-selected', 'false');
    item.textContent = label;
    if (pin) item.dataset.pin = String(pin);
    else item.dataset.term = term;
    if (info) {
      const detail = document.createElement('small');
      detail.textContent = info;
      item.append(detail);
    }
    list.append(item);
  }
  async function suggest(q) {
    const request = controller = new AbortController();
    try {
      const params = new URLSearchParams({q, lang:root.lang});
      const response = await fetch('/api/pins/autocomplete?' + params, {mode:'same-origin', signal:request.signal});
      if (!response.ok) return;
      const results = await response.json();
      if (request.signal.aborted || input !== document.activeElement) return;
      list.replaceChildren();
      for (const pin of results.pins || []) {
        if (Number.isSafeInteger(pin.id) && pin.id > 0) {
          const date = new Date(pin.utcStartDateTime);
          option(pin.title, null, pin.id, Number.isFinite(+date) ? date.toLocaleDateString(root.lang) : '');
        }
      }
      for (const [key, field] of [['companies','company'], ['people','person'], ['users','user'], ['tags','tag'], ['holidays','']]) {
        for (const row of results[key] || []) {
          const value = row.name || row.userName;
          if (!value) continue;
          const term = field ? field + ':"' + value.replace(/["“”]/g,'') + '"' : value;
          option(row.label || term, term, null, row.count || row.next);
        }
      }
      if (list.childElementCount) {
        list.hidden = false;
        input.setAttribute('aria-expanded', 'true');
      }
    } catch { /* Aborted or offline. */ }
  }
  function refresh() {
    close();
    clear.hidden = !input.value;
    const value = input.value.trim();
    if (value.length >= 2) timer = setTimeout(() => suggest(value), 200);
  }
  clear.hidden = !input.value;
  clear.addEventListener('click', () => {
    input.value = '';
    input.focus();
    refresh();
    if ((map || timeline) && params.get('q')) {
      if (map || watched) form.requestSubmit();
      else location.assign(pagePath('/'));
    }
  });
  input.addEventListener('input', event => { if (!event.isComposing) refresh(); });
  input.addEventListener('compositionend', refresh);
  input.addEventListener('focus', refresh);
  input.addEventListener('blur', close);
  list.addEventListener('mousedown', event => event.preventDefault());
  list.addEventListener('click', event => {
    const item = event.target.closest('[role=option]');
    if (item) choose(item);
  });
  input.addEventListener('keydown', event => {
    if (event.isComposing || list.hidden) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      close();
    } else if (event.key === 'Enter' && active >= 0) {
      event.preventDefault();
      choose(list.children[active]);
    } else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      const count = list.childElementCount;
      if (active >= 0) list.children[active].setAttribute('aria-selected','false');
      active = event.key === 'ArrowDown' ? (active + 1) % count : (active <= 0 ? count : active) - 1;
      const item = list.children[active];
      item.setAttribute('aria-selected', 'true');
      input.setAttribute('aria-activedescendant', item.id);
      item.scrollIntoView({block:'nearest'});
    }
  });
})();

// Secondary company data is optional. Never hold up the search results or
// fetch stock prices for a sidebar that stays closed.
(() => {
  const context = document.querySelector('.search-context');
  if (!context) return;
  const locale = document.documentElement.lang || undefined;
  const currencies = new Map();
  for (const amount of context.querySelectorAll('[data-pay]')) {
    const currency = amount.dataset.currency;
    if (!currencies.has(currency)) currencies.set(currency, new Intl.NumberFormat(locale, {
      style:'currency', currency, notation:'compact', maximumFractionDigits:2
    }));
    amount.textContent = currencies.get(currency).format(amount.dataset.pay);
  }

  const panel = context.querySelector('[data-company-stock]');
  if (!panel) return;
  const symbol = panel.dataset.companyStock;
  const svg = panel.querySelector('svg');
  const [top, bottom, start, end] = svg.querySelectorAll('text');
  const [price, change] = panel.querySelectorAll('figcaption b, figcaption small');
  const marker = svg.querySelector('g');
  const line = marker.querySelector('line');
  const dot = marker.querySelector('circle');
  const money = new Intl.NumberFormat(locale, {style:'currency', currency:'USD'});
  const percent = new Intl.NumberFormat(locale, {style:'percent', signDisplay:'exceptZero', maximumFractionDigits:2});
  const date = new Intl.DateTimeFormat(locale, {dateStyle:'medium', timeZone:'UTC'});
  let points, x, y, selected, live;

  function show(index) {
    selected = index;
    marker.setAttribute('visibility', index == null ? 'hidden' : 'visible');
    if (index == null) {
      const first = points[0].close;
      const last = points.at(-1).close;
      price.textContent = money.format(live ?? last);
      change.textContent = percent.format((last - first) / first);
      change.dataset.direction = last < first ? 'down' : 'up';
    } else {
      const day = points[index];
      price.textContent = money.format(day.close);
      change.textContent = date.format(new Date(day.day));
      delete change.dataset.direction;
      line.setAttribute('x1', x(index));
      line.setAttribute('x2', x(index));
      dot.setAttribute('cx', x(index));
      dot.setAttribute('cy', y(day.close));
    }
    svg.setAttribute('aria-label', [symbol, price.textContent, change.textContent].join(' '));
  }

  function draw(closes, button) {
    points = closes;
    const values = points.map(row => row.close);
    const min = Math.min(...values);
    const max = Math.max(...values);
    x = i => 46 + i / (points.length - 1) * 586;
    y = value => max === min ? 75 : 140 - (value - min) / (max - min) * 130;
    const path = points.map(({close}, i) => (i ? 'L' : 'M') + x(i).toFixed(1) + ' ' + y(close).toFixed(1)).join(' ');
    svg.querySelector('.stock-line').setAttribute('d', path);
    svg.querySelector('.stock-area').setAttribute('d', path + ' L632 140 L46 140 Z');
    top.textContent = Math.round(max);
    bottom.textContent = Math.round(min);
    start.textContent = points[0].day.slice(0, 7);
    end.textContent = points.at(-1).day.slice(0, 7);
    for (const range of panel.querySelectorAll('[data-days]')) range.setAttribute('aria-pressed', String(range === button));
    show(null);
    panel.hidden = false;
  }

  async function loadStock() {
    try {
      const response = await fetch('/api/stocks/' + encodeURIComponent(symbol));
      if (!response.ok) return;
      const data = await response.json();
      if (!Array.isArray(data.closes)) return;
      const rows = data.closes.filter(row => row && Number.isFinite(row.close) && row.close > 0
        && /^\d{4}-\d\d-\d\d$/.test(row.day) && Number.isFinite(Date.parse(row.day)))
        .sort((a,b) => a.day.localeCompare(b.day));
      if (Number.isFinite(data.price) && data.price > 0) live = data.price;
      for (const button of panel.querySelectorAll('[data-days]')) {
        const days = Number(button.dataset.days);
        const since = new Date(Date.now() - days * 86400000).toISOString().slice(0, 10);
        const range = rows.filter(row => row.day >= since);
        button.disabled = range.length < 2;
        if (button.disabled) continue;
        button.addEventListener('click', () => draw(range, button));
        if (days === 183 || (!points && days === 366)) draw(range, button);
      }
      if (!points) return;
      svg.addEventListener('pointermove', event => {
        const box = svg.getBoundingClientRect();
        if (!box.width) return;
        const ratio = ((event.clientX - box.left) / box.width * 640 - 46) / 586;
        show(Math.round(Math.max(0, Math.min(1, ratio)) * (points.length - 1)));
      });
      for (const event of ['pointerleave','pointercancel','blur']) svg.addEventListener(event, () => show(null));
      svg.addEventListener('keydown', event => {
        if (event.key === 'Escape') return show(null);
        if (!['ArrowLeft','ArrowRight','Home','End'].includes(event.key)) return;
        event.preventDefault();
        const end = points.length - 1;
        const next = (selected ?? end) + (event.key === 'ArrowLeft' ? -1 : 1);
        show(event.key === 'Home' ? 0 : event.key === 'End' ? end : Math.max(0,Math.min(next,end)));
      });
    } catch {
      panel.hidden = true;
    }
  }

  if ('IntersectionObserver' in window) {
    const observer = new IntersectionObserver(entries => {
      if (entries.some(entry => entry.isIntersecting)) {
        observer.disconnect();
        loadStock();
      }
    });
    observer.observe(context);
  } else loadStock();
})();
