INSERT INTO "HeavyUserPlan" ("userId", "plan", "stripeCustomerId", "lastSessionId", "status", "currentPeriodEnd")
       VALUES ($1, 'month', $2, $3, 'paid', now() + make_interval(days => $4))
       ON CONFLICT ("userId") DO UPDATE SET
         "plan" = CASE WHEN "HeavyUserPlan"."plan" = 'subscription' AND "HeavyUserPlan"."status" IN ('active', 'trialing', 'past_due') THEN 'subscription' ELSE 'month' END,
         "stripeCustomerId" = COALESCE(EXCLUDED."stripeCustomerId", "HeavyUserPlan"."stripeCustomerId"),
         "lastSessionId" = EXCLUDED."lastSessionId",
         "status" = CASE WHEN "HeavyUserPlan"."plan" = 'subscription' AND "HeavyUserPlan"."status" IN ('active', 'trialing', 'past_due') THEN "HeavyUserPlan"."status" ELSE 'paid' END,
         "currentPeriodEnd" = GREATEST(now(), COALESCE("HeavyUserPlan"."currentPeriodEnd", now())) + make_interval(days => $4),
         "utcUpdatedDateTime" = now()
       WHERE "HeavyUserPlan"."lastSessionId" IS DISTINCT FROM EXCLUDED."lastSessionId"
       RETURNING "userId"
