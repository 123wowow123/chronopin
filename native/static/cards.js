;(() => {
  const story = document.querySelector('[data-pin-page] .pin-story');
  const host = story || document.querySelector('#timeline, .results-grid:has(> .pin-card)');
  if (!host) return;

  // A card's contents may be recreated during pagination and windowing.
  // Measure the natural body, never the clipped box or the overlaid link.
  const sizes = new ResizeObserver(entries => {
    for (const {target, borderBoxSize} of entries) {
      const height = borderBoxSize?.[0]?.blockSize ?? target.offsetHeight;
      target.parentElement?.classList.toggle('truncated', height > 601);
    }
  });
  function updateClock(clock) {
    const date = new Date(clock.dataset.pinStart);
    if (clock.dataset.allDay === 'true') {
      const year = date.getUTCFullYear(), month = date.getUTCMonth(), day = date.getUTCDate();
      date.setFullYear(year, month, day);
      date.setHours(0, 0, 0, 0);
    }
    const target = date.getTime(), since = Date.parse(clock.dataset.pinSince);
    if (!Number.isFinite(target)) return;
    const elapsed = clock.querySelector('progress'), label = clock.querySelector('time');
    const relative = new Intl.RelativeTimeFormat(document.documentElement.lang);
    function tick() {
      const now = Date.now(), diff = Math.floor((target - now) / 1000);
      clock.hidden = false;
      clock.classList.toggle('started', diff <= 0);
      if (diff <= 0) {
        elapsed.value = 1;
        const [unit, scale] = [['year',31557600],['month',2629800],['day',86400],['hour',3600],['minute',60],['second',1]]
          .find(([,size]) => -diff >= size) || ['second',1];
        label.textContent = relative.format(Math.ceil(diff / scale), unit);
      } else {
        elapsed.value = since < target ? Math.max(0, (now-since) / (target-since)) : 0;
        const days = Math.floor(diff / 86400);
        const parts = [Math.floor(diff / 3600) % 24,Math.floor(diff / 60) % 60,diff % 60];
        label.textContent = (days ? days + 'd ' : '') + parts.map(n => String(n).padStart(2,'0')).join(':');
      }
      if (!document.hidden) timer = setTimeout(tick, diff < -3600 ? 60000 : 1000);
    }
    let timer;
    document.addEventListener('visibilitychange', () => {
      clearTimeout(timer);
      if (!document.hidden) tick();
    });
    tick();
  }

  // Only use a centre already supplied by the filter, account or location
  // controls. Keep it out of the markup, links, storage and weather requests.
  const visible = new Map();
  const params = new URLSearchParams(location.search);
  const imperial = /-US$/i.test(navigator.languages?.[0] || navigator.language);
  const miles = params.get('within') ? /mi/i.test(params.get('within')) : imperial;
  const distances = [0,1].map(maximumFractionDigits => new Intl.NumberFormat(document.documentElement.lang, {
    style:'unit', unit:miles ? 'mile' : 'kilometer', maximumFractionDigits
  }));
  let origin;
  function distance(link) {
    if (!origin) return;
    const lat = Number(link.dataset.lat), lon = Number(link.dataset.lon);
    const rad = Math.PI / 180;
    const a = Math.sin((lat - origin.lat) * rad / 2) ** 2
      + Math.cos(origin.lat * rad) * Math.cos(lat * rad) * Math.sin((lon - origin.lon) * rad / 2) ** 2;
    const km = 12742 * Math.asin(Math.min(1, Math.sqrt(a)));
    const value = miles ? km / 1.609344 : km;
    const text = distances[value < 10 ? 1 : 0].format(value);
    const english = document.documentElement.lang === 'en';
    link.textContent = english ? text + ' away' : text;
    const from = {city:'time zone city',account:'saved location',device:'device location',filter:'filter centre'};
    link.title = english ? text + ' from ' + from[origin.source] + ' · View on map' : text + ' · ' + cpLabel('Map');
    link.hidden = false;
  }
  if (!story) {
    window.cpCardOrigin = (lat, lon, source) => {
      const priority = ['city','account','device','filter'].indexOf(source);
      if (!Number.isFinite(lat) || !Number.isFinite(lon) || Math.abs(lat) > 90 || Math.abs(lon) > 180
          || priority < 0 || priority < origin?.priority) return;
      origin = {lat,lon,source,priority};
      for (const {link} of visible.values()) distance(link);
    };
    const near = params.get('near')?.split(',');
    if (near?.length === 2 && near.every(n => n.trim())) window.cpCardOrigin(Number(near[0]), Number(near[1]), 'filter');
  }

  const weatherIcons = {
    sun:'M16 12a4 4 0 1 1-8 0 4 4 0 0 1 8 0M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4',
    cloud:'M7 18h10a4 4 0 0 0 .6-8 6 6 0 0 0-11.4 1.6A3.2 3.2 0 0 0 7 18z',
    rain:'M7 14h10a4 4 0 0 0 .6-8 6 6 0 0 0-11.4 1.6A3.2 3.2 0 0 0 7 14zM8 17l-1 3M12 17l-1 3M16 17l-1 3',
    snow:'M12 3v18M4.2 7.5l15.6 9M4.2 16.5l15.6-9',
    storm:'M13 2 4 14h7l-1 8 9-12h-7z',
    thermometer:'M14 14.8V5a2 2 0 1 0-4 0v9.8a4 4 0 1 0 4 0zM12 9v7'
  };
  function showWeather(badge, data) {
    if (!Number.isFinite(data?.temperatureMax) || !['forecast','observed','typical'].includes(data.kind)) {
      badge.hidden = true;
      return;
    }
    const code = data.weatherCode;
    const kind = data.kind;
    const icon = kind === 'typical' || !Number.isInteger(code) ? 'thermometer'
      : code <= 1 ? 'sun' : code <= 48 ? 'cloud' : code >= 95 ? 'storm'
      : (code >= 71 && code <= 77) || code === 85 || code === 86 ? 'snow' : 'rain';
    const svg = document.createElementNS('http://www.w3.org/2000/svg','svg');
    const path = document.createElementNS(svg.namespaceURI,'path');
    path.setAttribute('d', weatherIcons[icon]);
    svg.setAttribute('viewBox','0 0 24 24');
    svg.setAttribute('aria-hidden','true');
    svg.append(path);
    const degrees = n => Math.round(imperial ? n * 1.8 + 32 : n) + '°';
    const high = degrees(data.temperatureMax);
    const low = Number.isFinite(data.temperatureMin) ? ' / ' + degrees(data.temperatureMin) : '';
    const english = document.documentElement.lang === 'en';
    const label = english ? {forecast:'Forecast',observed:'Recorded',typical:'Typical weather'}[kind]
      : cpLabel(kind === 'forecast' ? 'Forecasts' : 'Weather');
    const condition = english && {sun:'Clear',cloud:code >= 45 ? 'Fog' : 'Cloudy',rain:'Rain',snow:'Snow',storm:'Thunderstorm'}[icon];
    const years = kind === 'typical' && data.fromYear && data.toYear && data.fromYear + '–' + data.toYear;
    const place = badge.closest('.card-body')?.querySelector('.card-address')?.textContent;
    badge.title = [place,label,years,condition,high + low + (imperial ? 'F' : 'C')].filter(Boolean).join(' · ');
    badge.setAttribute('role','img');
    badge.setAttribute('aria-label',badge.title);
    badge.removeAttribute('aria-hidden');
    badge.dataset.kind = kind;
    badge.replaceChildren(svg,high);
    badge.hidden = false;
  }

  // Slow lookups retain only the pin ID. The queue is the current viewport,
  // so scrolling and detached timeline slots never accumulate pending work.
  const forecasts = new Map(), pending = new Set();
  let wake;
  async function weather(id) {
    pending.add(id);
    const controller = new AbortController();
    const timeout = setTimeout(() => controller.abort(), 12000);
    let data = null;
    try {
      const response = await fetch('/api/pins/' + id + '/weather', {
        mode:'same-origin', credentials:'omit', referrerPolicy:'no-referrer', signal:controller.signal
      });
      if (response.status === 200) data = await response.json();
    } catch {} // Weather is optional.
    clearTimeout(timeout);
    pending.delete(id);
    if (navigator.onLine !== false) {
      forecasts.set(id, {data, until:Date.now() + (data ? 900000 : 60000)});
      if (forecasts.size > 128) forecasts.delete(forecasts.keys().next().value);
    }
    refreshWeather();
  }
  function refreshWeather() {
    clearTimeout(wake);
    if (document.hidden || navigator.onLine === false) return;
    const now = Date.now();
    for (const [card,entry] of visible) {
      if (!entry.badge || !card.isConnected) continue;
      const id = entry.link.dataset.placePin;
      const cached = forecasts.get(id);
      if (cached?.until > now) {
        showWeather(entry.badge,cached.data);
        entry.badge = null;
      } else if (!pending.has(id) && pending.size < 2) {
        if (entry.ready > now) {
          wake = setTimeout(refreshWeather,entry.ready - now);
          break;
        }
        weather(id);
      }
    }
  }
  const locations = !story && 'IntersectionObserver' in window ? new IntersectionObserver(entries => {
    for (const {target:card,isIntersecting} of entries) {
      if (!isIntersecting || !card.isConnected) {
        visible.delete(card);
        continue;
      }
      const link = card.querySelector('[data-place-pin]');
      if (!link) continue;
      distance(link);
      visible.set(card,{link,badge:card.querySelector('.card-weather'),ready:Date.now() + 300});
    }
    refreshWeather();
  }) : null;
  if (locations) {
    document.addEventListener('visibilitychange',refreshWeather);
    window.addEventListener('online',refreshWeather);
  }

  const currencies = new Map();
  let pack;
  function mount(card) {
    pack?.observe(card);
    card.querySelector('[data-media-carousel]')?.addEventListener('wheel',wheelGallery,{passive:false});
    const body = card.querySelector('.card-body');
    if (body) sizes.observe(body);
    if (card.querySelector('[data-place-pin]')) locations?.observe(card);
    for (const el of card.querySelectorAll('[data-money]')) {
      const currency = el.dataset.currency.toUpperCase();
      if (!/^[A-Z]{3}$/.test(currency)) continue;
      const amount = Number(el.dataset.money);
      const compact = Math.abs(amount) >= 1e6;
      const key = currency + compact;
      if (!currencies.has(key)) {
        currencies.set(key, new Intl.NumberFormat(document.documentElement.lang, {
          style:'currency', currency, minimumFractionDigits:0, maximumFractionDigits:2,
          notation:compact ? 'compact' : 'standard'
        }));
      }
      el.textContent = currencies.get(key).format(amount);
    }
    for (const el of card.querySelectorAll('[data-count], [data-views]')) {
      if (story && el.hasAttribute('data-views')) continue;
      const count = Number(el.dataset.count || el.textContent);
      if (!Number.isInteger(count)) continue;
      if (el.hasAttribute('data-count')) el.dataset.count = String(count);
      el.textContent = compactViews.format(count);
    }
    for (const img of card.querySelectorAll('img')) {
      if (img.complete && !img.naturalWidth && !img.closest('[hidden]')) missing(img);
    }
  }
  function cardsWithin(node, visit) {
    if (node.nodeType !== Node.ELEMENT_NODE) return;
    if (node.classList.contains('pin-card')) visit(node);
    else node.querySelectorAll('.pin-card').forEach(visit);
  }
  if (story) {
    // Map tools are a deferred script following this bundle. Open the map
    // once their listener is in place, retaining the native disclosure.
    document.addEventListener('DOMContentLoaded', () => {
      const panel = document.querySelector('[data-pin-side] .pin-map');
      if (panel && window.cpMaps) panel.open = true;
    }, {once:true});
    const clock = story.querySelector('[data-pin-start]');
    if (clock) updateClock(clock);
  } else if (host.id !== 'timeline') {
    // Lift each search result under the preceding card in its column without
    // changing the ranking or keyboard order, then release the unused space.
    pack = new ResizeObserver(() => {
      const cards = [...host.querySelectorAll(':scope > .pin-card')];
      if (!cards.length) { host.style.marginBottom = ''; return; }
      const css = getComputedStyle(host);
      const columns = css.gridTemplateColumns.split(' ').length;
      const gap = parseFloat(css.rowGap);
      for (const card of cards) card.style.top = '';
      const boxes = cards.map(card => [card.offsetTop,card.offsetHeight]);
      const height = host.offsetHeight, bottoms = [];
      boxes.forEach(([top,h],i) => {
        const col = i % columns;
        const y = col in bottoms ? bottoms[col] + gap : top;
        cards[i].style.top = (y - top) + 'px';
        bottoms[col] = y + h;
      });
      host.style.marginBottom = Math.min(0, Math.max(...bottoms) - height) + 'px';
    });
    pack.observe(host);
  }
  if (!story) {
    new MutationObserver(changes => {
      for (const change of changes) {
        for (const node of change.removedNodes) cardsWithin(node, card => {
          if (playing && card.contains(playing.frame)) stopVideo();
          const body = card.querySelector('.card-body');
          if (body) sizes.unobserve(body);
          locations?.unobserve(card);
          pack?.unobserve(card);
          visible.delete(card);
        });
        for (const node of change.addedNodes) cardsWithin(node, mount);
      }
    }).observe(host, {childList:true, subtree:host.id === 'timeline'});
  }

  // Rebuild only known player URLs. The poster link stays usable when the
  // browser cannot embed a player, or the visitor opens it in a new tab.
  function playerSource(poster) {
    const {video,videoId:id,startSeconds} = poster.dataset;
    if (!id || !/^[a-zA-Z0-9_-]{1,128}$/.test(id)) return;
    if (video === 'YouTube' && id.length === 11) {
      const start = Number(startSeconds);
      return 'https://www.youtube-nocookie.com/embed/' + id + '?autoplay=1&playsinline=1'
        + (Number.isInteger(start) && start > 0 && start <= 86400 ? '&start=' + start : '');
    }
    if (video === 'Vimeo' && /^[0-9]{5,}$/.test(id))
      return 'https://player.vimeo.com/video/' + id + '?autoplay=1&dnt=1';
    if (video === 'Dailymotion' && /^[a-zA-Z0-9]+$/.test(id))
      return 'https://www.dailymotion.com/embed/video/' + id + '?autoplay=1';
    if (video === 'Twitch' && location.hostname)
      return 'https://clips.twitch.tv/embed?clip=' + id + '&autoplay=true&parent=' + encodeURIComponent(location.hostname);
  }

  let playing;
  function stopVideo(restoreFocus = false) {
    if (!playing) return;
    const {frame,poster,observer} = playing;
    playing = null;
    observer?.disconnect();
    // Removing the browsing context also stops playback in providers with
    // no JS API. An empty default slot reveals the original poster and dots.
    frame.shadowRoot.replaceChildren(document.createElement('slot'));
    if (restoreFocus && poster.isConnected) poster.focus({preventScroll:true});
  }
  function playVideo(poster) {
    const src = playerSource(poster);
    const frame = poster.closest('.card-media');
    if (!src || !frame?.attachShadow || poster.hidden) return false;
    stopVideo();
    // The timeline virtualizer saves slot.innerHTML. Shadow contents are
    // excluded, so restoring a card never reloads a third-party frame.
    const root = frame.shadowRoot || frame.attachShadow({mode:'open'});
    function element(tag,part,text) {
      const node = document.createElement(tag);
      node.setAttribute('part',part);
      if (text) node.textContent = text;
      return node;
    }
    const toolbar = element('div','video-tools');
    const link = element('a','video-link',poster.dataset.video + ' ↗');
    link.href = poster.href;
    link.rel = 'noopener noreferrer';
    link.target = '_blank';
    link.title = poster.title;
    toolbar.append(link);
    function control(symbol,label,action) {
      const button = element('button','video-button',symbol);
      button.type = 'button';
      button.title = label;
      button.setAttribute('aria-label',label);
      button.addEventListener('click',action);
      toolbar.append(button);
      return button;
    }
    if (frame.hasAttribute('data-media-carousel')) {
      control('‹','Previous',() => step(frame,-1));
      control('›','Next',() => step(frame,1));
    }
    const close = control('×',cpLabel('Close'),() => stopVideo(true));
    const observer = 'IntersectionObserver' in window ? new IntersectionObserver(entries => {
      if (playing?.observer === observer && !entries.at(-1).isIntersecting) stopVideo();
    }) : null;
    playing = {frame,poster,observer};
    root.replaceChildren(toolbar);
    // A blocked cross-origin frame may fire "load" instead of "error".
    // Keep the provider link and close control visible in either case.
    const failed = () => {
      if (playing?.observer !== observer || playing?.poster !== poster) return;
      const retry = element('button','video-failed',cpLabel('Try again'));
      retry.type = 'button';
      retry.addEventListener('click',() => playVideo(poster));
      root.replaceChildren(toolbar,retry);
    };
    if (navigator.onLine === false) failed();
    else {
      const player = element('iframe','video-frame');
      player.title = poster.getAttribute('aria-label');
      player.referrerPolicy = 'strict-origin';
      player.setAttribute('sandbox','allow-scripts allow-same-origin allow-presentation');
      player.allow = 'autoplay; encrypted-media; fullscreen; picture-in-picture';
      player.allowFullscreen = true;
      player.addEventListener('error', failed, {once:true});
      player.src = src;
      root.append(player);
    }
    close.focus({preventScroll:true});
    observer?.observe(frame);
    return true;
  }
  document.addEventListener('visibilitychange', () => { if (document.hidden) stopVideo(); });
  window.addEventListener('pagehide', () => stopVideo());

  function show(frame, to) {
    const photos = frame.querySelectorAll('.card-photo');
    if (!photos.length) return;
    const index = (to + photos.length) % photos.length;
    const active = document.activeElement;
    const focused = active === frame || active?.closest('.card-photo')?.parentElement === frame;
    if (playing?.frame === frame && photos[index] !== playing.poster) stopVideo();
    photos.forEach((slide, i) => slide.hidden = i !== index);
    if (focused && playing?.frame !== frame) photos[index].focus({preventScroll:true});
    frame.querySelectorAll('[data-slide]').forEach((dot, i) => {
      dot.dataset.slide = String(i);
      dot.setAttribute('aria-pressed', String(i === index));
    });
  }
  function step(frame, direction) {
    const active = frame.querySelector('[data-slide][aria-pressed=true]');
    if (active) show(frame, Number(active.dataset.slide) + direction);
  }
  function missing(img) {
    if (img.closest('.card-company')) { img.remove(); return; }
    const frame = img.closest('.card-media');
    if (!frame || !img.closest('.card-photo')) return;
    if (img.hasAttribute('srcset')) {
      img.removeAttribute('srcset'); // the source thumb may predate its WebP renditions
      return;
    }
    const slide = img.closest('.card-photo');
    if (slide.hasAttribute('data-video')) {
      img.remove(); // a broken poster must not remove the playable link
      return;
    }
    const photos = [...frame.querySelectorAll('.card-photo')];
    const active = photos.find(photo => !photo.hidden);
    const i = photos.indexOf(slide);
    slide.remove();
    frame.querySelector('[data-slide="'+i+'"]')?.remove();
    const rest = [...frame.querySelectorAll('.card-photo')];
    if (rest.length < 2) {
      frame.querySelector('.card-dots')?.remove();
      frame.removeAttribute('data-media-carousel');
    }
    if (!rest.length) {
      frame.className = 'card-place';
      frame.removeAttribute('dir');
    } else {
      show(frame, active === slide ? i : rest.indexOf(active));
    }
  }
  host.addEventListener('error', event => {
    if (event.target instanceof HTMLImageElement) missing(event.target);
  }, true);
  if (story) mount(story);
  else cardsWithin(host, mount);

  document.addEventListener('click', event => {
    for (const menu of host.querySelectorAll('.card-menu[open]')) {
      if (!menu.contains(event.target)) menu.open = false;
    }
    const poster = event.target.closest('.card-photo[data-video]');
    if (poster && host.contains(poster) && !event.defaultPrevented && !event.button &&
        !event.metaKey && !event.ctrlKey && !event.shiftKey && !event.altKey && playVideo(poster)) {
      event.preventDefault();
      return;
    }
    const button = event.target.closest('.card-dots button');
    if (!button) return;
    const frame = button.closest('.card-media');
    if (button.dataset.step) step(frame, Number(button.dataset.step));
    else show(frame, Number(button.dataset.slide));
  });
  host.addEventListener('keydown', event => {
    if (event.key === 'Escape') {
      if (playing?.frame === event.target) { stopVideo(true); return; }
      const menu = event.target.closest('.card-menu[open]');
      if (menu) {
        menu.open = false;
        menu.querySelector('summary').focus();
      }
    }
    const frame = event.target.closest('[data-media-carousel]');
    if (!frame || !['ArrowLeft','ArrowRight'].includes(event.key)) return;
    event.preventDefault();
    step(frame, event.key === 'ArrowRight' ? 1 : -1);
  });

  // Keep vertical page scrolling native. Advance just once per horizontal
  // trackpad gesture, even while momentum continues to deliver wheel events.
  const gestures = new WeakMap();
  function wheelGallery(event) {
    if (!event.currentTarget.hasAttribute('data-media-carousel') || event.ctrlKey || Math.abs(event.deltaX) <= Math.abs(event.deltaY)) return;
    event.preventDefault();
    const frame = event.currentTarget;
    const gesture = gestures.get(frame) || {};
    if (!gesture.time || event.timeStamp - gesture.time > 200) {
      gesture.dx = 0;
      gesture.locked = false;
    }
    gesture.time = event.timeStamp;
    gestures.set(frame,gesture);
    if (gesture.locked) return;
    gesture.dx += event.deltaX;
    if (Math.abs(gesture.dx) >= 50) {
      gesture.locked = true;
      step(frame,Math.sign(gesture.dx));
    }
  }

  // Pan-y and pinch-zoom stay native. Suppress only the click following a swipe.
  let drag, swiped;
  host.addEventListener('pointerdown', event => {
    swiped = null;
    const photo = event.target.closest('[data-media-carousel] .card-photo')
      || (playing?.frame === event.target && event.target.hasAttribute('data-media-carousel')
        && event.composedPath()[0].getAttribute('part') === 'video-tools' && event.target);
    if (!photo || !event.isPrimary || event.button !== 0) return;
    drag = {photo, id:event.pointerId, x:event.clientX, y:event.clientY};
    photo.setPointerCapture(event.pointerId);
  });
  host.addEventListener('pointercancel', () => { drag = null; });
  host.addEventListener('pointerup', event => {
    if (!drag || drag.id !== event.pointerId) return;
    const {photo,x,y} = drag;
    drag = null;
    const dx = event.clientX - x;
    if (Math.abs(dx) < 35 || Math.abs(dx) <= Math.abs(event.clientY-y)) return;
    swiped = photo;
    step(photo.closest('.card-media'), dx < 0 ? 1 : -1);
  });
  host.addEventListener('click', event => {
    if (event.detail && swiped?.contains(event.target)) event.preventDefault();
    swiped = null;
  }, true);
})();
