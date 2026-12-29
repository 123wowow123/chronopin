#!/bin/sh
# Uses only the private test network, local snapshots and generated icon bytes.
sql <<'SQL'
INSERT INTO "Pin"(id,"userId",title,address,"utcStartDateTime","sourceUrl") VALUES
(393001,17,'Kitchen','West Street, Sapporo, Japan','2024-01-01','https://example.org/kitchen');
SQL
cli <<'SCRIPT'
export CHRONOPIN_OFFLINE=1 CHRONOPIN_ROOT=/repo
mkdir /fixtures/hospitality
cd /fixtures/hospitality
mkdir dishes media-store guides
echo '{"found":{"West Street, Sapporo, Japan":{"lat":43.0618,"lon":141.3545}}}' >geocode.json
"$RUN" places:geocode-missing --snapshot geocode.json --out places.json --apply
grep -q '43.0618' places.json
echo '{"test/retired":"https://example.org/absent-activity"}' >changes.json
"$RUN" activities:sync-fixes --file changes.json --out activity.json
test -s activity.json
echo '{"pins":[],"content":[],"specials":[]}' >snapshot.json
"$RUN" hotels:expand-travel-shelves --snapshot snapshot.json --out travel.json
grep -q sourceUrl travel.json
if "$RUN" hotels:seed-budget-friendly-resorts >seed.log 2>&1; then exit 1; fi
grep -q 'Retired unsafe seed' seed.log
"$RUN" hotels:resort-reviews --out reviews.json
"$RUN" hotels:resort-rubrics --out rubrics.json
"$RUN" restaurants:dining-reviews --out dining.json
for report in reviews.json rubrics.json dining.json; do test -s "$report"; done
"$RUN" restaurants:check-fallback
"$RUN" restaurants:import-guide --snapshot snapshot.json --out guide.json
grep -q 'sourceUrl' guide.json
echo '{"specials":[],"pins":[],"content":[{"id":42,"enabled":true,"revision":5,"profile":{"pinSourceUrl":"http://www.example.org/branch/","menu":{"menus":[{"items":[{"name":"Soup","reviews":[{"sourceUrl":"https://other.invalid"}]}]}]}}}]}' >saved.json
"$RUN" restaurants:audit-guides --snapshot saved.json --out audit.json
grep -q 'example.org/branch' audit.json
echo '[{"pinSourceUrl":"https://example.org/branch","itemName":"Soup","review":{"sourceUrl":"https://review.invalid","quote":"good"}}]' >reviews-in.json
"$RUN" restaurants:menu-reviews --file reviews-in.json --snapshot saved.json --out menu-plan.json
grep -q 'review.invalid' menu-plan.json
echo '{"title":"Happy Hour","sections":[{"title":"Food","items":[{"title":"Crab cake","price":20}]}]}' >offer.json
"$RUN" restaurants:import-special-menu --file offer.json --out converted.json
grep -q 'Crab cake' converted.json
echo '{"entries":[{"specialSourceUrl":"https://example.org","opening":{"day":"2010-04-01","openedAt":"2010","precision":"year","dateConfidence":"estimated","quote":"In 2010","reason":"Approximate","sourceTitle":"Paper","sourceUrl":"https://news.example.org"}}]}' >repair.json
echo '{"pins":[],"content":[],"specials":[{"enabled":true,"profile":{"pinSourceUrl":"https://example.org","address":"Main","name":"Cafe","neighborhood":"Centre","checkedAt":"2010-04-01"}}]}' >venue.json
"$RUN" restaurants:repair-specials --snapshot venue.json --file repair.json --out opening.json
grep -q '2010-04-01T00:00:00Z' opening.json
cp ../commands/icons/apple-touch-icon.png dishes/cake.png
"$RUN" restaurants:upload-dishes --input dishes --dir media-store --apply --out uploaded.json
test -s media-store/r/v1/240/restaurant-dishes/dishes/cake-*.webp
"$RUN" restaurants:upload-pins --dir media-store --out pins.json
"$RUN" restaurants:upload-specials --dir media-store --out specials.json
"$RUN" restaurants:merge-guides --input guides --out merged.json
grep -q 'restaurantDetails' merged.json
echo '[{"pinSourceUrl":"https://example.org/kitchen","image":"https://img.chronopin.com/thumb/test.png","imageSourceUrl":"https://example.org/kitchen/image","imageCredit":"Test kitchen"}]' >credits.json
cp dishes/cake.png "$(printf %s https://img.chronopin.com/thumb/test.png | sha256sum | cut -d' ' -f1)"
for pass in 1 2; do
    "$RUN" restaurants:backfill-media --file credits.json --fixtures . --apply | grep 393001
done
SCRIPT
[ "$(sql -c 'SELECT count(*) FROM "Pin" p JOIN "PinMedium" pm ON p.id=pm."pinId" JOIN "Medium" m ON m.id=pm."mediumId" WHERE p.id=393001 AND ST_Y(p.location::geometry)=43.0618 AND m."authorName"=$$Test kitchen$$')" = 1 ]
echo 'Hospitality checks passed'
