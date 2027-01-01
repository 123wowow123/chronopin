// Price data is optional. The dated filings, rankings, forecasts and
// evidence links are all present before the market APIs respond.
;(() => {
  const page = document.querySelector('.trade-page');
  if (!page) return;
  // The high-volume panels above the filing list fill in asynchronously.
  // Keep a dated link in view until the reader starts navigating.
  const target = /^#trades-\d{4}-\d\d-\d\d$/.test(location.hash)
    && document.getElementById(location.hash.slice(1));
  const overview = page.querySelector('.trade-overview');
  if (target && overview && window.ResizeObserver) {
    const controller = new AbortController();
    const observer = new ResizeObserver(() => target.scrollIntoView({block:'start',behavior:'instant'}));
    const stop = () => {
      observer.disconnect();
      controller.abort();
      clearTimeout(timeout);
    };
    const timeout = setTimeout(stop,15000);
    for (const event of ['pointerdown','touchstart','wheel','keydown','hashchange','pagehide']) {
      window.addEventListener(event,stop,{passive:true,signal:controller.signal});
    }
    observer.observe(overview);
  }
  const lang = document.documentElement.lang || undefined;
  const pct = new Intl.NumberFormat(lang,{style:'percent',maximumFractionDigits:1,signDisplay:'exceptZero'});
  const labelDate = new Intl.DateTimeFormat(lang,{month:'short',day:'numeric',timeZone:'UTC'});
  const valid = s => typeof s === 'string' && /^[A-Z][A-Z0-9.-]{0,9}$/.test(s);
  const normalize = s => s.trim().replace(/^\$/,'').toUpperCase();
  const prefix = location.pathname.match(/^(.*?)\/(?:notifications\/)?trades\/?$/)?.[1] || '';
  const anchor = (s) => {
    const link = document.createElement('a');
    link.textContent = link.dataset.tradeTicker = s;
    link.href = prefix+'/search?q=ticker%3A'+encodeURIComponent(s);
    return link;
  };
  const get = async (url,options) => {
    const response = await fetch(url,{mode:'same-origin',signal:AbortSignal.timeout(45000),...options});
    if (!response.ok) throw Error();
    return response.json();
  };
  let last;
  function highlight(event) {
    const target = event.type === 'focusout' || event.type === 'pointerleave'
      ? null : event.target.closest('[data-trade-ticker]');
    if (event.type==='focusin' && target && !target.matches(':focus-visible')) return;
    if (target===last) return;
    last=target;
    for (const item of page.querySelectorAll('.trade-lit')) item.classList.remove('trade-lit');
    if (!target) return;
    const s = target.dataset.tradeTicker;
    for (const el of page.querySelectorAll('[data-trade-ticker="'+CSS.escape(s)+'"]')) el.classList.add('trade-lit');
  }
  page.addEventListener('pointerover',highlight);
  page.addEventListener('focusin',highlight);
  page.addEventListener('focusout',highlight);
  page.addEventListener('pointerleave',highlight);

  async function history() {
    const groups = new Map();
    for (const row of page.querySelectorAll('[data-side][data-known]')) {
      const s=row.querySelector('[data-trade-ticker]').dataset.tradeTicker;
      if (!valid(s)) continue;
      if (!groups.has(s)) groups.set(s,[]);
      groups.get(s).push(row);
    }
    const queue = [...groups];
    const score = () => {
      for (const box of page.querySelectorAll('[data-score]')) {
        const graded = Array.from(page.querySelectorAll('[data-side="'+box.dataset.score+'"][data-hit]'));
        const hits = graded.filter(row=>row.dataset.hit==='true').length;
        box.querySelector('dd').textContent=graded.length?Math.round(hits/graded.length*100)+'%':'–';
        box.querySelector('span').textContent=hits+' of '+graded.length+' went the predicted way';
      }
    };
    async function worker() {
      while (queue.length) {
        const [symbol,rows] = queue.shift();
        try {
          const res = await get('/api/stocks/'+encodeURIComponent(symbol));
          const closes = res.closes.filter(b=>Number.isFinite(b.close)&&b.close>0).sort((a,b)=>a.day.localeCompare(b.day));
          for (const row of rows) {
            const week = row.closest('[data-week]');
            const before = closes.findLast(b=>b.day<=row.dataset.known && b.day<=row.dataset.sunday);
            const after = closes.findLast(b=>b.day<=row.dataset.sunday);
            if (!before || !after || after.day<=before.day || after.day<week.dataset.week) continue;
            const move = after.close/before.close-1;
            const actual = row.querySelector('[data-actual]');
            actual.textContent = pct.format(move);
            if (week.dataset.open==='true') continue;
            const hit = row.dataset.side==='bullish'?move>0:move<0;
            row.dataset.hit=String(hit);
            const result=document.createElement('b');
            result.className=hit?'buy':'sell';
            result.textContent=hit?' Right':' Wrong';
            actual.append(result);
          }
          score();
        } catch { /* Missing prices are left out of both denominators. */ }
      }
    }
    await Promise.all(Array.from({length:3},worker));
    score();
  }
  if (page.classList.contains('history')) { history(); return; }

  const relative = new Intl.RelativeTimeFormat(lang,{numeric:'auto'});
  const weekday = new Intl.DateTimeFormat(lang,{weekday:'long',timeZone:'UTC'});
  const now = new Date();
  const today = Date.UTC(now.getFullYear(),now.getMonth(),now.getDate());
  for (const head of page.querySelectorAll('[data-weekday]')) {
    const d=Date.parse(head.dataset.weekday);
    if (!Number.isFinite(d)) continue;
    const delta=(d-today)/86400000;
    head.textContent = delta>=-1 ? relative.format(delta,'day') : weekday.format(d);
    head.parentElement.querySelector('time').textContent=labelDate.format(d);
  }
  const form = page.querySelector('.own-symbols');
  const ownList = page.querySelector('[data-own-symbols]');
  const own = Array.from(page.querySelectorAll('[data-remove-ticker]'),b=>normalize(b.dataset.removeTicker)).filter(valid);
  const input=form.querySelector('input');
  const status=form.querySelector('[role=status]');
  form.hidden=false;
  const days=Math.min(84,Number(page.dataset.tradeDays));
  const prices = (symbols,n) => get('/api/trades/high-volume?days='+n+'&symbols='+encodeURIComponent(symbols.join(',')));
  function busy(on) {
    for (const b of page.querySelectorAll('.own-symbols button,[data-remove-ticker]')) b.disabled=on;
  }
  form.addEventListener('submit',async e=>{
    e.preventDefault();
    const fresh = [...new Set(input.value.split(/[\s,]+/).map(normalize).filter(s=>s&&!own.includes(s)))];
    if (!fresh.length || !fresh.every(valid)) {status.textContent='Enter a new ticker symbol.';return;}
    if (own.length+fresh.length>20) {status.textContent='Up to 20 tickers.';return;}
    if (!ownList) {
      try {sessionStorage.setItem('pending-trade-symbols',fresh.join(' '));} catch {}
      location.assign(prefix+'/login?redirect='+encodeURIComponent(location.pathname+location.search));
      return;
    }
    busy(true);
    status.textContent='Checking prices…';
    try {
      const result=await prices(fresh,1);
      if (result.unchecked.length) {status.textContent='No price data for '+result.unchecked.join(', '); return;}
      await get('/api/own-tickers',{method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify({symbols:fresh})});
      location.reload();
    } catch {status.textContent='Unable to add tickers. Please try again.';}
    finally {busy(false);}
  });
  if (ownList) {
    try {
      const pending=sessionStorage.getItem('pending-trade-symbols');
      if (pending) {sessionStorage.removeItem('pending-trade-symbols');input.value=pending;}
    } catch {}
    ownList.addEventListener('click',async e=>{
      const s=e.target.closest('[data-remove-ticker]')?.dataset.removeTicker;
      if (!s) return;
      busy(true);
      try {
        await get('/api/own-tickers?symbol='+encodeURIComponent(s),{method:'DELETE'});
        location.reload();
      } catch {status.textContent='Unable to remove ticker.';busy(false);}
    });
    for (const link of page.querySelectorAll('[data-trade-ticker]')) if (own.includes(link.dataset.tradeTicker)) link.classList.add('trade-own');
  }
  const host = page.querySelector('.volume-panels');
  if (!host) return;
  const wide = matchMedia('(min-width:64rem)');
  const warnings = new Map();
  const ranks = Array.from(page.querySelectorAll('.trade-rank section'), section =>
    Array.from(section.querySelectorAll('[data-trade-ticker]'),link=>{
      const symbol = normalize(link.dataset.tradeTicker);
      const warning = link.parentElement.querySelector('.trade-warning');
      if (warning) warnings.set(symbol,warning);
      return symbol;
    }).filter(valid));
  // The server leaves long lists in independent disclosures without JS.
  // Enhance those lists into one shared button while keeping the full ranking
  // available to the price check, independent of the visible row count.
  const rankBox = page.querySelector('.trade-rank');
  const groups = [];
  for (const section of rankBox.querySelectorAll('section')) {
    const list = section.querySelector('ol');
    const more = section.querySelector('details');
    if (!list) continue;
    if (more) {
      list.append(...more.querySelectorAll('li'));
      more.remove();
    }
    groups.push([...list.children]);
  }
  const rankButton = node('button','Show more','rank-more');
  rankButton.type = 'button';
  rankButton.setAttribute('aria-expanded','false');
  rankBox.append(rankButton);
  function showRanks() {
    const max = wide.matches ? 18 : 25;
    const expanded = rankButton.getAttribute('aria-expanded') === 'true';
    rankButton.hidden = groups.every(rows=>rows.length<=max);
    rankButton.textContent = expanded ? 'Show less' : 'Show more';
    for (const rows of groups) rows.forEach((row,i)=>{
      row.hidden = !expanded && i >= max && !row.querySelector('.trade-own');
    });
  }
  rankButton.onclick = ()=>{
    rankButton.setAttribute('aria-expanded',String(rankButton.getAttribute('aria-expanded')!=='true'));
    showRanks();
  };
  const headings = ['Stock','Day','Change','Volume','Since %','Up / down','Above 200W','This week','Streak','Searches'];
  const shown = 8;
  const weekPct = new Intl.NumberFormat(lang,{style:'percent',maximumFractionDigits:0,signDisplay:'exceptZero'});
  const times = new Intl.NumberFormat(lang,{minimumFractionDigits:1,maximumFractionDigits:1});
  const localDate = new Intl.DateTimeFormat(lang,{month:'short',day:'numeric'});
  const amount = (n,format=pct) => Number.isFinite(n) ? format.format(n) : '—';
  const tone = n => n > 0 ? 'buy' : n < 0 ? 'sell' : 'neutral';
  const progress = document.createElement('div');
  progress.className = 'volume-progress';
  progress.setAttribute('role','status');
  host.append(progress);

  function node(tag,text,cls) {
    const el = document.createElement(tag);
    if (text != null) el.textContent = text;
    if (cls) el.className = cls;
    return el;
  }
  function sparkline(symbol,values) {
    if (!Array.isArray(values) || !values.length || !values.every(Number.isFinite)) return '—';
    const link = node('a',null,'volume-interest');
    link.href = 'https://trends.google.com/trends/explore?q=' + encodeURIComponent(symbol+' stock') + '&geo=US&date=now%207-d';
    link.target = '_blank';
    link.rel = 'noopener noreferrer';
    link.title = symbol + ' search interest now ' + values.at(-1) + ' of 100';
    const svgNode = (tag,attrs) => {
      const el = document.createElementNS('http://www.w3.org/2000/svg',tag);
      for (const [key,value] of Object.entries(attrs)) el.setAttribute(key,value);
      return el;
    };
    const points = values.map((value,i)=>[
      (1.5 + 53*i/Math.max(1,values.length-1)).toFixed(1),
      (14.5 - Math.max(0,Math.min(100,value))*.13).toFixed(1)
    ]);
    const svg = svgNode('svg',{role:'img','aria-label':link.title,viewBox:'0 0 56 16',width:56,height:16});
    svg.append(svgNode('polyline',{points:points.join(' ')}),svgNode('circle',{cx:points.at(-1)[0],cy:points.at(-1)[1],r:1.75}));
    link.append(svg);
    return link;
  }
  // Both directions share cached results. Only ask for rows the reader can
  // see, and keep optional interest failures independent of price history.
  const interest = new Map();
  let reading = false;
  async function showInterest() {
    if (reading) return;
    reading = true;
    try {
      while (true) {
        const unread = new Set();
        for (const cell of host.querySelectorAll('[data-interest]:empty')) {
          const symbol = cell.dataset.interest;
          if (interest.has(symbol)) cell.append(sparkline(symbol,interest.get(symbol)));
          else unread.add(symbol);
        }
        if (!unread.size) return;
        const batch = [...unread].slice(0,8);
        let series;
        try {
          ({series} = await get('/api/trades/search-interest?symbols='+encodeURIComponent(batch.join(','))));
        } catch { /* Unavailable interest uses a dash. */ }
        for (const symbol of batch) interest.set(symbol,series?.[symbol] ?? null);
      }
    } finally { reading = false; }
  }
  function weekly(week) {
    const cell = node('td');
    const forecast = node('span',Number.isFinite(week?.predicted) ? amount(week.predicted/100,weekPct) : '—','volume-forecast');
    const revised = Number.isFinite(week?.latestPredicted) && Number.isFinite(Date.parse(week.updatedAt))
      ? 'Updated prediction (' + localDate.format(new Date(week.updatedAt)) + ') ' + amount(week.latestPredicted/100,weekPct)
      : '';
    const note = [revised,week?.reason].filter(Boolean).join('\n');
    if (note) {
      forecast.title = note;
      forecast.tabIndex = 0;
      forecast.setAttribute('aria-description',note);
    }
    cell.append(forecast,' / ',node('span',amount(week?.actual,weekPct),tone(week?.actual)));
    return cell;
  }
  function addRow(body,stock) {
    const {symbol,trend,aboveWeekly,week,hits} = stock;
    const day = hits[0];
    const row = body.insertRow();
    const cell = node('th');
    cell.scope = 'row';
    const link = anchor(symbol);
    if (own.includes(symbol)) link.classList.add('trade-own');
    if (hits.length < stock.days.length) {
      row.classList.add('trade-both');
      link.title = 'Listed in both the bullish and bearish panels';
    }
    if (last?.dataset.tradeTicker === symbol) link.classList.add('trade-lit');
    cell.append(link);
    if (warnings.has(symbol)) cell.append(warnings.get(symbol).cloneNode(true));
    if (hits.length>1) {
      const count = node('small',hits.length+' days');
      count.title = hits.map(hit=>labelDate.format(new Date(hit.day))).join(', ');
      cell.append(count);
    }
    const moves = node('td');
    moves.title = day.up+' days up, '+day.down+' days down';
    moves.setAttribute('aria-label',moves.title);
    moves.append(node('span','▲'+day.up,tone(day.up)),' ',node('span','▼'+day.down,tone(-day.down)));
    const streak = node('td');
    if (trend) {
      const rising = trend.dir === 'up';
      streak.title = (rising?'Up ':'Down ')+trend.days+'d in a row';
      streak.setAttribute('aria-label',streak.title);
      streak.className = rising?'buy':'sell';
      if (trend.days < 3) streak.classList.add('volume-short');
      streak.textContent = (rising?'▲':'▼')+trend.days;
    }
    const searches = node('td');
    searches.dataset.interest = symbol;
    if (interest.has(symbol)) searches.append(sparkline(symbol,interest.get(symbol)));
    row.append(cell,node('td',labelDate.format(new Date(day.day))),node('td',amount(day.change),tone(day.change)),
      node('td',times.format(day.multiple)+'×'),node('td',amount(day.sinceChange),tone(day.sinceChange)),moves,
      node('td',amount(aboveWeekly),tone(aboveWeekly)),weekly(week),streak,searches);
  }
  function makeTable() {
    const table = node('table');
    const head = table.createTHead().insertRow();
    for (const label of headings) {
      const th = node('th',label);
      th.scope = 'col';
      head.append(th);
    }
    return table;
  }
  const panels = Array.from(host.querySelectorAll('[data-volume-list]'),(list,i)=>{
    const button = node('button','Show more','volume-more');
    button.type = 'button';
    button.hidden = true;
    button.setAttribute('aria-controls',list.id);
    button.setAttribute('aria-expanded','false');
    button.onclick = ()=>{
      const expanded = button.getAttribute('aria-expanded') !== 'true';
      button.setAttribute('aria-expanded',String(expanded));
      button.textContent = expanded?'Show less':'Show more';
      paint();
    };
    list.after(button);
    return {list,button,up:i===0};
  });
  function render({list,button,up},results,loading,checked) {
    const sorted = results.map(s=>({...s,hits:s.days.filter(d=>(d.change>0)===up)})).filter(s=>s.hits.length)
      .sort((a,b)=>Number(own.includes(b.symbol))-Number(own.includes(a.symbol)) ||
        b.hits[0].day.localeCompare(a.hits[0].day) || b.hits[0].multiple-a.hits[0].multiple);
    button.hidden = sorted.length <= shown;
    if (!sorted.length && !loading) {
      list.removeAttribute('aria-busy');
      const msg = node('p',checked?'None of these stocks in this period.':'No price histories available.');
      msg.setAttribute('role','status');
      list.replaceChildren(msg);
      return;
    }
    const table = makeTable();
    const body = table.createTBody();
    if (sorted.length) {
      list.removeAttribute('aria-busy');
      const rows = button.getAttribute('aria-expanded')==='true' ? sorted : sorted.slice(0,shown);
      for (const stock of rows) addRow(body,stock);
    } else {
      list.setAttribute('aria-busy','true');
      table.setAttribute('aria-hidden','true');
      for (let i=0;i<shown;i++) {
        const row = body.insertRow();
        for (const _ of headings) row.insertCell().append(node('span',null,'volume-placeholder'));
      }
    }
    const scroll = list.scrollLeft;
    const active = list.contains(document.activeElement) ? document.activeElement : null;
    const focused = active?.closest('tr')?.querySelector('[data-trade-ticker]')?.dataset.tradeTicker;
    list.replaceChildren(table);
    if (focused) {
      const row = table.querySelector('[data-trade-ticker="'+CSS.escape(focused)+'"]')?.closest('tr');
      const next = row?.querySelector(active.matches('.volume-forecast') ? '.volume-forecast' :
        active.matches('.volume-interest') ? '.volume-interest' : '[data-trade-ticker]');
      next?.focus({preventScroll:true});
    }
    list.scrollLeft = scroll;
  }

  // Unchecked and failed symbols can be retried independently. A null result
  // means the provider checked a stock but found no qualifying day.
  const stocks = new Map(), failed = new Set();
  let symbols = [], running = false;
  function paint() {
    const results = symbols.map(s=>stocks.get(s)).filter(Boolean);
    const loading = symbols.some(s=>!stocks.has(s) && !failed.has(s));
    const checked = symbols.some(s=>stocks.has(s));
    for (const panel of panels) render(panel,results,loading,checked);
    showInterest();
    progress.replaceChildren();
    if (loading) {
      const count = symbols.filter(s=>stocks.has(s) || failed.has(s)).length;
      progress.textContent='Checking volume… '+count+' / '+symbols.length;
      return;
    }
    const missing = symbols.filter(s=>failed.has(s));
    if (!missing.length) return;
    progress.append('Price history unavailable for '+missing.slice(0,4).join(', ')+(missing.length>4?' and '+(missing.length-4)+' more':'')+'. ');
    const retry = node('button','Retry');
    retry.type = 'button';
    retry.onclick = ()=>{
      for (const symbol of missing) failed.delete(symbol);
      volume();
    };
    progress.append(retry);
  }
  async function volume() {
    paint();
    if (running) return;
    running = true;
    try {
      while (true) {
        const batch = symbols.filter(s=>!stocks.has(s) && !failed.has(s)).slice(0,12);
        if (!batch.length) break;
        try {
          const data = await prices(batch,days);
          const hits = new Map(data.stocks.map(stock=>[stock.symbol,stock]));
          for (const symbol of batch) {
            if (data.unchecked.includes(symbol)) failed.add(symbol);
            else stocks.set(symbol,hits.get(symbol) || null);
          }
        } catch { for (const symbol of batch) failed.add(symbol); }
        paint();
      }
    } finally { running = false; }
  }
  function resizePanels() {
    showRanks();
    const limit = wide.matches ? 50 : 25;
    symbols = [...new Set([...own,...ranks.flatMap(list=>list.slice(0,limit))])];
    host.hidden = !symbols.length;
    if (symbols.length) volume();
  }
  wide.addEventListener('change',resizePanels);
  resizePanels();
})();
