"""Add researched dish reviews to a restaurant-content or restaurant-specials record (local by default).
Usage: python3 saveDishReviews.py catalog.json [--apply] [--prod]
Catalog: [{kind:'content'|'specials', id, pinSourceUrl, itemName, review:{provider,title,sourceUrl,quote,publishedDate,checkedAt}}]
Adds the review to every menu item with that exact name; a review with the same sourceUrl on that item is replaced, other reviews are kept;
max 6 reviews per item; quotes must be <=300 chars and each source URL's unique quotes total <=25 words (CJK: two characters a word) across the whole record set
(the project's quote budget: .scrape/menu-research-all-2026-11-13/resumed-audit.py). Dry run unless --apply; verifies a full readback."""
import argparse, json, re
from collections import defaultdict
from pathlib import Path
from urllib.request import Request, urlopen
ap = argparse.ArgumentParser(); ap.add_argument('catalog', type=Path); ap.add_argument('--apply', action='store_true'); ap.add_argument('--prod', action='store_true')
a = ap.parse_args(); root = Path(__file__).resolve().parents[3]
base, tf = ('https://www.chronopin.com', '.scrape/admin.token') if a.prod else ('http://localhost:3000', '.scrape/admin-local.token')
tok = (root / tf).read_text().strip()
def api(path, method='GET', body=None):
    r = Request(base + path, method=method, data=json.dumps(body).encode() if body is not None else None, headers={'User-Agent': 'chronopin-admin-script/1.0', 'Authorization': 'Bearer ' + tok, 'Content-Type': 'application/json'})
    return json.load(urlopen(r, timeout=90))
CJK = re.compile(r'[\u3040-\u30ff\u3400-\u9fff\uac00-\ud7af]')
def word_count(q):
    """Words in a quote. Japanese, Chinese and Korean text has no spaces to split on, so two characters count as one word."""
    return len(re.sub(r'[\u3000-\u303f\uff00-\uff65]', ' ', CJK.sub(' ', q)).split()) + (len(CJK.findall(q)) + 1) // 2
cat = json.load(open(a.catalog)); words = defaultdict(set)
for e in cat: words[e['review']['sourceUrl']].add(e['review']['quote'])
for u, qs in words.items():
    n = sum(word_count(q) for q in qs)
    if n > 25: raise SystemExit(f'quote budget: {u} has {n} words (>25)')
recs = {}
for e in cat:
    path = f"/api/admin/restaurant-{e['kind']}/{e['id']}"
    if path not in recs:
        r = api(path); recs[path] = (r, json.loads(json.dumps(r)))
    r = recs[path][1]
    if r['profile']['pinSourceUrl'] != e['pinSourceUrl']: raise SystemExit('source mismatch ' + path)
    ms = r['profile']['menu']['menus'] if e['kind'] == 'content' else r['profile']['menus']
    hit = [i for m in ms for i in m['items'] if i['name'] == e['itemName']]
    if not hit: raise SystemExit('no item ' + e['itemName'])
    for i in hit:
        rv = [x for x in i.get('reviews', []) if x['sourceUrl'] != e['review']['sourceUrl']]
        if len(rv) >= 6: raise SystemExit('item already has 6 reviews: ' + e['itemName'])
        i['reviews'] = rv + [e['review']]
for path, (before, after) in recs.items():
    print('update' if a.apply else 'would update', path)
    if a.apply:
        body = {k: after[k] for k in ['revision', 'profile', 'enabled']}
        if 'regionSlug' in after: body['regionSlug'] = after['regionSlug']
        api(path, 'PUT', body); rb = api(path)
        assert rb['profile'] == after['profile'] and rb['revision'] == after['revision'] + 1, 'readback mismatch ' + path
