#!/bin/sh
# Sourced by the disposable PostGIS test. Synthetic names, no external requests.
cli <<'SCRIPT'
export CHRONOPIN_OFFLINE=1
mkdir /fixtures/people-extra
cd /fixtures/people-extra
cat >sample.json <<'DATA'
{"profiles":[{"name":"Fixture Member","profile":{"name":"Fixture Member","role":"senator","jurisdiction":"Maine","office":"United States Senator from Maine","contributions":[{"title":"Test contribution","kind":"work","reference":"test-101","sourceUrl":"https://example.org/fixture-member"}],"researchNotes":[{"topic":"other","coverage":"partial","checkedDate":"2025-06-01","note":"Fixture only."}]}}]}
DATA
"$RUN" people:autopilot --file sample.json | grep '"create"'
"$RUN" people:autopilot --file sample.json --apply | grep '"create"'
"$RUN" people:autopilot --file sample.json --apply | grep '"unchanged"'
"$RUN" people:apply --prod --base https://example.org --only fixture-member --dry-run | grep 'would send fixture-member'
if "$RUN" people:apply --prod --base https://example.org --only fixture-member, --dry-run; then exit 1; fi
if "$RUN" people:apply --prod --base https://example.org --only absent-slug --dry-run; then exit 1; fi
"$RUN" people:wiki --sources --limit 1 --dry-run | grep '1 cited link'
echo '{"profiles":[{"name":"Fixture Member","portfolios":[{"key":"sample","name":"Sample","scope":"strategy","asOf":"2024-05-12","checkedAt":"2024-05-13","sourceUrl":"https://example.org/fund","complete":true,"holdings":[{"symbol":"xyz","name":"XYZ","weightPercent":100}]}]}]}' >holdings.json
"$RUN" people:holdings --file holdings.json --apply | grep '"changed": true'
"$RUN" people:holdings --file holdings.json --apply | grep '"changed": false'
echo '{"features":[{"properties":{"NAME":"Maine","STATE":"23"},"geometry":{"type":"Polygon","coordinates":[[[-69,44],[-69,45],[-68,45],[-69,44]]]}}]}' >states.geojson
echo '{"features":[]}' >districts.geojson
"$RUN" people:districts --dir . --date 2026-10-01 --apply >seats.json
grep fixture-member seats.json
echo ' SP Demo (ABC) [ST] P 01/01/2026 01/02/2026 $1,001 - $15,000' >report.txt
env -u DATABASE_URL "$RUN" people:ptr-probe --file report.txt --out trades.json
grep '"amountHigh": 15000' trades.json
if "$RUN" people:full-profiles --file sample.json --apply; then exit 1;fi
SCRIPT
[ "$(sql -c 'SELECT count(*) FROM "PersonDistrict" d JOIN "Person" p ON d."personId"=p.id WHERE p.slug=$$fixture-member$$ AND d.label=$$Maine$$')" = 1 ]
[ "$(sql -c 'SELECT count(*) FROM "PersonContribution" WHERE reference=$$test-101$$')" = 1 ]
[ "$(sql -c 'SELECT count(*) FROM "PersonWiki" WHERE page LIKE $$%https://example.org/fixture-member%$$')" = 1 ]
sql <<'SQL'
INSERT INTO "Person"(id,name,slug) SELECT n,'Review Fixture '||n,'review-fixture-'||n FROM generate_series(1275,1328) AS n;
SQL
sql <<'SQL' | docker exec -i "$name-cli" sh -eu -c 'cat >/fixtures/people-extra/full.json'
SELECT jsonb_build_object('sourceAudit',jsonb_build_array(jsonb_build_object('url','https://example.org/chart','verification','Verified in fixture')),
 'profiles',jsonb_agg(jsonb_build_object('name',name,'profile',jsonb_build_object('name',name,'office','Fixture office',
 'description',repeat('A reviewed profile for local validation. ',12)||'End.',
 'contributions',jsonb_build_array(jsonb_build_object('title','Public review','kind','work','reference','record','sourceUrl','https://example.org/chart'))))))
 FROM "Person" WHERE id BETWEEN 1275 AND 1328;
SQL
cli <<'SCRIPT'
cd /fixtures/people-extra
export CHRONOPIN_OFFLINE=1
"$RUN" people:full-profiles --file full.json --apply --out first.json
"$RUN" people:full-profiles --file full.json --apply --out second.json
test "$(grep -c '"update"' first.json)" = 54
test "$(grep -c '"unchanged"' second.json)" = 54
SCRIPT
[ "$(sql -c 'SELECT count(*) FROM "PersonWiki" WHERE "personId" BETWEEN 1275 AND 1328 AND page LIKE $$%https://example.org/chart%$$')" = 54 ]
cli <<'SCRIPT'
export CHRONOPIN_OFFLINE=1
cd /fixtures/people-extra
mkdir -p scripts/people/data
echo '{"profiles":[{"name":"Fixture Member","profile":{"contributions":[{"reference":"autopilot-33","sourceUrl":"https://start.joinautopilot.com/strategies/fixture"}]}}]}' >scripts/people/data/autopilot.json
echo '{"portfolioKey":33,"name":"Demo portfolio","holdings_as_of":"2025-04-01","other_holdings_count":0,"other_weight_pct":0,"holdings":[{"symbol":"demo","name":"Example","weight_pct":100}],"as_of":"2025-04-01","start":"2020-01-02","performance":{"monthly":0.02},"performanceDisclosure":"Simulated portfolio."}' >autopilot-33.json
CHRONOPIN_ROOT="$PWD" env -u DATABASE_URL "$RUN" people:holdings --refresh-dir . --date 2025-04-02 --out strategy.json
grep '"sha256"' strategy.json
"$RUN" people:holdings --file strategy.json --apply | grep '"changed": true'
sed 's/2025-04-01/2025-03-01/g' strategy.json >stale.json
if "$RUN" people:holdings --file stale.json --apply; then exit 1;fi
"$RUN" backup:data --only people --dir /fixtures/people-extra/export
grep -q 'Maine' export/seedPeople.json
grep -q 'nil-min' export/seedPeople.json
grep -q 'S0ME0002' export/seedPeople.json
grep -q 'C001' export/seedPeople.json
SCRIPT
[ "$(sql -c 'SELECT jsonb_array_length(h.portfolios) FROM "PersonHoldings" h JOIN "Person" p ON p.id=h."personId" WHERE p.slug=$$fixture-member$$')" = 2 ]
cli <<'SCRIPT'
cd /fixtures/people-extra
export CHRONOPIN_OFFLINE=1
echo '[{"id":9700251,"name":"Example"}]' >remote-people.json
echo '[{"id":9700251,"name":"Example"},{"id":9700252,"name":"Example"}]' >ambiguous.json
echo '[{"filingId":"sample","sourceUrl":"https://example.org/filing","filedDate":"2026-01-02","rows":[{"desc":"Demo","type":"sale","date":"2026-01-01","amount":"$1,001 - $15,000"}]}]' >remote-filing.json
"$RUN" people:oge-transcribed --prod --people-file remote-people.json --file remote-filing.json --person Example --dry-run | grep '1 reports, 1 rows'
if "$RUN" people:oge-transcribed --prod --people-file ambiguous.json --file remote-filing.json --person Example --dry-run; then exit 1; fi
if "$RUN" people:oge-transcribed --prod --people-file remote-people.json --file remote-filing.json --person Example; then exit 1; fi
echo '[{"id":{"bioguide":"A000001"}}]' >legislators-current.json
echo '[{"id":{"bioguide":"B000002"},"name":{"first":"Former","last":"Member"},"terms":[{"start":"2021-01-03","end":"2023-01-03","type":"rep","state":"ME","district":1,"party":"Independent"}]}]' >legislators-historical.json
"$RUN" people:terms --dir . --prod --people-file remote-people.json | grep '1 changes'
if "$RUN" people:terms --dir . --prod --people-file remote-people.json --apply; then exit 1; fi
SCRIPT
# Archived provider responses can be replayed without contacting any service.
sql <<'SQL'
INSERT INTO "Person"(id,name,slug,role,"bioguideId","leftOfficeDate") VALUES
 (351077,'Example Speaker','example-speaker','representative','X999977',NULL),
 (351078,'Example Senator','example-senator','senator','X999978','2023-01-03');
SQL
cli <<'SCRIPT'
cd /fixtures/people-extra
export CHRONOPIN_OFFLINE=1
cat >records.json <<'JSON'
{
 "enrich":{"results":{"bindings":[{"bio":{"value":"X999977"},"p":{"value":"https://www.wikidata.org/entity/Q999977"},"article":{"value":"https://en.wikipedia.org/wiki/Example_Speaker"}}]}},
 "education":{"results":{"bindings":[{"article":{"value":"https://en.wikipedia.org/wiki/Example_Speaker"},"p":{"value":"https://www.wikidata.org/entity/Q999977"},"degreeLabel":{"value":"Juris Doctor"}}]}},
 "tenure":{"results":{"bindings":[{"bio":{"value":"X999977"},"pos":{"value":"http://www.wikidata.org/entity/Q13218630"},"start":{"value":"2019-01-03T00:00:00Z"}}]}},
 "laws":{"X999977":{"pages":[{"sponsoredLegislation":[{"latestAction":{"text":"Introduced."}}],"pagination":{"count":2,"next":"https://api.congress.gov/v3/member/X999977/sponsored-legislation?offset=1&limit=1"}},{"sponsoredLegislation":[{"type":"HR","number":"11","title":"Fixture statute","congress":117,"latestAction":{"text":"Became Public Law No: 117-3.","actionDate":"2022-09-01"}}],"pagination":{"count":2}}]}},
 "salary":{"pages":[{"objects":[{"role_type":"representative","person":{"bioguideid":"X999977"},"startdate":"2019-01-03","enddate":"2021-01-03","leadership_title":null}],"meta":{"offset":0,"total_count":2,"next":"/api/v2/role?offset=1"}},{"objects":[{"role_type":"representative","person":{"bioguideid":"X999977"},"startdate":"2019-01-03","enddate":"2021-01-03","leadership_title":"Speaker"}],"meta":{"offset":1,"total_count":2}}]},
 "former":{"results":{"bindings":[{"p":{"value":"http://www.wikidata.org/entity/Q999979"},"pLabel":{"value":"Executive Example"},"pos":{"value":"http://www.wikidata.org/entity/Q11699"},"start":{"value":"2009-01-20"},"end":{"value":"2013-01-20"}}]}}
}
JSON
echo '{"X999977":{"sponsoredLegislation":[],"pagination":{"next":"another page"}}}' >incomplete-laws.json
if "$RUN" people:import --laws --file incomplete-laws.json; then exit 1; fi
echo '{"pages":[{"objects":[{"role_type":"senator"}],"meta":{"offset":0,"total_count":2}}]}' >truncated.json
if "$RUN" people:import --salary --file truncated.json; then exit 1; fi
if "$RUN" people:import --laws --limit 1; then exit 1; fi
if "$RUN" people:import --enrich --limit 1; then exit 1; fi
"$RUN" people:import --salary-former --salary-current --dry-run
for i in 1 2;do
 "$RUN" people:import --file records.json --enrich --education --tenure --salary --laws --former
done
"$RUN" people:import --salary-former --salary-current
SCRIPT
sql <<'SQL'
DO $$ BEGIN
 ASSERT EXISTS (SELECT FROM "Person" WHERE id=351077 AND "educationLevel"=4 AND "inOfficeSince"='2019-01-03' AND "utcLawsCheckedDateTime" IS NOT NULL), 'imported credentials';
 ASSERT EXISTS (SELECT FROM "PersonContribution" WHERE "personId"=351077 AND reference='Pub. L. 117-3'), 'enacted law';
 ASSERT (SELECT count(*) FROM "PersonEarning" WHERE "personId"=351077 AND amount=223500)=2, 'midyear salary';
 ASSERT EXISTS (SELECT FROM "PersonEarning" WHERE "personId"=351078 AND year=2022 AND amount=174000), 'former salary year';
 ASSERT (SELECT count(*) FROM "Person" WHERE name='Executive Example' AND role='vice-president')=1, 'former executive';
END $$;
SQL
