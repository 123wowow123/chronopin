#!/bin/sh
# Sourced inside test.sh's isolated PostGIS network only.
sql <<'SQL'
INSERT INTO "JobRun"(id,"jobId",slot,trigger,status) VALUES (990011,'news','fixture','manual','running');
INSERT INTO "Pin"(id,"userId",title,"sourceUrl","utcStartDateTime","dateConfidence","productName",address)
VALUES (350020,17,'Prediction fixture','https://polymarket.com/event/example-fixture',now()-interval '1 day','estimated','Test item',NULL),
(350021,17,'Test event','https://example.org/event',now()+interval '1 hour','confirmed',NULL,'Hall A');
INSERT INTO "PinTag"("pinId",name,kind,source) VALUES(350020,'Electronics','category','user'),(350021,'Conference','category','user');
INSERT INTO "PinDuplicate"("pinId","otherPinId",reason,status) VALUES (350020,350021,'similar','suggested');
SQL
cli <<'SCRIPT'
cd /fixtures
export CHRONOPIN_OFFLINE=1 CHRONOPIN_TRENDS_FILE=/fixtures/feed.xml CHRONOPIN_OIL_FILE=/fixtures/empty.json CHRONOPIN_STORM_DIR=/fixtures CHRONOPIN_EVENTS_DIR=/fixtures CHRONOPIN_CHART_FILE=/fixtures/chart.json CHRONOPIN_PREDICTIONS_FILE=/fixtures/daily-odds.json
echo '{"points":[{"name":"test","year":2026,"pinId":350020,"elo":1250,"price":1.0}]}' >chart.json
echo '{"odds":{"https://polymarket.com/event/example-fixture":{"closed":false,"outcomes":[{"label":"Yes","probability":0.5}]}}}' >daily-odds.json
echo '<item><title>Forecast launch</title><ht:approx_traffic>50000+</ht:approx_traffic></item>' >feed.xml
echo '{"markets":[]}' >empty.json
echo '{"events":[]}' >storms.json
echo '<a href="/tickets">Tickets</a>' >event-350021-0.html
"$RUN" jobs:mcp --run 990011 >daily.jsonl <<'RPC'
{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"restaurant_regions","arguments":{}}}
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"product_candidates","arguments":{}}}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"review_research_gaps","arguments":{}}}
{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"factory_profile_gaps","arguments":{}}}
{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"model_rubric_gaps","arguments":{}}}
{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"product_sales_status","arguments":{}}}
{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"product_competitor_gaps","arguments":{}}}
{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"forecast_candidates","arguments":{}}}
{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"market_impact_candidates","arguments":{}}}
{"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"duplicate_pairs","arguments":{}}}
{"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"predicted_pins","arguments":{}}}
{"jsonrpc":"2.0","id":12,"method":"tools/call","params":{"name":"predicted_date_checks","arguments":{}}}
{"jsonrpc":"2.0","id":13,"method":"tools/call","params":{"name":"model_scores","arguments":{}}}
{"jsonrpc":"2.0","id":14,"method":"tools/call","params":{"name":"pin_health_scan","arguments":{}}}
{"jsonrpc":"2.0","id":15,"method":"tools/call","params":{"name":"google_trends","arguments":{}}}
{"jsonrpc":"2.0","id":16,"method":"tools/call","params":{"name":"oil_commodity_markets","arguments":{}}}
{"jsonrpc":"2.0","id":17,"method":"tools/call","params":{"name":"storm_tracks","arguments":{"dry":true}}}
{"jsonrpc":"2.0","id":18,"method":"tools/call","params":{"name":"check_pin_health","arguments":{"pinId":350020,"references":true}}}
{"jsonrpc":"2.0","id":19,"method":"tools/call","params":{"name":"pending_event_info","arguments":{"limit":4}}}
{"jsonrpc":"2.0","id":20,"method":"tools/call","params":{"name":"record_event_info","arguments":{"readings":[{"pinId":350021,"ticketUrl":"https://example.org/tickets"}]}}}
{"jsonrpc":"2.0","id":21,"method":"tools/call","params":{"name":"decide_duplicate","arguments":{"pinId":350021,"otherPinId":350020,"decision":"different","reasoning":"Distinct events and dates"}}}
{"jsonrpc":"2.0","id":22,"method":"tools/call","params":{"name":"save_product_blurb","arguments":{"blurb":"Fixture product line","sourceUrl":"https://example.org/product","pinId":350020}}}
{"jsonrpc":"2.0","id":23,"method":"tools/call","params":{"name":"save_market_impact","arguments":{"weight":2,"reason":"Test event","assets":"AAA","pinId":350020}}}
{"jsonrpc":"2.0","id":24,"method":"tools/call","params":{"name":"save_pin_forecast","arguments":{"outcome":"Example","probability":63,"reasoning":"Sample evidence","pinId":350020}}}
{"jsonrpc":"2.0","id":25,"method":"tools/call","params":{"name":"save_model_tables","arguments":{"charts":[{"title":"Speed","unit":"s","bars":[{"label":"A","value":2},{"label":"B","value":3}]}],"pinId":350020}}}
{"jsonrpc":"2.0","id":26,"method":"tools/call","params":{"name":"save_model_training","arguments":{"parametersBillions":5,"sourceUrl":"https://example.org/model","pinId":350020}}}
{"jsonrpc":"2.0","id":27,"method":"tools/call","params":{"name":"save_pin_sales","arguments":{"figures":[{"metric":"units","value":23,"asOf":"2026-01-02","sourceUrl":"https://example.org/sales"}],"pinId":350020}}}
{"jsonrpc":"2.0","id":28,"method":"tools/call","params":{"name":"save_product_competitors","arguments":{"competitors":[{"name":"Another model","rank":1,"sourceUrl":"https://example.org/competitor"}],"pinId":350020}}}
{"jsonrpc":"2.0","id":29,"method":"tools/call","params":{"name":"save_researched_reviews","arguments":{"table":"PinCriticReview","reviews":[{"title":"Review","quote":"Durable product","publishedDate":"2026-01-02","url":"https://example.org/review","sentiment":0.4}],"basis":"Review excerpt","pinId":350020}}}
RPC
if grep -E '"isError":true|"error":' daily.jsonl; then exit 1; fi
[ "$(grep -c '"isError":false' daily.jsonl)" -eq 29 ]
grep -q 'missed' daily.jsonl
grep -q 'Fixture product line\|reviewRubric' daily.jsonl
"$RUN" jobs:mcp --run 990011 >refused.jsonl <<'RPC'
{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"decide_duplicate","arguments":{"pinId":350020,"otherPinId":350021,"decision":"same","reasoning":"Try twice"}}}
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"save_market_impact","arguments":{"pinId":350020,"weight":11,"reason":"bad"}}}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"read_page","arguments":{"url":"http://localhost/"}}}
{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"check_image","arguments":{"url":"http://127.0.0.1/"}}}
RPC
[ "$(grep -c '"isError":true' refused.jsonl)" -eq 4 ]
SCRIPT
sql <<'SQL'
DO $$ BEGIN
IF (SELECT count(*) FROM "PinDuplicate" WHERE "pinId"=350020 AND status='rejected' AND verdict='different')<>1
 OR NOT EXISTS(SELECT FROM "PinEventInfo" WHERE "pinId"=350021 AND "ticketUrl"='https://example.org/tickets')
 OR NOT EXISTS(SELECT FROM "PinMarketImpact" WHERE "pinId"=350020 AND weight=2)
 OR NOT EXISTS(SELECT FROM "PinForecast" WHERE "pinId"=350020 AND probability=63)
 OR NOT EXISTS(SELECT FROM "ProductBlurb" WHERE "pinId"=350020 AND blurb='Fixture product line')
 OR NOT EXISTS(SELECT FROM "PinModelTraining" WHERE "pinId"=350020 AND "parametersBillions"=5)
 OR NOT EXISTS(SELECT FROM "PinSales" WHERE "pinId"=350020 AND value=23)
 OR NOT EXISTS(SELECT FROM "PinCompetitor" WHERE "pinId"=350020 AND rank=1)
 OR NOT EXISTS(SELECT FROM "PinCriticReview" WHERE "pinId"=350020 AND reviews->0->>'quote'='Durable product')
 OR NOT EXISTS(SELECT FROM "PinPerf" WHERE "pinId"=350020 AND jsonb_array_length(charts)=1)
 OR (SELECT jsonb_array_length(actions) FROM "JobRun" WHERE id=990011)<>10 THEN
 RAISE EXCEPTION 'Daily writes or audit incomplete';
END IF;
END $$;
SQL
sql <<'SQL'
UPDATE "JobRun" SET status='ok',"utcFinishedDateTime"=now() WHERE id=990011;
INSERT INTO "AppSetting"(key,value,"userId","utcUpdatedDateTime") VALUES ('dailyJobs','{"jobs":[{"id":"news","enabled":true,"timeZone":"America/Los_Angeles","times":["06:00"],"tasks":["revisits"],"maxNewPins":0,"maxUpdates":0}]}',17,now()) ON CONFLICT(key) DO UPDATE SET value=excluded.value;
SQL
cli <<'SCRIPT'
export CHRONOPIN_OFFLINE=1
"$RUN" jobs:tick --dry-run --at 2026-12-29T14:30:00Z | grep 'news@2026-12-29T06:00 America/Los_Angeles'
"$RUN" jobs:tick --dry-run --at 2026-12-29T17:01:00Z | grep '"due":\[\]'
if "$RUN" jobs:tick --at 2026-12-29T14:30:00Z; then exit 1; fi
SCRIPT
sql <<'SQL'
INSERT INTO "JobRun"(id,"jobId",slot,trigger,status) VALUES (990012,'news','news@2026-12-29T06:00 America/Los_Angeles','schedule','running');
SQL
cli <<'SCRIPT'
export CHRONOPIN_OFFLINE=1
"$RUN" jobs:tick --dry-run --at 2026-12-29T14:30:00Z | grep '"due":\[\]'
echo '{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"save_product_blurb","arguments":{"pinId":350020,"blurb":"exceed budget"}}}' | "$RUN" jobs:mcp --run 990012 |grep 'limit reached'
SCRIPT
[ "$(sql -c 'SELECT blurb FROM "ProductBlurb" WHERE "pinId"=350020')" = 'Fixture product line' ]
