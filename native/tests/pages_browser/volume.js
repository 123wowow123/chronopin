// Runs on about:blank. Only the fixture can answer requests in this test.
(() => {
  document.documentElement.lang = 'en';
  const panels = ['buy','sell'].map(side =>
    '<section class="'+side+'"><h2>'+side+'</h2><div data-volume-list id="volume-'+side+'-list"></div></section>');
  const tickers = Array.from({length:51},(_,n)=>'T'+String(n).padStart(2,'0'));
  // The invalid entries must be discarded before choosing a screen's limit.
  const links = ['ABCDEFGHIJK','BAD/NAME',...tickers].map(symbol =>
    '<li><a href="#rank" data-trade-ticker="'+symbol+'">'+symbol+'</a></li>');
  document.body.innerHTML = '<main class="trade-page disclosures" data-trade-days="28">'+
    '<form class="own-symbols" hidden><input><button>Add</button><span role="status"></span></form>'+
    '<div data-own-symbols><button data-remove-ticker="BRK.B">Remove</button></div>'+
    '<div class="trade-overview"><div class="trade-rank"><section><ol>'+links.join('')+'</ol></section>'+
    '<section><ol><li><a href="#own" data-trade-ticker="BRK.B">BRK.B</a>'+
    '<span class="trade-warning" title="Possible conflict of interest · Energy">⚠</span></li></ol></section></div>'+
    '<div class="volume-panels" hidden>'+panels.join('')+'</div></div></main>';
  const day = {day:'2026-04-20',change:.042,multiple:2.5,sinceChange:-.03,up:2,down:3};
  const both = [day,{...day,day:'2026-04-18',change:-.07},{...day,day:'2026-04-16'}];
  const week = {predicted:4,latestPredicted:5,actual:-.02,updatedAt:'2026-04-20T13:00:00Z',reason:'New output <strong>up</strong>'};
  const stock = symbol => symbol==='BRK.B'
    ? {symbol,days:both,aboveWeekly:.25,trend:{dir:'up',days:4},week}
    : {symbol,days:[day],aboveWeekly:null,trend:{dir:'down',days:1},week:{}};
  const response = data => ({ok:true,json:async()=>data});
  const log = window.volumeFixture = {phase:0,prices:[[],[],[]],searches:[],unexpected:[]};
  window.fetch = async raw => {
    const url = new URL(raw,'https://fixture.invalid/');
    const batch = url.searchParams.get('symbols')?.split(',') || [];
    if (url.pathname==='/api/trades/high-volume' && url.searchParams.get('days')==='28') {
      log.prices[log.phase].push(batch);
      if (log.phase===0 && batch.includes('BRK.B')) return {ok:false,status:503};
      if (log.phase<2 && batch.includes('T11')) throw Error('Network failure');
      if (log.phase<2 && batch.includes('T24')) return response({stocks:[],unchecked:batch});
      return response({stocks:batch.map(stock),unchecked:[]});
    }
    if (url.pathname==='/api/trades/search-interest') {
      log.searches.push(batch);
      if (!batch.includes('BRK.B')) throw Error('Unavailable search interest');
      return response({series:{'BRK.B':[0,20,100,80]}});
    }
    log.unexpected.push(raw);
    throw Error('Unexpected route');
  };
})();
