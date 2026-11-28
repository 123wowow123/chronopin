"""Build an applyReviewed.py manifest from reviewed Yelp photo candidates.
Usage: SCRATCH=<dir> python3 mkManifest.py <batchdir> <accepted candidate numbers, comma separated>
<dir>/<batchdir>/cand.txt lines: folder|localRecordId|yelpSlug|itemName|photoId|yelpCaption; <n>.jpg are the downloaded photos
(numbered by line). <dir>/$VENUES (default dallas-venues.json): [{id,kind,name,...}] of local records. Writes up/<folder>/<item>.jpg, manifest.json and
files.txt (feed files.txt to uploadDishPhotos.ts auto, then applyReviewed.py --local --apply, then syncPhotosToProd.py)."""
import sys,json,re,shutil,os
from urllib.request import Request,urlopen
from urllib.parse import quote
S=os.environ.get('SCRATCH') or sys.exit('set SCRATCH=<work dir containing dallas-venues.json and <batchdir>/cand.txt>')
bd,acc=sys.argv[1],set(int(x) for x in sys.argv[2].split(','))
T=open(os.path.join(os.path.dirname(os.path.abspath(__file__)),'../../../.scrape/admin-local.token')).read().strip()
def g(p): return json.load(urlopen(Request('http://localhost:3000'+p,headers={'Authorization':'Bearer '+T}),timeout=60))
V={v['id']:v for v in json.load(open(S+'/'+os.environ.get('VENUES','dallas-venues.json')))}
rows=[l.rstrip('\n').split('|') for l in open(f'{S}/{bd}/cand.txt')]
recs={};man=[];files=[]
for n,r in enumerate(rows,1):
    if n not in acc: continue
    folder,vid,slug,item,pid,cap=r;vid=int(vid);v=V[vid]
    if vid not in recs:
        recs[vid]=g(f"/api/admin/restaurant-{'content' if v['kind']=='content' else 'specials'}/{vid}")
    rec=recs[vid];prof=rec['profile']
    ms=prof['menu']['menus'] if v['kind']=='content' else prof['menus']
    os.makedirs(f'{S}/{bd}/up/{folder}',exist_ok=True)
    f=f"{S}/{bd}/up/{folder}/{re.sub(r'[^a-z0-9]+','-',item.lower()).strip('-')}.jpg"
    shutil.copy(f'{S}/{bd}/{n}.jpg',f);files.append(f)
    labs=[m['label'] for m in ms if sum(i['name']==item for i in m['items'])==1]
    if not labs: print('NO LABEL',item)
    biz=slug
    for lab in labs:
        man.append(dict(kind=v['kind'],id=vid,pinSourceUrl=prof['pinSourceUrl'],menuLabel=lab,itemName=item,file=f,
         caption=f'{item} at {v["name"]} — Yelp reviewer photograph captioned "{cap[:120]}"; date not shown, presentation may vary.',
         credit='Yelp reviewer photo',sourceUrl=f'https://www.yelp.com/biz_photos/{slug}?select={pid}',sourceCaption=cap[:200],reviewed=True))
json.dump(man,open(f'{S}/{bd}/manifest.json','w'),indent=1)
open(f'{S}/{bd}/files.txt','w').write('\n'.join(files))
print(len(man),'entries',len(files),'files')
