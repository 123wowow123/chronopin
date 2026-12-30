// Progressive enhancements for server-rendered timeline panels.
;(() => {
  const side = document.querySelector('.timeline-side');
  if (!side) return;
  const controls = side.querySelector('.timeline-controls');
  const highlights = side.querySelector('.panel-highlights');
  const sections = Array.from(highlights?.querySelectorAll('section') || []);
  const drawer = document.querySelector('[data-drawer-panels]');
  const bar = side.querySelector('[data-today-bar]');
  const toggle = bar.querySelector('[aria-controls]');
  const mobile = matchMedia('(width < 64rem)');
  const wide = matchMedia('(width >= 80rem)');
  const form = controls.querySelector('form');
  const filteringMap = form.hasAttribute('data-map-filters');
  const filteringSearch = filteringMap || form.hasAttribute('data-search-filters');
  const zone = Intl.DateTimeFormat().resolvedOptions().timeZone;
  side.dataset.ready = '';

  // Divide the height between panels, counting only whole visible rows. Hide
  // the overflow from keyboard navigation and assistive tech as well.
  function fit() {
    if (!wide.matches || !highlights) return;
    const room = highlights.clientHeight;
    sections.forEach(section => {
      section.hidden = false;
      for (const row of section.querySelectorAll('li')) row.hidden = false;
    });
    const lists = sections.map(section => {
      const rows = Array.from(section.querySelectorAll('li'));
      const heights = rows.map(row => row.getBoundingClientRect().height);
      const base = section.getBoundingClientRect().height - heights.reduce((n,h) => n+h,0);
      return {section, rows, heights, base, count:0};
    });
    const gap = parseFloat(getComputedStyle(highlights).rowGap) || 0;
    let used = 0;
    let added;
    do {
      added = false;
      for (const list of lists) {
        const h = list.heights[list.count];
        if (!h) continue;
        const needed = h + (list.count ? 0 : list.base + (used ? gap : 0));
        if (used + needed > room) continue;
        list.count++;
        used += needed;
        added = true;
      }
    } while (added);
    for (const {section, rows, count} of lists) {
      section.hidden = !count;
      rows.forEach((row,i) => { row.hidden = i >= count; });
    }
  }

  // The drawer uses the same nodes as the desktop rail. No duplicated forms,
  // ids, thumbnails, or nested interactive headings.
  function position() {
    const inDrawer = mobile.matches && drawer;
    controls.open = false;
    if (inDrawer) {
      drawer.append(controls);
      if (highlights) drawer.append(highlights);
    } else {
      side.prepend(controls);
      if (highlights) controls.after(highlights);
    }
    for (const section of sections) {
      section.hidden = false;
      const heading = section.querySelector('h2');
      const list = section.querySelector('ol');
      list.hidden = !!inDrawer;
      const button = heading.querySelector('button');
      if (inDrawer && !button) {
        const fold = document.createElement('button');
        fold.type = 'button';
        list.id = heading.id + '-list';
        fold.setAttribute('aria-controls',list.id);
        fold.setAttribute('aria-expanded','false');
        fold.append(...heading.childNodes);
        heading.append(fold);
        fold.addEventListener('click', () => {
          list.hidden = !list.hidden;
          fold.setAttribute('aria-expanded',String(!list.hidden));
        });
      } else if (!inDrawer && button) {
        button.replaceWith(...button.childNodes);
      }
      Array.from(list.children).forEach((row,i) => { row.hidden = !!inDrawer && i >= 8; });
    }
    fit();
  }
  position();
  mobile.addEventListener('change', position);
  wide.addEventListener('change', position);
  if (highlights) {
    new ResizeObserver(fit).observe(highlights);
    document.fonts.ready.then(fit);
  }

  function closePill() {
    if (!wide.matches && !mobile.matches && controls.open) {
      controls.open = false;
      toggle.focus();
    }
  }
  controls.addEventListener('toggle', () => toggle.setAttribute('aria-expanded', String(controls.open)));
  toggle.addEventListener('click', () => {
    controls.open = !controls.open;
    if (controls.open) controls.querySelector('.panel-body a').focus();
  });
  document.addEventListener('keydown', event => {
    if (event.key === 'Escape' && !side.querySelector('dialog[open]')) closePill();
  });
  document.addEventListener('click', event => {
    if (!controls.contains(event.target) && !toggle.contains(event.target) && !side.querySelector('dialog[open]')) closePill();
  });

  const select = form.elements.created_within;
  const all = select?.querySelector('option[value=""]')?.textContent || 'All';
  // Keep the submitted value on the real select so custom spans and form
  // submissions work identically with and without scripting.
  function slider(host, source, steps, labels, caption) {
    const output = document.createElement('output');
    const ticks = document.createElement('span');
    ticks.className = 'panel-ticks';
    const input = document.createElement('input');
    input.type = 'range';
    input.min = 0;
    input.max = steps.length - 1;
    input.value = steps.indexOf(source.value);
    input.setAttribute('aria-label', caption);
    const update = () => {
      source.value = steps[input.value];
      output.textContent = labels[input.value];
      input.setAttribute('aria-valuetext', output.textContent);
    };
    input.addEventListener('input',update);
    for (const i of [0,steps.length - 1]) {
      const tick = document.createElement('button');
      tick.type = 'button';
      tick.textContent = labels[i];
      tick.addEventListener('click', () => { input.value = i; update(); });
      ticks.append(tick);
    }
    host.append(output,ticks,input);
    update();
  }
  if (select) {
    select.hidden = true;
    const options = Array.from(select.options);
    options.sort((a,b) => Number(a.value === '') - Number(b.value === ''));
    const host = document.createElement('div');
    host.className = 'panel-range';
    host.textContent = select.parentElement.firstChild.textContent.trim();
    select.parentElement.replaceWith(host);
    host.append(select);
    const labels = options.map(option => {
      const match = /^(\d+)(mo|h|d|w|y)$/.exec(option.value);
      if (!match || document.documentElement.lang === 'en') return option.text;
      const unit = {mo:'month', h:'hour', d:'day', w:'week', y:'year'}[match[2]];
      return new Intl.NumberFormat(document.documentElement.lang,{style:'unit',unit,unitDisplay:'long'}).format(Number(match[1]));
    });
    slider(host,select,options.map(o=>o.value),labels,host.firstChild.textContent);
  }

  // Do not ask for geolocation. As on the classic timeline, offer distance
  // only when a previously chosen centre or a time-zone city exists.
  async function distance() {
    let near = form.elements.near;
    let within = form.elements.within;
    let centre = near?.value;
    let place = '';
    if (!centre) {
      const res = await fetch('/api/place?tz=' + encodeURIComponent(zone));
      if (res.status !== 200) return;
      const data = await res.json();
      if (!Number.isFinite(data.latitude) || !Number.isFinite(data.longitude)) return;
      centre = data.latitude + ',' + data.longitude;
      place = data.name || '';
      window.cpCardOrigin?.(data.latitude, data.longitude, 'city');
    }
    const hidden = name => {
      const field = document.createElement('input');
      field.type = 'hidden';
      field.name = name;
      form.append(field);
      return field;
    };
    near ||= hidden('near');
    within ||= hidden('within');
    near.value = centre;
    const miles = within.value ? /mi/i.test(within.value) : navigator.language === 'en-US';
    const steps = (miles ? [5,10,25,50,100,250,500,1000,1500] : [10,25,50,100,250,500,1000,2500]).map(n=>n+(miles?'mi':'km'));
    if (within.value && !steps.includes(within.value)) steps.push(within.value);
    steps.push('');
    const row = document.createElement('div');
    row.className = 'panel-range';
    row.dataset.radius = '';
    row.textContent = controls.querySelector('.panel-body').dataset.distance;
    if (place) row.title = place;
    slider(row,within,steps,steps.map(s=>s.replace(/(km|mi)$/,' $1')||all),row.textContent);
    form.querySelector('.panel-options').before(row);
  }
  controls.addEventListener('toggle',function loadPlace() {
    if (!controls.open || filteringSearch) return;
    controls.removeEventListener('toggle',loadPlace);
    distance().catch(()=>{});
  });
  form.addEventListener('submit', () => {
    if (!filteringSearch && !form.elements.within?.value) {
      if (form.elements.near) form.elements.near.disabled = true;
      if (form.elements.within) form.elements.within.disabled = true;
    }
  });

  const cloud = side.querySelector('.panel-cloud');
  const search = cloud.querySelector('input');
  const terms = cloud.querySelector('.cloud-terms');
  const status = cloud.querySelector('[role=status]');
  const tabs = Array.from(cloud.querySelectorAll('[data-kind]'));
  const special = {
    Confirmed:'confidence:confirmed', Scheduled:'confidence:scheduled', Estimated:'confidence:estimated',
    Delayed:'confidence:delayed', Unverified:'confidence:unknown', Cancelled:'confidence:cancelled',
    'High confidence':'confidence:high', 'Medium confidence':'confidence:medium', 'Low confidence':'confidence:low',
    '100+ MW':'mw:>=100', '500+ MW':'mw:>=500', '1+ GW':'mw:>=1000'
  };
  let request;
  async function showCloud(kind) {
    request?.abort();
    const controller = request = new AbortController();
    for (const tab of tabs) {
      tab.setAttribute('aria-pressed',String(tab.dataset.kind === kind));
      if (tab.dataset.kind === kind) cloud.querySelector('h2').textContent = tab.textContent;
    }
    terms.replaceChildren();
    search.value = '';
    status.textContent = 'Loading…';
    if (!cloud.open) cloud.showModal();
    search.focus();
    const params = new URLSearchParams({limit:200});
    if (select?.value) params.set('created_within',select.value);
    const url = '/api/pins/' + (kind === 'tags' ? 'tag' : 'place') + '-counts?' + params;
    try {
      const response = await fetch(url,{signal:controller.signal});
      if (!response.ok) throw Error();
      const data = await response.json();
      const rows = kind === 'tags' ? data : data[kind];
      if (controller.signal.aborted) return;
      const fragment = document.createDocumentFragment();
      for (const item of rows) {
        if (!item.name || !item.count) continue;
        const link = document.createElement('a');
        const key = kind !== 'tags' ? 'place' : item.kind === 'category' ? 'category' : 'tag';
        const q = item.kind === 'reserved' && Object.hasOwn(special,item.name)
          ? special[item.name] : key + ':"' + item.name.replace(/"/g,'') + '"';
        const searchParams = new URLSearchParams({q:[form.elements.q?.value, q].filter(Boolean).join(' ')});
        if (select?.value) searchParams.set('created_within',select.value);
        if (form.elements.hasFavorite?.checked || form.elements.f?.checked) searchParams.set('f','watch');
        if (filteringMap) {
          for (const key of ['show','from','to']) {
            const field = form.elements[key];
            if (!field.disabled) searchParams.set(key,field.value);
          }
        }
        link.href = pagePath(filteringMap ? '/map' : '/search') + '?' + searchParams;
        link.textContent = item.name + ' ';
        link.style.fontSize = Math.min(25,13 + Math.log10(item.count)*3) + 'px';
        const count = document.createElement('small');
        count.textContent = item.count.toLocaleString();
        link.append(count);
        fragment.append(link);
      }
      terms.replaceChildren(fragment);
      search.dispatchEvent(new Event('input'));
    } catch (error) {
      if (!controller.signal.aborted) status.textContent = 'Unable to load results. Please try again.';
    }
  }
  controls.querySelectorAll('[data-cloud]').forEach(link => link.setAttribute('aria-haspopup','dialog'));
  for (const link of [...controls.querySelectorAll('[data-cloud]'),bar.querySelector('[data-cloud]')]) {
    link.addEventListener('click', event => {
      event.preventDefault();
      showCloud(link.dataset.cloud);
    });
  }
  for (const tab of tabs) tab.addEventListener('click', () => showCloud(tab.dataset.kind));
  search.addEventListener('input', () => {
    const query = search.value.trim().toLocaleLowerCase();
    let found = false;
    for (const link of terms.children) {
      link.hidden = !link.textContent.toLocaleLowerCase().includes(query);
      found ||= !link.hidden;
    }
    status.textContent = found ? '' : 'No matches';
  });
  cloud.addEventListener('close', () => request?.abort());

  // A failed small rendition falls back to the full thumbnail, original,
  // then the server-rendered first letter under the image.
  for (const image of highlights?.querySelectorAll('img') || []) {
    let index = 0;
    function fallback() {
      const src = image.dataset['fallback' + index++];
      if (src) image.src = src;
      else image.remove();
    }
    image.addEventListener('error', fallback);
    if (image.complete && !image.naturalWidth) fallback();
  }

  const times = Array.from(highlights?.querySelectorAll('time') || []);
  const relative = new Intl.RelativeTimeFormat(document.documentElement.lang);
  function updateTimes() {
    const now = new Date();
    const midnight = Date.UTC(now.getFullYear(),now.getMonth(),now.getDate());
    for (const time of times) {
      const day = time.dataset.allDay === 'true';
      const ms = day ? Date.parse(time.dateTime.slice(0,10)) - midnight : Date.parse(time.dateTime) - now.getTime();
      if (!Number.isFinite(ms)) continue;
      const days = Math.round(ms / 86400000);
      const [n,unit] = Math.abs(days) >= 365 ? [Math.round(days/36.525)/10,'year'] :
        day || Math.abs(ms) >= 86400000 ? [days,'day'] :
        Math.abs(ms) >= 3600000 ? [Math.round(ms/3600000),'hour'] : [Math.round(ms/60000),'minute'];
      const english = document.documentElement.lang === 'en';
      const when = day && !days ? bar.querySelector('[data-go-today]').textContent.trim().toLocaleLowerCase() : relative.format(n,unit);
      time.textContent = (english ? (ms < 0 ? 'Started ' : 'Starts ') : '') + when;
      time.toggleAttribute('data-upcoming',ms >= 0);
    }
  }
  if (times.length) {
    updateTimes();
    setInterval(() => { if (!document.hidden) updateTimes(); }, 60000);
  }

  const today = bar.querySelector('[data-go-today]');
  const dates = document.querySelector('[data-search-results="date"]');
  if (filteringSearch && !dates) today.hidden = true;
  const base = new URL(location.href);
  for (const key of ['pin','around','last_pin_id','from_date_time']) base.searchParams.delete(key);
  if (dates) base.searchParams.delete('offset');
  base.hash = '';
  today.href = base;
  today.addEventListener('click', event => {
    // A past-only search ends before today, and a future-only one starts
    // after it. Return to the nearest edge of those results.
    const day = document.querySelector('#timeline .day.today') ||
      dates?.querySelector('.day.future') || dates?.querySelector('.day:last-of-type');
    if (!day || event.ctrlKey || event.metaKey || event.shiftKey) return;
    event.preventDefault();
    day.scrollIntoView({block:'start'});
  });

  const week = bar.querySelector('[data-week-ahead]');
  if (!week || filteringSearch) return;
  let pins = [];
  const visited = new Set();
  const ahead = () => pins.filter(pin => {
    const card = document.getElementById('pin-' + pin.id);
    const item = card?.hidden ? card.closest('[data-day]') : card;
    return !visited.has(pin.id) && (!item || item.getBoundingClientRect().bottom > 56);
  });
  function countWeek() {
    week.hidden = !pins.length;
    const seen = pins.length - ahead().length;
    const count = (seen ? seen + '/' : '') + pins.length;
    week.lastElementChild.textContent = count;
    week.setAttribute('aria-label',week.firstElementChild.textContent + ' · ' + week.dataset.watchedLabel + ' ' + count);
  }
  async function loadWeek() {
    const res = await fetch('/api/pins/week-ahead?tz=' + encodeURIComponent(zone));
    if (!res.ok) return;
    pins = (await res.json()).pins;
    countWeek();
  }
  week.addEventListener('click', () => {
    const next = ahead()[0];
    if (!next) visited.clear();
    const pin = next || pins[0];
    if (!pin) return;
    visited.add(pin.id);
    const card = document.getElementById('pin-' + pin.id);
    if (card && !card.hidden) card.scrollIntoView({block:'start'});
    else {
      const target = new URL(base);
      target.searchParams.set('pin',pin.id);
      location.assign(target);
    }
    countWeek();
  });
  let frame = 0;
  addEventListener('scroll', () => {
    if (!frame && pins.length) frame = requestAnimationFrame(() => { frame = 0; countWeek(); });
  }, {passive:true});
  new MutationObserver(changes => {
    if (changes.some(c=>c.target.matches('[data-toggle$="/favorite"]'))) loadWeek().catch(()=>{});
  }).observe(document.getElementById('timeline'),{subtree:true,attributes:true,attributeFilter:['aria-pressed']});
  loadWeek().catch(()=>{});
})();
