#!/bin/sh
# Sourced by test.sh. All input files live in its disposable fixture volume.
# Exercise the review-only plans without a database or mounted research files.
cli <<'SCRIPT'
export CHRONOPIN_OFFLINE=1 CHRONOPIN_ROOT=/repo
unset DATABASE_URL
mkdir /fixtures/power
cd /fixtures/power
for pair in dams:8 estimates:5 timelines:17 media:18; do
  kind=${pair%:*}
  "$RUN" "construction:$kind" --out "$kind.json"
  test "$(grep -c '"planOnly": true' "$kind.json")" -eq "${pair#*:}"
done
if "$RUN" construction:dams --apply; then exit 1; fi
if "$RUN" construction:timelines --ids 2147483647; then exit 1; fi
# Exact SHA-256 of the compact, sorted snapshot object with no trailing LF.
pin='{"id":940101,"longFormSummary":"Initial evidence","title":"Iris Solar","userId":17,"utcEndDateTime":"2026-05-05T00:00:00Z","utcStartDateTime":"2026-05-01T00:00:00Z"}'
digest=$(printf '%s' "$pin" | sha256sum | cut -d' ' -f1)
cat >snapshot.json <<JSON
{"pins":[$pin],"tags":[{"id":12,"pinId":940101,"name":"Proposed"},{"id":13,"pinId":940101,"name":"Solar"}],"power":{"940101":null},"energy":{"940101":{"basis":"calculated"}}}
JSON
cat >report.json <<JSON
{
  "checkedAt":"2026-10-24",
  "environments":[{"base":"http://localhost:3080","pins":[{"id":940101,"title":"Iris Solar","status":"In Progress","expectedAuthorId":17,"expectedPinSha256":"$digest"}]}],
  "research":[{
    "id":940101,"status":"In Progress","note":"Confirmed construction",
    "sources":[{"url":"https://example.org/iris","title":"Planning board","quote":"Construction started ... 750 MW","openedAt":"2026-10-24"}],
    "patch":{"utcStartDateTime":"2026-06-10T00:00:00Z"},
    "price":5000000,"priceCurrency":"USD",
    "power":{"sourceUrl":"https://example.org/iris","megawatts":750,"kind":"generation","note":"Reviewed AC capacity"},
    "expectedPower":null,"removeCalculatedEnergy":{"basis":"calculated"}
  }]
}
JSON
echo '{"https://example.org/iris":"Construction started this spring. Capacity is 750 MW."}' >evidence.json
"$RUN" construction:status --manifest report.json --snapshot snapshot.json --out status.json
grep -q '"addStatus": true' status.json
grep -q '"removeStatusTagIds"' status.json
for job in research power; do
  "$RUN" "construction:$job" --manifest report.json --ids 940101 --snapshot snapshot.json --evidence evidence.json --out "$job-plan.json"
  grep -q '"identityChecked": true' "$job-plan.json"
  grep -q '"verifiedQuoteCount": 1' "$job-plan.json"
done
grep -q '2026-06-14T00:00:00.000Z' research-plan.json
grep -q 'Initial evidence' research-plan.json
grep -q '"megawatts": 750' power-plan.json
sed 's/Initial evidence/Revised/' snapshot.json >stale.json
if "$RUN" construction:research --manifest report.json --snapshot stale.json; then exit 1; fi
sed 's/calculated/published/' snapshot.json >protected.json
if "$RUN" construction:power --manifest report.json --snapshot protected.json; then exit 1; fi
echo '{"https://example.org/iris":"750 MW. Construction started."}' >reversed.json
if "$RUN" construction:power --manifest report.json --evidence reversed.json; then exit 1; fi
cat >nuclear.json <<'JSON'
{"sources":{"operator":["https://example.org/nuclear","Station output"]},"environments":[{"base":"http://127.0.0.1","pins":[
 {"id":940111,"date":"2018-01-01","title":"Plant shutdown","power":{"sourceUrl":"https://example.org/nuclear","megawatts":800,"note":"Nameplate","kind":"generation"}},
 {"id":940112,"parentId":940111,"date":"2026-10-03","title":"Plant restart","power":{"sourceUrl":"https://example.org/nuclear","megawatts":820,"note":"New target","kind":"generation"}}
]}]}
JSON
"$RUN" power:nuclear --manifest nuclear.json --ids 940112 --out nuclear-plan.json
grep -q '"parentId": 940111' nuclear-plan.json
sed 's/2018-01-01/2027-01-01/' nuclear.json >late.json
if "$RUN" power:nuclear --manifest late.json; then exit 1; fi
echo 'iVBORw0KGgoAAAANSUhEUgAAAyAAAAHCAQAAAAA/GJBlAAAAQ0lEQVR4nO3BgQAAAADDoPlTX+EAVQEAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAvAaxigABBuORigAAAABJRU5ErkJggg==' | base64 -d >site.png
echo '{"id":940101,"mediaCandidates":[{"credit":"Planning board","sourcePage":"https://example.org/iris","file":"site.png"},{"credit":"Operator","sourcePage":"https://example.org/photos","file":"missing.png"}]}' >images.json
"$RUN" construction:media --dir . --manifest images.json --out images-plan.json
grep -q "$(sha256sum site.png | cut -d' ' -f1)" images-plan.json
grep -q 'Missing local image' images-plan.json
sed 's|site.png|../site.png|' images.json >unsafe.json
if "$RUN" construction:media --dir . --manifest unsafe.json; then exit 1; fi
SCRIPT

# Deliberately use the existing fixture author, but unshared pin IDs and URLs.
sql <<'SQL'
INSERT INTO "Pin"(id,title,"userId","utcStartDateTime","sourceUrl",location) VALUES
 (940101,'Iris Solar 900 MWdc / 750 MWac',17,'2026-01-01','https://example.org/iris',ST_SetSRID(ST_MakePoint(-75,41),4326)::geography),
 (940102,'600-Unit Housing, 14 stories',17,'2026-01-02','https://example.org/iris-housing',NULL),
 (940103,'Mica 100 MW AI Campus',17,'2026-01-03','https://example.org/mica',ST_SetSRID(ST_MakePoint(-76,41),4326)::geography),
 (940104,'Solar 20 MW',17,'2026-01-04','https://example.org/hand',NULL),
 (940105,'Reviewed neighborhood',17,'2026-01-05','https://example.org/plans',NULL),
 (940106,'320-seat arena',17,'2026-01-06','https://example.org/held',NULL),
 (940107,'2 GW Battery Storage',17,'2026-01-07','https://example.org/battery',NULL),
 (940108,'Solar 30 MW purchase agreement',17,'2026-01-08','https://example.org/contract',NULL);
INSERT INTO "PinTag"("pinId",name,kind,source) VALUES
 (940101,'Solar','topic','user'),(940102,'Housing','topic','user'),(940106,'Arena','topic','user');
INSERT INTO "PinPower"("pinId",source,kind,megawatts) VALUES (940104,'hand','generation',40);
INSERT INTO "PinDatacenter"("pinId",cooling,"powerSource") VALUES (940103,'closed · water','gas, grid');
-- Earlier fixtures import explicit identities. Keep generated pins out of their range.
SELECT setval(pg_get_serial_sequence('"Pin"','id'),max(id)) FROM "Pin";
SQL
cli <<'SCRIPT'
export CHRONOPIN_ROOT=/repo CHRONOPIN_OFFLINE=1
cd /fixtures/power
ids=940101,940102,940103,940104,940105,940106,940107,940108
"$RUN" power:titles --ids "$ids" --dry-run --out power-titles.json | grep 'previewed 3 rows'
"$RUN" construction:titles --ids "$ids" --dry | grep 'previewed 1 rows'
"$RUN" power:normalize --ids 940103 --dry | grep 'Closed-loop water cooling'
if CHRONOPIN_ENV=production "$RUN" power:titles --ids "$ids" --apply; then exit 1; fi
if "$RUN" power:titles --dry --apply; then exit 1; fi
if "$RUN" construction:titles --ids 940102,0; then exit 1; fi
cat >review.json <<'JSON'
[{"id":940105,"units":80,"affordableUnits":22,"basis":"planned","sourceUrl":"https://example.org/plans"},
 {"id":940106,"seats":320,"basis":"published","sourceUrl":"https://example.org/held"}]
JSON
# The first valid change must roll back when the second row fails validation.
sed 's/"seats":320/"units":3,"affordableUnits":4/' review.json >inconsistent.json
if "$RUN" construction:apply inconsistent.json --apply; then exit 1; fi
SCRIPT
sql <<'SQL'
DO $$ BEGIN
 ASSERT (SELECT count(*) FROM "PinPower" WHERE "pinId" BETWEEN 940101 AND 940108)=1, 'power preview changed rows';
 ASSERT NOT EXISTS(SELECT FROM "PinProject" WHERE "pinId" BETWEEN 940101 AND 940108), 'failed project batch was partially committed';
 ASSERT (SELECT cooling FROM "PinDatacenter" WHERE "pinId"=940103)='closed · water', 'normalize preview changed cooling';
END $$;
SQL
cli <<'SCRIPT'
export CHRONOPIN_ROOT=/repo CHRONOPIN_OFFLINE=1
cd /fixtures/power
ids=940101,940102,940103,940104,940105,940106,940107,940108
for cmd in power:titles construction:titles power:normalize; do
  "$RUN" "$cmd" --ids "$ids" --apply
  "$RUN" "$cmd" --ids "$ids" --apply | grep 'applied 0 rows'
done
"$RUN" construction:apply review.json --hold 940106 --apply | grep 'applied 1 rows'
"$RUN" construction:apply --file review.json --hold 940106 --apply | grep 'applied 0 rows'
echo '[{"id":940103,"field":"cooling","status":"ok","value":"Reviewed cooling"},{"pinId":940103,"field":"powerSource","status":"pending","value":"Unconfirmed"}]' >cooling.json
"$RUN" power:cooling cooling.json --hold 940103 --apply | grep 'applied 0 rows'
"$RUN" power:cooling --file cooling.json --apply | grep 'applied 1 rows'
"$RUN" power:cooling cooling.json --apply | grep 'applied 0 rows'
echo '[{"id":940103,"field":"generators","value":"42"}]' >unsupported.json
if "$RUN" power:cooling unsupported.json --apply; then exit 1; fi
cat >facilities.json <<'JSON'
{"facilities":[{"pinId":940103,"title":"Mica","timelineDate":"2026-01-03","sourceUrl":"https://example.org/mica","datacenter":{"generators":30,"cooling":"Old tracker value"},"backingWikis":[{"title":"Mica","summary":"Site plans include thirty active generators.","tags":["power"],"url":"https://example.org/mica"}]}]}
JSON
for cmd in power:backfill power:wikis; do
  "$RUN" "$cmd" --file facilities.json --ids 940103 --apply | grep 'applied 1 rows'
  "$RUN" "$cmd" --file facilities.json --ids 940103 --apply | grep 'applied 0 rows'
done
sed 's/"generators":30/"generators":40,"buildings":3/' facilities.json >campuses.json
"$RUN" power:campuses --file campuses.json --ids 940103 --apply | grep 'applied 1 rows'
cat >seed.json <<'JSON'
[{"title":"Citrine AI Campus","timelineDate":"2026-01-12","sourceUrl":"https://example.org/citrine","latitude":42.2,"longitude":-75.2,"datacenter":{"megawatts":50,"buildings":2}},
 {"title":"Citrine duplicate","timelineDate":"2026-01-13","sourceUrl":"https://example.org/nearby","latitude":42.201,"longitude":-75.201,"datacenter":{"megawatts":50}},
 {"title":"Unverified","timelineDate":"2026-01-14","sourceUrl":"https://example.org/not-ready","verification":{"publicReadback":false},"datacenter":{"megawatts":60}}]
JSON
if "$RUN" power:seed --ids 940103 --file seed.json --apply; then exit 1; fi
"$RUN" power:seed --file seed.json --author 17 --dry-run | grep 'previewed 1 rows'
"$RUN" power:seed --file seed.json --author 17 --apply | grep 'applied 1 rows'
"$RUN" power:seed --file seed.json --author 17 --apply | grep 'applied 0 rows'
SCRIPT
sql <<'SQL'
DO $$ BEGIN
 ASSERT EXISTS(SELECT FROM "PinPower" WHERE "pinId"=940101 AND kind='generation' AND megawatts=750), 'AC capacity selection';
 ASSERT EXISTS(SELECT FROM "PinPower" WHERE "pinId"=940103 AND kind='usage' AND megawatts=100), 'campus power';
 ASSERT EXISTS(SELECT FROM "PinPower" WHERE "pinId"=940104 AND source='hand' AND megawatts=40), 'manual capacity replaced';
 ASSERT EXISTS(SELECT FROM "PinPower" WHERE "pinId"=940107 AND kind='storage' AND megawatts=2000), 'GW conversion';
 ASSERT NOT EXISTS(SELECT FROM "PinPower" WHERE "pinId"=940108), 'contract is not a facility';
 ASSERT EXISTS(SELECT FROM "PinProject" WHERE "pinId"=940102 AND units=600 AND stories=14 AND source='title'), 'construction title';
 ASSERT EXISTS(SELECT FROM "PinProject" WHERE "pinId"=940105 AND units=80 AND "affordableUnits"=22 AND source='hand'), 'reviewed housing';
 ASSERT NOT EXISTS(SELECT FROM "PinProject" WHERE "pinId"=940106), 'held project or minimum seat filter';
 ASSERT EXISTS(SELECT FROM "PinDatacenter" WHERE "pinId"=940103 AND generators=30 AND buildings=3 AND cooling='Reviewed cooling' AND "powerSource"<>'Unconfirmed' AND "waterBasis"='estimated' AND "waterGallonsPerDay"=119828), 'datacenter merge';
 ASSERT EXISTS(SELECT FROM "PinEnergy" WHERE "pinId"=940103 AND gwh=525.6 AND basis='calculated'), 'annual energy estimate';
 ASSERT EXISTS(SELECT FROM "PinSource" ps JOIN "Source" s ON s.id=ps."sourceId" WHERE ps."pinId"=940103 AND s.status='ready' AND s."wikiVersion">0), 'facility citation';
 ASSERT (SELECT count(*) FROM "Pin" WHERE "sourceUrl" IN ('https://example.org/citrine','https://example.org/nearby','https://example.org/not-ready'))=1, 'duplicate campus or unverified source';
 ASSERT EXISTS(SELECT FROM "Pin" p JOIN "PinDatacenter" d ON d."pinId"=p.id WHERE p."sourceUrl"='https://example.org/citrine' AND p."userId"=17 AND d.buildings=2), 'new campus';
END $$;
SQL

cli <<'SCRIPT'
export CHRONOPIN_ROOT=/repo CHRONOPIN_OFFLINE=1
cd /fixtures/power
# Untrusted GeoJSON must validate before saving. Restore ignores raw Overpass.
mkdir shapes
echo '{"source":"OpenStreetMap","geojson":{"type":"FeatureCollection","features":[]}}' >shapes/940101.json
if "$RUN" power:plant-shapes --dir shapes --restore --ids 940101 --apply; then exit 1; fi
cat >shapes/940101.json <<'JSON'
{"elements":[
 {"type":"way","id":8001,"tags":{"power":"plant","plant:source":"nuclear","name":"Iris"},"geometry":[[-75,41],[-75.1,41],[-75,41.1],[-75,41]]},
 {"type":"way","id":8002,"tags":{"power":"plant","plant:source":"solar","name":"Iris Solar"},"geometry":[[-75.005,40.995],[-74.995,40.995],[-74.995,41.005],[-75.005,41.005],[-75.005,40.995]]}
]}
JSON
"$RUN" power:plant-shapes --dir shapes --ids 940101 --restore --apply | grep 'applied 0 rows'
"$RUN" power:plant-shapes --dir shapes --ids 940101 --tags Solar --limit 1 --apply | grep 'applied 1 rows'
"$RUN" power:plant-shapes --dir shapes --ids 940101 --apply | grep 'applied 0 rows'
cat >data_centers.csv <<'CSV'
Name,Owner,Address,Current power (MW),Current H100 equivalents,Current total capital cost (2025 USD billions)
Quartz Fixture,Fixture Operator,"Austin, TX",100,9000,2.5
CSV
cat >data_center_timelines.csv <<'CSV'
Data center,Date,IT power (MW),Construction status
Quartz Fixture,2026-01-01,50,Groundbreaking
Quartz Fixture,2026-08-01,100,Open
Quartz Fixture,2027-01-01,200,
CSV
cat >epoch_map_unwrapped.json <<'JSON'
{"dataCenters":[{"id":"Quartz Fixture","lngLat":[-97.5,30.2],"shapes":{"features":[{"properties":{"type":"building"},"geometry":{"type":"Polygon","coordinates":[[[-97.5,30.2],[-97.6,30.2],[-97.5,30.3],[-97.5,30.2]]]}}]}}]}
JSON
"$RUN" power:epoch --dir . --author 17 --as-of 2026-10-31 --apply | grep 'applied 2 rows'
"$RUN" power:epoch --dir . --author 17 --as-of 2026-10-31 --apply | grep 'applied 0 rows'
"$RUN" power:site-shapes --dir . --apply | grep 'applied 1 rows'
"$RUN" power:export --ids 940101,940102,940103,940104,940105,940106,940107,940108 --out public.json | grep 'exported 6 rows'
grep -q 'openstreetmap.org/way/8002' public.json
grep -q '"affordableUnits": 22' public.json
grep -q 'Reviewed cooling' public.json
if grep -Eq '"id": (940106|940108)' public.json; then exit 1; fi
if "$RUN" power:export --ids 940103 --out public.json; then exit 1; fi
if "$RUN" power:export --apply --out forbidden.json; then exit 1; fi
test ! -e forbidden.json
SCRIPT
sql <<'SQL'
DO $$ DECLARE campus integer;
BEGIN
 SELECT id INTO STRICT campus FROM "Pin" WHERE "sourceUrl"='https://epoch.ai/data/data-centers#quartz-fixture';
 ASSERT EXISTS(SELECT FROM "PinSiteShape" WHERE "pinId"=940101 AND source='OpenStreetMap' AND "sourceUrl"='https://www.openstreetmap.org/way/8002'), 'fuel-specific shape';
 ASSERT EXISTS(SELECT FROM "PinSiteShape" WHERE "pinId"=campus AND source='Epoch AI' AND jsonb_array_length(geojson->'features')=1), 'Epoch site shape';
 ASSERT EXISTS(SELECT FROM "PinDatacenter" WHERE "pinId"=campus AND "h100Equivalents"=9000 AND "waterGallonsPerDay"=119828), 'Epoch datacenter';
 ASSERT EXISTS(SELECT FROM "PinPerf" WHERE "pinId"=campus AND charts#>>'{0,bars,1,highlight}'='true' AND charts#>>'{0,bars,2,label}'='2027-01-01 (proj.)' AND jsonb_array_length(tables#>'{0,rows}')=2), 'timeline and projection';
 UPDATE "PinPerf" SET charts='[{"sourceUrl":"https://example.org/independent","title":"Existing chart"}]' WHERE "pinId"=campus;
END $$;
SQL
cli <<'SCRIPT'
cd /fixtures/power
export CHRONOPIN_ROOT=/repo CHRONOPIN_OFFLINE=1
"$RUN" power:epoch --dir . --author 17 --apply | grep 'applied 0 rows'
SCRIPT
[ "$(sql -c "SELECT count(*) FROM \"PinPerf\" f JOIN \"Pin\" p ON p.id=f.\"pinId\" WHERE p.\"sourceUrl\"='https://epoch.ai/data/data-centers#quartz-fixture' AND charts#>>'{0,title}'='Existing chart'")" = 1 ]
echo 'Power and construction fixtures passed'
