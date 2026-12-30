// Price data is optional. The dated filings, rankings, forecasts and
// evidence links are all present before the market APIs respond.
;(() => {
  const page = document.querySelector('.trade-page');
  if (!page) return;
  const lang = document.documentElement.lang;
  const pct = new Intl.NumberFormat(lang,{style:'percent',maximumFractionDigits:1,signDisplay:'exceptZero'});
  const labelDate = new Intl.DateTimeFormat(lang,{month:'short',day:'numeric',timeZone:'UTC'});
  const valid = s => /^[A-Z][A-Z0-9.\-]{0,11}$/.test(s);
  const prefix = location.pathname.split('/trades')[0];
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
    const target = event.target.closest('[data-trade-ticker]');
    if (target===last) return;
    last=target;
    for (const item of page.querySelectorAll('.trade-lit')) item.classList.remove('trade-lit');
    if (!target) return;
    const s = target.dataset.tradeTicker;
    for (const el of page.querySelectorAll('[data-trade-ticker="'+CSS.escape(s)+'"]')) el.classList.add('trade-lit');
  }
  page.addEventListener('pointerover',highlight);
  page.addEventListener('focusin',highlight);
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
  const today = Date.parse(new Date().toISOString().slice(0,10));
  for (const head of page.querySelectorAll('[data-weekday]')) {
    const d=Date.parse(head.dataset.weekday);
    if (!Number.isFinite(d)) continue;
    const delta=(d-today)/86400000;
    head.textContent = delta>=-1 ? relative.format(delta,'day') : weekday.format(d);
    head.parentElement.querySelector('time').textContent=labelDate.format(d);
  }
  const form = page.querySelector('.own-symbols');
  const ownList = page.querySelector('[data-own-symbols]');
  const own = Array.from(page.querySelectorAll('[data-remove-ticker]'),b=>b.dataset.removeTicker);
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
    const fresh = [...new Set(input.value.toUpperCase().split(/[\s,]+/).map(s=>s.replace(/^\$/,'')).filter(s=>s&&!own.includes(s)))];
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
  const ranks = [...page.querySelectorAll('.trade-rank section')];
  const symbols = [...new Set([...own,...ranks.flatMap(el=>Array.from(el.querySelectorAll('[data-trade-ticker]'),a=>a.dataset.tradeTicker).slice(0,50))])].filter(valid);
  if (!symbols.length) return;
  const host=page.querySelector('.volume-panels');
  host.hidden=false;
  const sides = host.querySelectorAll('[data-volume-list]');
  const tableHead=['Stock','Day','Change','Volume','Since','Up / down','Streak'];
  function render(list,stocks,up,loading,unavailable) {
    const sorted=stocks.map(s=>({...s,days:s.days.filter(d=>(d.change>0)===up)})).filter(s=>s.days.length)
      .sort((a,b)=>Number(own.includes(b.symbol))-Number(own.includes(a.symbol)) ||
        b.days[0].day.localeCompare(a.days[0].day) || b.days[0].multiple-a.days[0].multiple);
    list.replaceChildren();
    if (sorted.length) {
      const table=document.createElement('table');
      const head=table.createTHead().insertRow();
      for (const label of tableHead) {const th=document.createElement('th');th.textContent=label;head.append(th);}
      const body=table.createTBody();
      for (const stock of sorted) {
        const d=stock.days[0];
        const row=body.insertRow();
        const cell=row.insertCell(),link=anchor(stock.symbol);
        if (own.includes(stock.symbol)) link.classList.add('trade-own');
        cell.append(link);
        if (stock.days.length>1) cell.append(' · '+stock.days.length+'d');
        const values=[labelDate.format(new Date(d.day)),pct.format(d.change),d.multiple.toFixed(1)+'×',pct.format(d.sinceChange),d.up+' / '+d.down,stock.trend ? (stock.trend.dir==='up'?'↑ ':'↓ ')+stock.trend.days:'—'];
        values.forEach(value=>row.insertCell().textContent=value);
      }
      list.append(table);
    }
    if (loading || unavailable || !sorted.length) {
      const msg=document.createElement('p');
      msg.setAttribute('role','status');
      msg.textContent=loading?'Checking volume…':unavailable?'Some price histories are unavailable.':'No qualifying stocks in this period.';
      list.append(msg);
    }
  }
  async function volume() {
    let stocks=[],unavailable=false;
    sides.forEach((el,i)=>render(el,stocks,!i,true,false));
    for(let i=0;i<symbols.length;i+=20){
      try{
        const data=await prices(symbols.slice(i,i+20),days);
        stocks.push(...data.stocks);
        unavailable ||= !!data.unchecked.length;
      }catch{unavailable=true;break;}
      sides.forEach((el,j)=>render(el,stocks,!j,true,false));
    }
    sides.forEach((el,i)=>render(el,stocks,!i,false,unavailable));
    if (unavailable) {
      const retry=document.createElement('button');
      retry.textContent='Retry';
      retry.onclick=()=>{retry.remove();volume();};
      host.append(retry);
    }
  }
  volume();
})();
