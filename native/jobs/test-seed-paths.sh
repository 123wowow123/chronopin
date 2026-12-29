#!/bin/sh
# Legacy path overrides on a disposable database only.
sql <<'SQL'
INSERT INTO "PinTranslation"("pinId",locale,title,"sourceHash") VALUES(1,'fr','Essai','0123456789abcdef0123456789abcdef01234567');
SQL
cli <<'SCRIPT'
cd /fixtures
"$RUN" backup:data --only public --dir public-files --pinfile fixture-pins.json.gz --companyfile fixture-co.json --publicuserfile fixture-people.json.gz >/dev/null
test -s fixture-pins.json.gz
test ! -e public-files/seedPins.json
test "$(stat -c %a fixture-people.json.gz)" = 600
gzip -cd fixture-people.json.gz | grep 'example'
"$RUN" create:search --dry-run --pinfile fixture-pins.json.gz
if "$RUN" backup:data --only public --dir no-export --pinfile fixture-pins.json.gz; then exit 1;fi
test ! -e no-export
"$RUN" backup:data --only translations --dir french --translationfile french/other.json.gz
test -s french/other.001.json.gz
SCRIPT
sql -c 'DELETE FROM "PinTranslation" WHERE "pinId"=1 AND locale=$$fr$$'
cli <<'SCRIPT'
cd /fixtures
"$RUN" create:data --only translations --dir french --translationfile french/other.json.gz
cp french/other.001.json.gz french/other.003.json.gz
if "$RUN" create:data --only translations --dir french --translationfile french/other.json.gz; then exit 1;fi
SCRIPT
[ "$(sql -c 'SELECT title FROM "PinTranslation" WHERE "pinId"=1 AND locale=$$fr$$')" = Essai ]
