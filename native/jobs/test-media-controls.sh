# Sourced by test-entertainment.sh with an offline container and temporary DB.
sql <<'SQL'
INSERT INTO "Pin"(id,"userId",title,"productName","utcStartDateTime","sourceUrl") VALUES
 (351050,150,'Retained','Retained','2026-11-14','https://example.org/retained'),
 (351051,150,'New title launches','New title','2026-12-01','https://example.org/new');
INSERT INTO "PinTag"("pinId",name,kind,source) VALUES (351050,'Gaming','category','user'),(351051,'Gaming','category','user');
INSERT INTO "Medium"(id,type,"originalUrl","thumbName","thumbWidth","thumbHeight","authorName","authorUrl")
 SELECT 351050+i,'1','https://example.org/photo-'||i,'fixture-'||i||'.png',800,450,'Example','https://example.org' FROM generate_series(1,3) i;
INSERT INTO "PinMedium"("pinId","mediumId") VALUES (351050,351051),(351050,351052),(351050,351053);
SQL
cli <<'SCRIPT'
cd /fixtures
cp fixture.png store/fixture-1.png
cp fixture.png store/fixture-2.png
"$RUN" media:dedupe --dir store --pin 351050 --pin 351051 --distance 0 | grep '"distance":0'
"$RUN" media:dedupe --dir store --ids 351050,351051 --apply --distance 0 | grep '"unreadable":351053'
"$RUN" media:dedupe --dir store --pin 351050 --distance 0 | grep '"changes":\[\]'
"$RUN" media:top-up --ids 351050,351051 --min --delay 0 | grep '"selected":\[351051\]'
echo '[{"pinId":351050,"streaming":[{"url":"https://www.hulu.com/show"},{"url":"https://hulu.com/show2"}],"video":{},"episodes":{"episodeCount":8,"episodeStatus":"complete"}},{"pinId":351051,"video":{},"episodes":{"episodeCount":12,"episodeStatus":"ongoing"}}]' >shows.json
"$RUN" media:screen --file shows.json --streaming-only --apply
"$RUN" media:screen --file shows.json --streaming-only --apply
"$RUN" media:screen --file shows.json --skip-trailer all --pin 351051 --apply
"$RUN" media:alt-videos --file shows.json --category Gaming --offset 1 --from-id 351050 | grep '"pinId":351051'
echo '{"search:New title":[{"id":777,"type":"app","name":"New title"},{"id":778,"type":"app","name":"New title"}],"777":{"type":"game","name":"New title","releaseYear":1992},"778":{"type":"game","name":"New title","releaseYear":2026,"price":30,"platforms":["windows"],"descriptors":[]}}' >search-cache.json
"$RUN" merchants:steam --ids 351051 --cache search-cache.json --out found.json --pause 0 --apply
grep 'app/778/' found.json
"$RUN" games:info --ids 351051 --cache search-cache.json --out info-found.json --apply
grep '"body"' info-found.json
SCRIPT
sql <<'SQL'
DO $$ BEGIN
 ASSERT (SELECT array_agg("mediumId" ORDER BY id) FROM "PinMedium" WHERE "pinId"=351050 AND "utcDeletedDateTime" IS NULL)=ARRAY[351051,351053], 'dedupe order and unreadable';
 ASSERT (SELECT count(*) FROM "Merchant" WHERE "pinId"=351050 AND label='Hulu')=1, 'streaming provider upsert';
 ASSERT (SELECT "episodeCount" FROM "Pin" WHERE id=351050) IS NULL, 'streaming-only isolation';
 ASSERT (SELECT "episodeCount" FROM "Pin" WHERE id=351051)=12, 'episode count';
 ASSERT (SELECT count(*) FROM "PinMedium" WHERE "pinId"=351051)=0, 'skipped trailer';
 ASSERT (SELECT url FROM "Merchant" WHERE "pinId"=351051)='https://store.steampowered.com/app/778/', 'release year disambiguation';
 ASSERT (SELECT source FROM "PinGameInfo" WHERE "pinId"=351051)='steam', 'game info';
END $$;
SQL
# Console-only metadata and score-only results without any Steam listing.
sql <<'SQL'
INSERT INTO "Pin"(id,"userId",title,"productName","utcStartDateTime","sourceUrl") VALUES
 (351062,150,'Console Fixture','Console Fixture','2026-02-10','https://example.org/console'),
 (351063,150,'Independent Fixture','Independent Fixture','2026-02-11','https://example.org/critic'),
 (351064,150,'Ambiguous Fixture','Ambiguous Fixture','2026-02-12','https://example.org/ambiguous');
INSERT INTO "PinTag"("pinId",name,kind,source)
 SELECT id,'Gaming','category','user' FROM "Pin" WHERE id BETWEEN 351062 AND 351064;
UPDATE "PinGameInfo" SET source='hand' WHERE "pinId"=351051;
SQL
cli <<'SCRIPT'
cd /fixtures
export CHRONOPIN_OFFLINE=1
cat >game-providers.json <<'JSON'
{
 "778":{"type":"game","name":"New title","platforms":["linux"],"descriptors":[],"metacritic":{"score":83,"url":"https://www.metacritic.com/game/example/?source=steam"}},
 "reviews:778":{"query_summary":{"total_positive":45,"total_negative":5}},
 "game:app:778":[{"item":"Q22","type":"Q7889","app":"778","by":"Q150248","score":"76/100"}],
 "game:Console Fixture":[
 {"item":"Q123","type":"Q7889","itemLabel":"Console Fixture","year":"2026","plLabel":"Nintendo Switch 2","pegiLabel":"PEGI 12","by":"Q150248","score":"84/100","mc":"game/console-fixture","oc":"111"},
 {"item":"Q124","type":"Q7889","itemLabel":"Console Fixture","year":"2030","plLabel":"Windows"},
 {"item":"Q125","type":"Q11424","itemLabel":"Console Fixture","year":"2026","plLabel":"Windows"}],
 "opencritic:111":"&q;topCriticScore&q;:88.6,&q;percentile&q;:95",
 "game:Independent Fixture":[{"item":"Q200","type":"Q7889","itemLabel":"Independent Fixture","year":"2026","by":"Q21039459","score":"90%","oc":"222"}],
 "game:Ambiguous Fixture":[{"item":"Q201","type":"Q7889","itemLabel":"Ambiguous Fixture","year":"2026","plLabel":"Linux"},{"item":"Q202","type":"Q7889","itemLabel":"Ambiguous Fixture","year":"2026","plLabel":"Windows"}]
}
JSON
for pass in 1 2; do
 "$RUN" games:info --cache game-providers.json --ids 351051,351062,351063,351064 --out "game-posts-$pass.json" --apply
done
cmp game-posts-1.json game-posts-2.json
grep -q 'OpenCritic' game-posts-1.json
SCRIPT
sql <<'SQL'
DO $$ BEGIN
 ASSERT EXISTS (SELECT FROM "PinGameInfo" WHERE "pinId"=351051 AND source='hand' AND platforms='["windows"]'::jsonb), 'protect reviewed platforms';
 ASSERT EXISTS (SELECT FROM "PinRating" WHERE "pinId"=351051 AND source='Steam' AND score=90), 'Steam review ratio';
 ASSERT EXISTS (SELECT FROM "PinRating" WHERE "pinId"=351051 AND source='Metacritic' AND score=83), 'prefer Steam Metacritic';
 ASSERT EXISTS (SELECT FROM "PinGameInfo" WHERE "pinId"=351062 AND source='wikidata' AND platforms='["switch2"]'::jsonb AND "maturityBoard"='PEGI' AND "maturityRating"='12'), 'console release identity';
 ASSERT EXISTS (SELECT FROM "PinRating" WHERE "pinId"=351062 AND source='OpenCritic' AND score=89), 'OpenCritic update';
 ASSERT EXISTS (SELECT FROM "PinRating" WHERE "pinId"=351063 AND source='OpenCritic' AND score=90), 'score without platform facts';
 ASSERT NOT EXISTS (SELECT FROM "PinGameInfo" WHERE "pinId" IN (351063,351064)), 'ambiguous match or missing facts';
END $$;
SQL
