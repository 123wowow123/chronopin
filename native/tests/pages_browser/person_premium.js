;(() => {
  document.head.insertAdjacentHTML('beforeend','<meta name="viewport" content="width=device-width,initial-scale=1">');
  document.body.innerHTML='<main id="content"><div class="results topic-page person-topic"><section id="premium-trades" class="person-section"><div data-portfolio="fixture" data-person="Reader" data-premium-url="/premium"></div></section></div></main>';
  window.box = document.querySelector('[data-portfolio]');
  box.dataset.labels = JSON.stringify(window.copy);
  window.requests = [];
  window.okRequest = ([path,o]) => path === '/api/traders/fixture' && o.cache === 'no-store' &&
    o.credentials === 'same-origin' && o.redirect === 'error' && o.mode === 'same-origin' && o.method === 'GET';
  window.fetch = (path,o) => new Promise(resolve => {
    requests.push([path,o]);
    window.reply=(body,status=200) => resolve(new Response(JSON.stringify(body),{status}));
  });
  window.restore = () => {
    dispatchEvent(new PageTransitionEvent('pagehide',{persisted:true}));
    if (box.textContent.includes('private text')) throw Error('stale positions');
    dispatchEvent(new PageTransitionEvent('pageshow',{persisted:true}));
  };
  const row = {traderSlug:'fixture',action:'buy',instrument:'stock',ticker:'AAA',tradeDate:'2026-01-02',
    estimatedPnlPercent:5,maxGainPercent:17,maxDrawdownPercent:-7,entryPrice:11,lastPrice:11.55,
    summary:'private text <img src=x>',sourceTitle:'Filing',sourceUrl:'https://example.org/filing'};
  window.moves = {locked:false,count:4,averagePnlPercent:3.4,positions:[
    row,{...row,ticker:'BBB',tradeDate:'2026-01-01',estimatedPnlPercent:15,maxGainPercent:24,maxDrawdownPercent:-4},
    {...row,ticker:'CCC',action:'sell',instrument:'put',strikePrice:30,expirationDate:'2026-04-20',estimatedPnlPercent:-9},
    {...row,ticker:'DDD',estimatedPnlPercent:null,sourceUrl:'javascript:bad',summary:'unbroken'.repeat(40)}
  ]};
  window.checkMoves = () => {
    const select=box.querySelector('select');
    if (box.querySelector('img') || box.querySelectorAll('a[rel="noopener noreferrer"]').length!==3) return 'unsafe content';
    if (box.querySelectorAll('section').length!==3 || !box.textContent.includes('$30.00') ||
        !box.textContent.includes('+3.4%') || !box.textContent.includes('2026-04-20')) return 'groups';
    for(const [key,first] of Object.entries({newest:'AAA',oldest:'BBB',best:'BBB',worst:'AAA',peak:'BBB',drawdown:'AAA'})){
      select.value=key; select.dispatchEvent(new Event('change'));
      if (!box.querySelector('li b').textContent.includes(first)) return key;
    }
    const [first,second]=box.querySelectorAll('.portfolio-columns section');
    if ((innerWidth>=1024)!==(first.offsetTop===second.offsetTop)) return 'columns';
    if(document.documentElement.scrollWidth>innerWidth+1)return 'overflow';
    return 'ok';
  };
})();
