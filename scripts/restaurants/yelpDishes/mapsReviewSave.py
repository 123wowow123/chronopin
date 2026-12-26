"""Save ONE Google Maps dish review (verbatim quote) to a production specials record.

Usage: python3 mapsReviewSave.py <specialsId> "<exact item name>" "<verbatim quote>" "<reviewer name>" "<maps search url>" [--apply]
Builds the catalog for saveDishReviews.py (provider "Google Maps", sourceUrl = the maps search url, publishedDate null because Maps
shows only "3 years ago") and runs it with --prod. Dry run unless --apply. Rules: the quote must be an opinion about that exact dish,
at most 25 words in total per source url (the script checks this inside the new catalog only, so count what prod already holds for the
same url), one review per item per source url (a second one replaces the first).
"""
import json, subprocess, sys
from pathlib import Path
from urllib.request import Request, urlopen

ROOT = Path(__file__).resolve().parents[3]
args = [a for a in sys.argv[1:] if a != '--apply']
apply = '--apply' in sys.argv
vid, item, quote, who, url = args
tok = (ROOT / '.scrape/admin.token').read_text().strip()
rec = json.load(urlopen(Request(f'https://www.chronopin.com/api/admin/restaurant-specials/{vid}', headers={'User-Agent': 'chronopin-admin-script/1.0', 'Authorization': 'Bearer ' + tok}), timeout=60))
prof = rec.get('profile', rec)
used = sum(len(r['quote'].split()) for m in prof['menus'] for i in m['items'] for r in i.get('reviews', []) if r['sourceUrl'] == url)
if used + len(quote.split()) > 25:
    sys.exit(f'quote budget: {url} already holds {used} words, this adds {len(quote.split())}')
cat = [dict(kind='specials', id=int(vid), pinSourceUrl=prof['pinSourceUrl'], itemName=item,
            review=dict(provider='Google Maps', title=f'{prof["name"]} — Google Maps review by {who}', sourceUrl=url, quote=quote,
                        publishedDate=None, checkedAt='2026-12-19'))]
path = ROOT / f'.scrape/gmaps-2026-12-19/reviews-{vid}-{abs(hash(item)) % 10000}.json'
path.write_text(json.dumps(cat, indent=1))
cmd = ['python3', 'scripts/restaurants/yelpDishes/saveDishReviews.py', str(path), '--prod'] + (['--apply'] if apply else [])
print(subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True).stdout.strip()[-200:])
