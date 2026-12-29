INSERT INTO "PrepaidPlan" ("userId", "plan", "stripeSessionId", "utcStartDateTime", "utcEndDateTime")
       SELECT $1, $2, $3, s.start, s.start + make_interval(days => $4)
       FROM (SELECT GREATEST(now(), COALESCE(max("utcEndDateTime"), now())) AS start FROM "PrepaidPlan" WHERE "userId" = $1 AND "plan" = $2) s
       ON CONFLICT ("stripeSessionId") DO NOTHING
       RETURNING "id"
