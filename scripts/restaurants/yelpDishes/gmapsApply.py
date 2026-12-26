"""Save viewed Google Maps menu photos for ONE specials venue: upload, manifest, local apply, prod sync.

Usage: python3 gmapsApply.py <region> <specialsId> "<venue name filter>" <mapsSearchUrl> <folder> <item>=<file>=<mapsLabel> [...] [--apply]
  <file>: a viewed, accepted jpg (one per item). <mapsLabel>: the exact label under the photo on the Maps Menu tab.
Dry run by default (uploads nothing). With --apply it uploads to Azure, saves locally (verified readback), then syncs prod
slowly (8 s delay) and reads the items back from prod. Existing photos are never replaced (applyReviewed.py rule).
Credit: "Google Maps contributor photo". Needs: local app on :3000, fresh admin tokens, `az` login.
"""
import json, re, shutil, subprocess, sys
from pathlib import Path
from urllib.request import Request, urlopen

ROOT = Path(__file__).resolve().parents[3]
args = [a for a in sys.argv[1:] if a != '--apply']
apply = '--apply' in sys.argv
region, vid, vname, maps_url, folder, *pairs = args
vid = int(vid)
D = ROOT / '.scrape/gmaps-2026-12-19'
prod_token = (ROOT / '.scrape/admin.token').read_text().strip()


def prod(path):
    return json.load(urlopen(Request('https://www.chronopin.com' + path, headers={'User-Agent': 'chronopin-admin-script/1.0', 'Authorization': 'Bearer ' + prod_token}), timeout=90))


rec = prod(f'/api/admin/restaurant-specials/{vid}')
profile = rec.get('profile', rec)
manifest, files = [], []
for pair in pairs:
    item, f, label = pair.split('=', 2)
    slug = re.sub(r'[^a-z0-9]+', '-', item.lower()).strip('-')[:60]
    dest = D / 'up' / folder / f'{slug}.jpg'
    dest.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy(f, dest)
    files.append(str(dest))
    menus = [m['menuLabel'] if 'menuLabel' in m else m['label'] for m in profile['menus'] if sum(i['name'] == item for i in m['items']) == 1]
    if not menus:
        sys.exit(f'item not found exactly once on any menu: {item}')
    for ml in menus:
        manifest.append(dict(kind='specials', id=vid, pinSourceUrl=profile['pinSourceUrl'], menuLabel=ml, itemName=item,
                             file=str(dest.relative_to(ROOT)),
                             caption=f'{item} at {profile["name"]}: Google Maps contributor photograph labelled "{label}"; date not shown, presentation may vary.',
                             credit='Google Maps contributor photo', sourceUrl=maps_url, sourceCaption=label, reviewed=True))
mp = D / f'manifest-{folder}.json'
mp.write_text(json.dumps(manifest, indent=1))
print(len(manifest), 'manifest entries for', profile['name'], [m['menuLabel'] for m in manifest])
if not apply:
    sys.exit('dry run: nothing uploaded')
up = subprocess.run(['npx', 'tsx', 'scripts/restaurants/uploadDishPhotos.ts', 'auto', *[str(Path(x).relative_to(ROOT)) for x in files]],
                    cwd=ROOT, capture_output=True, text=True, check=True).stdout
upl = D / f'uploads-{folder}.jsonl'
upl.write_text('\n'.join(l for l in up.splitlines() if l.startswith('{')) + '\n')
py = 'scripts/restaurants/yelpDishes/'
for cmd in (['python3', py + 'applyReviewed.py', str(mp), str(upl), '--local', '--apply'],
            ['python3', py + 'syncPhotosToProd.py', region, '--only', vname, '--delay', '8', '--apply']):
    print(subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True).stdout.strip()[-300:])
back = prod(f'/api/admin/restaurant-specials/{vid}')
back = back.get('profile', back)
for m in back['menus']:
    for i in m['items']:
        if any(i['name'] == p.split('=')[0] for p in pairs):
            print('prod readback:', m.get('label'), '|', i['name'], '|', (i.get('image') or {}).get('src'))
