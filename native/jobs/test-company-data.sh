# Included from test.sh. All provider responses come from local fixtures.
sql <<'SQL'
INSERT INTO "Company"(id,name,"tickerSymbol","websiteUrl")
 VALUES (350020,'Archive Fixture','FXT','https://example.org/');
SQL
cli <<'SCRIPT'
cd /fixtures
export CHRONOPIN_OFFLINE=1
cat >company-responses.json <<'JSON'
{"350020":{"wiki":{"title":"Archive Fixture","extract":"Archive Fixture makes clocks and other precision instruments. It was founded in 1970."},"entity":{"labels":{"ja":{"value":"時計工房"}}},"marketCap":{"data":{"summaryData":{"MarketCap":{"value":"$73,250,010"}}}}}}
JSON
for op in companies:logos companies:local-names companies:marketcap companies:describe; do
 "$RUN" "$op" --id 350020 --dry-run | grep '1 companies selected'
 "$RUN" "$op" --id 350020 --file company-responses.json
 "$RUN" "$op" --id 350020 --dry-run | grep '0 companies selected'
done
for op in duplicates:suggest duplicates:feed duplicates:verify; do
 "$RUN" "$op" --id 350004 --dry-run
done
echo '{"pins":{}}' >empty-company-cache.json
for op in hotels:rubric:prod reviews:sentiment:prod reviews:critic:prod; do
 "$RUN" "$op" --cache empty-company-cache.json --out "$op-plan.json" | grep 'requests planned'
done
SCRIPT
sql <<'SQL'
DO $$ BEGIN
 ASSERT EXISTS (SELECT FROM "Company" WHERE id=350020 AND "marketCap"=73250010 AND description LIKE 'Archive Fixture%' AND "logoUrl" IS NOT NULL AND "localNames"::text LIKE '%時計工房%'), 'Company provider fixture';
END $$;
SQL
cli <<'SCRIPT'
cd /fixtures
export CHRONOPIN_OFFLINE=1
echo '[{"id":4123,"name":"ARCHIVE FIXTURE"}]' >remote-companies.json
echo '[{"company":"Archive Fixture","executives":[{"name":"Example Executive","title":"Chief Executive"}]}]' >execs-remote.json
"$RUN" companies:parents --set 'Archive Fixture=Fixture Holding' --prod --companies-file remote-companies.json --dry-run | grep 'PUT /api/companies/4123/parent'
"$RUN" companies:executives --apply execs-remote.json --prod --companies-file remote-companies.json --dry-run | grep 'PUT /api/companies/4123/executives'
if "$RUN" companies:executives --apply execs-remote.json --prod --companies-file remote-companies.json; then exit 1; fi
echo '[{"id":1,"name":"Archive Fixture"},{"id":2,"name":"archive fixture"}]' >ambiguous-companies.json
if "$RUN" companies:parents --set 'Archive Fixture=Fixture Holding' --prod --companies-file ambiguous-companies.json --dry-run; then exit 1; fi
SCRIPT
[ "$(sql -c 'SELECT count(*) FROM "Company" WHERE name=$$Fixture Holding$$')" = 0 ]
[ "$(sql -c 'SELECT count(*) FROM "CompanyExecutive" WHERE "companyId"=350020')" = 0 ]
