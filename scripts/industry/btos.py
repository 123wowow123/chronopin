# Refreshes the Census BTOS AI lines in scripts/industry/btos.json.
#   python3 -I scripts/industry/btos.py <National.xlsx> [out.json]
# Download first: curl -L -o National.xlsx https://www.census.gov/hfp/btos/downloads/National.xlsx
# Each point is dated by the fortnight's reference-period end; values are the
# national "Yes" share for the AI-use question now and expected in six months.
import json
import re
import sys

import openpyxl

questions = {
    'Census BTOS: using AI now (all employer firms)': re.compile(
        r'^in the last two weeks, did this business use (?:artificial|super) intelligence\b', re.I
    ),
    'Census BTOS: expect to use AI in 6 months': re.compile(
        r'^during the next six months, do you think this business will be using (?:artificial|super) intelligence\b', re.I
    ),
}

wb = openpyxl.load_workbook(sys.argv[1], read_only=True)
dates = {}
for r in list(wb['Collection and Reference Dates'].iter_rows(values_only=True))[1:]:
    if r[3] and r[7]:
        dates[str(r[3])] = r[7].date().isoformat()
rows = list(wb['Response Estimates'].iter_rows(values_only=True))
head = rows[0]
out = []
for label, question in questions.items():
    matches = [row for row in rows[1:] if str(row[3]).strip().casefold() == 'yes' and question.match(str(row[1]).strip())]
    if len(matches) != 1:
        raise ValueError(f'{label}: expected one Yes row, found {len(matches)}')
    points = []
    for cell, cycle in zip(matches[0][4:], head[4:]):
        percentage = str(cell).strip().removesuffix('%')
        if str(cycle) in dates and percentage.replace('.', '', 1).isdigit():
            points.append({'x': dates[str(cycle)], 'value': float(percentage)})
    if len(points) < 2:
        raise ValueError(f'{label}: expected at least two dated observations')
    out.append({'label': label, 'points': sorted(points, key=lambda p: p['x'])})
json.dump(out, open(sys.argv[2] if len(sys.argv) > 2 else 'scripts/industry/btos.json', 'w'), indent=1)
print({line['label']: (line['points'][0]['x'], line['points'][-1]['x'], line['points'][-1]['value']) for line in out})
