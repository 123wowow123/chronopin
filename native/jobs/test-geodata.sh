#!/bin/sh
# Sourced by test.sh inside the isolated PostGIS suite. Only local fixture
# imports write data. Provider and publication commands stay offline.
sql <<'SQL'
INSERT INTO "User"(id,"userName","firstName","lastName",email)
VALUES (39001,'geotest','Geo','Fixture','geotest@example.org');
INSERT INTO "Pin"(id,"userId",title,"dateConfidence","allDay","utcStartDateTime","sourceUrl",location)
VALUES
 (39001,39001,'Harbour run','scheduled',true,'2028-04-20','https://example.org/run',NULL),
 (39002,39001,'North ward election','scheduled',true,'2028-05-01','https://example.org/election',NULL),
 (39003,39001,'Monaco Grand Prix','scheduled',true,'2028-05-21','https://example.org/gp',ST_SetSRID(ST_MakePoint(7.424,43.734),4326)::geography),
 (39004,39001,'Cyclone Ada','confirmed',false,'2024-02-28','https://eonet.gsfc.nasa.gov/api/v3/events/TEST-ADA',NULL);
INSERT INTO "PinTag"("pinId",name,kind,source) VALUES (39003,'Formula 1','topic','user');
SQL
cli <<'SCRIPT'
export CHRONOPIN_OFFLINE=1 CHRONOPIN_ROOT=/fixtures/geo
mkdir /fixtures/geo
cd /fixtures/geo
reject() {
    if "$RUN" "$@" >rejected.log 2>&1; then
        echo "Unexpected success for $*" >&2
        exit 1
    fi
}
echo '[[-63.57,44.65],[-63.58,44.66],[-63.61,44.67]]' >course.json
echo '[[0,3],[1.8,28],[5.05,12]]' >profile.json
"$RUN" routes:course-line --pins 39001 --file course.json --profile profile.json \
    --source "Harbour club" --url https://example.org/map --out course-plan.json --apply
grep -Fq '"lengthM":5050' course-plan.json
echo '[[0,10],[3,25],[1,22]]' >bad-profile.json
reject routes:course-line --pins 39001 --file course.json --profile bad-profile.json --source Club
grep -q 'ordered elevation' rejected.log

# The second OSM way runs backwards. Only the route command should join it.
cat >osm.json <<'JSON'
{"elements":[{"type":"relation","id":909,"members":[
 {"type":"way","geometry":[{"lon":-63.57,"lat":44.65},{"lon":-63.58,"lat":44.66}]},
 {"type":"way","geometry":[{"lon":-63.61,"lat":44.67},{"lon":-63.58,"lat":44.66}]}]}]}
JSON
"$RUN" routes:osm-route --pins 39001,39002 --file osm.json --dry-run --out joined.json
grep -Fq '"type":"LineString"' joined.json
grep -Fq '"pinId":39002' joined.json
"$RUN" routes:osm-line --pins 39001 --kind powerline --tol 0.0005 --file osm.json --apply --out utility.json
grep -Fq '"type":"MultiLineString"' utility.json
grep -Fq 'openstreetmap.org/relation/909' utility.json
"$RUN" routes:prod --out export.json
grep -Fq '"pinSourceUrl":"https://example.org/run"' export.json
grep -Fq 'Harbour club + OpenStreetMap' export.json

cat >circuits.json <<'JSON'
{"type":"FeatureCollection","features":[
 {"type":"Feature","properties":{"length":3337,"firstgp":1950},"geometry":{"type":"LineString","coordinates":[[7.424,43.734],[7.426,43.736],[7.427,43.733],[7.424,43.734]]}}]}
JSON
"$RUN" routes:race-circuits --file circuits.json --out nearest.json --apply
grep -Fq '"pinId":39003' nearest.json
grep -Fq '"firstGp":1950' nearest.json
"$RUN" routes:race-circuits --file circuits.json --out assigned.json
if grep -Fq '"pinId":39003' assigned.json; then exit 1; fi

# Replaying the same validated source from cache must retain its digest.
printf '選舉區,選舉區範圍\n第一選舉區,北區\n' >taiwan-districts.csv
"$RUN" boundaries:fetch-large2 --only taiwan-districts.csv --fixtures . --dir cache --apply --out inventory.json
grep -Fq '"origin":"fixture"' inventory.json
"$RUN" boundaries:fetch --group large2 --only taiwan-districts.csv --dir cache --out cached.json
grep -Fq '"origin":"cache"' cached.json
grep -Fq "$(sha256sum taiwan-districts.csv | cut -d' ' -f1)" cached.json

cat >districts.json <<'JSON'
[{"pinId":39002,"pinTitle":"North ward election","name":"North ward","kind":"district","vintage":"2028","source":"City registrar","sourceUrl":"https://example.org/plan","url":"https://example.org/districts.json","match":{"field":"ward","value":7}}]
JSON
cat >39002-district.json <<'JSON'
{"type":"FeatureCollection","features":[
 {"type":"Feature","properties":{"ward":6},"geometry":{"type":"Polygon","coordinates":[[[-63,44],[-62,44],[-62,45],[-63,44]]]}},
 {"type":"Feature","properties":{"ward":7},"geometry":{"type":"Polygon","coordinates":[[[-64,44],[-63,44],[-63,45],[-64,45],[-64,44]]]}}]}
JSON
"$RUN" boundaries:import --manifest districts.json --fixtures . --apply --out boundary.json
grep -Fq '"vintage":"2028"' boundary.json
sed 's/North ward election/Wrong title/' districts.json >wrong.json
reject boundaries:import --manifest wrong.json --fixtures . --apply
grep -q 'Pin title mismatch' rejected.log
echo '[{"pinId":39002,"pinTitle":"North ward election","address":null,"latitude":44.65,"longitude":-63.57,"sourceUrl":"https://example.org/centre"}]' >centre.json
"$RUN" boundaries:centres --manifest centre.json --apply --out centre-first.json
grep -Fq '"changed":true' centre-first.json
"$RUN" boundaries:centres --manifest centre.json --out centre-second.json
grep -Fq '"changed":false' centre-second.json
echo '[{"pinId":39002,"pinTitle":"North ward election","checkedAt":"2028-01-03","paragraphs":["Boundary pending final approval."],"references":[{"title":"Approval minutes","url":"https://example.org/minutes"}]}]' >wiki.json
"$RUN" boundaries:research-wikis --file wiki.json --out wiki-preview.json
grep -Fq '"verified":false' wiki-preview.json

cat >storms.json <<'JSON'
{"events":[{"title":"Cyclone Ada","link":"https://eonet.gsfc.nasa.gov/api/v3/events/TEST-ADA","sources":[{"id":"JTWC"}],"closed":"2024-03-02","geometry":[
 {"date":"2024-03-01","coordinates":[52.5,-21.5],"magnitudeValue":40},
 {"date":"2024-02-28","coordinates":[54.5,-18.5],"magnitudeValue":55},
 {"date":"2024-02-29","coordinates":[53.5,-20.5],"magnitudeValue":85}]}]}
JSON
"$RUN" events:storms --fixtures . --days 30 --min-kts 85 --out track.json
grep -Fq '"points":[[-18.5,54.5],[-20.5,53.5],[-21.5,52.5]]' track.json
grep -Fq 'Joint Typhoon Warning Center' track.json
"$RUN" events:storms --fixtures . --min-kts 86 --out weaker.json
test "$(cat weaker.json)" = '[]'
"$RUN" events:storm-imagery --pin 39004 --fixtures . --out frames.json
for day in 2024-02-28 2024-02-29 2024-03-01; do grep -Fq "TIME=$day" frames.json; done

cat >gdacs.json <<'JSON'
{"features":[
 {"properties":{"eventid":77,"episodeid":2,"country":"Kenya","alertlevel":"Red","fromdate":"2024-05-01","todate":"2024-05-05","source":"GLOFAS","url":{"geometry":"https://www.gdacs.org/77"}},"geometry":{"coordinates":[36.8,-1.3]}},
 {"properties":{"eventid":77,"episodeid":1,"country":"Kenya","alertlevel":"Orange","fromdate":"2024-05-01","todate":"2024-05-02","source":"GLOFAS"},"geometry":{"coordinates":[36.8,-1.3]}}]}
JSON
echo '{"features":[{"properties":{"Class":"Poly_Affected"},"geometry":{"type":"Polygon","coordinates":[[[36,-2],[37,-2],[37,-1],[36,-2]]]}}]}' >gdacs-77.json
"$RUN" events:gdacs --fixtures . --days 90 --out floods.json
grep -Fq 'GDACS red alert' floods.json
grep -Fq '"observedAt":"2024-05-05"' floods.json
if grep -Fq 'GDACS orange alert' floods.json; then exit 1; fi
"$RUN" events:volcanoes --out eruptions.json
grep -Fq 'Kanlaon erupts' eruptions.json
grep -Fq 'Anak Krakatau erupts' eruptions.json
echo '{"features":[{"properties":{"time":1709157600000,"type":"earthquake","url":"https://earthquake.usgs.gov/earthquakes/eventpage/usgeo1","mag":6.2,"place":"14 km SW of Hualien, Taiwan"},"geometry":{"coordinates":[121.5,23.9,12.3]}}]}' >earthquakes.json
"$RUN" events:earthquakes --fixtures . --min-mag 6 --out quakes.json
grep -Fq 'M 6.2 earthquake' quakes.json
SCRIPT

sql <<'SQL'
DO $$
BEGIN
 IF NOT EXISTS (SELECT FROM "PinSiteShape" WHERE "pinId"=39001 AND jsonb_array_length(geojson->'features')=2
   AND geojson #>> '{features,0,properties,lengthM}'='5050'
   AND geojson #>> '{features,1,properties,kind}'='powerline') THEN
   RAISE EXCEPTION 'Utility import lost the existing course';
 END IF;
 IF NOT EXISTS (SELECT FROM "PinSiteShape" s JOIN "Pin" p ON p.id=s."pinId" WHERE p.id=39002
   AND jsonb_array_length(geojson->'features')=1 AND geojson #>> '{features,0,geometry,coordinates,0,0,0}'='-64'
   AND abs(ST_Y(p.location::geometry)-44.65)<1e-9 AND p."longFormSummary" IS NULL) THEN
   RAISE EXCEPTION 'Unexpected district, centre or research preview write';
 END IF;
END $$;
SQL
