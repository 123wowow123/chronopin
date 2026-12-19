import re,collections,json
pins={}
for l in open('pins.tsv'):
    p=l.rstrip('\n').split('\t')
    if len(p)>=4: pins[int(p[0])]=(p[2],p[3])
tags=collections.defaultdict(set); bytag=collections.defaultdict(set)
for l in open('tags.tsv'):
    i,n=l.rstrip('\n').split('\t',1); i=int(i)
    if i in pins: tags[i].add(n.lower()); bytag[n.lower()].add(i)
stop={'thread','predicted','rumor','kalshi','polymarket','prediction market'}
cand={t:s for t,s in bytag.items() if 2<=len(s)<=10 and len(t)>=6 and t not in stop and not re.fullmatch(r'[\d\W ]+',t)}
title={i:pins[i][0].lower() for i in pins}
men=collections.defaultdict(set)
for t,h in cand.items():
    rx=re.compile(r'(?<!\w)'+re.escape(t)+r'(?!\w)')
    for a,tx in title.items():
        if a in h or t not in tx or not rx.search(tx): continue
        for b in h: men[(a,b)].add(t)
out=[]
for (a,b),ts in men.items():
    if a<b and (b,a) in men:
        sh=len(tags[a]&tags[b])
        if sh<2: out.append((a,b,sh,sorted(ts),sorted(men[(b,a)])))
print(len(out))
json.dump(out,open('pairs2.json','w'))
for a,b,sh,x,y in sorted(out):
    print(sh,a,pins[a][0][:55],'|',b,pins[b][0][:55],'|',x[:2],y[:2])
