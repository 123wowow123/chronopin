#!/bin/sh
sql <<'SQL'
INSERT INTO "Person"(id,name,slug,role) VALUES
(396740,'Pat Samples','oge-samples','cabinet'),
(396741,'Jane Fixture','oge-jane','other'),
(396742,'Janet Fixture','oge-janet','other');
SQL
cli <<'SCRIPT'
export CHRONOPIN_OFFLINE=1
mkdir /fixtures/pas
cd /fixtures/pas
cat >pas.json <<'JSON'
{"data":[
{"name":"Fixture, Jan","type":"<a href='/201/Presiden.nsf/PAS+Index/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/$FILE/ambiguous-278T.pdf'>Ignore</a>"},
{"name":"Samples, Pat","docDate":"2026-04-07","type":"<a href='/201/Presiden.nsf/PAS+Index/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb/$FILE/report-278T.pdf'>Example</a>"}
]}
JSON
file=BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB.txt
cat >"$file" <<'REPORT'
electronically signed on 04/06/2026
1    Sample (XYZ)    Purchase    04/01/2026   Yes   $1,001 -
                                                   $15,000
REPORT
"$RUN" people:trades --executive --fixtures . --dry-run | grep '"added":1'
"$RUN" people:trades --executive --fixtures . | grep '"added":1'
"$RUN" people:trades --executive --fixtures . | grep '0 filings processed'
echo '2   Unreadable Sale   15/01/2025 No $500' >>"$file"
if "$RUN" people:trades --executive --fixtures . --replace; then exit 1; fi
SCRIPT
sql <<'SQL'
DO $$
BEGIN
 ASSERT (SELECT count(*)=1 FROM "PersonTrade" WHERE "personId"=396740 AND chamber='executive' AND "amountHigh"=15000 AND "filedDate"='2026-04-06' AND ticker='XYZ'), 'OGE wrapped amount';
END $$;
SQL
