// The same field names are used by search completions and the tag cloud.
window.cpFilterTerm = (field, name, reserved) => {
  const terms = {
    New:'posted:>=yesterday', Updated:'updated:>=today',
    Confirmed:'confidence:confirmed', Scheduled:'confidence:scheduled', Estimated:'confidence:estimated',
    Delayed:'confidence:delayed', Unverified:'confidence:unknown', Cancelled:'confidence:cancelled',
    'High confidence':'confidence:high', 'Medium confidence':'confidence:medium', 'Low confidence':'confidence:low',
    '100+ MW':'mw:>=100', '500+ MW':'mw:>=500', '1+ GW':'mw:>=1000',
    'Power generation':'power:generation', 'Power usage':'power:usage', 'Power storage':'power:storage',
    '1+ TWh a year':'energy:>=1000', '10+ TWh a year':'energy:>=10000',
    'Cost $1B+':'cost:>=1000000000', 'Cost $10B+':'cost:>=10000000000'
  };
  if (reserved && Object.hasOwn(terms,name)) return terms[name];
  return field + ':"' + name.replace(/["“”]/g,'') + '"';
};

// Progressive enhancements for server-rendered timeline panels.
;(() => {
  const side = document.querySelector('.timeline-side');
  if (!side) return;
  const controls = side.querySelector('.timeline-controls');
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

  function position() {
    controls.open = false;
    if (mobile.matches && drawer) drawer.append(controls);
    else side.prepend(controls);
  }
  position();
  mobile.addEventListener('change', position);
  wide.addEventListener('change', position);

  function closePill() {
    if (!wide.matches && !mobile.matches && controls.open) {
      controls.open = false;
      toggle.focus();
    }
  }
  controls.addEventListener('toggle', () => toggle.setAttribute('aria-expanded', String(controls.open)));
  toggle.addEventListener('click', () => {
    controls.open = !controls.open;
    if (controls.open) controls.querySelector('.panel-body a').focus({preventScroll:true});
  });
  document.addEventListener('keydown', event => {
    if (event.key === 'Escape' && !side.querySelector('dialog[open]')) closePill();
  });
  document.addEventListener('click', event => {
    if (!controls.contains(event.target) && !toggle.contains(event.target) && !side.querySelector('dialog[open]')) closePill();
  });

  const select = form.elements.created_within;
  const all = select?.querySelector('option[value=""]')?.textContent || cpLabel('All');
  const units = {m:'minute',h:'hour',d:'day',w:'week',mo:'month',y:'year',km:'kilometer',mi:'mile'};
  function label(value) {
    if (!value) return all;
    if (value === '0d') return cpLabel('Now');
    const match = /^(\d+(?:\.\d+)?)(mo|mi|km|m|h|d|w|y)$/.exec(value);
    if (!match) return value;
    return new Intl.NumberFormat(root.lang,{style:'unit',unit:units[match[2]],
      unitDisplay:/mi|km/.test(match[2]) ? 'short' : 'long'}).format(Number(match[1]));
  }
  function control(text, title) {
    const node = document.createElement('button');
    node.type = 'button';
    node.textContent = text;
    if (title) {
      node.title = title;
      node.setAttribute('aria-label',title);
    }
    return node;
  }
  function glyph(path, title) {
    const button = control('',title);
    const svg = document.createElementNS('http://www.w3.org/2000/svg','svg');
    const line = document.createElementNS(svg.namespaceURI,'path');
    svg.setAttribute('aria-hidden','true');
    svg.setAttribute('viewBox','0 0 24 24');
    line.setAttribute('d',path);
    svg.append(line);
    button.append(svg);
    return button;
  }
  const filterOff = 'M3 3l18 18M6 4h15l-7 8m0 4v4l-4 1v-8L3 5V4';
  const exact = 'M15 5l4 4m-16 12 5-1L21 7a3 3 0 0 0-4-4L4 16z';
  const typing = document.body.hasAttribute('data-slider-typing');
  const dayUnits = {m:1/1440,h:1/24,d:1,w:7,mo:365.2425/12,y:365.2425};
  const aliases = {min:'m', mins:'m', hr:'h', hrs:'h', wk:'w', wks:'w', mon:'mo', mons:'mo',
    yr:'y', yrs:'y', kilometre:'km', kilometres:'km'};
  function readExact(text, distanceUnit, event) {
    const value = text.trim().toLowerCase();
    if (!value || value === all.toLowerCase()) return '';
    if (event && value === cpLabel('Now').toLowerCase()) return '0d';
    const match = /^(\d+(?:\.\d+)?)\s*([a-z]*)$/.exec(value);
    if (!match) return null;
    const n = Number(match[1]);
    let unit = match[2] || distanceUnit || 'd';
    unit = aliases[unit] || unit;
    for (const [abbr,name] of Object.entries(units)) {
      if (unit === name || unit === name + 's') unit = abbr;
    }
    if (distanceUnit) {
      const km = n * (unit === 'mi' ? 1.609344 : 1);
      if (!(km > 0 && km <= 20100 && ['km','mi'].includes(unit))) return null;
    } else {
      const days = n * dayUnits[unit];
      if (event && days === 0) return '0d';
      if (!(days > 0 && days <= 7300) || (['mo','y'].includes(unit) && !Number.isInteger(n))) return null;
    }
    // Do not send exponent notation to the server's decimal parser.
    return String(n).includes('e') ? null : n + unit;
  }

  // Keep the original select as the successful control. Insert any custom
  // value in ascending order so the next arrow key always advances one step.
  const mapSliders = new Map();
  let lastControl = '';
  function applyFilter(name) {
    lastControl = name;
    form.requestSubmit();
    if (filteringMap && form.hasAttribute('data-live')) {
      // Keep keyboard control after Now, All and the typed-value action.
      const target = form.querySelector('[data-range="' + CSS.escape(name) + '"] input[type=range]');
      target?.focus({preventScroll:true});
    }
  }
  function slider(host, source, steps, caption, event = false) {
    const radius = host.hasAttribute('data-radius');
    const distanceUnit = radius ? steps[0].slice(-2) : '';
    const suggested = radius ? steps[3] : source.name === 'future' ? '1d' : steps[0];
    function size(value) {
      if (!value) return Infinity;
      const unit = value.match(/[a-z]+$/i)?.[0].toLowerCase();
      return parseFloat(value) * (radius ? (/^mi/.test(unit) ? 1.609344 : 1) : dayUnits[unit]);
    }
    steps.sort((a,b) => size(a)-size(b));
    const heading = document.createElement('div');
    heading.className = 'range-heading';
    const title = control(caption);
    const output = document.createElement('output');
    title.append(output);
    const reset = glyph(filterOff,cpLabel('Reset') + ' ' + caption);
    const edit = glyph(exact,cpLabel('Type exact value') + ' · ' + caption);
    edit.dataset.editRange = '';
    edit.setAttribute('aria-expanded','false');
    const ticks = document.createElement('span');
    ticks.className = 'panel-ticks';
    const range = document.createElement('input');
    range.type = 'range';
    range.min = 0;
    range.setAttribute('aria-label',caption);
    const box = document.createElement('div');
    box.className = 'range-exact';
    box.hidden = true;
    const typed = document.createElement('input');
    typed.setAttribute('aria-label',caption);
    typed.type = 'text';
    typed.placeholder = radius ? label(steps[2]) : label('10d');
    typed.maxLength = 32;
    const set = control(cpLabel('Set'));
    const presets = document.createElement('div');
    box.append(typed,set,presets);
    function update(value) {
      if (!steps.includes(value)) {
        steps.push(value);
        steps.sort((a,b) => size(a)-size(b));
      }
      if (source.options && !Array.from(source.options).some(o=>o.value===value)) source.add(new Option(label(value),value));
      source.value = value;
      const i = steps.indexOf(value);
      range.max = steps.length-1;
      range.value = i;
      range.style.setProperty('--amount', 100*i/(steps.length-1) + '%');
      output.textContent = label(value);
      range.setAttribute('aria-valuetext',output.textContent);
      reset.hidden = !value;
      typed.value = value;
      typed.removeAttribute('aria-invalid');
      for (const button of presets.children) {
        button.setAttribute('aria-pressed', String(button.dataset.value === value));
      }
    }
    function choose(value) {
      update(value);
      source.dispatchEvent(new Event('change',{bubbles:true}));
      applyFilter(source.name);
    }
    if (source === select) {
      title.title = caption + ' ' + label('1d');
      title.addEventListener('click', () => choose('1d'));
    } else {
      title.addEventListener('click', () => choose(source.value ? '' : suggested));
    }
    reset.addEventListener('click', () => choose(''));
    range.addEventListener('input', () => update(steps[range.value]));
    range.addEventListener('change', () => choose(source.value));
    // The left thumb grows toward the past. Native vertical arrows do not
    // invert consistently across engines when the slider is right-to-left.
    if (source.name === 'past') range.addEventListener('keydown',event => {
      const delta = {ArrowUp:-1,ArrowDown:1,ArrowLeft:1,ArrowRight:-1}[event.key];
      if (!delta || event.altKey || event.metaKey || event.ctrlKey) return;
      event.preventDefault();
      const next = steps[range.valueAsNumber + delta];
      if (next != null) choose(next);
    });
    function preset(value) {
      const button = control(label(value));
      button.dataset.value = value;
      button.addEventListener('click', () => choose(value));
      return button;
    }
    if (!event) for (const step of [steps[0],'']) ticks.append(preset(step));
    for (const step of steps) presets.append(preset(step));
    edit.addEventListener('click', () => {
      if (box.hidden) form.querySelector('[data-edit-range][aria-expanded=true]')?.click();
      box.hidden = !box.hidden;
      edit.setAttribute('aria-expanded',String(!box.hidden));
      if (!box.hidden) { typed.focus(); typed.select(); }
    });
    set.addEventListener('click', () => {
      const value = readExact(typed.value,distanceUnit,event);
      if (value == null) {
        typed.setAttribute('aria-invalid','true');
        typed.focus();
      } else choose(value);
    });
    typed.addEventListener('keydown', event => {
      if (event.key === 'Enter' && !event.isComposing) { event.preventDefault(); set.click(); }
      if (event.key === 'Escape') {
        event.preventDefault();
        event.stopPropagation();
        edit.click();
        edit.focus();
      }
    });
    heading.append(title,reset);
    if (typing) heading.append(edit);
    host.replaceChildren(source,heading);
    if (!event) host.append(ticks);
    host.append(range);
    if (typing) host.append(box);
    host.dataset.range = source.name;
    update(source.value);
    if (filteringMap) mapSliders.set(source.name,update);
    return update;
  }
  function enhance(target, event) {
    const host = document.createElement('div');
    host.className = 'panel-range';
    const steps = Array.from(target.options, o => o.value).filter(Boolean);
    steps.push('');
    const caption = target.parentElement.firstChild.textContent.trim();
    target.hidden = true;
    target.parentElement.replaceWith(host);
    return slider(host,target,steps,caption,event);
  }
  if (select) enhance(select,false);
  const events = form.querySelector('[data-event-span]');
  if (events) {
    const [past,future] = Array.from(events.querySelectorAll('select'), target => enhance(target,true));
    events.dataset.sliders = '';
    function setBoth(a,b) {
      past(a);
      future(b);
      for (const side of ['past','future']) form.elements[side].dispatchEvent(new Event('change',{bubbles:true}));
      applyFilter('past');
    }
    const now = control(cpLabel('Now'));
    now.dataset.spanNow = '';
    now.addEventListener('click', () => setBoth('0d','1d'));
    const clear = glyph('M3 12h18m-5-5 5 5-5 5M8 7l-5 5 5 5',cpLabel('Reset'));
    clear.dataset.spanReset = '';
    clear.addEventListener('click', () => setBoth('',''));
    events.append(now,clear);
  }
  const watch = form.elements.f;
  const predictions = form.elements.predicted;
  if (watch && predictions && !watch.disabled) {
    const row = control(cpLabel('Predicted'));
    row.className = 'panel-switch';
    row.setAttribute('role','switch');
    row.setAttribute('aria-checked',String(predictions.disabled));
    form.prepend(row);
    row.addEventListener('click', () => {
      predictions.disabled = !predictions.disabled;
      row.setAttribute('aria-checked',String(predictions.disabled));
      applyFilter('predicted');
    });
  }
  // A GET navigation replaces the form. Keep the active slider reachable
  // for another keyboard step, including when it lives in the phone drawer.
  const memory = 'chronopin-reopen-filters';
  const watchedFilter = controls.querySelector('[data-watched]');
  function rememberFilter(path, control) {
    try {
      sessionStorage.setItem(memory,JSON.stringify({path,time:Date.now(),control}));
    } catch {}
  }
  watchedFilter?.addEventListener('click', event => {
    if (form.hasAttribute('data-live') || event.defaultPrevented || event.button ||
        event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    rememberFilter(watchedFilter.pathname,'watch');
  });
  let restore = '';
  function restoreControl() {
    if (!restore) return;
    const target = restore === 'watch' ? watchedFilter : restore === 'predicted' ? form.querySelector('.panel-switch') :
      form.querySelector('[data-range="' + CSS.escape(restore) + '"] input[type=range]');
    if (!target || target.disabled) return;
    restore = '';
    function focusControl() {
      if (!controls.open || !target.isConnected) return;
      target.focus({preventScroll:true});
      target.scrollIntoView({block:'nearest',behavior:'instant'});
    }
    requestAnimationFrame(focusControl);
    // Chrome can reset early focus to the body when the new page finishes
    // loading. Only retry if the reader hasn't moved to another control.
    if (document.readyState !== 'complete') {
      window.addEventListener('pageshow', () => requestAnimationFrame(() => {
        if (document.activeElement === document.body) focusControl();
      }), {once:true});
    }
  }
  try {
    const previous = JSON.parse(sessionStorage.getItem(memory));
    sessionStorage.removeItem(memory);
    if (previous?.path === location.pathname && Date.now()-previous.time < 30000) {
      restore = previous.control;
      if (mobile.matches && drawer) document.querySelector('[data-navbar] > .nav-menu-trigger')?.click();
      controls.open = true;
      restoreControl();
    }
  } catch {}
  form.addEventListener('submit', () => {
    if (!form.hasAttribute('data-live') && controls.open && (lastControl || wide.matches)) {
      rememberFilter(location.pathname,lastControl);
    }
  });

  // Do not ask for geolocation. As on the classic timeline, offer distance
  // only when a previously chosen centre or a time-zone city exists.
  async function distance() {
    let near = form.elements.near;
    let within = form.elements.within;
    let centre = near?.value;
    let place = '';
    // Clearing a radius removes both parameters. Reuse the previous page's
    // centre for this slider so the next keyboard step still works offline.
    if (!centre && restore === 'within' && document.referrer) {
      const previous = new URL(document.referrer);
      if (previous.origin === location.origin && previous.pathname === location.pathname) {
        const raw = previous.searchParams.get('near');
        const coords = raw?.split(',').map(Number);
        if (coords?.length === 2 && Math.abs(coords[0]) <= 90 && Math.abs(coords[1]) <= 180)
          centre = raw;
      }
    }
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
    slider(row,within,steps,row.textContent);
    if (place) {
      const city = document.createElement('small');
      city.textContent = place;
      row.querySelector('.range-heading').after(city);
    }
    form.append(row);
    restoreControl();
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
  const terms = cloud.querySelector('[data-cloud-main]');
  const reserved = cloud.querySelector('[data-cloud-special]');
  const caption = cloud.querySelector('.cloud-caption');
  const count = cloud.querySelector('[data-cloud-count]');
  const saved = cloud.querySelector('[data-cloud-saved]');
  const status = cloud.querySelector('[role=status]');
  const tabs = Array.from(cloud.querySelectorAll('[data-kind]'));
  const isTopic = kind => kind === 'tags' || kind === 'categories';
  let activeKind;
  function selectCloudTab(kind) {
    activeKind = kind;
    for (const tab of tabs) {
      tab.hidden = isTopic(tab.dataset.kind) !== isTopic(kind);
      tab.setAttribute('aria-pressed',String(tab.dataset.kind === kind));
      if (tab.dataset.kind === kind) cloud.querySelector('h2').textContent = tab.textContent;
    }
  }
  const clearCloud = cloud.querySelector('[data-cloud-clear]');
  const queryWords = () => (form.elements.q?.value || '').match(/(?:[^\s"'“‘]|"[^"]*"|'[^']*'|“[^”]*”|‘[^’]*’)+/g) || [];
  const canonical = s => s.toLowerCase().replace(/["'“”‘’]/g,'').replace(/^category:/,'tag:');
  const tagToken = s => /^(-?tag|category|confidence|place|power|mw|energy|cost):|^(posted:>=yesterday|updated:>=today)$/i.test(s);
  const tagName = word => word.slice(word.indexOf(':')+1).replace(/["'“”‘’]/g,'');
  const watching = () => !!form.elements.hasFavorite?.value || (!!watch && !watch.disabled);
  function destination(words) {
    const values = new URLSearchParams();
    const keep = words.filter((w,i) => w !== 'OR' || (i && i+1 < words.length && words[i-1] !== 'OR'));
    if (keep.length) values.set('q',keep.join(' '));
    if (select?.value) values.set('created_within',select.value);
    if (watching()) values.set('f','watch');
    if (predictions && !predictions.disabled) values.set('predicted','0');
    if (filteringMap) {
      for (const [date,side] of [['from','past'],['to','future']]) {
        if (form.elements[date].hasAttribute('data-absolute')) values.set(date,form.elements[date].value);
        else values.set(side,form.elements[side].value || 'all');
      }
    }
    const keys = filteringMap ? ['show'] : ['sort','past','future'];
    for (const key of keys) {
      const field = form.elements[key];
      if (field?.value && !field.disabled) values.set(key,field.value);
    }
    const route = filteringMap ? '/map' : keep.length || values.get('f') ? '/search' : '/';
    return pagePath(route) + (values.size ? '?' + values : '');
  }
  function updateSummary() {
    const activeWords = queryWords().filter(tagToken);
    for (const kind of ['tags','country']) {
      const button = controls.querySelector('[data-cloud=' + kind + ']');
      const chosen = activeWords.filter(word => /^place:/i.test(word) === (kind === 'country'));
      button.querySelector('span').textContent = chosen.length ? chosen.map(tagName).join(', ') : all;
    }
    const statusLabel = controls.querySelector('summary [data-active]');
    const narrowed = activeWords.map(tagName);
    if (filteringSearch && watching() && watchedFilter) narrowed.push(watchedFilter.textContent);
    if (!events?.disabled && (form.elements.past?.value || form.elements.future?.value)) {
      const past = form.elements.past?.value || '', future = form.elements.future?.value || '';
      narrowed.push(past === future ? '±' + label(past) : '−' + label(past) + ' +' + label(future));
    }
    const original = filteringMap ? select.value || all : statusLabel.textContent;
    if (original !== all) narrowed.push(original);
    if (filteringMap) {
      statusLabel.dataset.active = String(!!form.elements.q.value);
      statusLabel.textContent = all;
    }
    if (narrowed.length) {
      statusLabel.dataset.active = 'true';
      statusLabel.textContent = narrowed.join(' · ');
    }
    clearCloud.href = destination(queryWords().filter(word => !tagToken(word)));
    clearCloud.hidden = !activeWords.length;
  }
  updateSummary();
  if (filteringMap) form.addEventListener('mapfilterschange',({detail}) => {
    for (const [key,update] of mapSliders) {
      if (detail[key] !== form.elements[key].value) update(detail[key]);
    }
    updateSummary();
  });
  const defaultCaption = cpLabel('Select a tag to include it. Select it again to exclude it.');
  const shown = () => Array.from(terms.querySelectorAll('a:not([hidden])'));
  let request, cloudReady=false;
  function cloudLink(item, kind) {
    const link = document.createElement('a');
    const special = item.kind === 'reserved';
    const field = kind !== 'tags' ? 'place' : item.kind === 'category' ? 'category' : 'tag';
    const term = window.cpFilterTerm(field,item.name,special);
    const same = word => canonical(word).replace(/^-/,'') === canonical(term);
    const before = queryWords();
    const current = before.find(same);
    // Keep numeric presets in search suggestions unless they are active.
    if (!current && /^(mw|energy|cost):/.test(term)) return null;
    const after = before.filter(word=>!same(word));
    if (!current) after.push(term);
    else if (kind === 'tags' && !special && !current.startsWith('-')) after.push(window.cpFilterTerm('-tag',item.name));
    link.href = destination(after);
    link.dataset.type = item.kind || kind;
    link.dataset.name = item.name;
    if (current) {
      link.dataset.selection = current.startsWith('-') ? 'exclude' : 'include';
      link.setAttribute('aria-current','true');
    }
    const total = item.count.toLocaleString(root.lang);
    const note = item.name + (item.country && item.name !== item.country ? ', ' + item.country : '') + ' · ' + total + ' ' + cpLabel('Pins');
    link.addEventListener('mouseenter', () => caption.textContent = note);
    link.addEventListener('focus', () => caption.textContent = note);
    function restoreCaption() {
      caption.textContent = kind === 'tags' ? defaultCaption : cpLabel('Filter by place');
    }
    link.addEventListener('mouseleave',restoreCaption);
    link.addEventListener('blur',restoreCaption);
    link.title = note;
    link.append(document.createTextNode(item.name + ' '));
    const number = document.createElement('small');
    number.textContent = total;
    link.append(number);
    if (!special) {
      link.style.setProperty('--size',Math.min(34,12 + Math.log10(item.count)*4) + 'px');
      let hue = 0;
      for (const c of item.category || item.name) hue = (hue*31+c.charCodeAt(0)) % 360;
      link.style.setProperty('--hue',hue);
    }
    if (Number.isFinite(item.lon) && Number.isFinite(item.lat)) {
      link.dataset.x = (item.lon+180)/360;
      link.dataset.y = (84-item.lat)/142;
    }
    return link;
  }
  // Equirectangular land outline from the original Natural Earth 110m mask.
  function world() {
    const rows = [
      '.41#44.13#6.8#3.20#5.40','.36#49.9#10.8#3.20#9.36','.28#57.9#10.8#3.5#5.10#12.33','.27#55.12#10.13#8.7#16.10#8.14',
      '.26#56.14#7.12#12.2#27.2#8.14','#2.6#9.9#31.2#22.20#5.9#56.7#2','#2.4#52.3#20.16#13.#3.#65','#60.#19.#3.11#85',
      '#60.2#22.10#86','#60.2#13.2#7.8#88','#60.2#10.5#7.7#89','.6#54.3#7.9#3.4#3.2#89',
      '.6#41.3#10.4#6.16#4.#87.2','.7#9.3#43.23#88.7','.7#8.7#41.21#79.3#7.7','.7#4.11#41.21#79.3#6.8',
      '.22#43.19#79.4#4.9','.25#40.21#77.4#3.10','.26#39.22#76.17','.26#39.19#80.16',
      '.26#35.23#80.16','.26#30.28#80.16','.27#29.28#72.#5.18','.27#27.30#78.18',
      '.28#25.31#78.18','.28#25.31#77.19','.30#22.31#69.2#5.21','.30#21.31#70.2#3.23',
      '.31#15.#4.30#71.28','.32#11.4#5.29#71.28','.33#10.#10.26#72.28','.11#3.20#24.22#41.2#29.28',
      '.11#3.22#12.#9.22#41.3#23.2#3.28','.11#3.22#22.22#40.5#9.2#11.2#3.28','.38#12.30#39.6#8.3#10.3#4.27','.42#8.#10.19#37.9#5.7#8.3#5.26',
      '.44#17.19#37.9#6.6#8.4#4.26','.46#16.19#36.10#5.6#8.4#5.25','.47#18.17#35.10#5.5#7.2#9.25','.48#18.17#33.13#3.5#6.2#10.25',
      '.49#17.18#32.21#19.24','.48#21.24#22.22#21.22','.48#24.21#20.25#25.17','.48#25.20#19.27#29.12',
      '.48#26.20#17.28#29.12','.48#26.21#16.29#14.2#12.#3.8','.49#25.21#17.30#7.2#3.4#8.3#3.8','.49#25.21#17.#3.29#4.2#15.3#3.8',
      '.50#23.22#22.34#13.16','.50#22.23#22.33#14.14#2','.51#21.23#22.32#16.13#2','.52#20.23#21.31#19.5#3.4#2',
      '.54#17.24#14.#6.30#21.4#3.6','.53#18.24#14.#6.30#22.3#3.6','.53#17.26#13.#5.31#22.12','.53#15.28#13.2#4.31#22.12',
      '.53#14.29#12.38#22.12','.53#14.30#10.39#22.12','.53#13.32#8.40#22.7#3.2','.52#13.33#7.42#7.2#11.8#4.',
      '.52#12.34#4.45#4.6#10.8#5','.52#11.96#7.9#5','.52#10.98#5.9#6','.51#9.101#4.7#7.',
      '.51#8.102#4.7#6.2','.51#8.64#3.46#5.3','.51#7.#3.61#3.47#3.4','.51#7.#3.61#3.54',
      '.51#7.#3.118','.51#7.122','.53#5.122'
    ];
    const svg = document.createElementNS('http://www.w3.org/2000/svg','svg');
    const path = document.createElementNS(svg.namespaceURI,'path');
    svg.setAttribute('viewBox','0 0 180 71');
    svg.setAttribute('aria-hidden','true');
    path.setAttribute('d',rows.map((row,y) => {
      let x = 0, d = '';
      for (const [,kind,length] of row.matchAll(/([#.])(\d*)/g)) {
        const width = Number(length || 1);
        if (kind === '#') d += 'M' + x + ' ' + y + 'h' + width + 'v1h-' + width + 'z';
        x += width;
      }
      return d;
    }).join(''));
    svg.append(path);
    return svg;
  }
  function positionPlaces() {
    if (!terms.classList.contains('cloud-world') || !cloud.open) return;
    const w=terms.clientWidth, h=terms.clientHeight;
    const links=shown();
    const sizes=links.map(link=>[link.offsetWidth,link.offsetHeight]);
    const used=[];
    // The most common places get their geographic point first. Keep any
    // words that cannot fit in the accessible list beneath the outline.
    links.forEach((link,i) => {
      const [width,height] = sizes[i];
      const x=Number(link.dataset.x)*w, y=Number(link.dataset.y)*h;
      // Prefer horizontal text unless turning the whole label keeps it at
      // least one line closer to its point. Measure the unrotated box above.
      let best;
      for (let j=0; j<180; j++) {
        const radius=8*Math.sqrt(j), angle=2.4*j;
        if (best && radius>=best.score) break;
        const cx=x+radius*Math.cos(angle), cy=y+radius*Math.sin(angle);
        for (const vertical of [false,true]) {
          const score=radius+(vertical?height:0);
          if (best && score>=best.score) continue;
          const dx=(vertical?height:width)/2, dy=(vertical?width:height)/2;
          const l=cx-dx, t=cy-dy, r=cx+dx+4, b=cy+dy+3;
          if (!(l>=0 && t>=0 && r<=w && b<=h)) continue;
          if (used.some(a=>r>a.l && b>a.t && l<a.r && t<a.b)) continue;
          best={l,t,r,b,cx,cy,vertical,score};
          break;
        }
      }
      link.classList.toggle('placed',!!best);
      link.classList.toggle('vertical',!!best?.vertical);
      if (!best) return;
      used.push(best);
      link.style.left=(best.cx-width/2)+'px';
      link.style.top=(best.cy-height/2)+'px';
    });
  }
  new ResizeObserver(positionPlaces).observe(terms);
  function filterTerms() {
    // Filtering or changing topic tabs cannot turn a pending or failed
    // request into an empty result and erase the retry action.
    if (!cloudReady) return;
    const query = search.value.trim().toLocaleLowerCase();
    const grouped = activeKind === 'categories';
    const includes = link => link.dataset.name.toLocaleLowerCase().includes(query);
    for (const link of terms.querySelectorAll('a')) {
      link.hidden = !includes(link) || (grouped && link.dataset.type !== 'category');
    }
    for (const link of reserved.children) link.hidden = grouped || !includes(link);
    reserved.hidden = !reserved.querySelector('a:not([hidden])');
    const total = shown().length;
    count.textContent = total.toLocaleString(root.lang);
    if (total || !reserved.hidden) status.replaceChildren();
    else resultsFeedback(status,'No matches',query ? ()=>{
      search.value='';
      filterTerms();
      search.focus({preventScroll:true});
    } : null,'Reset');
    positionPlaces();
  }
  async function loadSaved(signal) {
    if (saved.childElementCount) return;
    const response = await fetch('/api/saved-searches',{signal});
    if (!response.ok) return;
    const data = await response.json();
    if (signal.aborted) return;
    for (const [query,meta] of Object.entries(data)) {
      if (!meta?.name || !query) continue;
      const link = document.createElement('a');
      link.textContent = meta.name;
      link.title = query;
      link.href = pagePath(filteringMap ? '/map' : '/search') + '?' + new URLSearchParams({q:query});
      saved.append(link);
    }
    saved.hidden = !saved.childElementCount;
  }
  async function showCloud(kind,retrying=false) {
    request?.abort();
    cloudReady=false;
    const controller = request = new AbortController();
    const tags = isTopic(kind);
    selectCloudTab(kind);
    terms.classList.toggle('cloud-world',!tags);
    terms.replaceChildren();
    reserved.replaceChildren();
    reserved.hidden = true;
    count.textContent = '';
    caption.textContent = tags ? defaultCaption : cpLabel('Filter by place');
    if (!retrying) search.value = '';
    search.placeholder = cpLabel(tags ? 'Find a tag' : 'Find a place');
    terms.setAttribute('aria-busy','true');
    resultsFeedback(status,'Loading…');
    if (!cloud.open) cloud.showModal();
    search.focus({preventScroll:true});
    const signal=AbortSignal.any([controller.signal,AbortSignal.timeout(15000)]);
    loadSaved(signal).catch(()=>{});
    const params = new URLSearchParams({limit:200});
    if (select?.value) params.set('created_within',select.value);
    if (form.elements.q?.value || watching()) {
      params.set('q',form.elements.q?.value || '');
      if (watching()) params.set('f','watch');
    }
    const url = '/api/pins/' + (tags ? 'tag' : 'place') + '-counts?' + params;
    try {
      const response = await fetch(url,{signal});
      if (!response.ok) throw Error();
      const data = await response.json();
      if (controller.signal.aborted) return;
      const rows = tags ? data : data[kind];
      const fragment = document.createDocumentFragment();
      if (!tags) fragment.append(world());
      for (const item of rows) {
        if (!item.name || !item.count) continue;
        const link = cloudLink(item,tags ? 'tags' : kind);
        if (!link) continue;
        if (item.kind === 'reserved') reserved.append(link);
        else fragment.append(link);
      }
      terms.replaceChildren(fragment);
      cloud.querySelector('.cloud-scroll').scrollTop = 0;
      cloudReady=true;
      filterTerms();
    } catch {
      if (!controller.signal.aborted) {
        resultsFeedback(status,'Unable to load results. Please try again.',()=>showCloud(activeKind,true));
      }
    } finally {
      if (controller===request) terms.removeAttribute('aria-busy');
    }
  }
  for (const link of [...controls.querySelectorAll('[data-cloud]'),bar.querySelector('[data-cloud]')]) {
    link.setAttribute('aria-haspopup','dialog');
    link.addEventListener('click', event => {
      if (event.ctrlKey || event.shiftKey || event.metaKey || event.altKey) return;
      event.preventDefault();
      showCloud(link.dataset.cloud);
    });
  }
  for (const tab of tabs) tab.addEventListener('click', () => {
    const kind = tab.dataset.kind;
    if (kind === activeKind) return;
    if (!isTopic(kind)) return showCloud(kind);
    // Both topic views share the same response and search text.
    selectCloudTab(kind);
    filterTerms();
  });
  search.addEventListener('input',filterTerms);
  cloud.addEventListener('click',event => {
    if (event.target !== cloud) return;
    const r = cloud.getBoundingClientRect();
    if (event.clientX < r.left || event.clientX > r.right || event.clientY < r.top || event.clientY > r.bottom) cloud.close();
  });
  cloud.addEventListener('close', () => request?.abort());

  const today = bar.querySelector('[data-go-today]');
  const dates = document.querySelector('[data-search-results="date"]');
  if (filteringSearch && !dates) today.hidden = true;
  const base = new URL(location.href);
  for (const key of ['pin','around','last_pin_id','from_date_time']) base.searchParams.delete(key);
  if (dates) base.searchParams.delete('offset');
  base.hash = '';
  today.href = base;
  const feed = document.getElementById('timeline');
  function reveal(item) {
    if (feed?.revealItem) feed.revealItem(item);
    else item.scrollIntoView({block:'start'});
  }
  today.addEventListener('click', event => {
    // A past-only search ends before today, and a future-only one starts
    // after it. Return to the nearest edge of those results.
    const day = document.querySelector('#timeline .day.today') ||
      dates?.querySelector('.day.future') || dates?.querySelector('.day:last-of-type');
    if (!day || event.ctrlKey || event.metaKey || event.shiftKey) return;
    event.preventDefault();
    reveal(day);
  });

  const week = bar.querySelector('[data-week-ahead]');
  if (!week || filteringSearch) return;
  let pins = [];
  const visited = new Set();
  const clock = new Intl.DateTimeFormat('sv-SE',{timeZone:zone,year:'numeric',month:'2-digit',day:'2-digit'});
  const slot = pin => document.getElementById('pin-' + pin.id);
  function ahead() {
    let topDay;
    return pins.filter(pin => {
      if (visited.has(pin.id)) return false;
      const card = slot(pin);
      if (card && !card.hidden) return card.getBoundingClientRect().bottom > 56;
      // A yet-unloaded or folded card is not ahead once its day is past.
      topDay ??= visibleDay(feed,56)?.dataset.day || '';
      return pin.day >= topDay;
    });
  }
  function countWeek() {
    if (!pins.length) {
      week.hidden = true;
      return;
    }
    const seen = pins.length - ahead().length;
    const count = (seen ? seen + '/' : '') + pins.length;
    if (!week.hidden && week.lastElementChild.textContent === count) return;
    week.hidden = false;
    week.lastElementChild.textContent = count;
    week.title = week.firstElementChild.textContent + ' · ' + week.dataset.watchedLabel + ' ' + count;
    week.setAttribute('aria-label',week.title);
  }
  let weekRequest, recount;
  async function loadWeek() {
    clearTimeout(recount);
    weekRequest?.abort();
    const request = weekRequest = new AbortController();
    const res = await fetch('/api/pins/week-ahead?tz=' + encodeURIComponent(zone),{signal:request.signal});
    if (!res.ok) return;
    const data = await res.json();
    if (request.signal.aborted) return;
    pins = data.pins.map(pin => ({
      id:pin.id,day:pin.allDay ? pin.utcStartDateTime.slice(0,10) : clock.format(new Date(pin.utcStartDateTime))
    })).sort((a,b) => a.day.localeCompare(b.day));
    countWeek();
  }
  week.addEventListener('click', () => {
    let next = ahead();
    if (!next.length) { visited.clear(); next = pins; }
    if (!next.length) return;
    // Read in visual rather than database order across the staggered columns.
    const visible = next.filter(pin => pin.day===next[0].day && slot(pin)?.getClientRects().length);
    const pin = visible.sort((a,b) => {
      const left=slot(a).getBoundingClientRect(), right=slot(b).getBoundingClientRect();
      return left.top-right.top || left.left-right.left;
    })[0] || next[0];
    visited.add(pin.id);
    const card = slot(pin);
    if (card && (!card.hidden || feed.revealItem)) reveal(card);
    else {
      const target = new URL(base);
      target.searchParams.set('pin',pin.id);
      location.assign(target);
    }
    countWeek();
  });
  let frame = 0, lastY = scrollY;
  function recountLater() {
    if (frame || !pins.length) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      if (scrollY < lastY) {
        for (const pin of pins) {
          if (visited.has(pin.id) && slot(pin)?.getBoundingClientRect().top >= innerHeight) visited.delete(pin.id);
        }
      }
      lastY = scrollY;
      countWeek();
    });
  }
  addEventListener('scroll',recountLater,{passive:true});
  addEventListener('resize',recountLater);
  document.addEventListener('cp-results',recountLater);
  // A remounted card may restore aria-pressed without changing any watch.
  // Refresh once per successful write, including changes to an offscreen pin.
  document.addEventListener('cp-watch-change',() => loadWeek().catch(()=>{}));
  document.addEventListener('cp-pin-change',() => {
    clearTimeout(recount);
    recount = setTimeout(() => loadWeek().catch(()=>{}),1000);
  });
  loadWeek().catch(()=>{});
})();

// Use the private alerts API. Signed-out visitors retain the submit button.
;(() => {
  const input = document.getElementById('site-search');
  if (!input || !document.getElementById('inbox')) return;
  const slot = input.closest('[data-search-slot]');
  const trigger = input.form.querySelector('[type=submit]');
  const params = new URLSearchParams(location.search);
  const query = location.pathname === pagePath('/search') && params.get('f') !== 'watch'
    ? params.get('q')?.trim() : '';
  if (!trigger || !slot) return;
  const title = cpLabel(query ? 'Save this search' : 'Saved searches');
  const api = '/api/search-alerts';
  const panel = document.createElement('div');
  panel.hidden = true;
  panel.className = 'saved-search-menu';
  panel.id = 'saved-search-menu';
  panel.setAttribute('role','dialog');
  panel.setAttribute('aria-label',title);
  slot.append(panel);
  let current, generation = 0;
  function hide(focus) {
    generation++;
    panel.hidden = true;
    trigger.setAttribute('aria-expanded','false');
    if (focus) trigger.focus();
  }
  function button(label) {
    const node = document.createElement('button');
    node.type = 'button';
    node.textContent = cpLabel(label);
    return node;
  }
  function link(label,route) {
    const node = document.createElement('a');
    node.href = pagePath(route);
    node.textContent = label;
    return node;
  }
  function saved(record) {
    current = record;
    trigger.toggleAttribute('data-saved', !!record);
    trigger.title = record ? cpLabel('Saved') : title;
    trigger.setAttribute('aria-label',trigger.title);
  }
  async function load(name) {
    const response = await fetch(api + (name ? '?' + new URLSearchParams({q:name}) : ''),
      {mode:'same-origin',cache:'no-store',redirect:'error',signal:AbortSignal.timeout(15000)});
    if (!response.ok) throw Error();
    return (await response.json()).searches;
  }
  function editor() {
    panel.innerHTML = '<label><span></span><input type="text" maxlength="120"></label><fieldset><legend></legend><label><input type="checkbox"></label><label><input type="checkbox"></label></fieldset><p role="alert" hidden></p><div></div>';
    const label = panel.querySelector('input');
    label.placeholder = query;
    label.value = current?.label || '';
    panel.querySelector('span').textContent = cpLabel('Name (optional)');
    panel.querySelector('legend').textContent = cpLabel('Alert me');
    const [bell,digest] = panel.querySelectorAll('[type=checkbox]');
    bell.checked = current?.notifyBell ?? true;
    digest.checked = current?.notifyDigest ?? true;
    bell.after(cpLabel('In the bell'));
    digest.after(cpLabel('In the Monday email digest'));
    const remove = button('Delete'), cancel = button('Cancel'), save = button('Save');
    const actions = panel.lastElementChild;
    remove.hidden = !current;
    actions.append(remove,cancel,save);
    const error = panel.querySelector('p');
    async function apply(deleting) {
      const ticket = generation;
      save.disabled = remove.disabled = true;
      error.hidden = true;
      try {
        const response = await fetch(deleting ? api + '/' + current.id : api, {
          mode:'same-origin',redirect:'error',method:deleting ? 'DELETE' : 'POST',
          headers:{'Content-Type':'application/json'},
          body:deleting ? undefined : JSON.stringify({query,label:label.value.trim() || null,notifyBell:bell.checked,notifyDigest:digest.checked})
        });
        if (!response.ok) throw Error();
        saved(deleting ? null : await response.json());
        if (ticket === generation) hide(true);
      } catch {
        error.textContent = cpLabel('Unable to save changes. Please try again.');
        error.hidden = false;
      } finally { save.disabled = remove.disabled = false; }
    }
    remove.addEventListener('click', () => apply(true));
    cancel.addEventListener('click', () => hide(true));
    save.addEventListener('click', () => apply(false));
    label.addEventListener('keydown', event => {
      if (event.key === 'Enter' && !event.isComposing) save.click();
    });
    label.focus();
  }
  async function showSaved(content,ticket) {
    resultsFeedback(content,'Loading…');
    try {
      const rows = await load();
      if (ticket !== generation) return;
      if (!rows.length) return resultsFeedback(content,'You have not saved a search yet.');
      content.replaceChildren();
      content.classList.remove('results-feedback');
      for (const row of rows) {
        const item = link(row.label || row.query,'/search?' + new URLSearchParams({q:row.query}));
        if (row.label) {
          const raw = document.createElement('small');
          raw.textContent = row.query;
          item.append(raw);
        }
        content.append(item);
      }
    } catch {
      if (ticket!==generation) return;
      resultsFeedback(content,'Unable to load results. Please try again.',()=>showSaved(content,ticket));
    }
  }
  function open() {
    if (!panel.hidden) return hide(true);
    const ticket = ++generation;
    trigger.setAttribute('aria-expanded','true');
    panel.hidden = false;
    if (query) editor();
    else {
      const content = document.createElement('div');
      const manage = link(cpLabel('Manage saved searches'),'/profile/search-alerts');
      panel.replaceChildren(content,manage);
      showSaved(content,ticket);
    }
    const heading = document.createElement('strong');
    heading.textContent = title;
    panel.prepend(heading);
  }
  function enable() {
    if (!document.getElementById('inbox')) return;
    trigger.type = 'button';
    trigger.dataset.savedToggle = '';
    trigger.setAttribute('aria-label',title);
    trigger.setAttribute('aria-expanded','false');
    trigger.setAttribute('aria-controls',panel.id);
    trigger.setAttribute('aria-haspopup','dialog');
    trigger.title = title;
    trigger.addEventListener('click',open);
    document.addEventListener('keydown', event => {
      if (event.key === 'Escape' && !panel.hidden) {
        event.preventDefault();
        hide(true);
      }
    });
    const outside = event => {
      if (!panel.hidden && !panel.contains(event.target) && !trigger.contains(event.target)) hide(false);
    };
    document.addEventListener('pointerdown',outside);
    document.addEventListener('focusin',outside);
  }
  if (query) load(query).then(rows => {
    if (!document.getElementById('inbox')) return;
    enable();
    trigger.innerHTML = '<svg class="nav-icon" viewBox="0 0 24 24" aria-hidden="true"><path d="m12 2 3.1 6.35 7 1.04-5.05 4.98 1.2 7.04L12 18.1l-6.25 3.31 1.2-7.04L1.9 9.39l7-1.04z"/></svg>';
    saved(rows[0]);
  }).catch(()=>{});
  else enable();
})();

// On the home page reuse the wide rail in the drawer. Elsewhere request the
// same localized HTML only when the phone menu is opened.
;(() => {
  const menu = document.getElementById('site-menu');
  const drawer = menu?.querySelector('[data-drawer-panels]');
  if (!drawer) return;
  const rail = document.querySelector('.timeline-side .panel-highlights, [data-drawer-panels] .panel-highlights');
  const controls = document.querySelector('.timeline-controls');
  const highlights = rail || document.createElement('div');
  highlights.className = 'panel-highlights';
  const mobile = matchMedia('(width < 64rem)');
  const wide = matchMedia('(width >= 80rem)');
  const today = cpLabel('Today').toLocaleLowerCase();

  // Divide the height between panels, counting only whole visible rows. Hide
  // the overflow from keyboard navigation and assistive tech as well.
  function fit() {
    if (!wide.matches || !rail) return;
    const sections = Array.from(highlights.querySelectorAll('section'));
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

  const relative = new Intl.RelativeTimeFormat(document.documentElement.lang);
  const shortRelative = new Intl.RelativeTimeFormat(document.documentElement.lang, {style:'narrow'});
  function updateTimes() {
    const now = new Date();
    const midnight = Date.UTC(now.getFullYear(),now.getMonth(),now.getDate());
    for (const time of highlights.querySelectorAll('time')) {
      const day = time.dataset.allDay === 'true';
      const ms = day ? Date.parse(time.dateTime.slice(0,10)) - midnight : Date.parse(time.dateTime) - now.getTime();
      if (!Number.isFinite(ms)) continue;
      const days = Math.round(ms / 86400000);
      const [n,unit] = Math.abs(days) >= 365 ? [Math.round(days/36.525)/10,'year'] :
        day || Math.abs(ms) >= 86400000 ? [days,'day'] :
        Math.abs(ms) >= 3600000 ? [Math.round(ms/3600000),'hour'] : [Math.round(ms/60000),'minute'];
      const english = document.documentElement.lang === 'en';
      const when = day && !days ? today : relative.format(n,unit);
      time.title = (english ? (ms < 0 ? 'Started ' : 'Starts ') : '') + when;
      const trending = time.parentElement.querySelector('[data-views]');
      time.textContent = trending ? (day && !days ? today : shortRelative.format(n,unit)) : time.title;
      time.toggleAttribute('data-upcoming',ms >= 0);
    }
  }

  function prepareRows() {
    for (const el of highlights.querySelectorAll('[data-views]')) {
      const value = parseInt(el.textContent, 10);
      if (Number.isFinite(value)) {
        el.title = el.textContent;
        el.textContent = el.textContent.replace(/^\d+/, compactViews.format(value));
      }
    }
    // A failed small rendition falls back to the full thumbnail, original,
    // then the server-rendered first letter under the image.
    for (const image of highlights.querySelectorAll('img')) {
      let index = 0;
      function fallback() {
        const src = image.dataset['fallback' + index++];
        if (src) image.src = src;
        else image.remove();
      }
      image.addEventListener('error', fallback);
      if (image.complete && !image.naturalWidth) fallback();
    }

    updateTimes();
  }

  function expand(active) {
    for (const button of highlights.querySelectorAll('h2 button')) {
      const open = button === active;
      button.setAttribute('aria-expanded',String(open));
      button.closest('section').querySelector('ol').hidden = !open;
    }
  }
  highlights.addEventListener('click',event => {
    const button = event.target.closest('h2 button');
    if (button) expand(button.getAttribute('aria-expanded') === 'true' ? null : button);
  });
  function position() {
    if (mobile.matches) drawer.append(highlights);
    else if (rail && controls) controls.after(highlights);
    else highlights.remove();
    for (const section of highlights.querySelectorAll('section')) {
      section.hidden = false;
      const heading = section.querySelector('h2');
      const list = section.querySelector('ol');
      const button = heading.querySelector('button');
      if (mobile.matches && !button) {
        const fold = document.createElement('button');
        fold.type = 'button';
        list.id = heading.id + '-list';
        list.hidden = true;
        fold.setAttribute('aria-controls',list.id);
        fold.setAttribute('aria-expanded','false');
        fold.append(...heading.childNodes);
        heading.append(fold);
      } else if (!mobile.matches && button) {
        button.replaceWith(...button.childNodes);
        list.hidden = false;
      }
      Array.from(list.children).forEach((row,i) => { row.hidden = mobile.matches && i >= 8; });
    }
    fit();
  }
  position();
  mobile.addEventListener('change', position);
  wide.addEventListener('change', position);
  if (rail) {
    prepareRows();
    new ResizeObserver(fit).observe(highlights);
    document.fonts.ready.then(fit);
  }

  const visible = () => !document.hidden && ((mobile.matches && menu.open) || (rail && wide.matches));
  let pending, timer;
  async function refresh(trip) {
    if (!visible()) return;
    pending?.abort();
    const request = pending = new AbortController();
    try {
      const response = await fetch(pagePath('/timeline-highlights'),{
        mode:'same-origin',redirect:'error',cache:'no-store',signal:request.signal
      });
      if (!response.ok) return;
      const template = document.createElement('template');
      template.innerHTML = await response.text();
      const next = template.content.querySelector('.panel-highlights');
      if (!next || request.signal.aborted || !visible()) return;
      const selected = highlights.querySelector('button[aria-expanded=true]')?.parentElement.id || trip?.highlight;
      const scroll = highlights.querySelector('ol:not([hidden])')?.scrollTop;
      const focused = highlights.contains(document.activeElement) ? document.activeElement : null;
      highlights.replaceChildren(...next.children);
      position();
      prepareRows();
      if (selected) {
        const heading = document.getElementById(selected);
        const button = highlights.contains(heading) && heading.querySelector('button');
        if (button) {
          expand(button);
          button.closest('section').querySelector('ol').scrollTop = scroll || 0;
        }
      }
      if (trip?.offset && menu.open && menu.scrollTop < trip.offset) menu.scrollTop = trip.offset;
      if (focused) {
        const target = focused.href
          ? Array.from(highlights.querySelectorAll('a')).find(a=>a.href===focused.href)
          : document.getElementById(focused.parentElement?.id)?.querySelector('button');
        (target || menu.querySelector('[data-close-menu]'))?.focus({preventScroll:true});
      }
    } catch { /* Keep the last good server-rendered list while offline. */ }
  }
  menu.addEventListener('cp-menu-open', event => refresh(event.detail));
  menu.addEventListener('close', () => { if (mobile.matches) pending?.abort(); });
  document.addEventListener('cp-pin-change', () => {
    clearTimeout(timer);
    if (visible()) timer = setTimeout(refresh,600);
  });
  document.addEventListener('cp-live-reconnect',refresh);
  setInterval(() => { if (visible()) updateTimes(); },60000);
})();
