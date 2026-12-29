#!/bin/sh
# Sourced after test-commands.sh on the private fixture database. Source URLs
# identify records only. The image inputs and workbook are local.
sql <<'SQL'
INSERT INTO "Pin"(id,"userId",title,"sourceUrl","utcStartDateTime") VALUES
(396710,17,'Offline factory','https://example.org/works','2026-04-03'),
(396711,17,'Offline vehicle','https://example.org/car','2026-04-04');
SQL
cli <<'SCRIPT'
export CHRONOPIN_OFFLINE=1
"$RUN" industry:forecasts
mkdir /fixtures/imports
cd /fixtures/imports
reject(){
  if "$RUN" "$@" >reject.log 2>&1; then
    echo "Unexpected success for $1" >&2
    exit 1
  fi
}
reject earnings:annual --out annual.json
grep -q 'Requires Wikidata access' reject.log
test ! -e annual.json

cat >delegated <<'DATA'
apnic|JP|ipv4|1.0.0.8|4
apnic|CN|ipv4|1.0.0.4|4
apnic|CN|ipv4|1.0.0.0|4
apnic|CN|ipv6|2400:3200::|32
DATA
"$RUN" data:china-ranges --file delegated --out ranges.json
grep -Fq '"v4":[[16777216,16777223]]' ranges.json
grep -Fq '"v6":[[' ranges.json
echo 'apnic|CN|ipv6|2400:3200::1|32' >>delegated
reject data:china-ranges --file delegated --out invalid.json
grep -q 'Unaligned IPv6 allocation' reject.log
test ! -e invalid.json

mkdir photos store cars
cp ../commands/icons/icons/icon-512.png photos/item.png
cat >candidates.json <<'JSON'
{"offline-product":{"name":"Local product","file":"item.png","source":"https://example.org/item.png","page":"https://example.org/item","whole":true}}
JSON
sed 's|"item.png"|"../candidates.json"|' candidates.json >escape.json
reject products:picture-gather --input photos --file escape.json
grep -q 'Invalid image path' reject.log
"$RUN" products:picture-gather --input photos --file candidates.json
grep -q 'offline-product' photos/upload.json
"$RUN" products:picture-sheets --input photos
test -s photos/sheets/sheet-01.jpg
grep -q 'offline-product' photos/sheets/index.json
"$RUN" products:picture-upload --file photos/upload.json --input photos --public-url https://example.org/thumb --dry-run --out preview.json
grep -q 'competitor-pictures/.*\.webp' preview.json
"$RUN" products:picture-upload --file photos/upload.json --input photos --public-url https://example.org/thumb --dir store --apply --out saved.json
cmp preview.json saved.json
set -- store/competitor-pictures/*.webp
test "$#" = 1 && test -s "$1" || exit 1
grep -Fq "https://example.org/thumb/${1#store/}" saved.json

# Duplicated invalid URLs count as separate targets but cannot be fetched.
cat >audit.json <<'JSON'
{"tables":[{"table":"PinDining","undated":[{"review":{"url":"file:///invalid"}},{"review":{"url":"file:///invalid"}},{"review":{"url":"https://guide.michelin.com/fixture"}},{"review":{}}]}]}
JSON
"$RUN" products:review-dates --audit audit.json --output dates.json
grep -q '"targets": 2' dates.json
grep -q 'Page could not be opened' dates.json
if grep -q michelin dates.json; then exit 1; fi

# Verify identity checks before applying a factory profile. Unknown scores
# must stay null instead of becoming zero.
axis='{"basis":"unknown","score":null,"reasoning":"No published measurements","sources":[]}'
cat >factory.json <<JSON
[{"key":"plant","pinIds":{"local":396710},"title":"Offline factory","sourceUrl":"https://example.org/works","profile":{"source":"session","rubricYear":2026,"assessmentDate":"2026-04-02","sector":"Vehicles","status":"construction","metrics":[],"axes":{"scale":$axis,"automation":$axis,"technical":$axis,"efficiency":$axis,"supplyChain":$axis,"workforce":$axis}}}]
JSON
sed 's/Offline factory/Other factory/' factory.json >wrong.json
reject factories:capability --file wrong.json --apply
grep -q 'Factory identity changed' reject.log
"$RUN" factories:capability --file factory.json --only plant --dry-run >factory-plan
grep -q '"rows":1' factory-plan
"$RUN" factories:capability --file factory.json --only plant --apply

# Only two figures are backed by accepted evidence. A rejected claim must
# not be written, even when the source URL matches.
cat >cars/chk.json <<'JSON'
[[396711,{"sourceUrl":"https://example.org/sales","quote":"January total"},"ok"],[396711,{"sourceUrl":"https://example.org/sales","quote":"February total"},"ok"],[396711,{"sourceUrl":"https://example.org/sales","quote":"Rumor"},"rejected"]]
JSON
cat >cars/batch.out.json <<'JSON'
{"pins":[{"pinId":396711,"figures":[{"sourceUrl":"https://example.org/sales","quote":"January total","period":"January","metric":"units","value":110},{"sourceUrl":"https://example.org/sales","quote":"February total","period":"February","metric":"units","value":121},{"sourceUrl":"https://example.org/sales","quote":"Rumor","metric":"units","value":999}]}]}
JSON
"$RUN" sales:cars --dir cars --dry-run >sales-plan
grep -q '"rows":1' sales-plan
"$RUN" sales:cars --dir cars --apply

# Two-cycle synthetic Census workbook. Its two sheets follow the source
# layout, including cycle IDs in D and collection end dates in H.
reject industry:btos --dry-run
grep -q 'Offline BTOS needs --file' reject.log
base64 -d >survey.xlsx <<'XLSX'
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
Mi54bWxQSwUGAAAAAAYABgCLAQAADAYAAAAA
XLSX
"$RUN" industry:btos --file survey.xlsx --dry-run >survey-plan
grep -q '"through":"2026-01-02"' survey-plan
"$RUN" industry:btos --file survey.xlsx >survey-saved
cmp survey-plan survey-saved
SCRIPT
sql <<'SQL'
DO $$
BEGIN
  ASSERT EXISTS (SELECT 1 FROM "CompetitorPicture" WHERE key='offline-product'
    AND "imageUrl" LIKE 'https://example.org/thumb/competitor-pictures/%.webp'
    AND "sourceUrl"='https://example.org/item.png'), 'Local competitor upload';
  ASSERT EXISTS (SELECT 1 FROM "PinFactory" WHERE "pinId"=396710
    AND profile->>'sector'='Vehicles' AND (profile::jsonb#>'{axes,scale,score}')='null'::jsonb), 'Factory profile';
  ASSERT (SELECT count(*)=2 AND sum(value)=231 FROM "PinSales" WHERE "pinId"=396711), 'Reviewed sales only';
  ASSERT EXISTS (SELECT 1 FROM "IndustryForecast" WHERE slug='us-ai-adoption'
    AND (snapshot#>>'{0,points,0,value}')::numeric=18
    AND (snapshot#>>'{1,points,1,value}')::numeric=23.5), 'Survey rows and cycle dates';
END $$;
SQL
