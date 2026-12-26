#!/usr/bin/env python3
"""Apply a legislation-tracker draft (construction-pin-research skill, section 13) to a production pin.

  python3 -I scripts/legislation/applyTracker.py DRAFT.json [--apply]

Draft keys: pinId, newTitle, introducedDate, estimatedEnd.date, statusTag, dateConfidenceReasoning,
addReferences, longFormSummarySections, profile. Dry run unless --apply. Needs .scrape/admin.token
(admin-login-refresh skill; never printed). Whole-pin PUT (the API's PATCH is not a merge), author checked
unchanged, then PUT /factory, cache expiry and a readback. Quotes: run legis/check_quotes.py first.
"""
import json, sys, urllib.request, urllib.error, os
BASE = 'https://www.chronopin.com'
STATUS = ('Proposed', 'In Progress', 'Completed', 'Withdrawn')
root = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
token = open(os.path.join(root, '.scrape/admin.token')).read().strip()

def call(method, path, body=None):
    req = urllib.request.Request(BASE + path, method=method, data=None if body is None else json.dumps(body).encode(),
                                 headers={'User-Agent': 'chronopin-admin-script/1.0', 'Authorization': 'Bearer ' + token, 'Content-Type': 'application/json'})
    try:
        with urllib.request.urlopen(req, timeout=120) as r:
            raw = r.read(); return json.loads(raw) if raw else None
    except urllib.error.HTTPError as e:
        raise SystemExit(f'{method} {path} -> {e.code}: {e.read()[:300].decode(errors="replace")}')

d = json.load(open(sys.argv[1])); apply = '--apply' in sys.argv
if d.get('verdict') != 'track': raise SystemExit(f"{d.get('pinId')}: verdict {d.get('verdict')} - not applied")
pid = d['pinId']; pin = call('GET', f'/api/pins/{pid}')
# No sourced end date: no bar and no status tag (a tag would label the start "Groundbreaking"); profile only.
profile_only = not d.get('estimatedEnd') or not d['estimatedEnd'].get('date')
if profile_only:
    print(f"{pid}: no sourced end date - profile and milestones only, pin dates/tags untouched")
    if not apply: raise SystemExit('dry run (add --apply)')
    call('PUT', f'/api/pins/{pid}/factory', {**d['profile'], 'assessmentDate': '2026-12-01', 'rubricYear': 2026, 'source': 'session'})
    call('POST', '/api/admin/pins/expire', {'ids': [pid]})
    print('  profile saved,', len(call('GET', f'/api/pins/{pid}/factory')['milestones']), 'milestones'); raise SystemExit(0)
start = d['introducedDate'] + 'T00:00:00.000Z'; end = d['estimatedEnd']['date'] + 'T00:00:00.000Z'
assert d['statusTag'] in STATUS and end > start, 'status tag / end after start required for the bar'
for m in d['profile'].get('milestones', []): assert len(m['label']) <= 100, m['label']
def clean(o):  # an unpublished date is null, never "" (the API refuses an empty string)
    if isinstance(o, dict):
        if 'quote' in o and o.get('publishedDate') == '': o['publishedDate'] = None
        for v in o.values(): clean(v)
    elif isinstance(o, list):
        for v in o: clean(v)
clean(d)
tags = [t['name'] for t in pin.get('tags', []) if t.get('source') != 'auto' and t['name'] not in STATUS] + [d['statusTag']]
known = {r['url'] for r in pin.get('references', [])}
WORDS = {'high': 90, 'medium': 75, 'low': 55}
for r in d['addReferences']:  # drafts may say high/medium/low; the API wants a whole number 0-100
    if isinstance(r.get('confidence'), str): r['confidence'] = WORDS[r['confidence'].lower()]
body = {**pin, 'title': d['newTitle'], 'longFormSummary': d['longFormSummarySections'], 'utcStartDateTime': start,
        'utcEndDateTime': end, 'allDay': True, 'dateConfidence': 'confirmed',
        'dateConfidenceReasoning': d['dateConfidenceReasoning'], 'tags': tags,
        'references': pin.get('references', []) + [r for r in d['addReferences'] if r['url'] not in known]}
print(f"{pid}: {pin['title'][:60]!r}\n  -> {d['newTitle'][:90]!r}\n  start {pin['utcStartDateTime'][:10]} -> {d['introducedDate']}, end {(pin.get('utcEndDateTime') or '-')[:10]} -> {d['estimatedEnd']['date']}, tag {d['statusTag']}, refs +{len(body['references']) - len(pin.get('references', []))}, milestones {len(d['profile'].get('milestones', []))}")
if not apply: raise SystemExit('dry run (add --apply)')
call('PUT', f'/api/pins/{pid}', body)
prof = {**d['profile'], 'assessmentDate': '2026-12-01', 'rubricYear': 2026, 'source': 'session'}
call('PUT', f'/api/pins/{pid}/factory', prof)
call('POST', '/api/admin/pins/expire', {'ids': [pid]})
back = call('GET', f'/api/pins/{pid}'); fac = call('GET', f'/api/pins/{pid}/factory')
own = lambda p: (p.get('user') or {}).get('userName')
ok = (own(back) == own(pin) and back['utcStartDateTime'][:10] == d['introducedDate'] and back['utcEndDateTime'][:10] == d['estimatedEnd']['date']
      and d['statusTag'] in [t['name'] for t in back['tags']] and len(fac['milestones']) == len(prof['milestones'])
      and len(back.get('media', [])) == len(pin.get('media', [])) and back.get('parentId') == pin.get('parentId'))
print('  readback', 'OK' if ok else 'MISMATCH', own(back), len(fac['milestones']), 'milestones')
