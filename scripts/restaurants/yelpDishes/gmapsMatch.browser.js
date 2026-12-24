// One-venue Google Maps lookup: labelled menu photos and review-topic sentences for a list of gap items.
// Run on a google.com/maps venue page (javascript_tool). Once per browser profile, store it as a string:
//   localStorage.cpfn = `<this file>`
// then per venue: navigate to /maps/search/<name+street+city>, wait 10 s, and run
//   eval(localStorage.cpfn); await go(["Dish one","Dish two"], '<street number>')
// Returns {a: street number seen on the page, p: ["item|photo url"], r: ["item|sentence|reviewer"], c: chips, near: labels}
// and keeps it in localStorage['r_<street number>'], so a timed-out tool call loses nothing.
// A review line ending |TRANSLATED is Google's translation: click "See original" and quote the original.
// At most two venues per browser_batch. Every photo and quote still needs a human check: labels can be wrong.
window.go = async function (want, num) {
  const zz = (ms) => new Promise((r) => setTimeout(r, ms));
  // Letters of any script, so Japanese, Chinese, Korean, Thai and Greek dish labels can match.
  const nz = (s) => s.normalize('NFD').replace(/[\u0300-\u036f]/g, '').normalize('NFC').toLowerCase().replace(/[(（][^)）]*[)）]/g, ' ')
    .split(/[^\p{L}\p{M}\p{N}]+/u).filter((w) => w && !['the', 'and', 'with', 'a', 'of'].includes(w)).map((w) => w.replace(/s$/, ''));
  const tab = (n) => [...document.querySelectorAll('[role=tab]')].find((t) => t.innerText.trim().startsWith(n));
  const o = { a: document.body.innerText.includes(num), p: [], r: [], near: [] };
  const W = want.map(nz);
  if (tab('Menu')) {
    tab('Menu').click();
    await zz(7000);
    for (const b of document.querySelectorAll('button[aria-label]')) {
      const l = b.getAttribute('aria-label'), s = b.querySelector('img')?.src || '';
      if (!s.includes('grass-cs') || /^Photo \d/.test(l)) continue;
      const t = nz(l);
      const k = W.findIndex((w) => w.slice().sort().join() == t.slice().sort().join());
      if (k >= 0) o.p.push(want[k] + '|' + s.split('=')[0]);
      else if (W.some((w) => t.filter((x) => w.includes(x)).length >= 2)) o.near.push(l);
    }
  }
  if (tab('Reviews')) {
    tab('Reviews').click();
    await zz(6000);
    const chips = () => [...document.querySelectorAll('button[role=radio]')];
    o.c = chips().map((b) => b.innerText.replace(/\n\d+/, '')).filter((c) => c != 'All');
    let n = 0;
    for (const c of o.c) {
      const t = nz(c);
      const k = W.findIndex((w) => t.length && t.every((x) => w.includes(x)) && t.length >= Math.min(2, w.length));
      if (k < 0 || n >= 4) continue;
      n++;
      chips().find((b) => b.innerText.startsWith(c))?.click();
      await zz(5000);
      // Show reviews in the reviewer's own language: translated text must never be quoted.
      for (const b of document.querySelectorAll('div[data-review-id] button')) if (/See original/.test(b.innerText)) b.click();
      await zz(1000);
      const seen = new Set();
      let got = 0;
      for (const d of document.querySelectorAll('div[data-review-id]')) {
        if (seen.has(d.dataset.reviewId)) continue;
        seen.add(d.dataset.reviewId);
        const x = d.querySelector('.wiI7pd')?.innerText || '';
        // Scripts written without spaces are matched as substrings, other words as whole words.
        const has = (z, q) => /[\p{sc=Han}\p{sc=Hiragana}\p{sc=Katakana}\p{sc=Hangul}\p{sc=Thai}]/u.test(q) ? z.normalize('NFC').includes(q) : nz(z).includes(q);
        const s = (x.match(/[^.!?。！？\n]+[.!?。！？]*/g) || []).find((z) => t.every((q) => has(z, q)));
        if (s && s.length < 150 && got < 3) {
          got++;
          o.r.push(want[k] + '|' + s.trim() + '|' + (d.querySelector('.d4r55')?.innerText || '')
            + (/See original|Translated by Google/.test(d.innerText) ? '|TRANSLATED' : ''));
        }
      }
    }
  }
  localStorage['r_' + num] = JSON.stringify(o);
  return JSON.stringify(o);
};
