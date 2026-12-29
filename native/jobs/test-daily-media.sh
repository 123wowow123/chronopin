#!/bin/sh
# Runs at the end of test-entertainment.sh on an isolated PostGIS service.
sql <<'SQL'
INSERT INTO "JobRun" (id,"jobId",slot,trigger,status,tasks) VALUES (351001,'news','test','manual','running','["steamPlayers","outcomePhotos","productLifecycle"]');
INSERT INTO "Pin"(id,"userId",title,"productName","utcStartDateTime","sourceUrl","utcCreatedDateTime") VALUES
 (351001,150,'Example Game launches','Game',now()+interval '2 days','https://store.steampowered.com/app/501/',now()),
 (351002,150,'Old example game','Game',now()-interval '40 days','https://store.steampowered.com/app/502/',now()-interval '45 days'),
 (351003,150,'Market fixture',NULL,now(),'https://polymarket.com/event/sample',now());
INSERT INTO "PinTag"("pinId",name,kind,source) VALUES (351001,'Gaming','category','user'),(351001,'Released','topic','user'),(351002,'Gaming','category','user');
SQL
cli <<'SCRIPT'
cd /fixtures
export CHRONOPIN_OFFLINE=1 CHRONOPIN_STEAM_CACHE=/fixtures/appdata.json CHRONOPIN_MARKET_ODDS=/fixtures/markets.json CHRONOPIN_THUMB_DIR=/fixtures/store CHRONOPIN_OUTCOME_FIXTURES=/fixtures/images
mkdir -p images store
echo '{"501":{"type":"game","name":"Example Game","comingSoon":false,"players":42}}' >appdata.json
echo '{"https://polymarket.com/event/sample":{"title":"Fixture odds","outcomes":[{"label":"Winner"},{"label":"Other"},{"label":"Runner"}]}}' >markets.json
cp fixture.png "images/$(printf %s https://example.org/photo.jpg | sha256sum | cut -d' ' -f1)"
"$RUN" jobs:mcp --run 351001 >results-media <<'RPC'
{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"product_lifecycle_sync","arguments":{}}}
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"steam_players_sync","arguments":{"days":14}}}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"steam_players_sync","arguments":{"days":14}}}
{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"outcome_photo_status","arguments":{}}}
{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"save_outcome_photos","arguments":{"pinId":351003,"photos":[{"label":"Winner","person":"Jane","imageSource":"https://example.org/photo.jpg","authorName":"Example","authorUrl":"https://example.org"},{"label":"Runner","person":"Joe","imageSource":"https://example.org/missing.jpg","authorName":"Example","authorUrl":"https://example.org"}]}}}
RPC
cat results-media
grep 'Fixture odds' results-media
test "$(grep -c '"isError":false' results-media)" -eq 5
SCRIPT
sql <<'SQL'
DO $$ BEGIN
 ASSERT (SELECT count(*) FROM "PinSteamApp" WHERE "pinId" IN (351001,351002))=1, 'new game only';
 ASSERT EXISTS(SELECT FROM "SteamPlayerDay" WHERE "appId"=501 AND samples=1 AND peak=42), 'initial sample';
 ASSERT EXISTS(SELECT FROM "PinTag" WHERE "pinId"=351001 AND name='Announced'), 'announced';
 ASSERT NOT EXISTS(SELECT FROM "PinTag" WHERE "pinId"=351001 AND name='Released'), 'future game';
 ASSERT EXISTS(SELECT FROM "PinTag" WHERE "pinId"=351002 AND name='Released'), 'released';
 ASSERT (SELECT count(*) FROM "PinOutcomePhoto" WHERE "pinId"=351003 AND label='Winner')=1, 'partial photo save';
 ASSERT (SELECT jsonb_array_length(actions) FROM "JobRun" WHERE id=351001)=5, 'task actions';
END $$;
SQL
