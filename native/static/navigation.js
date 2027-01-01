// Runs after the shared locale and theme helpers in timeline.js.
(() => {
  // Use native link navigation so keyboard and modifier clicks still work.
  const siteHosts = new Set([location.hostname, 'chronopin.com', 'www.chronopin.com']);
  function prepareExternalLink(link) {
    if (link.hasAttribute('download') || link.isContentEditable) return;
    const href = link.getAttribute('href');
    if (!/^(https?:)?\/\//i.test(href.trim())) return;
    let url;
    try { url = new URL(href, document.baseURI); } catch { return; }
    if (siteHosts.has(url.hostname) && !url.username && !url.password) {
      if (link.getAttribute('target') === '_blank') link.removeAttribute('target');
      return;
    }
    link.setAttribute('target', '_blank');
    for (const token of [...link.relList]) {
      if (token.toLowerCase() === 'opener') link.relList.remove(token);
    }
    link.relList.add('noopener', 'noreferrer');
  }
  document.querySelectorAll('a[href^="http" i], a[href^="//"]').forEach(prepareExternalLink);
  // Charts, messages and more results can add links after initial render.
  document.addEventListener('click', event => {
    const link = event.target.closest?.('a[href]');
    if (link) prepareExternalLink(link);
  }, true);

  for (const strip of document.querySelectorAll('.profile-tabs .tab-strip')) {
    const row = strip.querySelector('.tab-scroll');
    const before = strip.querySelector('[data-tab-step="-1"]');
    const after = strip.querySelector('[data-tab-step="1"]');
    const measure = () => {
      before.hidden = row.scrollLeft <= 1;
      after.hidden = row.scrollLeft + row.clientWidth >= row.scrollWidth - 1;
    };
    // Keep the selected link clear of the arrows without scrolling the document.
    const reveal = link => {
      if (!link) return;
      const left = link.offsetLeft, right = left + link.offsetWidth;
      const inset = Math.min(48, Math.max(0, (row.clientWidth - link.offsetWidth) / 2));
      if (left < row.scrollLeft + inset) row.scrollLeft = left - inset;
      else if (right > row.scrollLeft + row.clientWidth - inset) row.scrollLeft = right - row.clientWidth + inset;
      measure();
    };
    const align = () => {
      reveal(row.querySelector(':focus') || row.querySelector('[aria-current="page"]'));
      measure();
    };
    for (const step of [before, after]) {
      step.querySelector('button').addEventListener('click', () => row.scrollBy({
        left: Number(step.dataset.tabStep) * row.clientWidth * .7,
        behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'instant' : 'smooth'
      }));
    }
    row.addEventListener('scroll', measure, {passive:true});
    row.addEventListener('focusin', event => reveal(event.target));
    new ResizeObserver(align).observe(row);
    document.fonts.ready.then(align);
    align();
  }
  const menu = document.getElementById('site-menu');
  const input = document.getElementById('site-search');
  if (!menu || !input) return;

  const path = location.pathname.slice(pagePrefix.length) || '/';
  let params = new URLSearchParams(location.search);
  const map = path === '/map';
  const timeline = path === '/' || path === '/search';
  if (path === '/' && params.get('hasFavorite')) params.set('f','watch');
  let watched = (map || timeline) && params.get('f') === 'watch';
  const wide = matchMedia('(min-width:64rem)');

  // Keep search and date scope when switching views. Never copy the query of
  // an unrelated page (for example an account verification URL).
  function scope(keys) {
    const values = new URLSearchParams();
    if (map || timeline) {
      for (const key of keys) if (params.get(key) || (key === 'created_within' && params.has(key))) values.set(key, params.get(key));
    }
    return values;
  }
  function localPath(route, values) {
    return pagePath(route + (values.size ? '?' + values : ''));
  }
  const shared = ['q', 'f', 'from', 'to', 'past', 'future', 'posted', 'fit', 'created_within', 'predicted'];
  function refreshScope() {
    for (const link of document.querySelectorAll('[data-view-switch] a')) {
      const toMap = link.dataset.view === 'map';
      if (toMap ? map : timeline) link.setAttribute('aria-current', 'page');
      const values = scope(toMap ? shared : [...shared, 'sort']);
      const searching = values.has('q') || values.has('f');
      link.href = localPath(toMap ? '/map' : searching ? '/search' : '/', values);
    }
    for (const watch of document.querySelectorAll('[data-watched]')) {
      const values = scope([...shared, 'sort']);
      if (watched) {
        values.delete('f');
        values.delete('predicted');
      }
      else values.set('f', 'watch');
      watch.href = localPath(map ? '/map' : values.has('q') || !watched ? '/search' : '/', values);
      watch.setAttribute('aria-checked', String(watched));
    }
  }
  refreshScope();
  for (const link of document.querySelectorAll('a.nav-row:not([data-watched]),.nav-profile')) {
    const current = link.pathname === location.pathname || location.pathname.startsWith(link.pathname + '/');
    if (current && (!link.search || link.search === location.search)) link.setAttribute('aria-current', 'page');
  }
  for (const watch of document.querySelectorAll('[data-watched]')) {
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

  // Keep only one top-level menu open. Nested trade and message disclosures
  // belong to that menu and must not close it when their summary is pressed.
  const navbar = document.querySelector('[data-navbar]');
  const menus = document.querySelectorAll('[data-navbar] > details, [data-navbar] > nav > details');
  function closeOthers(except) {
    for (const popover of menus) if (popover !== except && popover.open) popover.open = false;
  }
  function measurePanel() {
    const toggle = navbar.querySelector('[data-view-switch]');
    if (!wide.matches || !toggle) return;
    const rect = toggle.getBoundingClientRect();
    const bar = navbar.getBoundingClientRect();
    const span = root.dir === 'rtl' ? rect.right - bar.left : bar.right - rect.left;
    navbar.style.setProperty('--nav-popover-width', 'calc(' + span + 'px - var(--desktop-edge))');
  }
  for (const popover of menus) {
    popover.addEventListener('toggle', () => {
      if (!popover.open) return;
      closeOthers(popover);
      measurePanel();
      if (popover.matches('#inbox,.nav-weather')) refreshWeather();
      if (popover.id === 'inbox') loadHoroscope(popover);
    });
  }
  document.addEventListener('pointerdown', event => {
    for (const popover of menus) if (popover.open && !popover.contains(event.target)) popover.open = false;
  });
  // Tabbing beyond the final link should not leave an open panel covering the
  // next focused control. Keep the panel while focus moves to a child dialog.
  document.addEventListener('focusin', event => {
    if (event.target.closest('dialog')) return;
    for (const popover of menus) if (popover.open && !popover.contains(event.target)) popover.open = false;
  });
  document.addEventListener('click', event => {
    // A retry or dismissal can remove the original button before this event
    // reaches the document. Its event path still identifies the owning menu.
    const path = event.composedPath();
    for (const popover of menus) {
      if (popover.open && (!path.includes(popover) ||
          (event.target.closest('a[href]') && !event.defaultPrevented))) popover.open = false;
    }
  });
  document.addEventListener('keydown', event => {
    if (event.key !== 'Escape' || event.defaultPrevented) return;
    for (const popover of menus) if (popover.open) {
      popover.open = false;
      popover.querySelector('summary').focus({preventScroll:true});
    }
  });
  // A scrollbar appearing or weather text arriving can move the view switch
  // without a window resize. The flexible search field takes up that change.
  const panelSize = new ResizeObserver(() => {
    if (navbar?.querySelector('details[open]')) measurePanel();
  });
  if (navbar) panelSize.observe(navbar);
  if (input.form) panelSize.observe(input.form);
  const controls = document.querySelectorAll('[data-open-menu]');
  const primary = navbar.querySelector('[data-open-menu]');
  function openMenu(trigger, trip) {
    closeOthers();
    refreshWeather();
    if (!menu.open) menu.showModal();
    if (trip?.more) menu.querySelector('.nav-more').open = true;
    if (trip?.filters) menu.querySelector('.timeline-controls')?.setAttribute('open','');
    menu.scrollTop = trip?.offset || 0;
    trigger.setAttribute('aria-expanded', 'true');
    menu.dispatchEvent(new CustomEvent('cp-menu-open',{detail:trip}));
  }

  // The arrow on an account page returns to the drawer over the page
  // beneath it. Keep the trip in this tab through reloads and account tabs.
  const tripKey = 'chronopin.drawer-trip';
  const accountPage = p => /^\/(profile|notifications|admin|messages)(\/|$)/.test(p);
  const here = () => location.pathname + location.search + location.hash;
  function saveTrip(trip) {
    try {
      if (trip) sessionStorage.setItem(tripKey,JSON.stringify(trip));
      else sessionStorage.removeItem(tripKey);
      return true;
    } catch { return false; }
  }
  function readTrip() {
    try {
      const trip = JSON.parse(sessionStorage.getItem(tripKey));
      if (trip && typeof trip.from === 'string' && trip.from.startsWith('/') &&
          new URL(trip.from,location.origin).origin === location.origin &&
          Date.now() - trip.started < 3600000) return trip;
    } catch { /* Storage may be unavailable. */ }
  }
  function backToDrawer() {
    const trip = readTrip();
    if (!trip || !saveTrip({...trip,returning:true})) return false;
    if (location.pathname === trip.to && document.referrer === new URL(trip.from.split('#')[0],location.origin).href && history.length > 1) history.back();
    else location.assign(trip.from);
    return true;
  }
  window.addEventListener('pageshow', () => {
    const trip = readTrip();
    if (!trip) return;
    if (trip.returning || !accountPage(path)) saveTrip(null);
    if (wide.matches || !trip.returning || here() !== trip.from) return;
    requestAnimationFrame(() => {
      window.scrollTo({top:trip.y,behavior:'instant'});
      openMenu(primary,trip);
    });
  });
  // The chat list builds its own arrow after the user has been verified.
  document.addEventListener('click', event => {
    if (!wide.matches && event.target.closest('[data-back-messages]') && backToDrawer()) {
      event.preventDefault();
      event.stopPropagation();
    }
  },true);
  for (const trigger of controls) {
    trigger.addEventListener('click', () => {
      if (!wide.matches && trigger.closest('main') && accountPage(path) && backToDrawer()) return;
      openMenu(trigger);
    });
  }
  menu.addEventListener('close', () => {
    for (const trigger of controls) trigger.setAttribute('aria-expanded', 'false');
  });
  menu.addEventListener('click', event => {
    const link = event.target.closest('a[href]');
    if (!event.defaultPrevented && link && !wide.matches && link.origin === location.origin &&
        !event.metaKey && !event.ctrlKey && !event.shiftKey && !event.altKey && !event.button &&
        !link.target && accountPage(link.pathname.slice(pagePrefix.length)) && link.href !== location.href) {
      saveTrip({
        from:here(),to:link.pathname,y:scrollY,offset:menu.scrollTop,started:Date.now(),
        more:menu.querySelector('.nav-more')?.open,filters:menu.querySelector('.timeline-controls')?.open,
        highlight:menu.querySelector('.panel-highlights h2 button[aria-expanded=true]')?.parentElement.id
      });
    }
    if (!event.defaultPrevented && event.target.closest('[data-close-menu], a[href]')) menu.close();
    if (event.target !== menu) return;
    const box = menu.getBoundingClientRect();
    if (event.clientX < box.left || event.clientX > box.right || event.clientY < box.top || event.clientY > box.bottom) menu.close();
  });
  wide.addEventListener('change', () => {
    if (menu.open) menu.close();
    closeOthers();
  });

  let swipe;
  menu.addEventListener('touchstart', event => {
    const start = event.touches[0];
    swipe = !wide.matches && event.touches.length === 1 && !event.target.closest('input,select,textarea,[data-no-swipe]')
      ? {x:start.clientX, y:start.clientY, time:event.timeStamp, dx:0} : null;
  }, {passive:true});
  menu.addEventListener('touchmove', event => {
    if (!swipe || event.touches.length !== 1) return;
    const touch = event.touches[0];
    const dx = swipe.x - touch.clientX;
    const dy = swipe.y - touch.clientY;
    if (!swipe.dragging) {
      if (Math.max(Math.abs(dx), Math.abs(dy)) < 8) return;
      if (Math.abs(dx) <= Math.abs(dy)) { swipe = null; return; }
      swipe.dragging = true;
    }
    const direction = root.dir === 'rtl' ? -1 : 1;
    swipe.dx = Math.max(0,dx * direction);
    menu.style.translate = -direction * swipe.dx + 'px 0';
  }, {passive:true});
  function endSwipe(event) {
    if (swipe?.dragging && event.type === 'touchend' &&
        (swipe.dx > menu.offsetWidth / 3 || swipe.dx / Math.max(1,event.timeStamp - swipe.time) > .5)) menu.close();
    menu.style.removeProperty('translate');
    swipe = null;
  }
  for (const name of ['touchend','touchcancel','close']) menu.addEventListener(name,endSwipe,{passive:true});

  const theme = menu.querySelector('#theme');
  if (theme) {
    const showTheme = () => {
      const value = root.dataset.theme || 'dark';
      theme.dataset.mode = cpLabel(value.charAt(0).toUpperCase() + value.slice(1));
    };
    showTheme();
    new MutationObserver(showTheme).observe(root,{attributes:true,attributeFilter:['data-theme']});
  }

  // A credential hint can be stale. Verify privately and paint only the
  // handle and avatar, using text nodes for all user-provided strings.
  function loginTarget(link) {
    if (['/login', '/signup', '/verify-email'].includes(path)) return;
    const next = path + location.search + location.hash;
    if (next !== '/') link.search = new URLSearchParams({redirect:next});
  }
  document.querySelectorAll('[data-login]').forEach(loginTarget);
  let member;
  if (document.getElementById('inbox')) {
    member = fetch('/api/users/me', {mode:'same-origin', cache:'no-store', redirect:'error'})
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
        const name = user.userName || '';
        const words = name.match(/[A-Z]?[a-z\d]+|[A-Z]+(?![a-z])|\d+/g) || [];
        const initials = ((words[0]?.[0] || Array.from(name.replace(/^@/,''))[0] || '@') +
          (words.length > 1 ? words.at(-1)[0] : '')).toUpperCase();
        const colors = ['#fcc849,#fb7f91,#c4264c','#7dd3fc,#3b82f6,#312e81','#bef264,#10b981,#065f46',
          '#f9a8d4,#c084fc,#6d28d9','#fde68a,#fb923c,#b91c1c','#67e8f9,#818cf8,#7e22ce'];
        let hash = 0x811c9dc5;
        for (const char of name.replace(/^@+/,'').toLowerCase()) hash = Math.imul(hash ^ char.charCodeAt(0),0x01000193) >>> 0;
        const photoURL = user.pictureUrl || '';
        for (const avatar of document.querySelectorAll('.nav-avatar')) {
          avatar.dataset.initials = '';
          avatar.style.setProperty('--avatar-colors',colors[hash % colors.length]);
          avatar.textContent = initials;
          if (!photoURL || /[\\\x00-\x20]/.test(photoURL)) continue;
          const photo = new Image();
          photo.alt = '';
          photo.referrerPolicy = 'no-referrer';
          photo.onload = () => avatar.replaceChildren(photo);
          if (/^(https:\/\/|\/(?!\/))/i.test(photoURL)) photo.src = photoURL;
          else if (/^[\w-][\w./-]*$/.test(photoURL) && !photoURL.includes('..')) photo.src = 'https://img.chronopin.com/thumb/' + photoURL;
        }
        if (user.role === 'admin') document.querySelectorAll('[data-admin]').forEach(node => node.hidden = false);
        return user;
      }).catch(() => {}); // The server still verifies every account link.
  }

  // The dock restores only conversations belonging to this authenticated account.
  window.cpChatAccount = member?.then(user => user?.id || null);

  // All previews share one request, including when a phone is rotated. Use
  // the time zone for the preview. Device location requires an explicit tap.
  const weatherRows = document.querySelectorAll('.nav-forecast');
  const sun = document.querySelector('.nav-forecast svg')?.cloneNode(true);
  const symbols = {
    moon:'M20.5 13A8.5 8.5 0 0 1 11 3.5 8.5 8.5 0 1 0 20.5 13Z',
    cloud:'M7 18h10a4 4 0 0 0 .6-8 6 6 0 0 0-11.4 1.6A3.2 3.2 0 0 0 7 18z',
    rain:'M7 14h10a4 4 0 0 0 .6-8 6 6 0 0 0-11.4 1.6A3.2 3.2 0 0 0 7 14zM8 17l-1 3M12 17l-1 3M16 17l-1 3',
    snow:'M12 3v18M4.2 7.5l15.6 9M4.2 16.5l15.6-9',
    storm:'M13 2 4 14h7l-1 8 9-12h-7z'
  };
  function showWeather(data) {
    const code = data.current.weatherCode ?? data.weatherCode;
    const condition = {0:'Clear',1:'Mainly clear',2:'Partly cloudy',3:'Overcast',45:'Fog',48:'Freezing fog',
      51:'Light drizzle',53:'Drizzle',55:'Heavy drizzle',56:'Freezing drizzle',57:'Freezing drizzle',
      61:'Light rain',63:'Rain',65:'Heavy rain',66:'Freezing rain',67:'Freezing rain',
      71:'Light snow',73:'Snow',75:'Heavy snow',77:'Snow grains',80:'Light showers',81:'Showers',82:'Heavy showers',
      85:'Snow showers',86:'Heavy snow showers',95:'Thunderstorm',96:'Thunderstorm with hail',99:'Thunderstorm with hail'}[code] || '';
    const icon = code <= 1 ? (data.current.isDay ? 'sun' : 'moon') : code <= 48 ? 'cloud' : code >= 95 ? 'storm'
      : (code >= 71 && code <= 77) || code === 85 || code === 86 ? 'snow' : 'rain';
    const svg = sun.cloneNode(true);
    if (symbols[icon]) svg.querySelector('path').setAttribute('d',symbols[icon]);
    const imperial = /-US$/i.test(navigator.languages?.[0] || navigator.language);
    const degrees = c => Number.isFinite(c) ? Math.round(imperial ? c * 1.8 + 32 : c) + '°' : '';
    const now = degrees(data.current.temperature);
    const range = [degrees(data.temperatureMax),degrees(data.temperatureMin)].filter(Boolean).join(' ');
    const rain = data.precipitationProbability == null ? '' : data.precipitationProbability + '% chance of rain';
    const place = [data.place || cpLabel('Local weather'), rain].filter(Boolean).join(' · ');
    const title = [place,condition,now,range + (imperial ? 'F' : 'C')].filter(Boolean).join(' · ');
    for (const row of weatherRows) {
      const heading = element('b',now);
      heading.append(element('span',cpLabel(condition)),element('small',range));
      row.querySelector('output').replaceChildren(heading,element('small',place));
      row.querySelector('svg').replaceWith(svg.cloneNode(true));
      row.title = title;
      row.dataset.ready = '';
    }
    for (const peek of document.querySelectorAll('[data-weather-peek]')) {
      peek.replaceChildren(svg.cloneNode(true),element('small',now));
      peek.title = title;
      const summary = peek.closest('.nav-weather > summary');
      if (summary) { summary.title = title; summary.setAttribute('aria-label',title); }
    }
  }
  let checking = false, checked = 0;
  async function refreshWeather(device = false) {
    if (!sun || checking || (!device && Date.now() - checked < 900000)) return;
    checking = true;
    const buttons = document.querySelectorAll('[data-locate-weather]');
    for (const button of buttons) {
      button.disabled = true;
      if (!button.hasAttribute('data-ready')) button.querySelector('output').textContent = cpLabel('Loading…');
    }
    try {
      let query = {tz:Intl.DateTimeFormat().resolvedOptions().timeZone};
      if (device && navigator.geolocation) {
        const {coords} = await new Promise((resolve, reject) =>
          navigator.geolocation.getCurrentPosition(resolve,reject,{timeout:10000,maximumAge:900000}));
        query = {lat:coords.latitude.toFixed(2),lon:coords.longitude.toFixed(2)};
        window.cpCardOrigin?.(Number(query.lat),Number(query.lon),'device');
      }
      const response = await fetch('/api/weather?' + new URLSearchParams(query), {mode:'same-origin',redirect:'error'});
      if (response.status !== 200) throw Error();
      showWeather(await response.json());
      checked = Date.now();
    } catch {
      for (const button of buttons) if (!button.hasAttribute('data-ready'))
        button.querySelector('output').textContent = cpLabel(!device && navigator.geolocation ? 'Show local weather' : 'Try again');
    } finally {
      for (const button of buttons) button.disabled = false;
      checking = false;
    }
  }
  for (const button of document.querySelectorAll('[data-locate-weather]')) {
    button.addEventListener('click', () => refreshWeather(true));
  }
  if (sun) {
    for (const peek of document.querySelectorAll('[data-weather-peek]:empty')) peek.append(sun.cloneNode(true));
    if (wide.matches || document.querySelector('.notice-overview')) setTimeout(() => refreshWeather(),500);
  }
  const signs = ['aries','taurus','gemini','cancer','leo','virgo','libra','scorpio','sagittarius','capricorn','aquarius','pisces'];
  const dates = ['Mar 21 – Apr 19','Apr 20 – May 20','May 21 – Jun 20','Jun 21 – Jul 22','Jul 23 – Aug 22',
    'Aug 23 – Sep 22','Sep 23 – Oct 22','Oct 23 – Nov 21','Nov 22 – Dec 21','Dec 22 – Jan 19','Jan 20 – Feb 18','Feb 19 – Mar 20'];
  let reading;
  async function loadHoroscope(inbox) {
    const row = inbox.querySelector('.nav-forecast');
    if (!row || inbox.querySelector('.nav-horoscope') || !await member) return;
    try {
      reading ??= fetch('/api/horoscope/me',{mode:'same-origin',redirect:'error',cache:'no-store'})
        .then(response => response.ok ? response.json() : Promise.reject());
      const data = await reading;
      if (!inbox.isConnected || inbox.querySelector('.nav-horoscope')) return;
      const index = signs.indexOf(data.sign);
      const link = element('a');
      link.className = 'nav-horoscope';
      link.href = pagePath(index < 0 ? '/profile' : '/horoscope');
      const mark = element('span',index < 0 ? '✧' : String.fromCodePoint(0x2648 + index));
      mark.setAttribute('aria-hidden','true');
      const body = element('span');
      if (index < 0) body.textContent = cpLabel('Add your birthday for your daily horoscope');
      else {
        const title = element('b',data.sign[0].toUpperCase() + data.sign.slice(1) + ' · ' + cpLabel('Horoscope'));
        title.append(element('small',cpLabel('See more')));
        const aspect = data.personal ? data.transits?.[0] : null;
        const note = [aspect && [aspect.planet,aspect.aspect,aspect.natal].join(' '),['Fire','Earth','Air','Water'][index%4],dates[index]];
        body.append(title,element('small',note.filter(Boolean).join(' · ')));
        if (data.text) body.append(element('p',data.text));
      }
      link.append(mark,body);
      row.after(link);
    } catch { reading = null; }
  }

  // Normal GET submission stays available when suggestions are offline.
  const form = input.form;
  if (map) {
    form.action = pagePath('/map');
    input.value = params.get('q') || '';
  }
  function searchScope() {
    for (const field of form.querySelectorAll('[data-search-scope]')) field.remove();
    for (const [name,value] of scope(map ? ['f', 'from', 'to', 'past', 'future', 'show','created_within','posted'] : ['f', 'sort', 'posted', 'past', 'future', 'created_within', 'predicted'])) {
      const field = document.createElement('input');
      field.type = 'hidden';
      field.dataset.searchScope = '';
      field.name = name;
      field.value = value;
      form.append(field);
    }
  }
  searchScope();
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
  if (map) document.addEventListener('mapfilterschange', () => {
    const previous = params.get('q');
    params = new URLSearchParams(location.search);
    watched = params.get('f') === 'watch';
    refreshScope();
    searchScope();
    if (previous !== params.get('q')) {
      input.value = params.get('q') || '';
      renderTerms();
    }
  });
  input.addEventListener('focus', () => { tokens.hidden = true; });
  input.addEventListener('blur', renderTerms);

  // A modal makes the page behind it inert. Keep one real search field and
  // bring it into the cloud while open, so its terms can be dropped here.
  const cloud = document.querySelector('.panel-cloud');
  if (cloud) {
    const slot = form.closest('[data-search-slot]');
    // Preserve its navbar position outside the dialog content. Native
    // dialogs make an input left behind in the page inert.
    const spacer = document.createElement('div');
    spacer.className = 'cloud-search-space';
    function placeSearch() {
      if (!spacer.isConnected) return;
      const {left,width,top} = spacer.getBoundingClientRect();
      slot.style.left = left+'px';
      slot.style.top = top+'px';
      slot.style.width = width+'px';
    }
    const resize = new ResizeObserver(placeSearch);
    new MutationObserver(() => {
      if (cloud.open) {
        slot.replaceWith(spacer);
        cloud.append(slot);
        placeSearch();
        resize.observe(spacer);
        window.addEventListener('resize',placeSearch);
      } else if (spacer.isConnected) {
        resize.disconnect();
        window.removeEventListener('resize',placeSearch);
        slot.style.left = slot.style.top = slot.style.width = '';
        spacer.replaceWith(slot);
      }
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
  const options = [];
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
    else if (item.dataset.term) {
      input.value = item.dataset.term;
      form.requestSubmit();
    }
  }
  function highlight(index, scroll) {
    if (active >= 0) options[active].setAttribute('aria-selected','false');
    active = index;
    const item = options[index];
    item.setAttribute('aria-selected', 'true');
    input.setAttribute('aria-activedescendant', item.id);
    if (scroll) item.scrollIntoView({block:'nearest'});
  }
  function element(name, text) {
    const node = document.createElement(name);
    if (text != null) node.textContent = text;
    return node;
  }
  const marks = {
    pin:'M19 11a8 8 0 1 1-16 0 8 8 0 0 1 16 0Zm-2 6 4 4',
    category:'M4 7h10m4 0h2M4 17h2m4 0h10M14 5v4M6 15v4',
    company:'M3 21h18M5 21V3h10v18m0-14h4v14M9 7h2M9 11h2M9 15h2',
    holiday:'M12 3.5 14 9l5.5 2-5.5 2-2 5.5-2-5.5-5.5-2L10 9zM19 3v4m-2-2h4',
    tag:'M3 3h9l9 9-9 9-9-9zM7 7h.01'
  };
  function mark(kind,row,name) {
    const icon = element('span');
    icon.className = 'suggestion-icon';
    icon.setAttribute('aria-hidden','true');
    if (kind === 'user' || kind === 'person') {
      icon.textContent = Array.from(name.replace(/^@/,''))[0]?.toUpperCase() || '?';
      icon.classList.add('suggestion-avatar');
    } else {
      const svg = document.createElementNS('http://www.w3.org/2000/svg','svg');
      const path = document.createElementNS(svg.namespaceURI,'path');
      path.setAttribute('d',marks[kind] || marks.tag);
      svg.setAttribute('viewBox','0 0 24 24');
      svg.append(path);
      icon.append(svg);
    }
    let url = row.logoUrl || row.pictureUrl || row.photoUrl;
    if (row.photoUrl && /^[\w.-]+$/.test(url)) url = 'https://img.chronopin.com/thumb/' + url;
    if (/^(https:\/\/|\/(?![\/\\]))/i.test(url || '')) {
      const image = new Image();
      image.alt = '';
      image.referrerPolicy = 'no-referrer';
      image.onload = () => icon.replaceChildren(image);
      image.src = url;
    }
    return icon;
  }
  function dateText(value, day) {
    const date = new Date(value);
    if (!Number.isFinite(+date)) return '';
    return date.toLocaleString(root.lang || undefined, day
      ? {dateStyle:'medium',timeZone:'UTC'} : {dateStyle:'medium',timeStyle:'short'});
  }
  function group(title, kind, rows, before) {
    let heading = false;
    for (const row of rows) {
      const name = row.name || row.userName || row.title;
      if (!name) continue;
      const item = element('li');
      const label = element('span',row.label || name);
      if (kind === 'pin') {
        if (!Number.isSafeInteger(row.id) || row.id <= 0) continue;
        item.dataset.pin = row.id;
        const body = element('span');
        body.append(label,element('small',dateText(row.utcStartDateTime, row.allDay)));
        item.append(mark(kind,row,name),body);
      } else {
        const term = kind === 'holiday' ? name : window.cpFilterTerm(kind, name, row.kind === 'reserved');
        const value = [before,term].filter(Boolean).join(' ');
        if (value.length > input.maxLength) continue;
        item.dataset.term = value;
        const note = row.kind === 'reserved' ? term : kind === 'holiday' ? (row.next ? dateText(row.next,true) : '') : row.count;
        if (row.line) label.append(element('small','  ' + row.line));
        if (row.kind === 'reserved') label.className = 'suggestion-reserved';
        item.append(mark(row.kind === 'reserved' ? 'category' : kind,row,name),label,element('small',note));
      }
      if (!heading) {
        const section = element('li',cpLabel(title));
        section.setAttribute('role','presentation');
        list.append(section);
        heading = true;
      }
      const index = options.length;
      item.id = 'site-option-' + index;
      item.dataset.kind = kind;
      item.setAttribute('role','option');
      item.setAttribute('aria-selected','false');
      item.addEventListener('mouseenter', () => highlight(index,false));
      options.push(item);
      list.append(item);
    }
  }
  function related(rows, query) {
    const strip = element('li',cpLabel('Related searches'));
    strip.className = 'suggestion-related';
    strip.setAttribute('role','presentation');
    const links = element('span');
    for (const row of rows) {
      if (!row.name || !row.count) continue;
      const term = window.cpFilterTerm(row.kind === 'category' ? 'category' : 'tag',row.name,row.kind === 'reserved');
      const value = insertTerm(query,term,query.length);
      if (!value || value.length > input.maxLength || query.toLowerCase().includes(term.replaceAll('"','').toLowerCase())) continue;
      const option = element('span',row.name);
      option.setAttribute('role','option');
      option.setAttribute('aria-selected','false');
      option.dataset.term = value;
      option.dataset.kind = row.kind;
      const index = options.length;
      option.id = 'site-option-' + index;
      option.addEventListener('mouseenter', () => highlight(index,false));
      options.push(option);
      links.append(option);
    }
    if (links.childElementCount) {
      strip.append(links);
      list.append(strip);
    }
  }
  async function suggest(value) {
    const request = controller = new AbortController();
    try {
      // Search the unfinished text while preserving existing field terms.
      let end = 0;
      for (const token of value.matchAll(parts)) {
        const finish = token.index + token[0].length;
        if (finish < value.length || value === params.get('q') || /\s$/.test(input.value)) end = finish;
      }
      const before = value.slice(0,end);
      const q = value.slice(end).trim();
      const url = q.length >= 2 ? '/api/pins/autocomplete?' + new URLSearchParams({q, lang:root.lang}) : null;
      const relatedUrl = before ? '/api/pins/tag-counts?' + new URLSearchParams({q:before,related:1,limit:40}) : null;
      const load = async url => {
        if (!url) return;
        const response = await fetch(url, {mode:'same-origin', signal:request.signal});
        if (response.ok) return response.json();
      };
      const [matches, nearby] = await Promise.allSettled([load(url),load(relatedUrl)]);
      if (request.signal.aborted || input !== document.activeElement) return;
      list.replaceChildren();
      options.length = 0;
      const results = matches.value || {};
      const tags = results.tags || [];
      if (nearby.value) related(nearby.value,before);
      group('Categories','category',tags.filter(row=>row.kind==='category'),before);
      group('Companies','company',results.companies || [],before);
      group('Accounts','user',results.users || [],before);
      group('People','person',results.people || [],before);
      group('Holidays','holiday',results.holidays || [],before);
      group('Tags','tag',tags.filter(row=>row.kind!=='category'),before);
      group('Pins','pin',results.pins || [],before);
      if (options.length) {
        list.hidden = false;
        list.scrollTop = 0;
        input.setAttribute('aria-expanded','true');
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
      choose(options[active]);
    } else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      const count = options.length;
      highlight(event.key === 'ArrowDown' ? (active + 1) % count : (active <= 0 ? count : active) - 1,true);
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
      if (data.delayed && data.priceDate) price.title = date.format(new Date(data.priceDate));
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
