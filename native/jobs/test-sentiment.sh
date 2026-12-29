#!/bin/sh
# Isolated disposable database. Replay the model envelopes, never send text.
sql <<'SQL'
INSERT INTO "Company"(id,name) VALUES(351111,'Fixture company');
UPDATE "Pin" SET "companyId"=351111 WHERE id=1;
INSERT INTO "Comment"(id,text,"userId","pinId") VALUES(351111,'A good day',150,1);
INSERT INTO "PinCriticReview"("pinId",reviews) VALUES(1,'[{"url":"https://example.org/fixture","title":"A review","quote":"Not a favorite","publishedDate":"2026-01-01"}]');
SQL
cli <<'SCRIPT'
cd /fixtures
"$RUN" companies:sentiment --export pin-tasks.json
grep -q '"companyId": 351111' pin-tasks.json
grep -q '"knownProducts": \[' pin-tasks.json
test "$(stat -c %a pin-tasks.json)" = 600
echo '[{"content":[{"type":"text","text":"{\"sentiment\":0.612,\"product\":\"Game\"}"}]}]' >pin-score.json
"$RUN" companies:sentiment --workers 2 --responses pin-score.json | grep '"scored":1'
echo '[{"id":99,"sentiment":1.5}]' >comment-score.json
"$RUN" comments:sentiment --responses comment-score.json | grep '"scored":1'
echo '[{"sentiment":-0.625}]' >review-score.json
"$RUN" reviews:sentiment --responses review-score.json | grep '"scored":1'
SCRIPT
sql <<'SQL'
DO $$ BEGIN
 ASSERT EXISTS(SELECT FROM "PinSentiment" WHERE "pinId"=1 AND product='Game' AND abs(sentiment-0.61)<0.001), 'pin score';
 ASSERT EXISTS(SELECT FROM "Comment" WHERE id=351111 AND sentiment=1), 'comment identity and clamp';
 ASSERT EXISTS(SELECT FROM "PinCriticReview" WHERE "pinId"=1 AND (reviews->0->>'sentiment')::numeric=-0.62), 'review rounded';
END $$;
UPDATE "PinSentiment" SET "productHash"=NULL,product=NULL WHERE "pinId"=1;
SQL
hash=$(sql -c 'SELECT left("textHash",12) FROM "PinSentiment" WHERE "pinId"=1')
printf '[{"id":1,"textHash":"%s"}]\n' "$hash" | docker exec -i "$name-cli" sh -c 'cat >/fixtures/needed.json'
cli <<'SCRIPT'
cd /fixtures
echo '[{"sentiment":-1,"product":"Game Two"}]' >only-product.json
"$RUN" companies:sentiment --products --responses only-product.json | grep '"scored":1'
"$RUN" companies:sentiment --prod --needed needed.json --export matched.json
grep 'Game Two' matched.json
if "$RUN" companies:sentiment --prod --needed needed.json --send; then exit 1;fi
SCRIPT
sql <<'SQL'
DO $$ BEGIN
 ASSERT EXISTS(SELECT FROM "PinSentiment" WHERE "pinId"=1 AND product='Game Two' AND abs(sentiment-0.61)<0.001), 'product-only preserved score';
END $$;
DELETE FROM "PinCriticReview" WHERE "pinId"=1;
DELETE FROM "PinSentiment" WHERE "pinId"=1;
DELETE FROM "Comment" WHERE id=351111;
UPDATE "Pin" SET "companyId"=NULL WHERE id=1;
DELETE FROM "Company" WHERE id=351111;
SQL
