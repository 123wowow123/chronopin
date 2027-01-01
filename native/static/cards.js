;(() => {
  const story = document.querySelector('[data-pin-page] .pin-story');
  const grid = document.querySelector('[data-related] .results-grid');
  const host = story || document.querySelector('#timeline, .results-grid:has(> .pin-card)');
  const list = grid || (!story && host);
  const surface = grid ? document.getElementById('content') : host;
  if (!host) return;

  // A card's contents may be recreated during pagination and windowing.
  // Measure the natural body, never the clipped box or the overlaid link.
  const sizes = new ResizeObserver(entries => {
    for (const {target, borderBoxSize} of entries) {
      const height = borderBoxSize?.[0]?.blockSize ?? target.offsetHeight;
      target.parentElement?.classList.toggle('truncated', height > 601);
    }
  });
  function projectTrack(clock, elapsed, target, end, lang) {
    const dates = new Intl.DateTimeFormat(lang, {year:'numeric', month:'2-digit', day:'2-digit'});
    const finish = document.createElement('time');
    finish.dateTime = clock.dataset.pinEnd;
    finish.textContent = clock.dataset.finish + ' ' + dates.format(end);
    const track = document.createElement('span');
    track.className = 'clock-track';
    elapsed.after(track, finish);
    const marks = JSON.parse(clock.dataset.marks).map(([day, name, date]) =>
      ({at:Date.parse(day), name, date})).sort((a,b) => a.at - b.at);
    // Structural work like "roof complete" is still construction.
    function phase(name) {
      if (/clearing|foundation|structur|roof|top(s|ped)? out|groundbreaking|breaks? ground|under construction/i.test(name)) return 1;
      if (/commercial|operational|full(y)? (campus|operation|capacity)|in service|completion|complete\b|delivered/i.test(name)) return 3;
      if (/commission|first power|energi[sz]|online|goes? live|\blive\b|first (compute|cluster|unit|production)|trial|test/i.test(name)) return 2;
      if (/announce|approv|acquire|permit|joint venture|tax abatement|agreement/i.test(name)) return 0;
    }
    const first = n => marks.find(m => phase(m.name) === n)?.at;
    const segments = [{from:target, tone:1}];
    const announced = first(0);
    if (announced < target) segments.unshift({from:announced, tone:0});
    for (const tone of [2, 3]) {
      const from = first(tone);
      if (from > segments.at(-1).from && from < end) segments.push({from, tone});
    }
    function point(kind, tip) {
      const button = document.createElement('button');
      button.type = 'button';
      button.className = kind;
      button.setAttribute('aria-label', tip);
      button.setAttribute('aria-expanded', 'false');
      const close = () => button.setAttribute('aria-expanded', 'false');
      button.addEventListener('click', () => {
        const open = button.getAttribute('aria-expanded') !== 'true';
        button.focus({preventScroll:true});
        button.setAttribute('aria-expanded', String(open));
      });
      button.addEventListener('blur', close);
      button.addEventListener('keydown', e => { if (e.key === 'Escape') close(); });
      track.append(button);
      return button;
    }
    segments.forEach((segment, i) => {
      const {from, tone} = segment;
      const to = segments[i+1]?.from ?? end;
      const button = point('clock-segment', dates.format(from) + ' – ' + dates.format(to));
      button.dataset.segment = tone;
      button.style.flexGrow = (to - from) / 1000;
      Object.assign(segment, {button, to});
    });
    const origin = segments[0].from;
    for (const mark of marks) {
      const at = 100 * (mark.at - origin) / (end - origin);
      if (at <= 1 || at >= 99) continue;
      mark.button = point('clock-mark', mark.name + ': ' + mark.date);
      mark.button.style.insetInlineStart = at + '%';
    }
    const fraction = (now, from, to) => Math.max(0, Math.min(1, (now - from) / (to - from)));
    return now => {
      elapsed.value = fraction(now, target, end);
      for (const {from, to, button} of segments) {
        button.style.setProperty('--filled', 100 * fraction(now, from, to) + '%');
      }
      const latest = marks.findLast(m => m.at <= now)?.at;
      for (const {at, button} of marks) {
        button?.classList.toggle('reached', at <= now);
        button?.classList.toggle('latest', at === latest);
      }
    };
  }

  function updateClock(clock) {
    function localStart(value) {
      const date = new Date(value);
      if (clock.dataset.allDay === 'true') {
        date.setFullYear(date.getUTCFullYear(), date.getUTCMonth(), date.getUTCDate());
        date.setHours(0, 0, 0, 0);
      }
      return date;
    }
    const date = localStart(clock.dataset.pinStart);
    const target = date.getTime(), since = Date.parse(clock.dataset.pinSince);
    const end = localStart(clock.dataset.pinEnd).getTime();
    if (!Number.isFinite(target)) return;
    const elapsed = clock.querySelector('progress'), label = clock.querySelector('time');
    const lang = document.documentElement.lang || 'en';
    const relative = new Intl.RelativeTimeFormat(lang);
    // Count calendar anniversaries before counting days, including leap years.
    function splitSpan(from, to) {
      const anniversary = new Date(from);
      const startYear = anniversary.getFullYear();
      let years = new Date(to).getFullYear() - startYear;
      if (anniversary.setFullYear(startYear + years) > to) {
        anniversary.setTime(from);
        anniversary.setFullYear(startYear + --years);
      }
      const rest = Math.floor((to - anniversary.getTime()) / 1000);
      const days = Math.floor(rest / 86400);
      return {rest, span:(years ? years + 'y ' : '') + (years || days ? days + 'd' : '')};
    }
    label.dateTime = clock.dataset.pinStart;
    const project = end > target ? projectTrack(clock, elapsed, target, end, lang) : null;
    if (!project && Number.isFinite(since) && since < target) {
      elapsed.title = new Date(since).toLocaleDateString(lang) + ' – ' + date.toLocaleDateString(lang);
    }
    function tick() {
      const now = Date.now(), diff = Math.ceil((target - now) / 1000);
      clock.hidden = false;
      clock.classList.toggle('started', diff <= 0);
      if (diff <= 0) {
        if (!project) elapsed.value = 1;
        const [unit, scale] = [['year',31557600],['month',2629800],['day',86400],['hour',3600],['minute',60],['second',1]]
          .find(([,size]) => -diff >= size) || ['second',1];
        const ago = relative.format(Math.ceil(diff / scale), unit);
        const {span} = splitSpan(target, now);
        label.textContent = lang === 'en' ? (clock.dataset.stage || 'Started') + ' ' + (span ? span + ' ago' : ago) : ago;
      } else {
        if (!project) elapsed.value = since < target ? Math.max(0, (now-since) / (target-since)) : 0;
        const {rest, span} = splitSpan(now, target);
        const parts = [Math.floor(rest / 3600) % 24, Math.floor(rest / 60) % 60, rest % 60];
        label.textContent = (span ? span + ' ' : '') + parts.map(n => String(n).padStart(2,'0')).join(':');
      }
      project?.(now);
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
    if (link.classList.contains('pin-distance') && english) {
      link.textContent = text + ' from ' + (origin.name || from[origin.source]);
    }
    link.hidden = false;
  }
  const pinLocation = story && document.querySelector('[data-pin-side] .pin-distance');
  if (!story || pinLocation) {
    window.cpCardOrigin = (lat, lon, source, name) => {
      const priority = ['city','account','device','filter'].indexOf(source);
      if (!Number.isFinite(lat) || !Number.isFinite(lon) || Math.abs(lat) > 90 || Math.abs(lon) > 180
          || priority < 0 || priority < origin?.priority) return;
      origin = {lat,lon,source,priority,name};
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
    if (badge.classList.contains('pin-weather')) {
      const heading = document.createElement('strong');
      heading.textContent = label;
      const description = document.createElement('div');
      description.append(heading);
      if (condition || years) description.append(condition || years);
      const readings = document.createElement('div');
      const temperatures = document.createElement('span');
      temperatures.title = high + low + (imperial ? 'F' : 'C');
      const maximum = document.createElement('b');
      maximum.textContent = high;
      temperatures.append(maximum);
      if (low) temperatures.append(' ' + degrees(data.temperatureMin));
      readings.append(temperatures);
      badge.dataset.kind = kind;
      badge.replaceChildren(svg,description,readings);
      const precip = Number.isFinite(data.precipitationProbability)
        ? data.precipitationProbability + '%' : data.precipitationSum > 0
        ? imperial ? (data.precipitationSum/25.4).toFixed(2)+' in' : data.precipitationSum.toFixed(1)+' mm' : '';
      function measurement(value) {
        const item = document.createElement('span');
        item.textContent = value;
        readings.append(item);
        return item;
      }
      if (precip) {
        const item = measurement(precip);
        const umbrella = svg.cloneNode(true);
        umbrella.querySelector('path').setAttribute('d','M2 12a10 10 0 1 1 20 0ZM12 12v7a2 2 0 0 0 4 0M12 2V1');
        item.prepend(umbrella);
        if (english) item.title = 'Precipitation ' + precip;
      }
      if (Number.isFinite(data.windSpeedMax)) {
        measurement((english ? 'Wind ' : '') + Math.round(imperial ? data.windSpeedMax/1.609344 : data.windSpeedMax) + (imperial ? ' mph' : ' km/h'));
      }
      badge.hidden = false;
      return;
    }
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
  if (locations || pinLocation) {
    document.addEventListener('visibilitychange',refreshWeather);
    window.addEventListener('online',refreshWeather);
  }

  const currencies = new Map();
  let pack;
  function mount(card) {
    if (card !== story) pack?.observe(card);
    for (const b of card.querySelectorAll('button[data-toggle]')) pinToggles.sync(b);
    for (const frame of card.querySelectorAll('.card-media:has(.card-photo[data-video])')) videoObserver?.observe(frame);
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
      if (card === story && el.hasAttribute('data-views')) continue;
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
    // A detail page has one weather request and one distance. Reuse the
    // card cache and never request a device location automatically.
    const panel = document.querySelector('[data-pin-side] .pin-map');
    const link = panel?.querySelector('[data-place-pin]');
    if (link) {
      visible.set(panel,{link,badge:panel.querySelector('.pin-weather'),ready:0});
      distance(link);
      refreshWeather();
      const tz = Intl.DateTimeFormat().resolvedOptions().timeZone;
      if (!origin && tz && tz !== 'UTC') {
        fetch('/api/place?tz='+encodeURIComponent(tz),{referrerPolicy:'no-referrer'})
          .then(response=>response.status===200 ? response.json() : null)
          .then(place=>{if(place)window.cpCardOrigin(place.latitude,place.longitude,'city',place.name);})
          .catch(()=>{});
      }
    }
    const clock = story.querySelector('[data-pin-start]');
    if (clock) updateClock(clock);
  }
  if (list && list.id !== 'timeline') {
    // Lift each search result under the preceding card in its column without
    // changing the ranking or keyboard order, then release the unused space.
    pack = new ResizeObserver(() => {
      const cards = [...list.querySelectorAll(':scope > .pin-card')];
      if (!cards.length) { list.style.marginBottom = ''; return; }
      const css = getComputedStyle(list);
      const columns = css.gridTemplateColumns.split(' ').length;
      const gap = parseFloat(css.rowGap);
      for (const card of cards) card.style.top = '';
      const boxes = cards.map(card => [card.offsetTop,card.offsetHeight]);
      const height = list.offsetHeight, bottoms = [];
      boxes.forEach(([top,h],i) => {
        const col = i % columns;
        const y = col in bottoms ? bottoms[col] + gap : top;
        cards[i].style.top = (y - top) + 'px';
        bottoms[col] = y + h;
      });
      list.style.marginBottom = Math.min(0, Math.max(...bottoms) - height) + 'px';
    });
    pack.observe(list);
  }
  if (list) {
    new MutationObserver(changes => {
      for (const change of changes) {
        for (const node of change.removedNodes) cardsWithin(node, card => {
          for (const frame of card.querySelectorAll('.card-media')) {
            videoObserver?.unobserve(frame);
            visibleVideo.delete(frame);
            stopVideo(frame);
          }
          const body = card.querySelector('.card-body');
          if (body) sizes.unobserve(body);
          locations?.unobserve(card);
          pack?.unobserve(card);
          visible.delete(card);
        });
        for (const node of change.addedNodes) cardsWithin(node, mount);
      }
    }).observe(list, {childList:true, subtree:list.id === 'timeline'});
  }

  // Rebuild only known player URLs. The poster link stays usable when the
  // browser cannot embed a player, or the visitor opens it in a new tab.
  function playerSource(poster) {
    const {video,videoId:id} = poster.dataset;
    if (!id || !/^[a-zA-Z0-9_-]{1,128}$/.test(id)) return;
    // YouTube pins keep the poster and use the external watch link.
    if (video === 'Vimeo' && /^[0-9]{5,}$/.test(id))
      return 'https://player.vimeo.com/video/' + id + '?autoplay=1&dnt=1';
    if (video === 'Dailymotion' && /^[a-zA-Z0-9]+$/.test(id))
      return 'https://www.dailymotion.com/embed/video/' + id + '?autoplay=1';
    if (video === 'Twitch' && location.hostname)
      return 'https://clips.twitch.tv/embed?clip=' + id + '&autoplay=true&parent=' + encodeURIComponent(location.hostname);
  }

  // Only the main story can consume an explicit playback link. Returning
  // from another tab or scrolling back to it must not start playback again.
  const storyFrame = story?.querySelector('.card-media');
  let playRequested = params.get('play') === '1' || params.get('autoplay') === '1';
  const mobileVideo = matchMedia('(width < 40rem)');
  const players = new Map(), visibleVideo = new Set(), dismissed = new WeakSet();
  function syncVideo(frame) {
    const key = mobileVideo.matches ? 'videoMobile' : 'videoDesktop';
    const enabled = frame === storyFrame || (Object.hasOwn(document.body.dataset,key) && document.body.dataset[key] !== 'false');
    if (!enabled || document.hidden) {
      if (players.get(frame)?.preview || document.hidden) stopVideo(frame);
      return;
    }
    const poster = frame.querySelector('.card-photo[data-video]:not([hidden])');
    if (poster && !dismissed.has(poster) && !players.has(frame)) playVideo(poster,true);
  }
  const videoObserver = 'IntersectionObserver' in window ? new IntersectionObserver(entries => {
    for (const {target:frame,isIntersecting} of entries) {
      if (isIntersecting && frame.isConnected) {
        visibleVideo.add(frame);
        syncVideo(frame);
      } else {
        visibleVideo.delete(frame);
        stopVideo(frame);
      }
    }
  }) : null;
  mobileVideo.addEventListener('change',() => visibleVideo.forEach(syncVideo));
  function stopVideo(frame, restoreFocus = false) {
    const active = players.get(frame);
    if (!active) return;
    const {poster} = active;
    players.delete(frame);
    if (restoreFocus) dismissed.add(poster);
    // Removing the browsing context also stops playback in providers with
    // no JS API. An empty default slot reveals the original poster and dots.
    frame.querySelector('.card-dots[slot]')?.removeAttribute('slot');
    frame.shadowRoot.replaceChildren(document.createElement('slot'));
    if (restoreFocus && poster.isConnected) poster.focus({preventScroll:true});
  }
  function playVideo(poster,autoMount = false) {
    const src = playerSource(poster);
    const frame = poster.closest('.card-media');
    if (!src || !frame?.attachShadow || poster.hidden) return false;
    const preview = autoMount && !(frame === storyFrame && playRequested);
    if (frame === storyFrame) playRequested = false;
    if (!preview) {
      for (const [other,player] of players) if (!player.preview) stopVideo(other);
    }
    stopVideo(frame);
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
    // Keep the story's actual gallery controls available while the iframe is
    // mounted, so changing slides updates one selection and stops the player.
    const dots = frame === storyFrame && frame.querySelector('.card-dots');
    const slot = document.createElement('slot');
    if (dots) {
      dots.slot = slot.name = 'gallery';
    } else if (frame.hasAttribute('data-media-carousel')) {
      control('‹','Previous',() => step(frame,-1));
      control('›','Next',() => step(frame,1));
    }
    const close = control('×',cpLabel('Close'),() => stopVideo(frame,true));
    const active = {poster,preview};
    players.set(frame,active);
    root.replaceChildren(toolbar);
    if (dots) root.append(slot);
    // A blocked cross-origin frame may fire "load" instead of "error".
    // Keep the provider link and close control visible in either case.
    const failed = () => {
      if (players.get(frame) !== active) return;
      const retry = element('button','video-failed',cpLabel('Try again'));
      retry.type = 'button';
      retry.addEventListener('click',() => playVideo(poster));
      root.replaceChildren(toolbar,retry);
      if (dots) root.append(slot);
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
      player.src = preview ? src.replace('autoplay=1','autoplay=0').replace('autoplay=true','autoplay=false') : src;
      root.append(player);
    }
    if (!autoMount) close.focus({preventScroll:true});
    return true;
  }
  document.addEventListener('visibilitychange', () => {
    if (document.hidden) players.forEach((_,frame) => stopVideo(frame));
    else visibleVideo.forEach(syncVideo);
  });
  window.addEventListener('pagehide', () => players.forEach((_,frame) => stopVideo(frame)));
  window.addEventListener('pageshow', () => visibleVideo.forEach(syncVideo));

  function show(frame, to) {
    const photos = frame.querySelectorAll('.card-photo');
    if (!photos.length) return;
    const index = (to + photos.length) % photos.length;
    const active = document.activeElement;
    const focused = active === frame || active?.closest('.card-photo')?.parentElement === frame;
    if (players.has(frame) && photos[index] !== players.get(frame).poster) stopVideo(frame);
    photos.forEach((slide, i) => slide.hidden = i !== index);
    if (visibleVideo.has(frame)) syncVideo(frame);
    if (focused) {
      const target = players.has(frame) ? frame.shadowRoot.querySelector('button') : photos[index];
      target.focus({preventScroll:true});
    }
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
    // The bands of an infographic all depend on the same failed source.
    const broken = slide.hasAttribute('data-media-band')
      ? photos.filter(photo => photo.hasAttribute('data-media-band') && photo.querySelector('img')?.src === img.src)
      : [slide];
    for (const photo of broken) {
      frame.querySelector('[data-slide="'+photos.indexOf(photo)+'"]')?.remove();
      photo.remove();
    }
    const rest = [...frame.querySelectorAll('.card-photo')];
    if (rest.length < 2) {
      frame.querySelector('.card-dots')?.remove();
      frame.removeAttribute('data-media-carousel');
    }
    if (!rest.length) {
      frame.className = 'card-place';
      frame.removeAttribute('dir');
    } else {
      show(frame, rest.includes(active) ? rest.indexOf(active) : i);
    }
  }
  surface.addEventListener('error', event => {
    if (event.target instanceof HTMLImageElement) missing(event.target);
  }, true);
  if (story) mount(story);
  else cardsWithin(host, mount);

  document.addEventListener('click', event => {
    const poster = event.target.closest('.card-photo[data-video]');
    if (poster && surface.contains(poster) && !event.defaultPrevented && !event.button &&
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
  surface.addEventListener('keydown', event => {
    if (event.key === 'Escape') {
      if (players.has(event.target)) { stopVideo(event.target,true); return; }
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
  surface.addEventListener('pointerdown', event => {
    swiped = null;
    const photo = event.target.closest('[data-media-carousel] .card-photo')
      || (players.has(event.target) && event.target.hasAttribute('data-media-carousel')
        && event.composedPath()[0].getAttribute('part') === 'video-tools' && event.target);
    if (!photo || !event.isPrimary || event.button !== 0) return;
    drag = {photo, id:event.pointerId, x:event.clientX, y:event.clientY};
    photo.setPointerCapture(event.pointerId);
  });
  surface.addEventListener('pointercancel', () => { drag = null; });
  surface.addEventListener('pointerup', event => {
    if (!drag || drag.id !== event.pointerId) return;
    const {photo,x,y} = drag;
    drag = null;
    const dx = event.clientX - x;
    if (Math.abs(dx) < 35 || Math.abs(dx) <= Math.abs(event.clientY-y)) return;
    swiped = photo;
    step(photo.closest('.card-media'), dx < 0 ? 1 : -1);
  });
  surface.addEventListener('click', event => {
    if (event.detail && swiped?.contains(event.target)) event.preventDefault();
    swiped = null;
  }, true);
})();

// One floating menu for the page. A card may sit inside a clipped description,
// a transformed grid, or a virtualized slot that disappears while it is open.
;(() => {
  if (!document.querySelector('#timeline,.results-grid,.pin-story,#comments,.pin-card,.user-menu,#photos')) return;
  const el = (tag, cls, text) => {
    const node = document.createElement(tag);
    if (cls) node.className = cls;
    if (text) node.textContent = text;
    return node;
  };
  const t = key => window.cpLabel?.(key) || key;
  const valid = value => /^[1-9]\d{0,9}$/.test(value);
  const glyphs = {
    share:'M4 19c0-8 5-10 10-10V4l7 7-7 7v-5c-5 0-8 2-10 6Z',
    eye:'M2 12Q12 -3 22 12Q12 27 2 12Z M15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0',
    hidden:'M3 3l18 18M10 5q7-2 12 7l-2 3M6 6l-4 6q6 9 15 6M9 9a4 4 0 0 0 6 6',
    user:'M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2M13 7a4 4 0 1 1-8 0a4 4 0 1 1 8 0M17 8l5 5M22 8l-5 5',
    company:'M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M5.6 5.6l12.8 12.8',
    cancel:'M5 5l14 14M19 5L5 19',
    sms:'M21 11a9 8 0 0 1-13 7l-5 2 1.6-5A9 8 0 1 1 21 11Z',
    email:'M4 5h16q2 0 2 2v10q0 2-2 2H4q-2 0-2-2V7q0-2 2-2ZM3 7l9 6 9-6',
    link:'M10 13a5 5 0 0 0 7.5.5l3-3a5 5 0 0 0-7-7L12 5M14 11a5 5 0 0 0-7.5-.5l-3 3a5 5 0 0 0 7 7L12 19',
    copy:'M9 9h12v12H9ZM5 15H3V3h12v2'
  };
  // The same local vector marks as PinShare. No provider is contacted
  // until the reader activates the corresponding share link.
  const marks = {
    whatsapp: ['#25D366','<path d="M12 3a9 9 0 0 0-7.8 13.5L3 21l4.6-1.2A9 9 0 1 0 12 3zm0 1.6a7.4 7.4 0 1 1-3.8 13.8l-.3-.2-2.7.7.7-2.6-.2-.3A7.4 7.4 0 0 1 12 4.6z" /> <path d="M9.2 7.8c-.2 0-.5 0-.7.3-.3.3-.9.9-.9 2.1s.9 2.4 1 2.6c.1.2 1.8 2.8 4.4 3.8 2.1.8 2.6.7 3 .6.5-.1 1.5-.6 1.7-1.2.2-.6.2-1.1.1-1.2l-.4-.3-1.6-.8c-.2-.1-.4-.1-.5.1l-.8 1c-.1.2-.3.2-.5.1-.9-.4-1.7-.9-2.3-1.6-.4-.4-.8-1-1-1.4-.1-.2 0-.3.1-.5l.4-.5.2-.4v-.4l-.8-1.8c-.1-.3-.3-.3-.4-.3z" />'],
    facebook: ['#1877F2','<path d="M13.5 21v-7.5H16l.4-3h-2.9V8.7c0-.9.3-1.5 1.5-1.5h1.5V4.5c-.3 0-1.2-.1-2.2-.1-2.2 0-3.7 1.3-3.7 3.8v2.3H8v3h2.6V21z" />'],
    x: ['#000','<path d="M17.3 3.5h2.9l-6.3 7.2 7.4 9.8h-5.8l-4.5-5.9-5.2 5.9H2.9l6.7-7.7-7.1-9.3h5.9l4.1 5.4zm-1 15.3h1.6L7.7 5.1H6z" />'],
    reddit: ['#FF4500','<ellipse cx="12" cy="14.5" rx="7" ry="4.8" /> <circle cx="5.2" cy="11.3" r="1.7" /> <circle cx="18.8" cy="11.3" r="1.7" /> <circle cx="17" cy="5" r="1.5" /> <path d="m12 9.7 1.1-5 3.9.8" stroke="currentColor" stroke-width="1.1" fill="none" stroke-linecap="round" stroke-linejoin="round" /> <circle cx="9.3" cy="13.8" r="1.2" fill="#FF4500" /> <circle cx="14.7" cy="13.8" r="1.2" fill="#FF4500" /> <path d="M9.3 16.6c1.6 1 3.8 1 5.4 0" stroke="#FF4500" stroke-width="1" fill="none" stroke-linecap="round" />'],
    linkedin: ['#0A66C2','<circle cx="7" cy="6.8" r="1.7" /> <path d="M5.6 9.5h2.8V19H5.6zM10.6 9.5h2.7v1.3c.5-.9 1.6-1.5 2.9-1.5 2.5 0 3.4 1.5 3.4 4V19h-2.8v-4.7c0-1.2-.4-2-1.5-2-1.2 0-1.9.8-1.9 2.1V19h-2.8z" />'],
    email:['#EA4335'],sms:['#0A84FF']
  };
  function symbol(key) {
    const node = el('span','menu-symbol');
    const [color,mark] = marks[key] || [];
    if (color) Object.assign(node.style,{background:color,color:'#fff'});
    const svg = document.createElementNS('http://www.w3.org/2000/svg','svg');
    svg.setAttribute('viewBox','0 0 24 24');
    svg.setAttribute('aria-hidden','true');
    if (mark) {
      svg.setAttribute('fill','currentColor');
      svg.innerHTML = mark; // static glyph constants only
    } else {
      const path = document.createElementNS(svg.namespaceURI,'path');
      path.setAttribute('d',glyphs[key]);
      for (const [attr,value] of Object.entries({fill:'none',stroke:'currentColor','stroke-width':2,'stroke-linecap':'round','stroke-linejoin':'round'})) path.setAttribute(attr,value);
      svg.append(path);
    }
    node.append(svg);
    return node;
  }

  let current, frame;
  function close(state, focus = true) {
    if (!state || current !== state) return;
    current = null;
    cancelAnimationFrame(frame);
    state.listeners.abort();
    state.observer.disconnect();
    state.menu.remove();
    state.button.setAttribute('aria-expanded','false');
    state.button.removeAttribute('aria-controls');
    if (focus && state.button.isConnected) state.button.focus({preventScroll:true});
  }
  function position(s) {
    if (current !== s) return;
    const {menu,button} = s;
    const box = button.getBoundingClientRect();
    const width = document.documentElement.clientWidth, height = innerHeight;
    if (!button.isConnected || !box.width || box.top >= height || box.bottom <= 0 ||
        box.left >= width || box.right <= 0) return close(s,false);
    const above = box.top - 18, below = height - box.bottom - 18;
    const up = (s.comment || s.picker || below < 242) && (above >= Math.min(s.inner.scrollHeight+2,260) || above>below);
    const left = Math.max(8,Math.min(s.address?box.left:box.right-menu.offsetWidth,width-menu.offsetWidth-8));
    menu.classList.toggle('above',up);
    menu.style.setProperty('--room',Math.max(32,(up?above:below)-2)+'px');
    menu.style.setProperty('--tail',Math.max(9,Math.min((box.left+box.right)/2-left-6,menu.offsetWidth-22))+'px');
    Object.assign(menu.style,{left:left+'px',top:(up?box.top-10-menu.offsetHeight:box.bottom+10)+'px'});
  }
  function reveal(s, ...nodes) {
    if (current !== s) return;
    s.inner.replaceChildren(...nodes);
    s.inner.scrollTop=0;
    position(s);
    (s.inner.querySelector('[aria-pressed=true]') || s.inner.querySelector('button,a') || s.menu).focus({preventScroll:true});
  }
  function open(button, picker=false) {
    close(current,false);
    const menu = el('div'), inner = el('div','pin-menu-inner');
    const comment = button.closest('.comment-actions')?.dataset;
    const s = {menu,inner,button,picker,comment,address:button.matches('.address-share'),listeners:new AbortController()};
    current = s;
    menu.id = 'pin-actions';
    menu.tabIndex = -1;
    menu.setAttribute('role',picker?'group':'menu');
    menu.setAttribute('aria-label',picker?'Choose a reaction':button.getAttribute('aria-label'));
    if (picker) {menu.className='reaction-options';menu.dir='ltr'}
    else if (comment) menu.className='comment-options';
    button.setAttribute('aria-expanded','true');
    button.setAttribute('aria-controls',menu.id);
    menu.append(inner);
    (button.closest('dialog[open]') || document.body).append(menu);
    const signal = s.listeners.signal;
    // A scroll that brought the button into view can dispatch after opening.
    // Dismiss only when the picker actually moves away from its anchor.
    const anchor = picker && button.getBoundingClientRect();
    const follow = e => {
      if (e.target instanceof Node && menu.contains(e.target)) return;
      if (picker && e.type==='scroll') {
        const box = button.getBoundingClientRect();
        if (box.left!==anchor.left || box.top!==anchor.top) close(s,false);
        return;
      }
      cancelAnimationFrame(frame);
      frame=requestAnimationFrame(() => position(s));
    };
    s.observer = new ResizeObserver(() => position(s));
    s.observer.observe(menu);
    s.observer.observe(button);
    window.addEventListener('scroll',follow,{signal,capture:true,passive:true});
    window.addEventListener('resize',follow,{signal});
    window.addEventListener('pagehide',()=>close(s,false),{signal});
    const outside = e => {
      if (!menu.contains(e.target) && !button.contains(e.target)) close(s,false);
    };
    document.addEventListener('pointerdown',outside,{signal,capture:true});
    document.addEventListener('focusin',outside,{signal});
    document.addEventListener('keydown',e=>{
      if (current!==s) return;
      if (e.key==='Escape' || e.key==='Tab') {
        if (e.key==='Escape') {e.preventDefault();e.stopPropagation()}
        close(s);
        return;
      }
      const controls = [...inner.querySelectorAll('button:not(:disabled),a')];
      const i=controls.indexOf(document.activeElement), n=controls.length;
      if (!n) return;
      const jump=inner.querySelector('.share-buttons')?4:1;
      const next = {Home:0,End:n-1,ArrowRight:i+1,ArrowLeft:i-1,ArrowDown:i+jump,ArrowUp:i-jump}[e.key];
      if (typeof next!=='number') return;
      e.preventDefault();
      controls[(next+n)%n].focus();
    },{signal,capture:true});
    return s;
  }
  function action(key, text, run, icon, hint, danger=false) {
    const button=el('button',danger?'danger':'');
    button.type='button';
    button.setAttribute('role','menuitem');
    button.dataset.action=key;
    if (icon) {
      const body=el('span');
      body.append(el('strong','',text));
      if (hint) body.append(el('small','',hint));
      button.append(symbol(icon),body);
    } else button.textContent=text;
    button.onclick=run;
    return button;
  }
  function message(s,text,success=false) {
    const p=el('p',success?'success':'danger',text);
    p.setAttribute('role','status');
    reveal(s,p);
    if (success) setTimeout(()=>close(s),1400);
  }
  const divider=()=>{const node=el('div');node.setAttribute('role','separator');return node};
  async function copy(text) {
    try {await navigator.clipboard.writeText(text);return true}
    catch {
      const field=el('textarea');
      field.value=text;
      field.readOnly=true;
      Object.assign(field.style,{position:'fixed',top:'0',left:'0',opacity:0});
      (current?.menu||document.body).append(field);
      try {field.select();field.setSelectionRange(0,text.length);return document.execCommand('copy')}
      catch {return false}
      finally {field.remove()}
    }
  }
  function share(s) {
    const {button,address} = s;
    const article=button.closest('article');
    const text=(address?button.dataset.address || button.nextElementSibling.textContent:article.querySelector('h1,h2').textContent).trim();
    const url=address?'':location.origin+pagePath(button.dataset.menuUrl);
    const q=encodeURIComponent, body=q(url?text+' '+url:text), link=q(url);
    const row=el('div','share-buttons');
    const tiles=[
      ['sms',t('Message'),'sms:?&body='+q(url||text)],
      ['whatsapp','WhatsApp','https://wa.me/?text='+body],
      ['facebook','Facebook',url && 'https://www.facebook.com/sharer/sharer.php?u='+link],
      ['x','X','https://x.com/intent/post?text='+q(text)+(url?'&url='+link:'')],
      ['reddit','Reddit',url && 'https://www.reddit.com/submit?url='+link+'&title='+q(text)],
      ['linkedin','LinkedIn',url && 'https://www.linkedin.com/sharing/share-offsite/?url='+link],
      ['email',t('Email'),'mailto:?subject='+q(text.replace(/[\r\n]+/g,' '))+'&body='+body],
      ['copy',t(url?'Copy link':'Copy'),null]
    ];
    for (const [key,label,href] of tiles) {
      if (href==='') continue;
      const tile=el(href?'a':'button'), caption=el('span','',label);
      tile.dataset.share=key;
      tile.setAttribute('role','menuitem');
      tile.append(symbol(key==='copy'&&url?'link':key),caption);
      if (href) {
        tile.href=href;
        if (href.startsWith('https://')) {tile.target='_blank';tile.rel='noopener noreferrer'}
        tile.onclick=()=>setTimeout(()=>close(s),0);
      } else {
        tile.type='button';
        tile.onclick=async()=>{
          if (await copy(url||text)) {
            caption.textContent=t('Copied');
            tile.setAttribute('aria-live','polite');
            setTimeout(()=>close(s),900);
          } else if (current===s) window.prompt(label,url||text);
        };
      }
      row.append(tile);
    }
    reveal(s,el('p','share-title',t(address?'Share address':'Share')),row);
  }

  // Only contact account endpoints when a member opens the menu. Keep IDs in
  // this page's memory, never in shared HTML, storage or a card's saved markup.
  let account, expires=0;
  async function api(path,method='GET',body) {
    const options={method,mode:'same-origin',credentials:'same-origin',redirect:'error',cache:'no-store',signal:AbortSignal.timeout(15000)};
    if (body) {options.headers={'content-type':'application/json'};options.body=JSON.stringify(body)}
    const response=await fetch('/api/'+path,options);
    if (!response.ok) throw Error(String(response.status));
    return response.status===204?null:response.json();
  }
  const reactions=[['love','❤️','Love'],['haha','😆','Haha'],['wow','😮','Wow'],['sad','😢','Sad'],['angry','😡','Angry'],['like','👍','Like']];
  function photoReactions(photo,tag) {
    const counts=photo.querySelector('.photo-counts');
    if (!counts||photo.dataset.flagged==='true')return;
    const form=photo.querySelector('form[data-request=reaction]');
    const select=form?.elements.reaction;
    const group=el('div','photo-reactions');
    group.setAttribute('role','group');
    group.setAttribute('aria-label',t('Choose a reaction'));
    const buttons=reactions.map(([name,emoji,label])=>{
      const b=el('button','',emoji);
      b.type='button';
      b.title=t(select?label:'Log in to react');
      b.setAttribute('aria-label',t(label));
      b.dataset.readerReaction=name;
      b.disabled=!select;
      b.onclick=()=>{
        if(!select||select.disabled)return;
        select.value=select.value===name?'':name;
        form.requestSubmit();
      };
      group.append(b);
      return b;
    });
    if(select) {
      select.closest('label')?.setAttribute('hidden','');
      form.querySelector('button').hidden=true;
    }
    function update(data) {
      if(tag){
        const used=reactions.filter(([name])=>data?.[name]>0).sort(([a],[b])=>data[b]-data[a]);
        const total=used.reduce((n,[name])=>n+Number(data[name]),0);
        tag.hidden=!total;
        tag.textContent=used.slice(0,3).map(([,emoji])=>emoji).join('')+' '+total;
      }
      buttons.forEach((b,i)=>{
        const [name,emoji]=reactions[i];
        b.setAttribute('aria-pressed',String(select?.value===name));
        b.textContent=emoji+(data?.[name]?' '+data[name]:'');
      });
    }
    update(JSON.parse(counts.dataset.counts||'{}'));
    counts.hidden=true;
    counts.after(group);
    return update;
  }
  function setupPhotos(host) {
    const photos=[...host.querySelectorAll('article[data-photo-endpoint]')];
    const library=host.querySelector('.reader-library');
    const libraryGrid=library?.querySelector('.reader-library-grid');
    if (library) {
      for(const node of host.querySelectorAll('.reader-explainer,#photos-heading,.reader-heading strong,.reader-heading a,.reader-heading button[data-pick-photos]')){
        node.textContent=t(node.textContent);
      }
      for(const node of host.querySelectorAll('.photo-dishes span')){
        node.parentElement.textContent=t('Tagged: {items}').replace('{items}',()=>node.textContent);
      }
      const open=()=>{
        if (!library.open) library.showModal();
      };
      library.querySelector('[data-reader-close]').onclick=()=>{
        if(library.getAttribute('aria-busy')!=='true')library.close();
      };
      library.addEventListener('click',event=>{
        if(event.target===library && library.getAttribute('aria-busy')!=='true')library.close();
      });
      const total=t(photos.length===1?'{count} photo':'{count} photos').replace('{count}',photos.length);
      if(photos.length){
        for(const h of host.querySelectorAll('#photos-heading,.reader-heading strong')){
          h.append(el('small','reader-total',total));
        }
      }else{
        libraryGrid?.before(el('p','reader-empty',t('Be the first to share a photo, rate it and tag the menu items.')));
      }
      const label=photos.length ?
        t('See all photos ({count})').replace('{count}',photos.length) : t('Be the first to share a photo, rate it and tag the menu items.');
      const all=el('button','reader-show');
      all.append(el('span','',label));
      all.type='button';
      all.setAttribute('aria-haspopup','dialog');
      all.onclick=open;
      host.append(all);
      if(location.hash==='#add-photos' && library.querySelector('[data-pick-photos]'))open();
    }
    if (!photos.length) return;
    const grid=el('div','reader-grid'), viewer=el('dialog','reader-viewer');
    viewer.setAttribute('aria-label',t('User Photos'));
    const nav=el('div','reader-nav'), status=el('span'), panel=el('div');
    const renderCounts=[];
    status.setAttribute('role','status');
    let index=0;
    function control(label,text,run) {
      const b=el('button','',text);
      b.type='button';
      b.setAttribute('aria-label',t(label));
      b.onclick=run;
      return b;
    }
    function collapse(photo,focus=false) {
      const flag=photo.querySelector('.photo-flag');
      if (!flag) return;
      photo.querySelector('[role=menu]').hidden=true;
      flag.setAttribute('aria-expanded','false');
      if (focus) flag.focus();
    }
    function show(i) {
      const focused=nav.contains(document.activeElement)?document.activeElement:null;
      collapse(photos[index]);
      index=(i+photos.length)%photos.length;
      photos.forEach((photo,i)=>photo.hidden=index!==i);
      const current=photos[index], frame=current.querySelector('.reader-image');
      const by=current.querySelector('.reader-byline');
      if(frame)frame.append(nav);
      else viewer.prepend(nav);
      if(by)by.after(status);
      else nav.prepend(status);
      status.textContent=(by?' · ':'')+(index+1)+'/'+photos.length;
      if (!viewer.open) viewer.showModal();
      if (focused) focused.focus({preventScroll:true});
      const image=current.querySelector('img');
      if (image) image.loading='eager';
      viewer.scrollTop=0;
    }
    if (photos.length>1) nav.append(control('Previous photo','‹',()=>show(index-1)),control('Next photo','›',()=>show(index+1)));
    const close=control('Close','×',()=>viewer.close());
    close.className='reader-dismiss';
    nav.append(close);
    status.className='reader-position';
    viewer.append(nav,panel);
    viewer.addEventListener('keydown',e=>{
      if (e.target.closest('input,textarea,select')) return;
      if (e.key==='ArrowLeft'||e.key==='ArrowRight') {
        e.preventDefault();
        show(index+(e.key==='ArrowLeft'?-1:1));
        nav.querySelector('button').focus();
      }
    });
    // Keep the current photo open after saving. The generic page form
    // handler reloads on success, so handle just this form before it runs.
    viewer.addEventListener('submit',async event=>{
      const form=event.target;
      if (!form.matches('form[data-request=reaction]')) return;
      event.preventDefault();
      event.stopPropagation();
      const photo=form.closest('[data-photo-endpoint]'), path=photo.dataset.photoEndpoint;
      const select=form.elements.reaction, submit=form.querySelector('button');
      if (submit.disabled||!/^pins\/[1-9]\d*\/photos\/[1-9]\d*$/.test(path)) return;
      const status=form.querySelector('[role=status]');
      select.disabled=submit.disabled=true;
      status.textContent=t('Saving…');
      try {
        const data=await api(path+'/reaction','PUT',{reaction:select.value||null});
        const counts=photo.querySelector('.photo-counts');
        counts.replaceChildren();
        for (const [name,emoji] of reactions) {
          if (data.reactions?.[name]) counts.append(el('small','',emoji+' '+data.reactions[name]+' '));
        }
        select.value=data.myReaction||'';
        renderCounts[photos.indexOf(photo)]?.(data.reactions);
        for (const option of select.options) option.defaultSelected=option.selected;
        status.textContent=t('Saved.');
      } catch {
        form.reset();
        status.textContent=t('Try again');
      } finally {select.disabled=submit.disabled=false}
    },true);
    viewer.addEventListener('cancel',e=>{
      if (photos[index].querySelector('[role=menu]:not([hidden])')) {
        e.preventDefault();
        collapse(photos[index],true);
      }
    });
    viewer.addEventListener('click',e=>{if(e.target===viewer)viewer.close()});
    photos.forEach((photo,i)=>{
      const image=photo.querySelector('img');
      const tile=control(t('Open photo')+' '+(i+1)+' · '+image.alt,'',()=>show(i));
      tile.append(image.cloneNode());
      const by=photo.querySelector('.reader-byline');
      const frame=photo.querySelector('.reader-image');
      if(frame && by){
        const caption=by.nextElementSibling;
        const meta=[caption?.matches('p')?caption:null,by,photo.querySelector('.photo-rating'),photo.querySelector('.photo-dishes')];
        frame.after(...meta.filter(Boolean));
      }
      if(Number(by?.dataset.total)>0){
        const name=by.textContent;
        by.textContent=t(by.dataset.total==='1'?'{count} photo by {name}':'{count} photos by {name}')
          .replace('{count}',by.dataset.total).replace('{name}',()=>name);
      }
      const hidden=photo.dataset.flagged==='true';
      if(hidden)tile.classList.add('reader-moderated');
      if(i<3 || !libraryGrid)grid.append(tile);
      let badge;
      if(libraryGrid) {
        const full=tile.cloneNode(true);
        full.onclick=()=>show(i);
        badge=el('span','reader-badge');
        if(hidden)badge.textContent=t('Hidden after flags and under review. Only you can see it.');
        else badge.hidden=true;
        full.append(badge);
        libraryGrid.append(full);
        const all=host.querySelector('.reader-show');
        tile.setAttribute('aria-label',all.textContent);
        tile.onclick=()=>all.click();
      }
      renderCounts.push(photoReactions(photo,badge));
      panel.append(photo);
      const flag=photo.querySelector('.photo-flag'), choices=photo.querySelector('[role=menu]');
      if (!flag) return;
      const options=[...choices.querySelectorAll('button')];
      flag.onclick=()=>{
        if (!choices.hidden) return collapse(photo,true);
        choices.hidden=false;
        flag.setAttribute('aria-expanded','true');
        options[0].focus();
      };
      choices.addEventListener('keydown',e=>{
        const n=options.length, i=options.indexOf(e.target);
        const next={Home:0,End:n-1,ArrowUp:i-1,ArrowDown:i+1}[e.key];
        if (typeof next!=='number') return;
        e.preventDefault();
        options[(next+n)%n].focus();
      });
      choices.addEventListener('focusout',e=>{
        if (e.relatedTarget && e.relatedTarget!==flag && !choices.contains(e.relatedTarget)) collapse(photo);
      });
      for (const b of options) b.onclick=async()=>{
        const path=photo.dataset.photoEndpoint;
        if (flag.disabled||!/^pins\/[1-9]\d*\/photos\/[1-9]\d*$/.test(path)) return;
        collapse(photo);
        flag.disabled=true;
        try {
          const data=await api(path+'/flag','POST',{reason:b.dataset.reason});
          if (data?.hidden) return location.reload();
          const done=el('span','',t('Flagged'));
          done.setAttribute('role','status');
          flag.replaceWith(done);
          choices.remove();
        } catch {flag.disabled=false;flag.textContent='Try flagging again'}
        if (index===i&&viewer.open) nav.querySelector('button').focus();
      };
    });
    const all=host.querySelector('.reader-show');
    host.insertBefore(grid,all);
    if(all)grid.append(all);
    host.append(viewer);
    const byUrl=new Map(photos.map((photo,i)=>[photo.querySelector('img').src,i]));
    window.cpShowReviewPhoto=url=>{
      if(!byUrl.has(url))return false;
      show(byUrl.get(url));
      return true;
    };
    for (const link of document.querySelectorAll('#reviews .review-photos a')) {
      if(!byUrl.has(link.href))continue;
      link.setAttribute('aria-haspopup','dialog');
      link.addEventListener('click',event=>{
        if(event.button || event.metaKey || event.ctrlKey || event.altKey || event.shiftKey)return;
        event.preventDefault();
        show(byUrl.get(link.href));
      });
    }
  }
  document.querySelectorAll('#photos').forEach(setupPhotos);
  function preferences() {
    if (!account || Date.now()>expires) {
      expires=Date.now()+30000;
      account=Promise.all(['','/not-interested','/blocks','/company-blocks'].map(path=>api('users/me'+path)))
        .then(([me,pins,users,companies])=>me && ({
          id:me.id,pins:new Set(pins),users:new Set(users.map(u=>u.id)),companies:new Set(companies.map(c=>c.id))
        })).catch(err=>{account=null;throw err});
    }
    return account;
  }
  async function save(s,path,method,body,done) {
    if (s.busy || current!==s) return;
    s.busy=true;
    s.inner.querySelectorAll('button').forEach(b=>b.disabled=true);
    try {
      const updated=await api(path,method,body);
      if (!s.picker) account=null;
      done(updated);
    } catch {
      message(s,"Couldn't save that. Try again.");
    } finally {s.busy=false}
  }
  // Remove a whole measured slot, including its reserved height. Never remove
  // the dedicated pin page: its menu lets the reader undo a preference.
  const removed={menuPin:new Set(),authorId:new Set(),companyId:new Set()};
  function removeHidden(card) {
    const trigger=card.querySelector('button.card-menu');
    if (trigger && Object.entries(removed).some(([k,ids])=>ids.has(trigger.dataset[k]))) {
      (card.closest('[data-start]')||card).remove();
    }
  }
  let watching;
  function removeComment(control) {
    const article=control.closest('article');
    if (!article) return;
    const item=article.parentElement;
    if (!item.matches('#comments li')) return article.remove();
    const list=item.parentElement;
    const replies=item.querySelector(':scope > ul');
    // A deleted or blocked author does not take other readers' replies away.
    item.replaceWith(...(replies?.children || []));
    if (!list.childElementCount) list.remove();
  }
  function exclude(key,id) {
    removed[key].add(id);
    document.querySelectorAll('.pin-card').forEach(removeHidden);
    if (key==='authorId') {
      for (const item of document.querySelectorAll('#comments .comment-actions')) {
        if (item.dataset.authorId===id) removeComment(item);
      }
    }
    const timeline=document.querySelector('#timeline,.results-grid');
    if (timeline && !watching) {
      watching=new MutationObserver(changes=>{
        for (const change of changes) for (const node of change.addedNodes) {
          if (node.nodeType!==1) continue;
          if (node.matches('.pin-card')) removeHidden(node);
          else node.querySelectorAll('.pin-card').forEach(removeHidden);
        }
      });
      watching.observe(timeline,{childList:true,subtree:true});
    }
  }
  document.addEventListener('cp-block',event=>{
    account=null;
    const {group,id,blocked}=event.detail;
    const key=group==='companies'?'companyId':'authorId';
    if (blocked) exclude(key,id);
    else removed[key].delete(id);
  });
  function blockAction(s,company,id,name,blocked=false) {
    const icon=company?'company':'user';
    const title=t(blocked?'Unblock':'Block')+' '+name;
    const hint=company?"You won't see pins about "+name:"You won't see their pins or comments";
    const run=()=>save(s,(company?'companies/':'users/')+id+'/block',blocked?'DELETE':'PUT',null,()=>{
      close(s);
      // Refresh the server-filtered profile and counts after following ends.
      if (!company && [...document.querySelectorAll('.user-menu')].some(b=>b.dataset.authorId===id)) {
        location.reload();
        return;
      }
      const group=company?'companies':'users';
      syncPinBlock(group,id,!blocked);
      document.dispatchEvent(new CustomEvent('cp-block',{detail:{group,id,blocked:!blocked}}));
    });
    const confirm=()=>{
      const detail=company?"Its pins leave your timeline and search, and you'll stop following it.":
        "You won't see each other's comments, they can't reply to or react to yours, and you won't see their pins. They won't be told.";
      s.menu.classList.add('expanded');
      reveal(s,el('p','',title+'? '+detail),
        action('confirm',title,run,s.comment?null:icon,null,true),
        action('cancel',t('Cancel'),()=>close(s),s.comment?null:'cancel'));
    };
    return action(icon,s.comment?t('Block'):title,blocked?run:confirm,s.comment?null:icon,blocked?null:hint);
  }
  async function actions(s) {
    const d=s.button.dataset;
    const shareButton=action('share',t('Share'),()=>share(s),'share','Text it or post it to a social site');
    reveal(s,shareButton);
    if (!document.getElementById('inbox') || !valid(d.menuPin)) return;
    let viewer;
    try {viewer=await preferences()}
    catch (error) {
      if (current===s && shareButton.isConnected && error.message!=='401') {
        s.inner.append(el('p','danger','Account actions unavailable.'),action('retry',t('Try again'),()=>actions(s)));
      }
      return;
    }
    if (!viewer || current!==s || !shareButton.isConnected) return;
    const hidden=viewer.pins.has(+d.menuPin);
    const change=()=>save(s,'pins/'+d.menuPin+'/not-interested',hidden?'DELETE':'PUT',null,()=>{
      close(s);
      if (!hidden) exclude('menuPin',d.menuPin);
      else removed.menuPin.delete(d.menuPin);
    });
    const interest=hidden?
      action('interest','Show this pin again',change,'eye','Put it back in your timeline and search'):
      action('interest','Not interested',change,'hidden','Hide this pin from your timeline and search');
    const blocks=[];
    if (valid(d.authorId) && d.authorName && +d.authorId!==viewer.id)
      blocks.push(blockAction(s,false,d.authorId,d.authorName,viewer.users.has(+d.authorId)));
    if (valid(d.companyId) && d.companyName)
      blocks.push(blockAction(s,true,d.companyId,d.companyName,viewer.companies.has(+d.companyId)));
    s.inner.append(divider(),interest);
    if (blocks.length) s.inner.append(divider(),...blocks);
    position(s);
  }
  function commentPath(d) {
    if (!valid(d.commentPin)||!valid(d.commentId)) throw Error('Invalid comment');
    return 'pins/'+d.commentPin+'/comment/'+d.commentId;
  }
  function commentActions(s) {
    const d=s.comment, path=commentPath(d), rows=[];
    if (d.canDelete==='true') rows.push(action('remove',t('Remove'),()=>{
      s.menu.classList.add('expanded');
      reveal(s,el('p','','Delete this comment?'),
        action('confirm',t('Remove'),()=>save(s,path,'DELETE',null,()=>{
          close(s,false);
          removeComment(s.button);
        }),null,null,true),
        action('cancel',t('Cancel'),()=>close(s)));
    }));
    if (d.reportable==='true') rows.push(action('report',t('Report'),()=>{
      s.menu.classList.add('expanded');
      const reasons=[['spam',t('Spam')],['harassment','Harassment or hate'],['misleading','Misleading'],['other','Something else']];
      reveal(s,el('p','',"What's wrong with this comment?"),...reasons.map(([reason,label])=>
        action(reason,label,()=>save(s,path+'/report','POST',{reason},()=>message(s,'Thanks - an admin will take a look.',true)))));
    }));
    if (d.canBlock==='true' && valid(d.authorId) && d.authorName) rows.push(blockAction(s,false,d.authorId,d.authorName));
    reveal(s,...rows);
  }
  for (const group of document.querySelectorAll('#comments .comment-actions')) group.hidden=false;

  function commentCounts(area,counts) {
    const ranked=reactions.filter(([name])=>counts?.[name]>0)
      .sort(([a],[b])=>counts[b]-counts[a]);
    area.querySelectorAll('small,span[data-icons]').forEach(node=>node.remove());
    area.removeAttribute('title');
    area.removeAttribute('aria-label');
    if (!ranked.length) return;
    const total=ranked.reduce((sum,[name])=>sum+counts[name],0);
    area.title=ranked.map(([name,emoji])=>emoji+' '+counts[name]).join('  ');
    area.setAttribute('aria-label',t(total===1?'{count} reaction':'{count} reactions').replace('{count}',String(total)));
    const icons=el('span','',ranked.slice(0,3).map(([,emoji])=>emoji).join(''));
    icons.dataset.icons='';
    icons.setAttribute('aria-hidden','true');
    area.append(icons);
    if (total>1) area.append(el('small','',String(total)));
  }
  for (const area of document.querySelectorAll('#comments .comment-counts')) {
    commentCounts(area,JSON.parse(area.dataset.counts || '{}'));
  }
  function chosen(button) {
    if (button.matches('.comment-react')) return button.dataset.mine;
    return button.getAttribute('aria-pressed')==='true'?(button.dataset.likePicker||'love'):'';
  }
  function updateReaction(button) {
    const key=chosen(button);
    if (button.matches('.comment-react')) button.setAttribute('aria-pressed',!!key);
    const emoji=reactions.find(r=>r[0]===key)?.[1];
    const icon=button.querySelector('svg');
    button.querySelector('[data-emoji]')?.remove();
    if (icon) icon.style.display=emoji?'none':'';
    if (!emoji) return;
    const node=el('span','',emoji);
    node.dataset.emoji=key;
    node.setAttribute('aria-hidden','true');
    button.prepend(node);
  }
  async function pick(s,key) {
    if (s.busy || current!==s) return;
    const b=s.button, reaction=chosen(b)===key?null:key;
    if (!s.comment) {
      s.busy=true;
      for (const choice of s.inner.querySelectorAll('button')) choice.disabled=true;
      try {await pinToggles.change(b,reaction);close(s)}
      catch {message(s,"Couldn't save that. Try again.")}
      finally {s.busy=false}
      return;
    }
    save(s,commentPath(s.comment)+'/reaction','PUT',{reaction},data=>{
      close(s);
      b.dataset.mine=data.myReaction||'';
      const area=b.closest('article').querySelector('.comment-counts');
      commentCounts(area,data.reactions);
      updateReaction(b);
    });
  }
  function picker(button) {
    if (button.disabled || !document.getElementById('inbox')) return false;
    const s=open(button,true);
    reveal(s,...reactions.map(([name,emoji,label])=>{
      const button=el('button');
      button.type='button';
      button.setAttribute('aria-label',t(label));
      button.setAttribute('aria-pressed',chosen(s.button)===name);
      button.dataset.reaction=name;
      button.append(el('span','',emoji));
      button.onclick=()=>pick(s,name);
      return button;
    }));
    return true;
  }
  document.addEventListener('cp-reaction',e=>updateReaction(e.target));
  document.querySelectorAll('[data-like-picker][aria-pressed=true],.comment-react').forEach(updateReaction);
  let timer, held;
  function cancelHold(){clearTimeout(timer)}
  document.addEventListener('pointerdown',event=>{
    cancelHold();
    held=null;
    const b=event.target.closest('[data-like-picker]');
    if (!b || event.button || b.disabled || current?.button===b) return;
    const {clientX:x,clientY:y}=event;
    const cancelMove=e=>{if(Math.hypot(e.clientX-x,e.clientY-y)>10) cancelHold()};
    const end=()=>{cancelHold();listeners.abort()};
    const listeners=new AbortController(), signal=listeners.signal;
    window.addEventListener('pointermove',cancelMove,{signal,passive:true});
    window.addEventListener('pointerup',end,{signal});
    window.addEventListener('pointercancel',end,{signal});
    timer=setTimeout(()=>{if (b.isConnected && picker(b)) held=b},400);
  });
  document.addEventListener('pointerup',e=>{
    if (held && current?.button===held) {
      const picked=document.elementFromPoint(e.clientX,e.clientY)?.closest('[data-reaction]');
      if (picked && current.menu.contains(picked)) picked.click();
    }
  });
  document.addEventListener('contextmenu',e=>{
    const b=e.target.closest('[data-like-picker]');
    if (b && document.getElementById('inbox')) {
      e.preventDefault();
      cancelHold();
      if (current?.button!==b) picker(b);
    }
  });
  document.addEventListener('keydown',e=>{
    const b=e.target.closest('[data-like-picker]');
    if (!b) return;
    held=null;
    if (e.key==='ArrowUp' && picker(b)) e.preventDefault();
  });
  document.addEventListener('click',e=>{
    const b=e.target.closest('button.card-menu,.address-share,.user-menu,.comment-menu,.comment-react,[data-like-picker]');
    if (!b) return;
    if (b.hasAttribute('data-like-picker')) {
      if (held===b || current?.button===b) {
        e.preventDefault();
        e.stopImmediatePropagation();
        if (held!==b) close(current);
        held=null;
        return;
      }
      return;
    }
    e.preventDefault();
    e.stopPropagation();
    if (current?.button===b) return close(current);
    if (b.matches('.comment-react')) return picker(b);
    if (b.matches('.address-share') && navigator.share && matchMedia('(pointer:coarse)').matches) {
      navigator.share({text:b.dataset.address || b.nextElementSibling.textContent}).catch(error=>{
        if (error.name!=='AbortError' && b.isConnected && !current) share(open(b));
      });
      return;
    }
    const s=open(b);
    if (s.address) share(s);
    else if (b.matches('.user-menu')) {
      const {authorId,authorName,blocked}=b.dataset;
      if (!valid(authorId) || b.dataset.userAction!=='/api/users/'+authorId+'/block') return close(s);
      reveal(s,blockAction(s,false,authorId,authorName,blocked==='true'));
    }
    else if (s.comment) commentActions(s);
    else actions(s);
  },true);
})();

// Enhance the server-rendered menu. All sections stay readable without JS.
;(() => {
  document.querySelectorAll('.dish-tabs').forEach((list,group)=>{
    const buttons=[...list.children], panels=[...list.parentElement.children].filter(node=>node.matches('.dish-panel'));
    if (buttons.length!==panels.length) return;
    const tabs=list.getAttribute('role')==='tablist', attr=tabs?'aria-selected':'aria-pressed';
    function select(index) {
      buttons.forEach((b,i)=>{
        b.setAttribute(attr,i===index);
        if (tabs) b.tabIndex=i===index?0:-1;
        panels[i].hidden=i!==index;
        if (!tabs) panels[i].querySelector('.dish-expand[aria-expanded=true]')?.click();
      });
    }
    buttons.forEach((b,i)=>{
      const id='dish-'+group+'-'+i;
      b.id=id;
      panels[i].id=id+'-panel';
      b.setAttribute('aria-controls',panels[i].id);
      b.onclick=()=>select(i);
      if (!tabs) return;
      panels[i].setAttribute('role','tabpanel');
      panels[i].setAttribute('aria-labelledby',id);
      panels[i].tabIndex=0;
      b.onkeydown=e=>{
        const dir=document.documentElement.dir==='rtl'?-1:1;
        const next={ArrowRight:i+dir,ArrowLeft:i-dir,Home:0,End:buttons.length-1}[e.key];
        if (typeof next!=='number') return;
        e.preventDefault();
        const index=(next+buttons.length)%buttons.length;
        select(index);
        buttons[index].focus();
      };
    });
    select(Math.max(0,buttons.findIndex(b=>b.getAttribute(attr)==='true')));
  });
  document.querySelectorAll('.dish-expand').forEach((button,i)=>{
    const list=button.previousElementSibling;
    list.id='dish-list-'+i;
    button.setAttribute('aria-controls',list.id);
    const label=button.textContent;
    function expand(value) {
      button.setAttribute('aria-expanded',value);
      button.textContent=value?'Show fewer items':label;
      for (const row of [...list.children].slice(6)) row.hidden=!value;
    }
    button.onclick=()=>expand(button.getAttribute('aria-expanded')!=='true');
    expand(false);
  });
})();
