#!/bin/sh
# Raw saved provider indexes and layout text, replayed in an isolated database.
sql <<'SQL'
INSERT INTO "Person"(id,name,slug,role,jurisdiction,"bioguideId") VALUES
(395801,'Jane Testsenator','fixture-efd','senator','California','X998801'),
(395802,'Mark Example','fixture-clerk','representative','California','X998802'),
(395803,'Mark Example','fixture-wrong-state','representative','Florida','X998803');
SQL
cli <<'SCRIPT'
mkdir /fixtures/disclosures
cd /fixtures/disclosures
export CHRONOPIN_OFFLINE=1
cat >2026FD.xml <<'XML'
<FinancialDisclosure>
<Member><First>Mark</First><Last>Example</Last><FilingType>P</FilingType><DocID>199111</DocID><FilingDate>11/07/2026</FilingDate><StateDst>CA10</StateDst></Member>
<Member><First>Mark</First><Last>Example</Last><FilingType>A</FilingType><DocID>199112</DocID></Member>
</FinancialDisclosure>
XML
echo ' SP Example (TST) [ST]  S (partial) 10/26/2026 10/27/2026 $1,001 - $15,000' >199111.txt
echo '{"recordsFiltered":1,"data":[["Jane","Testsenator","Senator","<a href=\"/search/view/ptr/fixture-01/\">PTR</a>","11/08/2025"]]}' >senate-0.json
cat >senate-fixture-01.html <<'HTML'
<table><tbody><tr><td>1</td><td>11/01/2025</td><td>Self</td><td>TST</td><td>Fixture</td><td>Stock</td><td>Purchase</td><td>$1,001 - $15,000</td></tr></tbody></table>
HTML
"$RUN" people:trades --house --year 2026 --fixtures . --dry-run | grep '"added":1'
"$RUN" people:trades --house --year 2026 --fixtures . | grep '"added":1'
"$RUN" people:trades --house --year 2026 --fixtures . | grep '0 filings processed'
sed -i 's/TST/ABC/' 199111.txt
"$RUN" people:trades --house --year 2026 --fixtures . --replace
"$RUN" people:trades --senate --fixtures . | grep '"added":1'
"$RUN" people:trades --senate --fixtures .
SCRIPT
sql <<'SQL'
DO $$
BEGIN
 ASSERT (SELECT count(*)=1 AND bool_and("personId"=395802 AND ticker='ABC' AND owner='spouse' AND "amountHigh"=15000) FROM "PersonTrade" WHERE "filingId"='199111' AND chamber='house');
 ASSERT (SELECT count(*)=1 AND bool_and("personId"=395801 AND ticker='TST' AND "txType"='purchase') FROM "PersonTrade" WHERE "filingId"='fixture-01' AND chamber='senate');
END $$;
SQL
