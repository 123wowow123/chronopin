#!/bin/sh
# Sourced after daily media fixture. Odds, history and listings are synthetic.
sql <<'SQL'
UPDATE "Pin" SET "dateConfidence"='estimated' WHERE id=351003;
INSERT INTO "Pin"(id,"userId",title,"utcStartDateTime","sourceUrl") VALUES(351004,150,'Historical market',now(),'https://polymarket.com/event/history');
SQL
cli <<'SCRIPT'
cd /fixtures
export CHRONOPIN_PREDICTIONS_FILE=/fixtures/predictions.json
cat > predictions.json <<'JSON'
{
 "now":"2026-10-01T00:00:00Z",
 "polyWeek":[{"title":"A test market","slug":"sample","volume":"42000","markets":[{"outcomePrices":"[0.4,0.6]"}]}],
 "kalshiNew":[{"event_ticker":"KXSPACE-X","close_time":"2026-12-30T00:00:00Z","volume_fp":"30000","last_price_dollars":"0.7"}],
 "kalshiOdds":{"KXSPACE-X":{"title":"Space flight","outcomes":[{"label":"yes","probability":0.7}]}},
 "odds":{"https://polymarket.com/event/sample":{"closed":false,"title":"A test market","outcomes":[{"label":"Yes","probability":0.4},{"label":"No","probability":0.6}]} }
}
JSON
"$RUN" jobs:mcp --run 351001 >pred-live <<'RPC'
{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"prediction_markets","arguments":{}}}
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"prediction_accuracy","arguments":{}}}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"prediction_accuracy","arguments":{"apply":true}}}
{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"prediction_accuracy","arguments":{"apply":true}}}
RPC
cat pred-live
test "$(grep -c '"isError":false' pred-live)" -eq 4
grep -q 'Space flight' pred-live
grep -q 'coveredByPin.*351003' pred-live
cat >predictions.json <<'JSON'
{"odds":{
 "https://polymarket.com/event/sample":{"closed":true,"title":"A test market","outcomes":[{"label":"Yes","probability":1},{"label":"No","probability":0}]},
 "https://polymarket.com/event/history":{"closed":true,"title":"A settled market","closeTime":"2026-01-08T00:00:00Z","outcomes":[{"label":"Yes","history":"polymarket:ID","probability":0.5}]}
},"history":{"polymarket:ID":{"history":[{"t":1767225599,"p":0.61},{"t":1767225601,"p":0.99}]}}}
JSON
"$RUN" jobs:mcp --run 351001 >pred-settled <<'RPC'
{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"prediction_accuracy","arguments":{"apply":true}}}
{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"prediction_accuracy","arguments":{"historical":true,"apply":true}}}
RPC
cat pred-settled
test "$(grep -c '"isError":false' pred-settled)" -eq 2
SCRIPT
sql <<'SQL'
DO $$ BEGIN
 ASSERT EXISTS (SELECT FROM "PredictionRecord" WHERE "pinId"=351003 AND status='resolved' AND basis='live' AND outcomes->0->>'probability'='0.4'), 'live record survives settlement';
 ASSERT EXISTS (SELECT FROM "PredictionRecord" WHERE "pinId"=351004 AND status='void' AND basis='historical' AND outcomes->0->>'probability'='0.61' AND "utcSnapshotDateTime"='2026-01-01T00:00Z'), 'no lookahead';
END $$;
SQL
