// Paste into javascript_tool on a yelp.com tab (claude-in-chrome). Pace is deliberate: Yelp 403s fast bursts.
// 1. window.P = { "<venueId>": ["<yelp-slug>", ["<menu item>", ...], <first photo offset, optional>], ... }   (drop packaged drinks
//    first). Give an offset (a multiple of 30, e.g. 240) when an earlier pass already read the first pages of that gallery.
//    List each item under several search names that all map back to it: the menu name, its English translation
//    ("Camaron A La Plancha Tacos" -> "grilled shrimp tacos"), and its menu-description ingredients for house names
//    ("New York taco" -> "Angus beef taco"). Run it once per Yelp listing at the same address (find them with Yelp
//    search by name; one business can have unrelated slugs such as kikos-place-seafood-san-diego and kikos-place-san-diego-15).
// 2. paste this file; poll window.PR2 ({done, stop, err, note, fin}); calls over 45 s time out so the loop runs un-awaited.
//    Finished venues are saved to localStorage.cpR and skipped on a re-paste, so a lost tab or a stop loses nothing
//    (localStorage.removeItem('cpR') before a new region). Gateway errors (5xx) are retried; 403/429 stop the run.
// 3. dump: document.body.innerHTML='<pre id=o></pre>'; o.textContent = Object.entries(R).filter(([k,v])=>Object.keys(v.m).length)
//      .map(([k,v])=>k+'|'+v.slug+'|'+Object.entries(v.m).map(([i,[p,c]])=>i+'='+p+'~~'+c).join(';;')).join('\n')
//    then read it with get_page_text. Review the captions: drop any that name a different or several dishes, then
//    remove the '~~caption' parts and save as the dump file for download.py / apply.py.
const SW = new Set('the and with a of de la el en y al in on for pc add plus gf v our served du des le'.split(' '));
window.toks = s => (s.toLowerCase().normalize('NFD').replace(/[̀-ͯ]/g, '').replace(/\([^)]*\)/g, ' ').replace(/[^a-z0-9 ]/g, ' ')
  .split(/\s+/).filter(w => w && !SW.has(w) && !/^\d+$/.test(w)).map(w => (w.length > 3 && w.endsWith('s') && !w.endsWith('ss') ? w.slice(0, -1) : w)));
window.saved = () => { try { return JSON.parse(localStorage.getItem('cpR') || '{}'); } catch { return {}; } }; // no localStorage under the unit test
window.R = window.saved(); window.PR2 = { done: 0, stop: false, cur: '', note: '' };
// worker timers: Chrome throttles page timers while the window is covered
window.tw = window.tw || (typeof Worker === 'undefined' ? { postMessage: m => setTimeout(() => window.tw.onmessage({ data: m[0] }), m[1]) } : new Worker(URL.createObjectURL(new Blob(['onmessage=e=>setTimeout(()=>postMessage(e.data[0]),e.data[1])'], { type: 'text/javascript' }))));
window.tw.waits = {}; window.tw.wid = window.tw.wid || 0;
window.tw.onmessage = e => { window.tw.waits[e.data](); delete window.tw.waits[e.data]; };
window.sl = ms => new Promise(r => { window.tw.waits[++window.tw.wid] = r; window.tw.postMessage([window.tw.wid, ms]); });
window.photoCaption = (business, alt) => {
  const prefix = new RegExp('^' + business.trim().split(/\s+/).map(part => part.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('\\s+') + '\\s+-\\s+', 'i');
  const matched = alt.match(prefix);
  return matched ? alt.slice(matched[0].length).split(' - ')[0] : null;
};
window.getPh = async (slug, from = 0) => {
  const seen = {};
  let fails = 0;
  for (let s = from; s <= 1500; s += 30) { // every page: some trucks have 1,000+ photos
    if (window.PR2.stop) break;
    let r; try { r = await fetch('/biz_photos/' + slug + '?tab=food&start=' + s); } catch (e) { r = { status: 599 }; }
    if (r.status >= 500 && ++fails <= 2) { await window.sl(45000); s -= 30; continue; } // gateway timeout: retry the same page
    if (r.status !== 200) { window.PR2.stop = true; window.PR2.err = slug + ' ' + r.status; break; } // bot check: ask the user to clear it
    fails = 0;
    const d = new DOMParser().parseFromString(await r.text(), 'text/html'); let n = 0;
    const heading = d.querySelector('h1')?.textContent?.trim() || '';
    // Business names can contain " - " (Lionfish ... - San Diego). Splitting
    // the whole alt at segment 1 silently treated the city as the caption.
    if (!heading.startsWith('Photos and videos for ')) {
      // past the last page Yelp can answer with a page that has no gallery heading; only the first page proves a problem
      if (s === 0) { window.PR2.stop = true; window.PR2.err = slug + ' missing photo-gallery heading'; } else window.PR2.note += slug + ' end@' + s + ' ';
      break;
    }
    const business = heading.slice('Photos and videos for '.length);
    for (const i of d.querySelectorAll('img')) {
      const src = i.src || '';
      const caption = window.photoCaption(business, i.alt);
      if (!src.includes('/bphoto/') || caption === null) continue;
      const id = src.split('/bphoto/')[1].split('/')[0];
      if (!seen[id]) { seen[id] = caption; n++; }
    }
    await window.sl(3500 + Math.random() * 1800);
    if (n < 5) break;
  }
  return seen;
};
// every significant token of the item in the caption; a photo claimed by two items is dropped
window.match = (items, ph) => {
  const res = {};
  for (const it of items) {
    const t = [...new Set(window.toks(it))]; if (!t.length) continue; let best = null;
    for (const [id, cap] of Object.entries(ph)) {
      const ct = window.toks(cap), hit = t.filter(w => ct.includes(w)).length;
      if (hit === t.length && (t.length >= 2 || ct.length <= t.length + 2)) { const extra = ct.length - t.length; if (!best || extra < best.extra) best = { id, cap, extra }; }
    }
    if (best) res[it] = [best.id, best.cap];
  }
  const cnt = {}; for (const v of Object.values(res)) cnt[v[0]] = (cnt[v[0]] || 0) + 1;
  for (const k of Object.keys(res)) if (cnt[res[k][0]] > 1) delete res[k];
  return res;
};
(async () => {
  for (const [vid, [slug, items, from]] of Object.entries(window.P)) {
    if (window.R[vid]) { window.PR2.done++; continue; }
    if (window.PR2.stop) break; window.PR2.cur = vid;
    const ph = await window.getPh(slug, from); if (window.PR2.stop) break; // a cut-off venue is rescanned from the start
    window.R[vid] = { slug, n: Object.keys(ph).length, m: window.match(items, ph) }; window.PR2.done++;
    localStorage.setItem('cpR', JSON.stringify(window.R));
    await window.sl(4000);
  }
  window.PR2.fin = 1;
})();
